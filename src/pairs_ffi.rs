//! The C interface of the pairs for LIME on Android and iOS. `lime_pairs.h` describes it.
//!
//! Safety: the host keeps each input alive until the call returns. The callback must not throw.
use crate::check::text;
use crate::common::{self, attach_read_only};
use crate::failure::{Code, fail};
use crate::ld_ffi::run;
use crate::learn::{PairChange, Side, clear_pairs};
use crate::learn_ffi::file;
use crate::lime_files::{FileResult, Utf8};
use crate::pairs;
use crate::renew;
use crate::sqlite::Connection;
use std::collections::HashSet;
use std::ffi::c_void;

fn complete_model(db: &mut Connection, schema: &str) -> crate::sqlite::Result<bool> {
    if !renew::has_model(db, schema)? || !common::exists(db, schema, "metadata")? {
        return Ok(false);
    }
    let sql = match schema {
        "main" => c"SELECT 1 FROM main.metadata WHERE key='ngram_data'",
        "supplied" => c"SELECT 1 FROM supplied.metadata WHERE key='ngram_data'",
        _ => return Err(1),
    };
    let mut stmt = db.query(sql, &[])?;
    Ok(stmt.next()?)
}

/// The options. The values are a part of the C interface, and `KEYBOARD` and `APP` are the values of `lime_phrases.h`.
const ADDED: i32 = 1;
const KEYBOARD: i32 = 2;
const APP: i32 = 4;

#[repr(C)]
pub struct View {
    first: Utf8,
    second: Utf8,
    uses: i32,
    state: i32,
}

type Visit = unsafe extern "C" fn(*mut c_void, *const View, usize);

/// Two texts with all their characters. lime_pair_list can give each text of a row, also one with a control character.
fn texts(first: Utf8, second: Utf8) -> crate::failure::Result<[Vec<u16>; 2]> {
    let read = |text: &Utf8| text.bytes().and_then(|bytes| std::str::from_utf8(bytes).ok()).map(|text| text.encode_utf16().collect());
    match [read(&first), read(&second)] {
        [Some(first), Some(second)] => Ok([first, second]),
        _ => fail(Code::Argument, "pair"),
    }
}

fn change(database: Utf8, first: Utf8, second: Utf8, options: i32, generation: i32, removed: bool) -> FileResult {
    run(|| {
        let side = match options & !ADDED {
            0 => Side::One,
            KEYBOARD => Side::Keyboard,
            APP => Side::App,
            _ => return fail(Code::Argument, "options"),
        };
        let added = options & ADDED != 0;
        if added && removed {
            return fail(Code::Argument, "options");
        }
        let ([first, second], path) = (texts(first, second)?, file(database)?);
        let mut db = Connection::open(text(&path)?, true)?;
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        let Some(first) = pairs::texts(&mut db, &first, &second, added)? else { return fail(Code::Argument, "pair") };
        db.close()?;
        let change = PairChange { first, second: &second, removed, added, side, generation };
        Ok(change.write(text(&path)?)?)
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_pair_remove(database: Utf8, first: Utf8, second: Utf8, options: i32, generation: i32) -> FileResult {
    change(database, first, second, options, generation, true)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_pair_allow(database: Utf8, first: Utf8, second: Utf8, options: i32, generation: i32) -> FileResult {
    change(database, first, second, options, generation, false)
}

/// Restore the deleted supplied pairs in one transaction.
#[unsafe(no_mangle)]
unsafe extern "C" fn lime_pair_restore(database: Utf8, supplied: Utf8, options: i32, generation: i32) -> FileResult {
    run(|| {
        if options != 0 {
            return fail(Code::Argument, "options");
        }
        let (database, supplied) = (file(database)?, file(supplied)?);
        if database == supplied {
            return fail(Code::Argument, "paths");
        }
        let mut db = Connection::open(text(&database)?, false)?;
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
        attach_read_only(&db, "supplied", text(&supplied)?)?;
        let (mut wrong_model, mut time_overflow) = (false, false);
        let result = db.write(|db| {
            common::current(db, generation)?;
            if !complete_model(db, "main")? || !complete_model(db, "supplied")? {
                wrong_model = true;
                return Err(1);
            }
            let mut supplied_rows = HashSet::new();
            let mut stmt = db.query(c"SELECT context,word FROM supplied.ngram WHERE basescore IS NOT NULL", &[])?;
            while stmt.next()? {
                supplied_rows.insert((stmt.text(0)?, stmt.text(1)?));
            }
            drop(stmt);
            let mut changed = false;
            for decision in pairs::all(db)?.into_iter().filter(|one| one.removed) {
                let (context, word) = pairs::row(&decision.first, &decision.second);
                if !supplied_rows.contains(&(context.into_owned(), word.into_owned())) {
                    continue;
                }
                if decision.time >= common::LAST_TIME {
                    time_overflow = true;
                    return Err(1);
                }
                changed |= pairs::restore(db, &decision.first, &decision.second)?;
            }
            if changed {
                crate::learn::changed(db)?;
            }
            Ok(())
        });
        if wrong_model {
            return fail(Code::OtherSchema, "model");
        }
        if time_overflow {
            return fail(Code::TooLarge, "pair time");
        }
        result?;
        db.close()?;
        Ok(())
    })
}

/// The keyboard has no list to empty, so `KEYBOARD` is an error.
#[unsafe(no_mangle)]
unsafe extern "C" fn lime_pair_clear(database: Utf8, options: i32, generation: i32) -> FileResult {
    run(|| {
        let side = match options {
            0 => Side::One,
            APP => Side::App,
            _ => return fail(Code::Argument, "options"),
        };
        Ok(clear_pairs(text(&file(database)?)?, side, generation)?)
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_pair_list(database: Utf8, visit: Option<Visit>, context: *mut c_void) -> FileResult {
    run(|| {
        let Some(visit) = visit else { return fail(Code::Argument, "visit") };
        let mut db = Connection::open(text(&file(database)?)?, true)?;
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        // One transaction, so that both tables are from the same moment
        db.execute(c"BEGIN", &[])?;
        let found = pairs::list(&mut db)?;
        // The file is closed before the call, so the host can use the other functions there.
        db.close()?;
        let texts: Vec<_> = found.iter().map(|one| [&one.first, &one.second].map(|text| String::from_utf16_lossy(text))).collect();
        let list: Vec<_> = found
            .iter()
            .zip(&texts)
            .map(|(one, text)| View {
                first: Utf8::view(&text[0]),
                second: Utf8::view(&text[1]),
                uses: one.uses,
                state: one.removed.map_or(0, |removed| if removed { 2 } else { 1 }),
            })
            .collect();
        unsafe { visit(context, list.as_ptr(), list.len()) };
        Ok(())
    })
}

#[cfg(test)]
mod tests;
