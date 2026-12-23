//! The supplied rows of `related`. A comparison with them finds the pairs of the user and the supplied pairs that
//! the user edited. The number of a row says nothing about this.
//!
//! LIME changes only `score` when it learns. The edit page of Android writes only `basescore`. Thus a supplied row
//! is unchanged if its two words and its `basescore` are in the list.
//!
//! An update writes the list of the supplied rows into the table `lime_related_base` of the database. A list has no text.
//! docs/LIME_CORE_DBSERVER.md on the branch of the documents describes the format.
//!
//! A database can also have no list, a damaged list, or a list that does not describe its rows. For this case, the
//! library has the lists of the released tables, see `KNOWN`. The table that fits best is the origin of the rows. An
//! import can put the rows of one table beside the rows of another one. Then the rows near a pair show its origin.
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

/// The supplied tables that a database can have without a list: LIME up to 6.1.38, and the table of d9466e7. For each
/// later table that a program without this module supplies, make a list with scripts/build_related_base.py, and add it
/// here. THIRD_PARTY_NOTICES.md has the licenses.
const KNOWN: [&[u8]; 2] = [include_bytes!("related_base.bin"), include_bytes!("related_d9466e7.bin")];
pub const TABLE: &str = "lime_related_base";
/// A list in a package is untrusted. These limits are far above each real list.
const MAX_ROWS: u64 = 4_000_000;
const MAX_BYTES: u64 = 64 << 20;
/// SQLite refuses a statement with more than 1,000,000 bytes, and one byte of data has two digits.
const PART: usize = 200_000;

/// The start of a stream: three signs and the version. The SHA-256 of these four bytes and of the packed data follows,
/// and then the packed data. The commit d21a50a wrote only the packed data. A later version must keep this start.
const SIGN: &[u8] = b"LRB";
const FORMAT: u8 = 1;
const HEAD: usize = 4 + 32;
/// The error for a list of a later version. SQLite does not use this number.
pub const NEWER: i32 = 1 << 24 | 1;

/// A smaller list always describes its database, because a few edits can change most of its rows.
const SMALL: u64 = 1000;
/// The number of rows before and after a pair that show its origin
const NEAR: usize = 32;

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

/// Put the start in front of packed data.
pub fn seal(version: u8, packed: &[u8]) -> Vec<u8> {
    let head = [SIGN, &[version]].concat();
    let sum = Sha256::new().chain_update(&head).chain_update(packed).finalize();
    [&head[..], &sum[..], packed].concat()
}

/// The packed data of a stream, and true if it has a start. The result is `None` for damaged data.
fn unseal(data: &[u8]) -> Result<Option<(&[u8], bool)>> {
    if !data.starts_with(SIGN) {
        return Ok(Some((data, false)));
    }
    let Some((head, packed)) = data.split_at_checked(HEAD) else { return Ok(None) };
    let sum = Sha256::new().chain_update(&head[..4]).chain_update(packed).finalize();
    match head[3] {
        _ if sum[..] != head[4..] => Ok(None),
        FORMAT => Ok(Some((packed, true))),
        0 => Ok(None),
        _ => Err(NEWER),
    }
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

/// The table `lime_related_base` of a database
struct Carried {
    list: List,
    marks: Vec<Mark>,
    /// The list has a start with the checksum.
    sealed: bool,
}

/// What is known about the supplied rows of one database
#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    /// The origin of the rows, or of most of them
    list: Option<List>,
    /// The first rows are supplied. The seed of DIME carries this number, and DIME has no page for an edit.
    first: i32,
    /// Other supplied tables. A merge can bring their learned rows, and an equal row has no value of the user. If the
    /// database has a list that fits, they are not the origin of the rows here, so they show no edit.
    others: Vec<List>,
    /// The list is from the database, and it describes the rows.
    fits: bool,
    /// The database has only the number of its supplied rows.
    numbered: bool,
    /// A pair up to this row can be an old supplied pair that no list has. It belongs to the user only if it has a
    /// score or a `basescore`.
    pub old: i32,
    /// Sorted
    marks: Vec<Mark>,
    /// LIME has no rows of another supplied table, so a different number of a supplied pair is always an edit.
    pub exact: bool,
}

