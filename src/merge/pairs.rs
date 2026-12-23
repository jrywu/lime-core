//! The supplied rows of `related`. A comparison with them finds the pairs of the user and the supplied pairs that
//! the user edited. The number of a row says nothing about this.
//!
//! LIME changes only `score` when it learns. The edit page of Android writes only `basescore`. Thus a supplied row
//! is unchanged if its two words and its `basescore` are in the list.
//!
//! The library has the list of the table that LIME released up to now. A database with other supplied rows carries
//! its list in `lime_related_base`. scripts/build_related_base.py explains the format. A list has no text.
//!
//! An update gives an edited pair a new number, so this number does not show the direction of the edit any more.
//! Therefore the table also has marks for these pairs. See `Mark`.
use super::places::{Edit, place as new_places};
use crate::common::{self, exists, run};
use crate::sqlite::{Connection, Result};
use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::io::Read;

const RELEASED: &[u8] = include_bytes!("related_base.bin");
pub const TABLE: &str = "lime_related_base";
/// A list in a package is untrusted. These limits are far above each real list.
const MAX_ROWS: u64 = 4_000_000;
const MAX_BYTES: u64 = 64 << 20;
/// SQLite refuses a statement with more than 1,000,000 bytes, and one byte of data has two digits.
const PART: usize = 200_000;

/// The last number of a supplied row in `related` of released LIME. Before 2015, LIME had other rows, all without a
/// `basescore`, and the list does not have them. This number is only for a database without its own list.
const OLD_PAIRS: i32 = 64_326;

/// The marks start at this part of the table. A version without marks reads all parts as one stream, and it ignores the
/// data after the end of the list.
const MARKS: i32 = 1_000_000;
/// The number of rows for the place of a mark that belongs to no list. Its place has 48 bits.
const NO_LIST: u64 = 1 << 32;

/// The meaning of a row. The values are in a temporary table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Supplied = 0,
    /// The user or LIME added the pair.
    Added,
    /// A supplied pair with another `basescore`
    Edited,
    /// A mark says that the user edited the pair. The value 0 counts too.
    Marked,
}

/// What the last update knew about one pair
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Note {
    /// The user moved the pair up, or added it with a number.
    Raised = 0,
    Lowered,
    /// A learned pair that the supplied table does not have. Its number is not from the user.
    Learned,
    /// The user deleted the pair. An earlier update knew this.
    Deleted,
}

/// A note about one pair, without its text
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Mark {
    /// The place depends on this number of rows. A deleted pair is only known by its place in an earlier list.
    rows: u64,
    place: u64,
    note: Note,
    /// The number that the update wrote. If the pair has another number now, the user edited it again.
    value: i64,
}

fn write_marks(marks: &[Mark]) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    for mark in marks {
        [mark.rows, mark.place, mark.note as u64, mark.value as u64].into_iter().for_each(|value| put(&mut data, value));
    }
    pack(&data)
}

/// Damaged data gives no marks.
fn read_marks(packed: &[u8]) -> Vec<Mark> {
    let mut data = Vec::new();
    if DeflateDecoder::new(packed).take(MAX_BYTES).read_to_end(&mut data).is_err() {
        return Vec::new();
    }
    let (mut data, mut marks) = (data.into_iter().peekable(), Vec::new());
    while data.peek().is_some() {
        let mut next = || take(&mut data);
        let (Some(rows), Some(place), Some(note), Some(value)) = (next(), next(), next(), next()) else { return Vec::new() };
        let note = match note {
            0 => Note::Raised,
            1 => Note::Lowered,
            2 => Note::Learned,
            3 => Note::Deleted,
            _ => return Vec::new(),
        };
        if rows == 0 || rows > NO_LIST || value > i32::MAX as u64 {
            return Vec::new();
        }
        marks.push(Mark { rows, place, note, value: value as i64 });
    }
    marks.sort_unstable();
    marks
}

