//! Two changes of the learning that a larger count of the other file must not take back:
//! - Delete the places `@#table/code` of one table. LIME needs it if the user removes an input method without its learned words, or
//!   imports a table without them.
//! - Move the uses of a place or of a phrase to another one. LIME needs it if the user corrects the code or the word of a record.
//!
//! On iOS, the app and the keyboard have one file each, and in the exchange the larger count wins. So `lime_core` keeps a marker
//! with the time of the change. It works as the generation of a reset, but only for one table, one place, or one phrase: the file with the
//! smaller marker makes the same change, deletes its waiting uses of these places, and takes the marker. A use after that counts.
//!
//! A move also has a key of its own, with the old row, the new row, and its time, because the uses that wait in the keyboard belong to
//! the new row now. The keyboard follows each move that it does not know, in the order of the times. An older version ignores these keys.
//!
//! A merge of a package and a restore do not read the markers. The user starts them on purpose, so they can bring the rows back.
use crate::common;
use crate::converter;
use crate::pairs;
use crate::sqlite::{Connection, Result};
use crate::uses::{self, IS_PLACE};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;

/// The start of the key in `lime_core`. The name of the table follows. include/lime_learn.h has this text too.
const TABLE: &str = "lime_forgotten/";
/// The start of the key for one place or one phrase. The context, a tab, and the word follow. The value is the time and the count.
/// The context of a phrase is empty.
const PLACE: &str = "lime_place/";
/// The start of the key for one move. Its time follows, and no two moves of a file have the same one. The value is the length of the old
/// context, of the old word, and of the new context in UTF-16, and then these three texts and the new word.
const MOVED: &str = "lime_moved/";

/// The context and the word
type Place = (Vec<u16>, Vec<u16>);
/// The number of the last entry of each run that the file of the app has
pub type Taken = HashMap<Vec<u16>, i32>;

/// The user corrected a place, a phrase, or a pair, so its uses belong to the new one.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub old: Place,
    pub new: Place,
}

impl Move {
    fn has(&self, place: &Place) -> bool {
        self.old == *place || self.new == *place
    }

    /// Both rows are in the lists of this table. A phrase has an empty name, and a pair has none.
    fn table(&self) -> Option<String> {
        table_of(&self.old.0)
    }

