//! Two changes of the learning that a larger count of the other file must not take back:
//! - Delete the places `@#table/code` of one table. LIME needs it if the user removes an input method without its learned words, or
//!   imports a table without them.
//! - Move the uses of a place or of a phrase to another one. LIME needs it if the user corrects the code or the word of a record.
//!
//! On iOS, the app and the keyboard have one file each, and in the exchange the larger count wins. So `lime_core` keeps a marker
//! with the time of the change. It works as the generation of a reset, but only for one table, one place, or one phrase: the file with the
//! smaller marker makes the same change, deletes its waiting uses of these places, and takes the marker. A use after that counts.
//!
//! A merge of a package and a restore do not read the markers. The user starts them on purpose, so they can bring the rows back.
use crate::common;
use crate::converter;
use crate::sqlite::{Connection, Result};
use crate::uses::{self, IS_PLACE};
use std::collections::BTreeMap;
use std::ffi::CString;

/// The start of the key in `lime_core`. The name of the table follows. include/lime_learn.h has this text too.
const TABLE: &str = "lime_forgotten/";
/// The start of the key for one place or one phrase. The context, a tab, and the word follow. The value is the time and the count.
/// The context of a phrase is empty.
const PLACE: &str = "lime_place/";

/// The context and the word
type Place = (Vec<u16>, Vec<u16>);

/// The changes that a file knows
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Markers {
    /// The table and the time of its last deletion
    pub tables: BTreeMap<String, i32>,
    /// The place or the phrase, the time of its last change, and its count after it. A place from before the last deletion of its
    /// table is not here.
    pub places: BTreeMap<Place, (i32, i32)>,
}

impl Markers {
    fn deleted(&self, table: &str) -> i32 {
        self.tables.get(table).copied().unwrap_or(0)
    }

    /// The time and the count of a place. The larger pair is the later change.
    fn set(&self, place: &Place) -> (i32, i32) {
        self.places.get(place).copied().unwrap_or((0, 0))
    }
}

/// The table of a place, and an empty name for a phrase. The other rows of `ngram` have no marker.
fn table_of(context: &[u16]) -> Option<String> {
    if context.is_empty() { Some(String::new()) } else { uses::place(context).map(|(table, _)| table) }
}

fn wide(text: impl ToString) -> Vec<u16> {
    text.to_string().encode_utf16().collect()
}

/// The keys of `lime_core` with this start, without the start, and their values
fn rows(db: &Connection, schema: &str, start: &str) -> Result<Vec<(Vec<u16>, Vec<u16>)>> {
    let sql = format!("SELECT substr(key,{}),CAST(value AS TEXT) FROM {schema}.lime_core WHERE key GLOB '{start}*' AND value IS NOT NULL", start.len() + 1);
    let mut stmt = db.once(&CString::new(sql).map_err(|_| 1)?)?;
    let mut result = Vec::new();
    while stmt.next()? {
        result.push((stmt.text(0)?, stmt.text(1)?));
    }
    Ok(result)
}

/// The markers of a file, the numbers as text. A text that this version cannot read is from a later version.
pub fn markers(db: &Connection, schema: &str) -> Result<Markers> {
    let mut result = Markers::default();
    if !common::exists(db, schema, "lime_core")? {
        return Ok(result);
    }
    for (table, time) in rows(db, schema, TABLE)? {
        let (table, time) = (String::from_utf16_lossy(&table), String::from_utf16_lossy(&time));
        if let (true, Ok(time)) = (uses::is_name(&table), time.parse()) {
            result.tables.insert(table, time);
        }
    }
    for (key, value) in rows(db, schema, PLACE)? {
        let Some(end) = key.iter().position(|&ch| ch == u16::from(b'\t')) else { continue };
        let Some(table) = table_of(&key[..end]) else { continue };
        let value = String::from_utf16_lossy(&value);
        let Some((Ok(time), Ok(count))) = value.split_once(' ').map(|(time, count)| (time.parse::<i32>(), count.parse::<i32>())) else { continue };
        if time > result.deleted(&table) && count >= 0 {
            result.places.insert((key[..end].to_vec(), key[end + 1..].to_vec()), (time, count));
        }
    }
    Ok(result)
}