fn pack(data: &[u8]) -> Result<Vec<u8>> {
    let mut packed = Vec::new();
    DeflateEncoder::new(data, Compression::best()).read_to_end(&mut packed).map_err(|_| 1)?;
    Ok(packed)
}

/// One list, sorted by the place of the rows
#[derive(Clone, Debug, PartialEq)]
struct List {
    rows: u64,
    entries: Vec<(u64, i64)>,
}

/// What is known about the supplied rows of one database
#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    list: Option<List>,
    /// The first rows are supplied. The seed of DIME carries this number, and DIME has no page for an edit.
    first: i32,
    /// Other supplied tables. A merge can bring their learned rows, and an equal row has no value of the user. They
    /// are not the origin of the rows here, so they show no edit.
    others: Vec<List>,
    /// A pair up to this row can be an old supplied pair that no list has. It belongs to the user only if it has a
    /// score or a `basescore`.
    pub old: i32,
    /// Sorted
    marks: Vec<Mark>,
    /// LIME has no rows of another supplied table, so a different number of a supplied pair is always an edit.
    pub exact: bool,
}

fn place(rows: u64, first: &str, second: &str) -> u64 {
    let hash = Sha256::new().chain_update(first).chain_update([0]).chain_update(second).finalize();
    let hash = hash[..8].iter().fold(0, |value, byte| value << 8 | u64::from(*byte));
    (u128::from(hash) * u128::from(rows << 16) >> 64) as u64
}

fn put(data: &mut Vec<u8>, mut value: u64) {
    while value > 127 {
        data.push(value as u8 | 128);
        value >>= 7;
    }
    data.push(value as u8);
}

fn take(data: &mut impl Iterator<Item = u8>) -> Option<u64> {
    let mut value = 0;
    for shift in (0..63).step_by(7) {
        let byte = data.next()?;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

impl List {
    fn new(rows: &[(String, String, i64)]) -> Self {
        let count = rows.len() as u64;
        let mut entries: Vec<_> = rows.iter().map(|(first, second, base)| (place(count, first, second), (*base).max(0))).collect();
        entries.sort_unstable();
        Self { rows: count, entries }
    }

    fn write(&self) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        put(&mut data, self.rows);
        let mut last = 0;
        for (place, _) in &self.entries {
            put(&mut data, place - last);
            last = *place;
        }
        self.entries.iter().for_each(|(_, base)| put(&mut data, *base as u64));
        pack(&data)
    }

    fn read(packed: &[u8]) -> Option<Self> {
        let mut data = Vec::new();
        DeflateDecoder::new(packed).take(MAX_BYTES).read_to_end(&mut data).ok()?;
        let mut data = data.into_iter();
        let rows = take(&mut data).filter(|rows| (1..=MAX_ROWS).contains(rows))?;
        let mut last = 0;
        let mut entries = Vec::new();
        for _ in 0..rows {
            last = take(&mut data)?.checked_add(last)?;
            entries.push((last, 0));
        }
        for entry in &mut entries {
            entry.1 = take(&mut data)? as i64;
        }
        data.next().is_none().then_some(Self { rows, entries })
    }

    /// The base scores of all rows at the place of this pair. Two pairs can have one place.
    fn find(&self, first: &str, second: &str) -> &[(u64, i64)] {
        let place = place(self.rows, first, second);
        let start = self.entries.partition_point(|entry| entry.0 < place);
        let end = self.entries.partition_point(|entry| entry.0 <= place);
        &self.entries[start..end]
    }
}

/// Read the pairs of `related` with their number: `_id`, two words, and `basescore`.
fn pairs(db: &Connection, schema: &str, mut visit: impl FnMut(i32, String, String, i64)) -> Result<()> {
    let Some([_, base]) = common::pair_scores(db, schema)? else { return Ok(()) };
    let sql = format!(
        "SELECT _id,pword,cword,CASE WHEN typeof({base})='integer' THEN min({base},2147483647) ELSE 0 END FROM {schema}.related
        WHERE typeof(pword)='text' AND typeof(cword)='text' AND pword<>'' AND cword<>'' ORDER BY _id"
    );
    let mut stmt = db.once(&CString::new(sql).map_err(|_| 1)?)?;
    while stmt.next()? {
        let text = |column| stmt.text(column).map(|t| String::from_utf16_lossy(&t));
        visit(stmt.int(0), text(1)?, text(2)?, i64::from(stmt.int(3)));
    }
    Ok(())
}

fn list(db: &Connection, schema: &str, last: i32) -> Result<List> {
    let mut rows = Vec::new();
    pairs(db, schema, |id, first, second, base| {
        if id <= last {
            rows.push((first, second, base));
        }
    })?;
    Ok(List::new(&rows))
}

/// The list that a database carries. A damaged list has no effect.
fn carried(db: &Connection, schema: &str) -> Result<Option<List>> {
    Ok(parts(db, schema, &format!("part<{MARKS}"))?.and_then(|data| List::read(&data)))
}

/// The bytes of these parts. Return `None` if there is no table or too much data.
fn parts(db: &Connection, schema: &str, which: &str) -> Result<Option<Vec<u8>>> {
    if common::columns(db, schema, TABLE, &["part", "data"])?.len() < 2 {
        return Ok(None);
    }
    let mut data = Vec::new();
    let sql = CString::new(format!("SELECT hex(data) FROM {schema}.{TABLE} WHERE {which} ORDER BY part")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    while stmt.next()? {
        let digits: Vec<_> = stmt.text(0)?.iter().map(|unit| char::from(*unit as u8).to_digit(16).unwrap_or(0) as u8).collect();
        data.extend(digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]));
        if data.len() as u64 > MAX_BYTES {
            return Ok(None);
        }
    }
    Ok(Some(data))
}

