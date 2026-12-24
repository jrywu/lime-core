//! The C interface of the added phrases for LIME on Android and iOS. `lime_phrases.h` describes it.
//!
//! Safety: the host keeps each input alive until the call returns. The callback must not throw.
use crate::check::text;
use crate::common;
use crate::learn::{self, Side};
use crate::failure::{Code, Failure, Result, fail};
use crate::lime_files::{FileResult, INTERNAL, Utf8};
use crate::phrases::{self, COUNT_USE, Change, Phrase, State, Table};
use crate::sqlite::Connection;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[repr(C)]
pub struct Unit {
    pub(crate) key: Utf8,
    pub(crate) character: Utf8,
}

type Visit = unsafe extern "C" fn(*mut c_void, Utf8, i32, *const Unit, usize);

pub(crate) fn run(work: impl FnOnce() -> Result<()>) -> FileResult {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(())) => FileResult { code: 0, sqlite: 0 },
        Ok(Err(Failure { code, sqlite, .. })) => FileResult { code: code as i32, sqlite },
        Err(_) => FileResult { code: INTERNAL, sqlite: 0 },
    }
}

/// Open the live learning file. Its journal mode stays.
fn open(path: Utf8, read_only: bool) -> Result<Connection> {
    let mut db = Connection::open(text(&path.path()?)?, read_only)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    common::erase_deleted(&mut db)?;
    Ok(db)
}

/// A new phrase, or a phrase that can be in the file.
type Make = fn(Option<Table>, &[(String, String)]) -> Option<Phrase>;

/// An empty name is for a phrase of the list with an unknown prefix.
unsafe fn phrase(make: Make, table: Utf8, units: *const Unit, count: usize) -> Result<Phrase> {
    let read = || {
        // The limit protects the read of the array.
        if units.is_null() || count > phrases::UNITS {
            return None;
        }
        let units = unsafe { std::slice::from_raw_parts(units, count) };
        // An old row can have an empty key.
        let key = |key: &Utf8| if key.is_empty() { Ok(String::new()) } else { key.text("key").map(String::from) };
        let units: Result<Vec<_>> =
            units.iter().map(|u| Ok((key(&u.key)?, u.character.text("character")?.to_string()))).collect();
        let table = if table.is_empty() { None } else { Some(Table::named(table.text("table").ok()?)?) };
        make(table, &units.ok()?)
    };
    read().map_or_else(|| fail(Code::Argument, "phrase"), Ok)
}

unsafe fn write(output: *mut i32, value: i32) {
    if !output.is_null() {
        unsafe { output.write(value) };
    }
}

/// The options for iOS. The values are a part of the C interface.
const KEYBOARD: i32 = 2;
const APP: i32 = 4;

/// Add or block a phrase, also for the other file on iOS.
unsafe fn mark(
    learning: Utf8, table: Utf8, units: *const Unit, count: usize, options: i32, generation: i32, before: *mut i32, block: bool,
) -> FileResult {
    run(|| {
        let side = match options & !COUNT_USE {
            0 => Side::One,
            KEYBOARD => Side::Keyboard,
            APP => Side::App,
            _ => return fail(Code::Argument, "options"),
        };
        let count_use = options & COUNT_USE != 0;
        if block && count_use {
            return fail(Code::Argument, "options");
        }
        let make: Make = if block { |table, units| Phrase::removed_in(table?, units) } else { |table, units| Phrase::new_in(table?, units) };
        let phrase = unsafe { phrase(make, table, units, count) }?;
        let mut db = open(learning, false)?;
        let (context, word) = phrase.row();
        let state = learn::Change { context, word, block, count_use, side, generation }.write(&mut db)?;
        db.close()?;
        unsafe { write(before, state as i32) };
        Ok(())
    })
}

unsafe fn change(
    learning: Utf8, table: Utf8, units: *const Unit, count: usize, options: i32, generation: i32, before: *mut i32, change: Change,
) -> FileResult {
    run(|| {
        let phrase = unsafe { phrase(Phrase::stored_in, table, units, count) }?;
        let mut db = open(learning, false)?;
        let state = phrase.change(&mut db, change, options, generation)?;
        db.close()?;
        unsafe { write(before, state as i32) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_phrase_add(
    learning: Utf8, table: Utf8, units: *const Unit, count: usize, options: i32, generation: i32, before: *mut i32,
) -> FileResult {
    unsafe { mark(learning, table, units, count, options, generation, before, false) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_phrase_block(
    learning: Utf8, table: Utf8, units: *const Unit, count: usize, options: i32, generation: i32, before: *mut i32,
) -> FileResult {
    unsafe { mark(learning, table, units, count, options, generation, before, true) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_phrase_remove(
    learning: Utf8, table: Utf8, units: *const Unit, count: usize, options: i32, generation: i32, before: *mut i32,
) -> FileResult {
    unsafe { change(learning, table, units, count, options, generation, before, Change::Remove) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_phrase_state(
    learning: Utf8, table: Utf8, units: *const Unit, count: usize, state: *mut i32,
) -> FileResult {
    run(|| {
        let phrase = unsafe { phrase(Phrase::stored_in, table, units, count) }?;
        let found = phrase.state(&mut open(learning, true)?)?;
        unsafe { write(state, found as i32) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_phrase_list(learning: Utf8, visit: Option<Visit>, context: *mut c_void) -> FileResult {
    run(|| {
        let Some(visit) = visit else { return fail(Code::Argument, "visit") };
        // The file is closed before the first call, so the host can use the other functions there.
        let phrases = phrases::list(&mut open(learning, true)?)?;
        for phrase in &phrases {
            let units: Vec<_> =
                phrase.units.iter().map(|(key, ch)| Unit { key: Utf8::view(key), character: Utf8::view(ch) }).collect();
            let table = phrase.units.first().and_then(|(key, _)| Table::of(key)).map_or("", Table::name);
            unsafe { visit(context, Utf8::view(table), State::Added as i32, units.as_ptr(), units.len()) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_phrase_generation(learning: Utf8, generation: *mut i32) -> FileResult {
    run(|| {
        let found = common::generation(&mut open(learning, true)?)?;
        unsafe { write(generation, found) };
        Ok(())
    })
}

#[cfg(test)]
mod tests;