fn write(db: &mut Connection, key: &[u16], value: &str) -> Result<()> {
    db.execute(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES(?,?)", &[&key.to_vec(), &wide(value)])
}

fn write_table(db: &mut Connection, table: &str, time: i32) -> Result<()> {
    write(db, &wide(format!("{TABLE}{table}")), &time.to_string())
}

fn write_place(db: &mut Connection, (context, word): &Place, (time, count): (i32, i32)) -> Result<()> {
    write(db, &[&wide(PLACE)[..], context, &[u16::from(b'\t')], word].concat(), &format!("{time} {count}"))
}

/// `other` has a later change of this place or phrase, so the uses of the row are from before it. A mark in the row is no part of the place.
pub fn is_old(context: &[u16], word: &[u16], own: &Markers, other: &Markers) -> bool {
    table_of(context).is_some_and(|table| {
        let one = (context.to_vec(), word.to_vec());
        other.deleted(&table) > own.deleted(&table) || other.set(&one) > own.set(&one)
    })
}

/// Delete the places and the waiting uses of the table, and set its marker. The phrases with their keys in this table stay.
/// The caller owns the transaction, and `lime_core` exists.
fn delete(db: &mut Connection, table: &str, time: i32) -> Result<()> {
    // The old scores in the table must not bring the rows back.
    converter::forget_places(db, table)?;
    // `0` is the character after `/`. So the range has `@#array/` and not `@#array10/`.
    let (from, to) = (format!("@#{table}/"), format!("@#{table}0"));
    let places = [wide(format!("{PLACE}{from}")), wide(format!("{PLACE}{to}"))];
    let (from, to) = (wide(from), wide(to));
    let run = |sql: &str| db.execute(&CString::new(sql).map_err(|_| 1)?, &[&from, &to]);
    run(&format!("DELETE FROM main.ngram WHERE context>=? AND context<? AND {IS_PLACE} AND customorder IS NULL"))?;
    run(&format!("UPDATE main.ngram SET userscore=0 WHERE context>=? AND context<? AND {IS_PLACE}"))?;
    if common::exists(db, "main", "learn_waiting")? {
        run(&format!("DELETE FROM main.learn_waiting WHERE kind=1 AND context>=? AND context<? AND {IS_PLACE}"))?;
    }
    db.execute(c"DELETE FROM main.lime_core WHERE key>=? AND key<?", &[&places[0], &places[1]])?;
    write_table(db, table, time)
}

/// The user deletes the places of this table. The caller owns the transaction, and `lime_core` exists.
pub fn forget(db: &mut Connection, table: &str) -> Result<()> {
    let own = markers(db, "main")?;
    let changes = own.places.iter().filter(|((context, _), _)| uses::place(context).is_some_and(|(name, _)| name == table));
    let last = changes.map(|(_, (time, _))| *time).fold(own.deleted(table), i32::max);
    delete(db, table, common::clock().max(last.saturating_add(1)))
}

/// The old score of a place or of a phrase in the tables must not bring a larger count back.
fn keep_base(db: &mut Connection, row: &Place) -> Result<()> {
    match uses::place(&row.0) {
        Some((table, code)) => converter::forget_place(db, &table, &code, &row.1),
        None => converter::forget_rows(db, |key| key == row),
    }
}

/// Give the place or the phrase this count, delete its waiting uses, and set its marker. The caller owns the transaction, and
/// `lime_core` exists.
fn give(db: &mut Connection, place: &Place, change: (i32, i32)) -> Result<()> {
    let (context, word) = place;
    keep_base(db, place)?;
    db.execute(
        c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,CAST(? AS INTEGER))
        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore",
        &[context, word, &wide(change.1)],
    )?;
    db.execute(
        c"DELETE FROM main.ngram WHERE context=? AND word=? AND userscore=0 AND customorder IS NULL AND basescore IS NULL",
        &[context, word],
    )?;
    if common::exists(db, "main", "learn_waiting")? {
        db.execute(c"DELETE FROM main.learn_waiting WHERE kind=1 AND context=? AND word=?", &[context, word])?;
    }
    write_place(db, place, change)
}