impl Base {
    fn of(list: Option<List>) -> Self {
        Self { list, first: 0, others: Vec::new(), old: 0, marks: Vec::new(), exact: false }
    }

    /// Find the supplied rows of a database: its own list, or its number of rows, or the table of released LIME.
    pub fn find(db: &Connection, schema: &str) -> Result<Self> {
        let released = List::read(RELEASED).ok_or(1)?;
        let mut result = Self::of(carried(db, schema)?);
        if result.list.is_some() {
            result.marks = parts(db, schema, &format!("part>={MARKS}"))?.map_or(Vec::new(), |data| read_marks(&data));
        } else {
            match common::related_rows(db, schema)? {
                Some(rows) => result.first = rows,
                None => {
                    result.list = Some(released);
                    result.old = OLD_PAIRS;
                    return Ok(result);
                }
            }
        }
        result.others.push(released);
        Ok(result)
    }

    /// All rows of `related` are supplied.
    pub fn all(db: &Connection, schema: &str) -> Result<Self> {
        Ok(Self::of(Some(list(db, schema, i32::MAX)?)))
    }

    /// Also know the unchanged rows of a new supplied table.
    pub fn and(mut self, other: &Self) -> Self {
        self.others.extend(other.list.clone());
        self
    }

    /// The database has no list, but its first rows are the rows of the new table. So the list of the new table is
    /// correct for it, and shows the edits before this call. Without this case, all first rows count as unchanged.
    pub fn use_list_of(&mut self, new: &Self) {
        (self.list, self.first) = (new.list.clone(), 0);
    }

    /// The old list has the same rows. Take its marks of the edits, and the present deletions. Return true if the
    /// marks changed.
    pub fn keep_marks(&mut self, old: &Self, changes: &mut Changes) -> bool {
        let edits = old.marks.iter().filter(|mark| mark.note != Note::Deleted);
        changes.marks.extend(edits);
        changes.mark(self);
        self.marks != old.marks
    }