fn hash(first: &str, second: &str) -> u64 {
    let hash = Sha256::new().chain_update(first).chain_update([0]).chain_update(second).finalize();
    hash[..8].iter().fold(0, |value, byte| value << 8 | u64::from(*byte))
}

fn scale(rows: u64, hash: u64) -> u64 {
    (u128::from(hash) * u128::from(rows << 16) >> 64) as u64
}

fn place(rows: u64, first: &str, second: &str) -> u64 {
    scale(rows, hash(first, second))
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
    fn find(&self, hash: u64) -> &[(u64, i64)] {
        let place = scale(self.rows, hash);
        let start = self.entries.partition_point(|entry| entry.0 < place);
        let end = start + self.entries[start..].iter().take_while(|entry| entry.0 == place).count();
        &self.entries[start..end]
    }

    fn has(&self, hash: u64, base: i64) -> bool {
        self.find(hash).iter().any(|entry| entry.1 == base.max(0))
    }

    /// The entries whose pair is in none of the other lists. A place is a range of hashes, so a comparison is possible.
    fn without(&self, others: &[&List]) -> Vec<(u64, i64)> {
        let hash = |place: u64| (u128::from(place) << 64).div_ceil(u128::from(self.rows << 16)).min(u128::from(u64::MAX)) as u64;
        let shared = |entry: &(u64, i64)| {
            others.iter().any(|list| {
                let (from, to) = (scale(list.rows, hash(entry.0)), scale(list.rows, hash(entry.0 + 1).saturating_sub(1)));
                let start = list.entries.partition_point(|other| other.0 < from);
                list.entries.get(start).is_some_and(|other| other.0 <= to)
            })
        };
        self.entries.iter().filter(|entry| !shared(entry)).copied().collect()
    }

    /// How many rows have a pair of this list, and how many of them have its number
    fn count(&self, rows: &[(u64, i64)], marks: &Base) -> (u64, u64) {
        let (mut known, mut equal) = (0, 0);
        for (hash, base) in rows.iter().filter(|row| !self.find(row.0).is_empty()) {
            known += 1;
            equal += u64::from(self.has(*hash, *base) || marks.mark(*hash).is_some_and(|mark| mark.value == (*base).max(0)));
        }
        (known, equal)
    }

    /// The rows come from this list: at least half of its pairs are there, and 9 of 10 of them have its number.
    fn describes(&self, (known, equal): (u64, u64)) -> bool {
        known * 2 >= self.rows && equal * 10 >= known * 9
    }
}