/// Change the count of a place or of a phrase now. The caller owns the transaction, and `lime_core` exists.
pub fn change(db: &mut Connection, row: &Place, count: i32) -> Result<()> {
    let own = markers(db, "main")?;
    let table = table_of(&row.0).ok_or(1)?;
    let last = own.set(row).0.max(own.deleted(&table));
    give(db, row, (common::clock().max(last.saturating_add(1)), count))
}

/// The user corrected the text of a record, so the new place or phrase gets the uses of the old one too. The caller owns the
/// transaction, and `lime_core` exists.
pub fn transfer(db: &mut Connection, old: &Place, new: &Place) -> Result<()> {
    // A learned phrase without uses is still a known phrase, but a row of the model without uses is no learning.
    let mut find = |row: &Place| -> Result<Option<i32>> {
        let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=? AND (userscore>0 OR basescore IS NULL)", &[&row.0, &row.1])?;
        Ok(if stmt.next()? { Some(stmt.int(0).max(0)) } else { None })
    };
    let Some(uses) = find(old)? else {
        // The host can keep the old score in the corrected record. A file from before the conversion still needs it.
        return if converter::converted(db)? { keep_base(db, new) } else { Ok(()) };
    };
    let sum = uses.saturating_add(find(new)?.unwrap_or(0)).min(1_000_000);
    change(db, new, sum)?;
    change(db, old, 0)
}

/// Make the later changes of the other file here too. The caller owns the transaction, and `lime_core` exists.
pub fn follow(db: &mut Connection, other: &Markers) -> Result<()> {
    let own = markers(db, "main")?;
    for (table, &time) in &other.tables {
        if time > own.deleted(table) {
            delete(db, table, time)?;
        }
    }
    let own = markers(db, "main")?;
    for (place, &change) in &other.places {
        // A place from before the deletion of its table is gone.
        let deleted = table_of(&place.0).map_or(i32::MAX, |table| own.deleted(&table));
        if change.0 > deleted && change > own.set(place) {
            give(db, place, change)?;
        }
    }
    Ok(())
}

/// This file takes the state of another file after a reset or a restore. The markers are then the same, also if they were
/// larger here. The caller owns the transaction, and `lime_core` exists.
pub fn replace(db: &mut Connection, other: &Markers) -> Result<()> {
    follow(db, other)?;
    db.execute(c"DELETE FROM main.lime_core WHERE key GLOB 'lime_forgotten/*' OR key GLOB 'lime_place/*'", &[])?;
    other.tables.iter().try_for_each(|(table, &time)| write_table(db, table, time))?;
    other.places.iter().try_for_each(|(place, &change)| write_place(db, place, change))
}

/// Forget the markers of the phrases, because a reset removes their counts. The caller owns the transaction.
pub fn drop_phrases(db: &Connection) -> Result<()> {
    if !common::exists(db, "main", "lime_core")? {
        return Ok(());
    }
    db.execute(c"DELETE FROM main.lime_core WHERE key GLOB 'lime_place/'||char(9)||'*'", &[])
}

/// Give the tables of a package the counts of the changed places, because DIME 2.0 reads the scores there. See
/// `converter::write_scores`. The caller owns the transaction.
pub fn write_scores(db: &mut Connection) -> Result<()> {
    converter::write_scores(db, markers(db, "main")?.places.into_keys())
}