    /// Replace the number of rows with a list. The caller does this before the first change of the rows.
    pub fn complete(&mut self, db: &Connection) -> Result<()> {
        if self.first > 0 {
            self.list = Some(list(db, "main", self.first)?);
            self.first = 0;
            self.write(db, "main")?;
        }
        Ok(())
    }

    /// Write the list into a database.
    pub fn write(&self, db: &Connection, schema: &str) -> Result<()> {
        let Some(list) = &self.list else { return Ok(()) };
        run(db, &format!("CREATE TABLE IF NOT EXISTS {schema}.{TABLE}(part INTEGER PRIMARY KEY, data BLOB NOT NULL)"))?;
        run(db, &format!("DELETE FROM {schema}.{TABLE}"))?;
        let (list, marks) = (list.write()?, if self.marks.is_empty() { Vec::new() } else { write_marks(&self.marks)? });
        for (part, data) in (0..).zip(list.chunks(PART)).chain((MARKS..).zip(marks.chunks(PART))) {
            let digits: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
            run(db, &format!("INSERT INTO {schema}.{TABLE} VALUES({part},x'{digits}')"))?;
        }
        Ok(())
    }

    /// The last mark that an update wrote for a pair in the table
    fn mark(&self, first: &str, second: &str) -> Option<&Mark> {
        if self.marks.is_empty() {
            return None;
        }
        let place = place(NO_LIST, first, second);
        let start = self.marks.partition_point(|mark| (mark.rows, mark.place) < (NO_LIST, place));
        self.marks.get(start).filter(|mark| (mark.rows, mark.place) == (NO_LIST, place) && mark.note != Note::Deleted)
    }

    /// The user moved the pair down.
    fn lowered(&self, first: &str, second: &str, base: i64) -> bool {
        let known = self.list.as_ref().map_or(&[][..], |list| list.find(first, second));
        let mark = self.mark(first, second);
        let numbers = || known.iter().map(|entry| entry.1).chain(mark.map(|mark| mark.value));
        match mark {
            // A number between the supplied number and the number of the last update has the old direction.
            Some(mark) if numbers().min() <= Some(base) && Some(base) <= numbers().max() => mark.note == Note::Lowered,
            _ => numbers().min().is_some_and(|number| base < number),
        }
    }

    /// The database carries this list.
    pub fn is_in(&self, db: &Connection, schema: &str) -> Result<bool> {
        Ok(exists(db, schema, TABLE)? && carried(db, schema)? == self.list)
    }

    /// The database has no list, and its first rows are these supplied rows.
    pub fn is_numbered(&self, db: &Connection, schema: &str) -> Result<bool> {
        let rows = self.list.as_ref().map(|list| list.rows);
        Ok(!exists(db, schema, TABLE)? && common::related_rows(db, schema)?.map(|rows| rows.max(0) as u64) == rows)
    }

    fn kind(&self, id: i32, first: &str, second: &str, base: i64) -> Kind {
        if let Some(mark) = self.mark(first, second).filter(|mark| mark.value == base.max(0)) {
            return if mark.note == Note::Learned { Kind::Supplied } else { Kind::Marked };
        }
        let equal = |found: &[(u64, i64)]| found.iter().any(|entry| entry.1 == base.max(0));
        let found = self.list.as_ref().map_or(&[][..], |list| list.find(first, second));
        let others = if self.exact && !found.is_empty() { &[] } else { &self.others[..] };
        if (1..=self.first).contains(&id) || equal(found) || others.iter().any(|list| equal(list.find(first, second))) {
            Kind::Supplied
        } else if found.is_empty() {
            Kind::Added
        } else {
            Kind::Edited
        }
    }

