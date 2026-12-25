//! Two changes of the learned places `@#table/code` that a larger count of the other file must not take back:
//! - Delete the places of one table. LIME needs it if the user removes an input method without its learned words, or imports a
//!   table without them.
//! - Set the count of one place. LIME needs it if the user edits the score of a record.
//!
//! On iOS, the app and the keyboard have one file each, and in the exchange the larger count wins. So `lime_core` keeps a marker
//! with the time of the change. It works as the generation of a reset, but only for one table or for one place: the file with the
//! smaller marker makes the same change, deletes its waiting uses of these places, and takes the marker. A use after that counts.
//!
//! A merge of a package and a restore do not read the markers. The user starts them on purpose, so they can bring the rows back.
use crate::common;
use crate::converter;
use crate::sqlite::{Connection, Result};
use std::collections::BTreeMap;
use std::ffi::CString;

/// The start of the key in `lime_core`. The name of the table follows. include/lime_learn.h has this text too.
const TABLE: &str = "lime_forgotten/";
/// The start of the key for one place. The context, a tab, and the word follow. The value is the time and the count.
const PLACE: &str = "lime_place/";

/// The context and the word
type Place = (Vec<u16>, Vec<u16>);

/// The changes that a file knows
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Markers {
    /// The table and the time of its last deletion
    pub tables: BTreeMap<String, i32>,
    /// The place, the time of its last change, and the count that the user gave. A place from before the last deletion of its table
    /// is not here.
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

fn wide(text: impl ToString) -> Vec<u16> {
    text.to_string().encode_utf16().collect()
}

/// The name can be in SQL text without quotes.
pub fn is_name(table: &str) -> bool {
    !table.is_empty() && table.bytes().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_')
}

/// The table and the code of a place, or None for another context
fn parts(context: &[u16]) -> Option<(String, Vec<u16>)> {
    let start: Vec<u16> = crate::uses::ORDER.encode_utf16().collect();
    let text = context.strip_prefix(&start[..])?;
    let end = text.iter().position(|&ch| ch == u16::from(b'/'))?;
    let table = String::from_utf16(&text[..end]).ok()?;
    is_name(&table).then(|| (table, text[end + 1..].to_vec()))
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
        if let (true, Ok(time)) = (is_name(&table), time.parse()) {
            result.tables.insert(table, time);
        }
    }
    for (key, value) in rows(db, schema, PLACE)? {
        let Some(end) = key.iter().position(|&ch| ch == u16::from(b'\t')) else { continue };
        let Some((table, _)) = parts(&key[..end]) else { continue };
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

/// `other` has a later change of this place, so the row is from before it.
pub fn is_old(context: &[u16], word: &[u16], own: &Markers, other: &Markers) -> bool {
    parts(context).is_some_and(|(table, _)| {
        let place = (context.to_vec(), word.to_vec());
        other.deleted(&table) > own.deleted(&table) || other.set(&place) > own.set(&place)
    })
}

/// Delete the rows and the waiting uses of the table, and set its marker. The caller owns the transaction, and `lime_core` exists.
fn delete(db: &mut Connection, table: &str, time: i32) -> Result<()> {
    // The old scores in the table must not bring the rows back.
    converter::forget_places(db, table)?;
    // `0` is the character after `/`. So the range has `@#array/` and not `@#array10/`.
    let (from, to) = (format!("@#{table}/"), format!("@#{table}0"));
    let places = [wide(format!("{PLACE}{from}")), wide(format!("{PLACE}{to}"))];
    let (from, to) = (wide(from), wide(to));
    db.execute(c"DELETE FROM main.ngram WHERE context>=? AND context<?", &[&from, &to])?;
    if common::exists(db, "main", "learn_waiting")? {
        db.execute(c"DELETE FROM main.learn_waiting WHERE context>=? AND context<?", &[&from, &to])?;
    }
    db.execute(c"DELETE FROM main.lime_core WHERE key>=? AND key<?", &[&places[0], &places[1]])?;
    write_table(db, table, time)
}

/// The user deletes the places of this table. The caller owns the transaction, and `lime_core` exists.
pub fn forget(db: &mut Connection, table: &str) -> Result<()> {
    let own = markers(db, "main")?;
    let changes = own.places.iter().filter(|((context, _), _)| parts(context).is_some_and(|(name, _)| name == table));
    let last = changes.map(|(_, (time, _))| *time).fold(own.deleted(table), i32::max);
    delete(db, table, common::clock().max(last.saturating_add(1)))
}

/// Give the place this count, delete its waiting uses, and set its marker. The caller owns the transaction, and `lime_core` exists.
fn give(db: &mut Connection, place: &Place, change: (i32, i32)) -> Result<()> {
    let (context, word) = place;
    let Some((table, code)) = parts(context) else { return Err(1) };
    // The old score in the table must not bring the larger count back.
    converter::forget_place(db, &table, &code, word)?;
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
        db.execute(c"DELETE FROM main.learn_waiting WHERE context=? AND word=?", &[context, word])?;
    }
    write_place(db, place, change)
}

/// The user sets the count of a place. Return the count from before. The caller owns the transaction, and `lime_core` exists.
pub fn set_place(db: &mut Connection, table: &str, code: &[u16], word: &[u16], count: i32) -> Result<i32> {
    let place = (crate::uses::order(table, code), word.to_vec());
    let own = markers(db, "main")?;
    let last = own.set(&place).0.max(own.deleted(table));
    let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &[&place.0, &place.1])?;
    let before = if stmt.next()? { stmt.int(0) } else { 0 };
    drop(stmt);
    give(db, &place, (common::clock().max(last.saturating_add(1)), count))?;
    Ok(before)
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
        let deleted = parts(&place.0).map_or(i32::MAX, |(table, _)| own.deleted(&table));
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

/// Lower the old scores in the tables to the counts that the user set. Only the copy for a package needs it, because DIME 2.0 reads
/// these scores. The smallest score is 1: DIME and LIME take a word of the user from a package only if it has a score. The caller
/// owns the transaction.
pub fn lower_scores(db: &mut Connection) -> Result<()> {
    for (context, word) in markers(db, "main")?.places.into_keys() {
        let Some((table, code)) = parts(&context) else { continue };
        let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &[&context, &word])?;
        let score = wide(if stmt.next()? { stmt.int(0).max(1) } else { 1 });
        drop(stmt);
        for source in [table.clone(), format!("{table}_user")] {
            if common::columns(db, "main", &source, &["code", "word", "score"])?.len() == 3 {
                let sql = format!("UPDATE main.[{source}] SET score=CAST(?1 AS INTEGER) WHERE code=?2 AND word=?3 AND score>CAST(?1 AS INTEGER)");
                db.execute(&CString::new(sql).map_err(|_| 1)?, &[&score, &code, &word])?;
            }
        }
    }
    Ok(())
}