    fn write(&self, db: &mut Connection, time: i32) -> Result<()> {
        let ((context, word), (new_context, new_word)) = (&self.old, &self.new);
        let start = wide(format!("{} {} {} ", context.len(), word.len(), new_context.len()));
        let value = [&start[..], context, word, new_context, new_word].concat();
        db.execute(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES(?,?)", &[&wide(format!("{MOVED}{time}")), &value])
    }

    /// None for a text that this version cannot read
    fn parse(value: &[u16]) -> Option<Self> {
        let mut parts = value.splitn(4, |&ch| ch == u16::from(b' '));
        let mut length = || String::from_utf16_lossy(parts.next()?).parse::<usize>().ok();
        let lengths = [length()?, length()?, length()?];
        let mut rest = parts.next()?;
        let mut text = |length: usize| {
            let (one, more) = rest.split_at_checked(length)?;
            rest = more;
            Some(one.to_vec())
        };
        let (old, context) = ((text(lengths[0])?, text(lengths[1])?), text(lengths[2])?);
        let one = Self { old, new: (context, rest.to_vec()) };
        let same = |kind: fn(&[u16]) -> bool| kind(&one.old.0) && kind(&one.new.0);
        let good = same(|context| table_of(context).is_some()) || same(pairs::is_context);
        good.then_some(one)
    }
}

/// The changes that a file knows
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Markers {
    /// The table and the time of its last deletion
    pub tables: BTreeMap<String, i32>,
    /// The place or the phrase, the time of its last change, and its count after it. A place from before the last deletion of its
    /// table is not here.
    pub places: BTreeMap<Place, (i32, i32)>,
    /// The moves in the order of their times. A move from before the last deletion of its table is not here.
    pub moves: BTreeMap<i32, Move>,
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
    for (time, value) in rows(db, schema, MOVED)? {
        if let (Ok(time), Some(one)) = (String::from_utf16_lossy(&time).parse(), Move::parse(&value))
            && one.table().is_none_or(|table| time > result.deleted(&table))
        {
            result.moves.insert(time, one);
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
    drop_moves(db, |one| one.table().is_some_and(|name| name == table))?;
    write_table(db, table, time)
}

/// The user deletes the places of this table. The caller owns the transaction, and `lime_core` exists.
pub fn forget(db: &mut Connection, table: &str) -> Result<()> {
    let own = markers(db, "main")?;
    let changes = own.places.iter().filter(|((context, _), _)| uses::place(context).is_some_and(|(name, _)| name == table));
    let moves = own.moves.iter().filter(|(_, one)| one.table().is_some_and(|name| name == table)).map(|(time, _)| *time);
    let last = changes.map(|(_, (time, _))| *time).chain(moves).fold(own.deleted(table), i32::max);
    delete(db, table, common::clock().max(last.saturating_add(1)))
}

/// The old score of a place or of a phrase in the tables must not bring a larger count back.
fn keep_base(db: &mut Connection, row: &Place) -> Result<()> {
    match uses::place(&row.0) {
        Some((table, code)) => converter::forget_place(db, &table, &code, &row.1),
        None => converter::forget_rows(db, |key| key == row),
    }
}

/// Give the place or the phrase this count, and set its marker. `waiting` has the uses that still wait: they stay, and they count too. With
/// `None`, delete all waiting uses. The caller owns the transaction, and `lime_core` exists.
fn give(db: &mut Connection, place: &Place, change: (i32, i32), waiting: Option<i32>) -> Result<()> {
    let (context, word) = place;
    keep_base(db, place)?;
    db.execute(
        c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,CAST(? AS INTEGER))
        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore",
        &[context, word, &wide(change.1.saturating_add(waiting.unwrap_or(0)).min(1_000_000))],
    )?;
    drop_empty(db, place)?;
    if waiting.is_none() && common::exists(db, "main", "learn_waiting")? {
        db.execute(c"DELETE FROM main.learn_waiting WHERE kind=1 AND context=? AND word=?", &[context, word])?;
    }
    write_place(db, place, change)
}

/// Remove a row without any information.
fn drop_empty(db: &Connection, (context, word): &Place) -> Result<()> {
    db.execute(
        c"DELETE FROM main.ngram WHERE context=? AND word=? AND userscore=0 AND customorder IS NULL AND basescore IS NULL",
        &[context, word],
    )
}

/// Change the count of a place or of a phrase now. The caller owns the transaction, and `lime_core` exists.
#[cfg(test)]
pub fn change(db: &mut Connection, row: &Place, count: i32) -> Result<()> {
    let own = markers(db, "main")?;
    let table = table_of(&row.0).ok_or(1)?;
    let last = own.set(row).0.max(own.deleted(&table));
    give(db, row, (common::clock().max(last.saturating_add(1)), count), None)
}

/// Write a move for the other file, and return its time. It is later than each earlier move and than each change of the two rows. The
/// caller owns the transaction, and `lime_core` exists.
pub fn keep_move(db: &mut Connection, old: &Place, new: &Place) -> Result<i32> {
    let own = markers(db, "main")?;
    let one = Move { old: old.clone(), new: new.clone() };
    let last = [own.moves.last_key_value().map_or(0, |(time, _)| *time), own.set(old).0, own.set(new).0, one.table().map_or(0, |table| own.deleted(&table))];
    let time = common::clock().max(last.into_iter().fold(0, i32::max).saturating_add(1));
    one.write(db, time)?;
    Ok(time)
}

/// The user corrected the text of a record, so the new place or phrase gets the uses of the old one too. The caller owns the
/// transaction, and `lime_core` exists.
pub fn transfer(db: &mut Connection, old: &Place, new: &Place) -> Result<()> {
    // Uses can wait in the keyboard, also if this file does not have the old row.
    let time = keep_move(db, old, new)?;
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
    give(db, new, (time, sum), None)?;
    give(db, old, (time, 0), None)
}

/// The waiting uses of the old pair, phrase, or place belong to the new one. The caller owns the transaction.
pub fn move_waiting(db: &Connection, Move { old, new }: &Move) -> Result<()> {
    if !common::exists(db, "main", "learn_waiting")? {
        return Ok(());
    }
    db.execute(c"UPDATE main.learn_waiting SET context=?,word=? WHERE kind=1 AND context=? AND word=?", &[&new.0, &new.1, &old.0, &old.1])
}

/// Make the move of the other file here too, with all uses that this file has.
fn follow_move(db: &mut Connection, one: &Move) -> Result<()> {
    move_waiting(db, one)?;
    let Move { old, new } = one;
    let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &[&old.0, &old.1])?;
    let uses = if stmt.next()? { stmt.int(0) } else { 0 };
    drop(stmt);
    if uses > 0 {
        uses::add(db, &new.0, &new.1, uses)?;
        db.execute(c"UPDATE main.ngram SET userscore=0 WHERE context=? AND word=?", &[&old.0, &old.1])?;
        drop_empty(db, old)?;
    }
    // The old scores in the tables must not count again. A file from before the conversion still needs them.
    if converter::converted(db)? {
        match one.table() {
            Some(_) => [old, new].into_iter().try_for_each(|row| keep_base(db, row))?,
            None => converter::forget_rows(db, |key| one.has(key))?,
        }
    }
    Ok(())
}

/// The uses of this row that wait and that the app does not have
fn pending(db: &mut Connection, (context, word): &Place, taken: &Taken) -> Result<i32> {
    if !common::exists(db, "main", "learn_waiting")? {
        return Ok(0);
    }
    let mut stmt = db.query(c"SELECT run,number,uses FROM main.learn_waiting WHERE kind=1 AND context=? AND word=?", &[context, word])?;
    let mut uses = 0i32;
    while stmt.next()? {
        if stmt.int(1) > taken.get(&stmt.text(0)?).copied().unwrap_or(0) {
            uses = uses.saturating_add(stmt.int(2));
        }
    }
    Ok(uses)
}

/// Make the later changes of the other file here too. `taken` is from the file of the app: a use that it has is in its counts already.
/// The caller owns the transaction, and `lime_core` exists.
pub fn follow(db: &mut Connection, other: &Markers, taken: &Taken) -> Result<()> {
    let own = markers(db, "main")?;
    for (table, &time) in &other.tables {
        if time > own.deleted(table) {
            delete(db, table, time)?;
        }
    }
    // The deletion of a table came before each move of its places that is still here.
    let own = markers(db, "main")?;
    for (time, one) in &other.moves {
        let deleted = one.table().map_or(0, |table| own.deleted(&table));
        if *time > deleted && own.moves.get(time) != Some(one) {
            follow_move(db, one)?;
            one.write(db, *time)?;
        }
    }
    for (place, &change) in &other.places {
        // A place from before the deletion of its table is gone.
        let deleted = table_of(&place.0).map_or(i32::MAX, |table| own.deleted(&table));
        if change.0 > deleted && change > own.set(place) {
            // After a move, the waiting uses are right. After another change, for example of an older version, they are from before it.
            let moved = other.moves.get(&change.0).is_some_and(|one| one.has(place));
            let waiting = if moved { Some(pending(db, place, taken)?) } else { None };
            give(db, place, change, waiting)?;
        }
    }
    Ok(())
}

/// This file takes the state of another file after a reset or a restore. The markers are then the same, also if they were
/// larger here. The caller owns the transaction, and `lime_core` exists.
pub fn replace(db: &mut Connection, other: &Markers, taken: &Taken) -> Result<()> {
    follow(db, other, taken)?;
    db.execute(c"DELETE FROM main.lime_core WHERE key GLOB 'lime_forgotten/*' OR key GLOB 'lime_place/*' OR key GLOB 'lime_moved/*'", &[])?;
    other.tables.iter().try_for_each(|(table, &time)| write_table(db, table, time))?;
    other.moves.iter().try_for_each(|(&time, one)| one.write(db, time))?;
    other.places.iter().try_for_each(|(place, &change)| write_place(db, place, change))
}

/// Delete the keys of these moves.
fn drop_moves(db: &mut Connection, gone: impl Fn(&Move) -> bool) -> Result<()> {
    for (time, value) in rows(db, "main", MOVED)? {
        if Move::parse(&value).is_some_and(|one| gone(&one)) {
            db.execute(c"DELETE FROM main.lime_core WHERE key=?", &[&[&wide(MOVED)[..], &time].concat()])?;
        }
    }
    Ok(())
}

/// Forget the markers and the moves of the phrases and of the pairs, because a reset removes their counts. The caller owns the
/// transaction.
pub fn drop_phrases(db: &mut Connection) -> Result<()> {
    if !common::exists(db, "main", "lime_core")? {
        return Ok(());
    }
    db.execute(c"DELETE FROM main.lime_core WHERE key GLOB 'lime_place/'||char(9)||'*'", &[])?;
    drop_moves(db, |one| one.table().is_none_or(|table| table.is_empty()))
}

/// Give the tables of a package the counts of the changed places, because DIME 2.0 reads the scores there. See
/// `converter::write_scores`. The caller owns the transaction.
pub fn write_scores(db: &mut Connection) -> Result<()> {
    converter::write_scores(db, markers(db, "main")?.places.into_keys())
}