    /// Put the rows that are not unchanged supplied rows into the temporary table `name(row, kind)`.
    pub fn sort(&self, db: &Connection, schema: &str, name: &str) -> Result<()> {
        run(db, &format!("DROP TABLE IF EXISTS temp.{name}"))?;
        run(db, &format!("CREATE TEMP TABLE {name}(row INTEGER PRIMARY KEY, kind INTEGER)"))?;
        let mut found = Vec::new();
        pairs(db, schema, |id, first, second, base| {
            let kind = self.kind(id, &first, &second, base);
            if kind != Kind::Supplied {
                found.push((id, kind));
            }
        })?;
        let sql = CString::new(format!("INSERT INTO temp.{name} VALUES(CAST(? AS INTEGER),CAST(? AS INTEGER))")).map_err(|_| 1)?;
        let mut stmt = db.once(&sql)?;
        for (id, kind) in found {
            let text = |number: i32| number.to_string().encode_utf16().collect::<Vec<_>>();
            stmt.again(&[&text(id), &text(kind as i32)])?;
        }
        Ok(())
    }
}

/// One row of the old table
struct Old {
    id: i32,
    second: String,
    score: i32,
    base: i64,
    kind: Kind,
}

/// The old pairs of each first word. For duplicate rows, the merge uses the same row.
fn old_pairs(db: &Connection, base: &Base) -> Result<HashMap<String, Vec<Old>>> {
    let mut scores = HashMap::new();
    let mut stmt = db.once(c"SELECT _id,score FROM pack.related WHERE typeof(score)='integer' AND score>0")?;
    while stmt.next()? {
        scores.insert(stmt.int(0), stmt.int(1));
    }
    let mut result: HashMap<String, Vec<Old>> = HashMap::new();
    pairs(db, "pack", |id, first, second, number| {
        let kind = base.kind(id, &first, &second, number);
        let row = Old { id, second, score: scores.get(&id).copied().unwrap_or(0), base: number, kind };
        result.entry(first).or_default().push(row);
    })?;
    for rows in result.values_mut() {
        rows.sort_by_key(|row| (std::cmp::Reverse((row.kind as i32, row.score, row.base)), row.id));
        let best: HashMap<_, _> = rows.iter().rev().map(|row| (row.second.clone(), row.score)).fold(HashMap::new(), |mut best, (second, score)| {
            let value = best.entry(second).or_insert(0);
            *value = score.max(*value);
            best
        });
        let mut seen = HashSet::new();
        rows.retain(|row| seen.insert(row.second.clone()));
        rows.iter_mut().for_each(|row| row.score = best[&row.second]);
    }
    Ok(result)
}

/// What the user did to the old supplied pairs. `pack` has the old table, and `main` has the new supplied rows.
#[derive(Debug, Default)]
pub struct Changes {
    /// The rows of `main` for pairs that the user deleted
    pub deleted: Vec<i32>,
    /// The new `basescore` of the edited pairs
    pub placed: Vec<(String, String, i64)>,
    marks: Vec<Mark>,
}

impl Changes {
    /// Write the marks together with the new list.
    pub fn mark(&mut self, new: &mut Base) {
        self.marks.sort_unstable();
        self.marks.dedup();
        new.marks = std::mem::take(&mut self.marks);
    }
}