#[cfg(test)]
thread_local! {
    /// Generated tables in place of `KNOWN`
    static GENERATED: std::cell::RefCell<Vec<List>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn known() -> Result<Vec<List>> {
    #[cfg(test)]
    if let Some(lists) = GENERATED.with_borrow(|lists| (!lists.is_empty()).then(|| lists.clone())) {
        return Ok(lists);
    }
    KNOWN.into_iter().map(|data| List::read(data).ok_or(1)).collect()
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

/// The list that a database carries. A damaged list has no effect, and damaged marks have no effect. A list or marks of a
/// later version give the error `NEWER`.
fn carried(db: &Connection, schema: &str) -> Result<Option<Carried>> {
    if !regular(db, schema)? {
        return Ok(None);
    }
    let (list, marks) = (parts(db, schema, &format!("part<{MARKS}"))?, parts(db, schema, &format!("part>={MARKS}"))?);
    let (list, marks) = (list.as_deref().map(unseal).transpose()?.flatten(), marks.as_deref().map(unseal).transpose()?.flatten());
    let Some((packed, sealed)) = list else { return Ok(None) };
    let marks = marks.filter(|marks| marks.1 == sealed).map_or(Vec::new(), |marks| read_marks(marks.0));
    Ok(List::read(packed).map(|list| Carried { list, marks, sealed }))
}

/// A later version wrote the list.
pub fn is_newer(db: &Connection, schema: &str) -> Result<bool> {
    match carried(db, schema) {
        Err(NEWER) => Ok(true),
        result => result.map(|_| false),
    }
}

/// The database has a list that this version can read.
pub fn is_readable(db: &Connection, schema: &str) -> Result<bool> {
    Ok(carried(db, schema)?.is_some())
}

/// The table has the two columns and no other ones.
fn regular(db: &Connection, schema: &str) -> Result<bool> {
    let all = common::count(db, &format!("SELECT count(*) FROM pragma_table_info('{TABLE}','{schema}')"))?;
    Ok(all == 2 && common::columns(db, schema, TABLE, &["part", "data"])?.len() == 2)
}

/// The bytes of these parts. Return `None` for too much data.
fn parts(db: &Connection, schema: &str, which: &str) -> Result<Option<Vec<u8>>> {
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
        Self { list, first: 0, others: Vec::new(), fits: false, numbered: false, old: 0, marks: Vec::new(), exact: false }
    }

    /// Find the supplied rows of a database: its own list if it describes the rows, or a known table, or its number of
    /// rows. `new` is the new supplied table of an update. The database can have its rows already.
    pub fn find(db: &Connection, schema: &str, new: Option<&Self>) -> Result<Self> {
        let mut result = Self::of(None);
        let mut tables = Vec::new();
        let own = carried(db, schema)?.map(|own| {
            result.marks = own.marks;
            tables.push(own.list);
        });
        let new = new.and_then(|new| new.list.clone());
        for list in known()?.into_iter().chain(new.clone()) {
            if !tables.contains(&list) {
                tables.push(list);
            }
        }
        let mut rows = Vec::new();
        pairs(db, schema, |_, first, second, base| rows.push((hash(&first, &second), base)))?;
        if own.is_some() && (tables[0].rows < SMALL || tables[0].describes(tables[0].count(&rows, &result))) {
            (result.list, result.fits) = (Some(tables.remove(0)), true);
            result.others = tables;
            return Ok(result);
        }
        let counts: Vec<_> = tables.iter().map(|list| list.count(&rows, &result)).collect();
        let sure = |i: usize| tables[i].rows >= SMALL && tables[i].describes(counts[i]);
        // For equal numbers of rows, the smaller table has fewer missing pairs.
        let mut best = 0;
        for i in (0..tables.len()).filter(|i| sure(*i) || Some(&tables[*i]) != new.as_ref()) {
            if (counts[i].1, std::cmp::Reverse(tables[i].rows)) > (counts[best].1, std::cmp::Reverse(tables[best].rows)) && counts[i].1 > 0 {
                best = i;
            }
        }
        let first = if own.is_none() { common::related_rows(db, schema)? } else { None };
        result.numbered = first.is_some();
        match first {
            // The number of a table that the library does not know is better than a similar table.
            Some(first) if !sure(best) || tables[best].rows != first as u64 => result.first = first,
            _ => (result.list, result.old) = (Some(tables.remove(best)), OLD_PAIRS),
        }
        result.others = tables;
        Ok(result)
    }

    /// The rows have the numbers of this table already.
    pub fn is_from(&self, new: &Self) -> bool {
        self.list.is_some() && self.list == new.list
    }

    /// All rows of `related` are supplied.
    pub fn all(db: &Connection, schema: &str) -> Result<Self> {
        Ok(Self::of(Some(list(db, schema, i32::MAX)?)))
    }

    /// The database has no list, but its first rows are the rows of the new table. So the list of the new table is
    /// correct for it, and shows the edits before this call. Without this case, all first rows count as unchanged.
    pub fn use_list_of(&mut self, new: &Self) {
        (self.list, self.first, self.fits) = (new.list.clone(), 0, true);
    }

    /// The old list has the same rows. Take its marks of the edits, and the present deletions. Return true if the
    /// marks changed.
    pub fn keep_marks(&mut self, old: &Self, changes: &mut Changes) -> bool {
        // A pair of another table has a new mark.
        let new: HashSet<_> = changes.marks.iter().filter(|mark| mark.note != Note::Deleted).map(|mark| (mark.rows, mark.place)).collect();
        let edits = old.marks.iter().filter(|mark| mark.note != Note::Deleted && !new.contains(&(mark.rows, mark.place)));
        changes.marks.extend(edits);
        changes.mark(self);
        self.marks != old.marks
    }

    /// Replace the number of rows with a list. The caller does this before the first change of the rows.
    pub fn complete(&mut self, db: &Connection) -> Result<()> {
        if self.first > 0 {
            self.list = Some(list(db, "main", self.first)?);
            self.first = 0;
        }
        if std::mem::take(&mut self.numbered) { self.write(db, "main") } else { Ok(()) }
    }

    /// Write the list into a database.
    pub fn write(&self, db: &Connection, schema: &str) -> Result<()> {
        let Some(list) = &self.list else { return Ok(()) };
        if exists(db, schema, TABLE)? && !regular(db, schema)? {
            run(db, &format!("DROP TABLE {schema}.{TABLE}"))?;
        }
        run(db, &format!("CREATE TABLE IF NOT EXISTS {schema}.{TABLE}(part INTEGER PRIMARY KEY, data BLOB NOT NULL)"))?;
        run(db, &format!("DELETE FROM {schema}.{TABLE}"))?;
        let marks = if self.marks.is_empty() { Vec::new() } else { seal(FORMAT, &write_marks(&self.marks)?) };
        let list = seal(FORMAT, &list.write()?);
        for (part, data) in (0..).zip(list.chunks(PART)).chain((MARKS..).zip(marks.chunks(PART))) {
            let digits: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
            run(db, &format!("INSERT INTO {schema}.{TABLE} VALUES({part},x'{digits}')"))?;
        }
        Ok(())
    }

    /// The last mark that an update wrote for a pair in the table
    fn mark(&self, hash: u64) -> Option<&Mark> {
        if self.marks.is_empty() {
            return None;
        }
        let place = scale(NO_LIST, hash);
        let start = self.marks.partition_point(|mark| (mark.rows, mark.place) < (NO_LIST, place));
        self.marks.get(start).filter(|mark| (mark.rows, mark.place) == (NO_LIST, place) && mark.note != Note::Deleted)
    }

    /// The origins that a row can have. The first one is the origin of most rows.
    fn tables(&self) -> Vec<&List> {
        self.list.iter().chain(self.others.iter().filter(|_| !self.fits && self.first == 0)).collect()
    }

    /// The origin of each row. `rows` has the pairs in the order of their `_id`. An import adds its rows together, so the
    /// rows near a pair have the same origin. This is important only for a pair that is in several tables.
    fn origins(&self, rows: &[(u64, i64)]) -> Vec<usize> {
        let tables = self.tables();
        if tables.len() < 2 {
            return vec![0; rows.len()];
        }
        // Only a pair in several tables shows which of them gave the numbers here. LIME 6 can add the pairs of the new table
        // and also change the numbers of the present pairs. The pairs that only the old table has then keep the old number.
        let shared: Vec<_> = rows.iter().map(|row| tables.iter().filter(|list| !list.find(row.0).is_empty()).count() > 1).collect();
        // For each table, the number of such rows with its number before each row
        let sums: Vec<Vec<u32>> = tables
            .iter()
            .map(|list| {
                let mut sum = 0;
                let equal = rows.iter().zip(&shared).map(|(row, shared)| {
                    sum += u32::from(*shared && list.has(row.0, row.1));
                    sum
                });
                std::iter::once(0).chain(equal).collect()
            })
            .collect();
        let origin = |(i, row): (usize, &(u64, i64))| {
            let (from, to) = (i.saturating_sub(NEAR), (i + NEAR + 1).min(rows.len()));
            let mut possible: Vec<_> = (0..tables.len()).filter(|t| tables[*t].has(row.0, row.1)).collect();
            // LIME 6 calculates a number in the scale of the new table for an edited pair, also if the new table does not have
            // the pair. So the rows near it are more important than the tables that have the pair.
            if possible.is_empty() {
                possible = (0..tables.len()).collect();
            }
            let votes = |t: usize| (sums[t][to] - sums[t][from], !tables[t].find(row.0).is_empty());
            possible.into_iter().max_by_key(|t| (votes(*t), std::cmp::Reverse(*t))).unwrap_or(0)
        };
        rows.iter().enumerate().map(origin).collect()
    }

    /// The user moved the pair down from its number in this table.
    fn lowered(&self, list: &List, hash: u64, base: i64) -> bool {
        let known = list.find(hash);
        let mark = self.mark(hash);
        let numbers = || known.iter().map(|entry| entry.1).chain(mark.map(|mark| mark.value));
        match mark {
            // A number between the supplied number and the number of the last update has the old direction.
            Some(mark) if numbers().min() <= Some(base) && Some(base) <= numbers().max() => mark.note == Note::Lowered,
            _ => numbers().min().is_some_and(|number| base < number),
        }
    }

    /// The database carries this list in the present format.
    pub fn is_in(&self, db: &Connection, schema: &str) -> Result<bool> {
        Ok(carried(db, schema)?.is_some_and(|own| own.sealed && Some(own.list) == self.list))
    }

    /// The database has no list, and its first rows are these supplied rows.
    pub fn is_numbered(&self, db: &Connection, schema: &str) -> Result<bool> {
        let rows = self.list.as_ref().map(|list| list.rows);
        Ok(!exists(db, schema, TABLE)? && common::related_rows(db, schema)?.map(|rows| rows.max(0) as u64) == rows)
    }

    fn kind(&self, id: i32, first: &str, second: &str, base: i64) -> Kind {
        let hash = hash(first, second);
        if let Some(mark) = self.mark(hash).filter(|mark| mark.value == base.max(0)) {
            return if mark.note == Note::Learned { Kind::Supplied } else { Kind::Marked };
        }
        let known = self.list.as_ref().is_some_and(|list| !list.find(hash).is_empty());
        let others = if self.exact && self.fits && known { &[] } else { &self.others[..] };
        if (1..=self.first).contains(&id) || self.list.iter().chain(others).any(|list| list.has(hash, base)) {
            Kind::Supplied
        } else if self.tables().iter().all(|list| list.find(hash).is_empty()) {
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
    hash: u64,
    /// The place in `Base::tables`
    origin: usize,
}

/// The old pairs of each first word. For duplicate rows, the merge uses the same row.
fn old_pairs(db: &Connection, base: &Base) -> Result<HashMap<String, Vec<Old>>> {
    let mut scores = HashMap::new();
    let mut stmt = db.once(c"SELECT _id,score FROM pack.related WHERE typeof(score)='integer' AND score>0")?;
    while stmt.next()? {
        scores.insert(stmt.int(0), stmt.int(1));
    }
    let mut result: HashMap<String, Vec<Old>> = HashMap::new();
    let mut rows = Vec::new();
    pairs(db, "pack", |_, first, second, number| rows.push((hash(&first, &second), number)))?;
    let mut origins = rows.iter().zip(base.origins(&rows));
    pairs(db, "pack", |id, first, second, number| {
        let kind = base.kind(id, &first, &second, number);
        let (hash, origin) = origins.next().map_or((0, 0), |(row, origin)| (row.0, origin));
        let row = Old { id, second, score: scores.get(&id).copied().unwrap_or(0), base: number, kind, hash, origin };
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
    /// Compare the old table with its supplied rows. An edit needs a new number if it has the scale of another table
    /// than `new`. If `same` is true, all rows have the scale of `new`.
    pub fn changes(&self, db: &Connection, new: &Self, same: bool) -> Result<Changes> {
        let tables = self.tables();
        let new: Vec<_> = tables.iter().map(|list| same || Some(*list) == new.list.as_ref()).collect();
        let own = |row: &Old| new.get(row.origin).copied().unwrap_or(same);
        let old = old_pairs(db, self)?;
        let mut new: HashMap<String, Vec<(i32, String, i64)>> = HashMap::new();
        pairs(db, "main", |id, first, second, base| new.entry(first).or_default().push((id, second, base)))?;
        let (deleted, marks) = self.deleted(&old, &new);
        let mut changes = Changes { deleted, placed: Vec::new(), marks };
        let deleted: HashSet<_> = changes.deleted.iter().copied().collect();
        for (first, rows) in &old {
            let group: Vec<_> = new.get(first).into_iter().flatten().filter(|row| !deleted.contains(&row.0)).collect();
            let supplied = |second: &str| group.iter().find(|row| row.1 == second).map(|row| row.2);
            // The old mark is correct for a number that stays.
            changes.marks.extend(rows.iter().filter(|row| own(row)).filter_map(|row| self.mark(row.hash).filter(|mark| mark.value == row.base)));
            let zero = |row: &&Old| row.base == 0 && !own(row) && (row.kind == Kind::Marked || row.kind == Kind::Edited && row.score == 0);
            for row in rows.iter().filter(zero) {
                changes.marks.push(Mark { rows: NO_LIST, place: place(NO_LIST, first, &row.second), note: Note::Lowered, value: 0 });
            }
            let edited = |row: &&Old| row.base > 0 && (row.kind != Kind::Supplied || row.score > 0 && supplied(&row.second).is_none());
            let (keep, edits): (Vec<_>, Vec<_>) = rows.iter().filter(edited).partition(|row| own(row));
            if edits.is_empty() {
                continue;
            }
            let lowered = |row: &Old| row.kind != Kind::Supplied && tables.get(row.origin).is_some_and(|list| self.lowered(list, row.hash, row.base));
            let names: HashSet<_> = keep.iter().chain(&edits).map(|row| row.second.as_str()).collect();
            let mut others: Vec<_> = group.iter().filter(|row| !names.contains(row.1.as_str())).map(|row| row.2).collect();
            others.extend(keep.iter().map(|row| row.base));
            let mut placed = Vec::new();
            // Only numbers of one table have the same scale.
            for origin in 0..tables.len().max(1) {
                let edits: Vec<_> = edits.iter().copied().filter(|row| row.origin == origin).collect();
                let values: Vec<_> = edits
                    .iter()
                    .map(|row| Edit { old: row.base, lowered: lowered(row), supplied: supplied(&row.second) })
                    .collect();
                // A pair of the user with the value 0 keeps it, so it stays behind all others without a count.
                let same = rows.iter().filter(|row| row.origin == origin && (row.base > 0 || row.kind == Kind::Supplied));
                let numbers: Vec<_> = same.map(|row| row.base).collect();
                let found = new_places(&values, &numbers, &others);
                others.extend(&found);
                placed.extend(edits.into_iter().zip(found));
            }
            for (row, value) in placed {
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
        let mut known = HashMap::new();
        for (first, rows) in old {
            known.extend(rows.iter().map(|row| ((first.as_str(), row.second.as_str()), row.hash)));
        }
        let marked: HashSet<_> = self.marks.iter().filter(|mark| mark.note == Note::Deleted).map(|mark| (mark.rows, mark.place)).collect();
        // The places without a row for each entry, and the number of missing rows without a mark
        let missing = |rows: u64, entries: &[(u64, i64)]| {
            let mut present: HashMap<u64, usize> = HashMap::new();
            // A table can have a pair two times.
            old.values().flatten().for_each(|row| *present.entry(scale(rows, row.hash)).or_default() += 1);
            let (mut places, mut unknown) = (HashSet::new(), 0);
            for same in entries.chunk_by(|a, b| a.0 == b.0) {
                let count = same.len().saturating_sub(present.get(&same[0].0).copied().unwrap_or(0));
                if count > 0 {
                    places.insert(same[0].0);
                    unknown += count - usize::from(marked.contains(&(rows, same[0].0)));
                }
            }
            (places, unknown)
        };
        let (places, unknown) = missing(list.rows, &list.entries);
        if known.is_empty() || unknown > (list.entries.len() / 20).max(20) {
            return Default::default();
        }
        // The places of the deleted pairs in this list, and in earlier lists
        let mut gone: HashMap<u64, HashSet<u64>> = HashMap::from([(list.rows, places)]);
        // An import can have added the rows of another table. Its deletions are only known if nearly all pairs that no
        // table before it has are here. A later table with a few more pairs does not show that the user deleted them.
        let mut lists = vec![list];
        for other in self.tables().into_iter().skip(1) {
            let entries = other.without(&lists);
            let (places, unknown) = missing(other.rows, &entries);
            if !entries.is_empty() && unknown * 20 <= entries.len() {
                gone.entry(other.rows).or_default().extend(places);
                lists.push(other);
            }
        }
        // An earlier list can have the same number of rows, so also look for the place in these lists.
        let listed = |rows: u64, place: u64| {
            lists.iter().any(|list| rows == list.rows && list.entries.binary_search_by_key(&place, |entry| entry.0).is_ok())
        };
        for (rows, place) in marked.iter().filter(|(rows, place)| !listed(*rows, *place)) {
            gone.entry(*rows).or_default().insert(*place);
        }
        let mut found: HashMap<(u64, u64), Vec<i32>> = HashMap::new();
        for (first, rows) in new {
            for (id, second, _) in rows.iter().filter(|row| !known.contains_key(&(first.as_str(), row.1.as_str()))) {
                let hash = hash(first, second);
                for (rows, places) in &gone {
                    let place = scale(*rows, hash);
                    if places.contains(&place) {
                        found.entry((*rows, place)).or_default().push(*id);
                    }
                }
            }
        }
        // The user can have added a deleted pair again. The released table has some pairs two times, and they need no mark.
        let mut again = HashSet::new();
        for (rows, places) in &gone {
            for hash in known.values() {
                let place = scale(*rows, *hash);
                if places.contains(&place) {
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

/// The packed list of generated rows, as d21a50a wrote it
#[cfg(test)]
pub fn packed(rows: &[(String, String, i64)]) -> Vec<u8> {
    List::new(rows).write().unwrap()
}

/// Use generated tables in place of `KNOWN` in this thread.
#[cfg(test)]
pub fn know(tables: &[&[(String, String, i64)]]) {
    GENERATED.set(tables.iter().map(|rows| List::new(rows)).collect());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the checksum, about 6 of 10 changed bits gave a list with wrong rows.
    #[test]
    fn each_changed_bit_is_found() {
        let rows: Vec<_> = (0..2000).map(|n| (format!("甲{n}"), "乙".to_string(), n * n * 70)).collect();
        let good = seal(FORMAT, &List::new(&rows).write().unwrap());
        assert!(unseal(&good).unwrap().is_some_and(|(packed, sealed)| sealed && List::read(packed).is_some()));
        let mut seed = 5_u64;
        let random = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % (good.len() * 8)
        });
        for bit in (0..HEAD * 8).chain(random.take(3000)) {
            let mut data = good.clone();
            data[bit / 8] ^= 1 << (bit % 8);
            let result = unseal(&data).unwrap();
            // Without the three signs, the data looks like a list of d21a50a, but it is not a stream of DEFLATE.
            assert!(result.is_none_or(|(packed, sealed)| !sealed && List::read(packed).is_none()), "{bit}");
        }
        for end in 0..good.len().min(300) {
            assert!(unseal(&good[..end]).unwrap().is_none_or(|(packed, _)| List::read(packed).is_none()));
        }
        assert_eq!(unseal(&seal(FORMAT + 1, b"later")), Err(NEWER));
        assert_eq!(unseal(&seal(0, b"wrong")), Ok(None));
    }

    #[test]
    fn a_list_has_the_same_content_after_a_write_and_a_read() {
        let rows: Vec<_> = (0..3000).map(|n| (format!("甲{n}"), format!("乙{}", n % 7), n * n * 70)).collect();
        let list = List::new(&rows);
        let packed = list.write().unwrap();
        assert_eq!(List::read(&packed), Some(list.clone()));
        assert!(rows.iter().all(|(a, b, base)| list.has(hash(a, b), *base)));
        let wrong = (0..3000).filter(|n| !list.find(hash("別", &n.to_string())).is_empty()).count();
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
        let old = HashMap::from([("後".to_string(), vec![Old { id: 1, second: "乙".into(), score: 1, base: 0, kind: Kind::Added, hash: hash("後", "乙"), origin: 0 }])]);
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
        let base = Base { fits: true, others: vec![list(&[("甲", 4), ("丙", 3)])], ..Base::of(Some(list(&[("甲", 900), ("乙", 800)]))) };
        let kind = |word: &str, value: i64| base.kind(1, "前", word, value);
        assert_eq!([kind("甲", 900), kind("甲", 4), kind("丙", 3)], [Kind::Supplied; 3]);
        assert_eq!([kind("甲", 5), kind("乙", 3)], [Kind::Edited; 2]);
        // The other table is not the origin of the rows here, so a new pair with the value 0 is not an edit.
        assert_eq!(kind("丙", 0), Kind::Added);
    }

    #[test]
    fn the_released_list_knows_its_rows() {
        let rows: Vec<_> = known().unwrap().iter().map(|list| (list.rows, list.entries.len())).collect();
        assert_eq!(rows, [(64_325, 64_325), (93_301, 93_301)]);
        let base = Base { others: known().unwrap(), ..Base::of(List::read(KNOWN[0])) };
        assert_eq!(base.kind(1, "generated", "pair", 16), Kind::Added);
    }

    /// $env:LIME_TEST_LIME = '<lime.db of released LIME>'
    #[test]
    #[ignore = "needs LIME_TEST_LIME"]
    fn the_released_list_is_correct() {
        let path = std::env::var("LIME_TEST_LIME").expect("LIME_TEST_LIME");
        let db = Connection::open(&path, true).unwrap();
        let base = Base::find(&db, "main", None).unwrap();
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
