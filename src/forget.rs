//! Delete the learned places `@#table/code` of one table. LIME needs it if the user removes an input method without its learned
//! words, or imports a table without them.
//!
//! On iOS, the app and the keyboard have one file each, and in the exchange the larger count wins. So `lime_core` keeps a marker
//! for each table, with the time of the deletion. It works as the generation of a reset, but only for one table: the file with the
//! smaller marker deletes its rows and its waiting uses of this table, and takes the marker. A use after that counts from zero.
//!
//! A merge of a package and a restore do not read the markers. The user starts them on purpose, so they can bring the rows back.
use crate::common;
use crate::converter;
use crate::sqlite::{Connection, Result};
use std::collections::BTreeMap;
use std::ffi::CString;

/// The start of the key in `lime_core`. The name of the table follows. include/lime_learn.h has this text too.
const KEY: &str = "lime_forgotten/";

/// The table and the time of its last deletion
pub type Markers = BTreeMap<String, i32>;

fn wide(text: impl ToString) -> Vec<u16> {
    text.to_string().encode_utf16().collect()
}

/// The name can be in SQL text without quotes.
pub fn is_name(table: &str) -> bool {
    !table.is_empty() && table.bytes().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_')
}

/// The markers of a file, the time as text. Another text after the start of the key is from a later version.
pub fn markers(db: &Connection, schema: &str) -> Result<Markers> {
    let mut result = Markers::new();
    if !common::exists(db, schema, "lime_core")? {
        return Ok(result);
    }
    let sql = format!("SELECT substr(key,{}),CAST(value AS INTEGER) FROM {schema}.lime_core WHERE key GLOB '{KEY}*'", KEY.len() + 1);
    let mut stmt = db.once(&CString::new(sql).map_err(|_| 1)?)?;
    while stmt.next()? {
        let table = String::from_utf16_lossy(&stmt.text(0)?);
        if is_name(&table) {
            result.insert(table, stmt.int(1));
        }
    }
    Ok(result)
}

fn set(db: &mut Connection, table: &str, time: i32) -> Result<()> {
    db.execute(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES(?,?)", &[&wide(format!("{KEY}{table}")), &wide(time)])
}

/// The table of a place, or None for another context
fn table(context: &[u16]) -> Option<String> {
    let text = String::from_utf16_lossy(context);
    text.strip_prefix(crate::uses::ORDER)?.split_once('/').map(|(table, _)| table.to_string())
}

/// `other` has a later deletion of the table of this row, so the row is from before it.
pub fn is_old(context: &[u16], own: &Markers, other: &Markers) -> bool {
    table(context).is_some_and(|table| other.get(&table).copied().unwrap_or(0) > own.get(&table).copied().unwrap_or(0))
}

/// Delete the rows and the waiting uses of the table, and set its marker. The caller owns the transaction, and `lime_core` exists.
fn delete(db: &mut Connection, table: &str, time: i32) -> Result<()> {
    // The old scores in the table must not bring the rows back.
    converter::forget_places(db, table)?;
    // `0` is the character after `/`. So the range has `@#array/` and not `@#array10/`.
    let (from, to) = (wide(format!("@#{table}/")), wide(format!("@#{table}0")));
    db.execute(c"DELETE FROM main.ngram WHERE context>=? AND context<?", &[&from, &to])?;
    if common::exists(db, "main", "learn_waiting")? {
        db.execute(c"DELETE FROM main.learn_waiting WHERE context>=? AND context<?", &[&from, &to])?;
    }
    set(db, table, time)
}

/// The user deletes the places of this table. The caller owns the transaction, and `lime_core` exists.
pub fn forget(db: &mut Connection, table: &str) -> Result<()> {
    let last = markers(db, "main")?.get(table).copied().unwrap_or(0);
    delete(db, table, common::clock().max(last.saturating_add(1)))
}

/// Do the later deletions of the other file here too. The caller owns the transaction, and `lime_core` exists.
pub fn follow(db: &mut Connection, other: &Markers) -> Result<()> {
    let own = markers(db, "main")?;
    for (table, &time) in other {
        if time > own.get(table).copied().unwrap_or(0) {
            delete(db, table, time)?;
        }
    }
    Ok(())
}

/// This file takes the state of another file after a reset or a restore. The markers are then the same, also if they were
/// larger here. The caller owns the transaction, and `lime_core` exists.
pub fn replace(db: &mut Connection, other: &Markers) -> Result<()> {
    follow(db, other)?;
    for table in markers(db, "main")?.keys() {
        match other.get(table) {
            Some(&time) => set(db, table, time)?,
            None => db.execute(c"DELETE FROM main.lime_core WHERE key=?", &[&wide(format!("{KEY}{table}"))])?,
        }
    }
    Ok(())
}