impl Base {
    /// Compare the old table with its supplied rows. `number` tells if the edits need a new number. This is false if
    /// the old table has the scale of the new rows already.
    pub fn changes(&self, db: &Connection, number: bool) -> Result<Changes> {
        let old = old_pairs(db, self)?;
        let mut new: HashMap<String, Vec<(i32, String, i64)>> = HashMap::new();
        pairs(db, "main", |id, first, second, base| new.entry(first).or_default().push((id, second, base)))?;
        let (deleted, marks) = self.deleted(&old, &new);
        let mut changes = Changes { deleted, placed: Vec::new(), marks };
        if !number {
            return Ok(changes);
        }
        let deleted: HashSet<_> = changes.deleted.iter().copied().collect();
        for (first, rows) in &old {
            let group: Vec<_> = new.get(first).into_iter().flatten().filter(|row| !deleted.contains(&row.0)).collect();
            let supplied = |second: &str| group.iter().find(|row| row.1 == second).map(|row| row.2);
            for row in rows.iter().filter(|row| row.base == 0 && (row.kind == Kind::Marked || row.kind == Kind::Edited && row.score == 0)) {
                changes.marks.push(Mark { rows: NO_LIST, place: place(NO_LIST, first, &row.second), note: Note::Lowered, value: 0 });
            }
            let edited = |row: &&Old| row.base > 0 && (row.kind != Kind::Supplied || row.score > 0 && supplied(&row.second).is_none());
            let edits: Vec<_> = rows.iter().filter(edited).collect();
            if edits.is_empty() {
                continue;
            }
            let lowered = |row: &Old| row.kind != Kind::Supplied && self.lowered(first, &row.second, row.base);
            let values: Vec<_> = edits
                .iter()
                .map(|row| Edit { old: row.base, lowered: lowered(row), supplied: supplied(&row.second) })
                .collect();
            let names: HashSet<_> = edits.iter().map(|row| row.second.as_str()).collect();
            let others: Vec<_> = group.iter().filter(|row| !names.contains(row.1.as_str())).map(|row| row.2).collect();
            // A pair of the user with the value 0 keeps it, so it stays behind all others without a count.
            let numbers: Vec<_> = rows.iter().filter(|row| row.base > 0 || row.kind == Kind::Supplied).map(|row| row.base).collect();
            for (row, value) in edits.iter().zip(new_places(&values, &numbers, &others)) {
                changes.placed.push((first.clone(), row.second.clone(), value));
                let note = match row.kind {
                    Kind::Supplied => Note::Learned,
                    _ if lowered(row) => Note::Lowered,
                    _ => Note::Raised,
                };
                changes.marks.push(Mark { rows: NO_LIST, place: place(NO_LIST, first, &row.second), note, value });
            }
        }
        Ok(changes)
    }

    /// Find the new rows whose pair was in the old supplied table and is not in the old table now. Also return a mark
    /// for each such pair. The new table can be without the pair, and a later one can have it again.
    ///
    /// A row comes if there is a doubt: two new pairs fit one missing entry, or the old table has so few of its
    /// supplied rows that an import probably replaced it. The deletions with a mark do not count for this limit.
    fn deleted(&self, old: &HashMap<String, Vec<Old>>, new: &HashMap<String, Vec<(i32, String, i64)>>) -> (Vec<i32>, Vec<Mark>) {
        let Some(list) = &self.list else { return Default::default() };
        let mut present: HashMap<u64, usize> = HashMap::new();
        let mut known = HashSet::new();
        for (first, rows) in old {
            for row in rows {
                *present.entry(place(list.rows, first, &row.second)).or_default() += 1;
                known.insert((first.as_str(), row.second.as_str()));
            }
        }
        let missing = |place: u64, entries: usize| entries.saturating_sub(present.get(&place).copied().unwrap_or(0));
        let marked: HashSet<_> = self.marks.iter().filter(|mark| mark.note == Note::Deleted).map(|mark| (mark.rows, mark.place)).collect();
        let unknown = |place: u64, entries: usize| missing(place, entries).saturating_sub(usize::from(marked.contains(&(list.rows, place))));
        let all: usize = list.entries.chunk_by(|a, b| a.0 == b.0).map(|same| unknown(same[0].0, same.len())).sum();
        if known.is_empty() || all > (list.entries.len() / 20).max(20) {
            return Default::default();
        }
        // The places of the deleted pairs in this list, and in earlier lists
        let mut gone: HashMap<u64, HashSet<u64>> = HashMap::new();
        for same in list.entries.chunk_by(|a, b| a.0 == b.0).filter(|same| missing(same[0].0, same.len()) > 0) {
            gone.entry(list.rows).or_default().insert(same[0].0);
        }
        // An earlier list can have the same number of rows, so also look for the place in this list.
        let listed = |rows: u64, place: u64| rows == list.rows && list.entries.binary_search_by_key(&place, |entry| entry.0).is_ok();
        for (rows, place) in marked.iter().filter(|(rows, place)| !listed(*rows, *place)) {
            gone.entry(*rows).or_default().insert(*place);
        }
        let mut found: HashMap<(u64, u64), Vec<i32>> = HashMap::new();
        for (first, rows) in new {
            for (id, second, _) in rows.iter().filter(|row| !known.contains(&(first.as_str(), row.1.as_str()))) {
                for (rows, places) in &gone {
                    let place = place(*rows, first, second);
                    if places.contains(&place) {
                        found.entry((*rows, place)).or_default().push(*id);
                    }
                }
            }
        }
        // The user can have added a deleted pair again.
        let mut again = HashSet::new();
        for (rows, places) in &gone {
            for (first, second) in &known {
                let place = place(*rows, first, second);
                if places.contains(&place) && !listed(*rows, place) {
                    again.insert((*rows, place));
                }
            }
        }
        let mut marks: Vec<_> = gone
            .iter()
            .flat_map(|(rows, places)| places.iter().map(|place| (*rows, *place)))
            .filter(|key| !found.contains_key(key) && !again.contains(key))
            .map(|(rows, place)| Mark { rows, place, note: Note::Deleted, value: 0 })
            .collect();
        found.retain(|_, rows| rows.len() == 1);
        let mut found: Vec<_> = found.into_values().flatten().collect();
        found.sort_unstable();
        found.dedup();
        // The new list has these pairs.
        let new_rows = new.values().map(Vec::len).sum::<usize>() as u64;
        for (first, rows) in new {
            for (_, second, _) in rows.iter().filter(|row| found.binary_search(&row.0).is_ok()) {
                marks.push(Mark { rows: new_rows, place: place(new_rows, first, second), note: Note::Deleted, value: 0 });
            }
        }
        (found, marks)
    }
}

/// Give a generated database the list of its supplied rows: two words and `basescore`.
#[cfg(test)]
pub fn carry(path: &str, rows: &[(&str, &str, i64)]) {
    let rows: Vec<_> = rows.iter().map(|(first, second, base)| (first.to_string(), second.to_string(), *base)).collect();
    let base = Base::of(Some(List::new(&rows)));
    base.write(&Connection::open(path, false).unwrap(), "main").unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_has_the_same_content_after_a_write_and_a_read() {
        let rows: Vec<_> = (0..3000).map(|n| (format!("甲{n}"), format!("乙{}", n % 7), n * n * 70)).collect();
        let list = List::new(&rows);
        let packed = list.write().unwrap();
        assert_eq!(List::read(&packed), Some(list.clone()));
        assert!(rows.iter().all(|(a, b, base)| list.find(a, b).iter().any(|found| found.1 == *base)));
        let wrong = (0..3000).filter(|n| !list.find("別", &n.to_string()).is_empty()).count();
        assert_eq!(wrong, 0);
        // A package can have each content.
        for end in 0..packed.len().min(200) {
            assert_eq!(List::read(&packed[..end]), None);
        }
        assert_eq!(List::read(b"text"), None);
    }

    /// A package can have each content. A version without marks reads the parts of the marks together with the list.
    #[test]
    fn marks_do_not_disturb_the_list() {
        let list = List::new(&[("前".into(), "後".into(), 5)]);
        let mark = |rows, note, value| Mark { rows, place: 1 << 40, note, value };
        let marks = [mark(7, Note::Deleted, 0), mark(NO_LIST, Note::Raised, 9), mark(NO_LIST, Note::Learned, i64::from(i32::MAX))];
        let packed = write_marks(&marks).unwrap();
        assert_eq!(read_marks(&packed), marks);
        assert_eq!(List::read(&[list.write().unwrap(), packed.clone()].concat()), Some(list));
        for end in 0..packed.len() {
            assert_eq!(read_marks(&packed[..end]), []);
        }
        for wrong in [[0, 1, 1, 1], [NO_LIST + 1, 1, 1, 1], [5, 1, 4, 1], [5, 1, 1, 1 << 31]] {
            let mut data = Vec::new();
            wrong.into_iter().for_each(|value| put(&mut data, value));
            assert_eq!(read_marks(&pack(&data).unwrap()), []);
        }
    }

    /// Two new pairs can have the place of one missing entry. Then the deleted pair is not known, so both come.
    #[test]
    fn a_doubt_about_a_deleted_pair_brings_both_rows() {
        let row = |word: &str| ("前".to_string(), word.to_string(), 5);
        let list = List::new(&[row("甲")]);
        let wanted = place(1, "前", "甲");
        let other = (0..).map(|n| n.to_string()).find(|word| place(1, "前", word) == wanted).unwrap();
        let base = Base::of(Some(list));
        let old = HashMap::from([("後".to_string(), vec![Old { id: 1, second: "乙".into(), score: 1, base: 0, kind: Kind::Added }])]);
        let deleted = |words: &[&str]| {
            let rows = words.iter().zip(1..).map(|(word, id)| (id, word.to_string(), 9)).collect();
            base.deleted(&old, &HashMap::from([("前".to_string(), rows)])).0
        };
        assert_eq!(deleted(&["乙", "甲"]), [2]);
        assert_eq!(deleted(&["乙", "甲", &other]), Vec::<i32>::new());
        assert_eq!(deleted(&["乙"]), Vec::<i32>::new());
    }

    /// DIME can have a learned row of an old supplied table. Its value is not a value of the user.
    #[test]
    fn a_row_of_another_supplied_table_has_no_value_of_the_user() {
        let list = |rows: &[(&str, i64)]| List::new(&rows.iter().map(|(word, base)| ("前".into(), word.to_string(), *base)).collect::<Vec<_>>());
        let base = Base { others: vec![list(&[("甲", 4), ("丙", 3)])], ..Base::of(Some(list(&[("甲", 900), ("乙", 800)]))) };
        let kind = |word: &str, value: i64| base.kind(1, "前", word, value);
        assert_eq!([kind("甲", 900), kind("甲", 4), kind("丙", 3)], [Kind::Supplied; 3]);
        assert_eq!([kind("甲", 5), kind("乙", 3)], [Kind::Edited; 2]);
        // The other table is not the origin of the rows here, so a new pair with the value 0 is not an edit.
        assert_eq!(kind("丙", 0), Kind::Added);
    }

    #[test]
    fn the_released_list_knows_its_rows() {
        let list = List::read(RELEASED).unwrap();
        assert_eq!((list.rows, list.entries.len()), (64_325, 64_325));
        let base = Base::of(Some(list));
        assert_eq!(base.kind(1, "generated", "pair", 16), Kind::Added);
    }

    /// $env:LIME_TEST_LIME = '<lime.db of released LIME>'
    #[test]
    #[ignore = "needs LIME_TEST_LIME"]
    fn the_released_list_is_correct() {
        let path = std::env::var("LIME_TEST_LIME").expect("LIME_TEST_LIME");
        let db = Connection::open(&path, true).unwrap();
        let base = Base::find(&db, "main").unwrap();
        let mut found = [0; 3];
        pairs(&db, "main", |_, first, second, base_score| {
            found[0] += i32::from(base.kind(0, &first, &second, base_score) == Kind::Supplied);
            found[1] += i32::from(base.kind(0, &first, &second, base_score + 7_000) == Kind::Edited);
            found[2] += 1;
        })
        .unwrap();
        assert_eq!(found, [64_325; 3]);
        assert_eq!(list(&db, "main", i32::MAX).unwrap(), base.list.unwrap());
    }
}
