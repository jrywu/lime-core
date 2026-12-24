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
use crate::progress::again;
use crate::sqlite::{Connection, Result};
use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::io::Read;

/// The supplied tables that a database can have without a list: LIME up to 6.1.38, and the table of d9466e7. For each
/// later table that a program without this module supplies, make a list with scripts/build_related_base.py, and add it
/// here. THIRD_PARTY_NOTICES.md has the licenses. The first table has the number 1, and the second one has the number 2.
const KNOWN: [&[u8]; 2] = [include_bytes!("related_base.bin"), include_bytes!("related_d9466e7.bin")];
pub const TABLE: &str = "lime_related_base";
/// A list in a package is untrusted. These limits are far above each real list: the largest one has 93,301 rows and
/// 362,000 bytes. `MAX_ROWS` is also the limit for the marks, and `MAX_BYTES` counts the stored or the unpacked data.
const MAX_ROWS: u64 = 1_000_000;
const MAX_BYTES: u64 = 32 << 20;
/// The number of entries at one place. LIME 6.1.38 has some pairs two times. Each row reads all entries at its place.
const MAX_SAME: usize = 16;
/// A loop tells the host after this number of rows that the work continues, so the host can stop it.
const STEP: usize = 4096;
/// SQLite refuses a statement with more than 1,000,000 bytes, and one byte of data has two digits.
const PART: usize = 200_000;

/// The start of a stream: three signs and the version. The SHA-256 of these four bytes and of the packed data follows,
/// and then the packed data. The commit d21a50a wrote only the packed data. A later version must keep this start.
const SIGN: &[u8] = b"LRB";
const FORMAT: u8 = 1;
const HEAD: usize = 4 + 32;
/// The error for a list of a later version. SQLite does not use this number.
pub const NEWER: i32 = 1 << 24 | 1;
/// The error for an update to an older table
pub const OLDER: i32 = 1 << 24 | 2;

/// A smaller list always describes its database, because a few edits can change most of its rows.
const SMALL: u64 = 1000;
/// The largest number on the edit page of Android. The user wants the first place.
const LARGEST: i64 = 9_999;
/// The number of rows before and after a pair that show its origin
const NEAR: usize = 32;

/// The marks start at this part of the table. A version without marks reads all parts as one stream, and it ignores the
/// data after the end of the list.
const MARKS: i32 = 1_000_000;
/// The number of rows for the place of a mark that belongs to no list. Its place has 48 bits.
const NO_LIST: u64 = 1 << 32;

/// The meaning of a row. The values are in a temporary table.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Kind {
    Supplied = 0,
    /// It is not certain who made the pair, or LIME learned a pair that the supplied table does not have. The pair always
    /// stays. Its number is not from the user, so it takes the supplied number if there is one.
    Kept,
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
    /// The pair stays, but its number is not from the user. See `Kind::Kept`.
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
    let Some((data, _)) = unpack(packed) else { return Vec::new() };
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
        if rows == 0 || rows > NO_LIST || value > i32::MAX as u64 || marks.len() as u64 == MAX_ROWS {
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

/// The data, and the bytes after the packed data. Return `None` for damaged data and for too much data.
fn unpack(packed: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let (mut data, mut decoder) = (Vec::new(), DeflateDecoder::new(packed));
    decoder.by_ref().take(MAX_BYTES + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= MAX_BYTES).then_some((data, &packed[decoder.total_in() as usize..]))
}

fn pack(data: &[u8]) -> Result<Vec<u8>> {
    let mut packed = Vec::new();
    DeflateEncoder::new(data, Compression::best()).read_to_end(&mut packed).map_err(|_| 1)?;
    Ok(packed)
}

/// One list, sorted by the place of the rows
#[derive(Clone, Debug)]
struct List {
    rows: u64,
    entries: Vec<(u64, i64)>,
    /// Each published table has a larger number than the table before it. The value 0 means that it is not known. The
    /// number is after the packed data, and the checksum protects it. A version that does not know it ignores it.
    number: u64,
}

/// The number is no part of the rows, so an equal list can be without it.
impl PartialEq for List {
    fn eq(&self, other: &Self) -> bool {
        (self.rows, &self.entries) == (other.rows, &other.entries)
    }
}

/// The table `lime_related_base` of a database
struct Carried {
    /// A merge can write marks into a database without a list.
    list: Option<List>,
    marks: Vec<Mark>,
    /// The data has a start with the checksum.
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
    /// The rows show that `list` is their origin. Otherwise a pair with a number of the list can also be from the user.
    sure: bool,
    /// The same for each table of `others`. An empty list means that no row shows it.
    mixed: Vec<bool>,
    /// Sorted
    marks: Vec<Mark>,
    /// LIME has no rows of another supplied table, so a different number of a supplied pair is always an edit.
    pub exact: bool,
    /// Most supplied pairs have no number, as in LIME before June 2015 or in a text file. The order of `_id` counts there, and
    /// each number of the user moves a pair up.
    bare: bool,
    /// Too many supplied pairs have a number that no table has. So the rows are from a table that the library does not know.
    unknown: bool,
    /// For an unknown table: a pair of this list takes the number of the list.
    better: Option<List>,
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
        Self { rows: count, entries, number: 0 }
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
        let mut packed = pack(&data)?;
        if self.number > 0 {
            put(&mut packed, self.number);
        }
        Ok(packed)
    }

    fn read(packed: &[u8]) -> Option<Self> {
        let (data, rest) = unpack(packed)?;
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
        let few = entries.chunk_by(|a, b| a.0 == b.0).all(|same| same.len() <= MAX_SAME);
        (few && data.next().is_none()).then_some(Self { rows, entries, number: take(&mut rest.iter().copied()).unwrap_or(0) })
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
    fn count(&self, rows: &[(u64, i64)], marks: &Base) -> Result<(u64, u64)> {
        let (mut known, mut equal) = (0, 0);
        for part in rows.chunks(STEP) {
            again()?;
            for (hash, base) in part.iter().filter(|row| !self.find(row.0).is_empty()) {
                known += 1;
                equal += u64::from(self.has(*hash, *base) || marks.mark(*hash).is_some_and(|mark| mark.value == (*base).max(0)));
            }
        }
        Ok((known, equal))
    }

    /// The same for the pairs of this list. An import can have added a pair a second time with another number.
    fn count_once(&self, rows: &[(u64, i64)]) -> (u64, u64) {
        let same: HashSet<_> = rows.iter().map(|row| (scale(self.rows, row.0), row.1)).collect();
        let places: HashSet<_> = same.iter().map(|row| row.0).collect();
        let known = self.entries.iter().filter(|entry| places.contains(&entry.0)).count();
        (known as u64, self.entries.iter().filter(|entry| same.contains(entry)).count() as u64)
    }

    /// An import added this table beside `list`: 9 of 10 pairs that only this table has are there with its number.
    fn is_beside(&self, list: &List, rows: &[(u64, i64)]) -> bool {
        let entries = self.without(&[list]);
        let present: HashSet<_> = rows.iter().map(|row| (scale(self.rows, row.0), row.1)).collect();
        !entries.is_empty() && entries.iter().filter(|entry| present.contains(entry)).count() * 10 >= entries.len() * 9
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
    KNOWN.into_iter().zip(1..).map(|(data, number)| Ok(List { number, ..List::read(data).ok_or(1)? })).collect()
}

/// Read the pairs of `related` with their number: `_id`, two words, and `basescore`.
fn pairs(db: &Connection, schema: &str, mut visit: impl FnMut(i32, String, String, i64)) -> Result<()> {
    let Some([_, base]) = common::pair_scores(db, schema)? else { return Ok(()) };
    let sql = format!(
        "SELECT _id,pword,cword,CASE WHEN typeof({base})='integer' THEN min({base},2147483647) ELSE 0 END FROM {schema}.related
        WHERE typeof(pword)='text' AND typeof(cword)='text' AND pword<>'' AND cword<>'' ORDER BY _id"
    );
    let mut stmt = db.once(&CString::new(sql).map_err(|_| 1)?)?;
    let mut done = 0_usize;
    while stmt.next()? {
        done += 1;
        if done % STEP == 0 {
            again()?;
        }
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

/// The pairs of the LIME database that the user added or moved up. The score says nothing about them. A pair that can be
/// a supplied one is not in the result, because the model has it. Without a table of LIME, the result is empty.
pub fn of_user(db: &Connection) -> Result<Vec<(Vec<u16>, Vec<u16>)>> {
    if !common::filled(db, "main", "related")? || common::columns(db, "main", "related", &["_id"])?.is_empty() {
        return Ok(Vec::new());
    }
    let mut base = match Base::find(db, "main", None) {
        // This version cannot read the list of a later version.
        Err(NEWER) => return Ok(Vec::new()),
        base => base?,
    };
    base.exact = true;
    let mut found = Vec::new();
    pairs(db, "main", |id, first, second, number| {
        let hash = hash(&first, &second);
        // The table that the rows come from knows best. Each table has its own scale.
        let largest = |list: &List| list.find(hash).iter().map(|entry| entry.1).max();
        let supplied = || base.list.as_ref().and_then(largest).or_else(|| base.others.iter().filter_map(largest).max());
        let added = || base.sure && base.list.as_ref().is_some_and(|list| list.find(hash).is_empty());
        let wanted = match base.kind(id, &first, &second, number) {
            Kind::Supplied => false,
            // LIME writes no number for a pair that the user adds. The supplied rows of such a table have one.
            _ if number <= 0 && base.sure && !base.bare => true,
            Kind::Kept => false,
            Kind::Added => true,
            // Another supplied table can have a pair that the user made here.
            Kind::Edited => number >= LARGEST || added() || supplied().is_none_or(|supplied| number > supplied),
            Kind::Marked => base.mark(hash).is_some_and(|mark| mark.note == Note::Raised),
        };
        if wanted {
            found.push((first.encode_utf16().collect(), second.encode_utf16().collect()));
        }
    })?;
    Ok(found)
}

/// The first `_id` of the supplied rows in each released file. The rows follow without a gap. The file with the second list still
/// counts from the end of the first one.
const STARTS: [u64; 2] = [1, 64_327];

/// The supplied pairs that the user deleted in LIME: the places in their list, and the number of rows of this list. The text is
/// not known here.
///
/// A wrong list would make thousands of false deletions. So the result is empty if there is a doubt:
/// - The rows must come from one released list. An update with this module or a mix of two lists says nothing.
/// - Each missing pair must have left one gap in `_id`. All other rows of this range must be in the list, and SQLite must have
///   used the complete range. So a similar list of another version does not fit.
pub fn deleted_by_user(db: &Connection) -> Result<(u64, Vec<u64>)> {
    let none = (0, Vec::new());
    if !common::filled(db, "main", "related")? || exists(db, "main", TABLE)? || common::columns(db, "main", "related", &["_id"])?.is_empty() {
        return Ok(none);
    }
    let base = Base::find(db, "main", None)?;
    let Some(list) = base.list.as_ref().filter(|_| base.sure && !base.fits && !base.numbered && !base.unknown && !base.bare) else { return Ok(none) };
    if base.mixed.contains(&true) {
        return Ok(none);
    }
    let count = |sql: &str| common::count(db, sql);
    let mut last = count("SELECT coalesce(max(_id),0) FROM main.related")?;
    if exists(db, "main", "sqlite_sequence")? {
        last = last.max(count("SELECT coalesce(max(CAST(seq AS INTEGER)),0) FROM main.sqlite_sequence WHERE name='related'")?);
    }
    let mut rows = Vec::new();
    pairs(db, "main", |id, first, second, base| rows.push((id, hash(&first, &second), base)))?;
    let present: HashSet<_> = rows.iter().map(|row| scale(list.rows, row.1)).collect();
    let foreign = rows.iter().filter(|row| row.2 > 0 && list.find(row.1).is_empty() && base.others.iter().any(|other| !other.find(row.1).is_empty()));
    if foreign.count() > 20 {
        return Ok(none);
    }
    for start in STARTS {
        // The list of LIME 6.1.38 is without one row of its file, because this row has no second word.
        let wrong = format!(
            "SELECT count(*) FROM main.related WHERE _id BETWEEN {start} AND {} AND NOT (typeof(pword)='text' AND typeof(cword)='text' AND pword<>'' AND cword<>'')",
            start + list.rows
        );
        let length = list.rows + count(&wrong)? as u64;
        let end = start + length - 1;
        if (last as u64) < end {
            continue;
        }
        let gaps = length - count(&format!("SELECT count(*) FROM main.related WHERE _id BETWEEN {start} AND {end}"))? as u64;
        let supplied = |id: i32| (start..=end).contains(&(id.max(0) as u64));
        if gaps > (list.rows / 20).max(20) || rows.iter().any(|row| supplied(row.0) && list.find(row.1).is_empty()) {
            continue;
        }
        let mut there: HashMap<u64, usize> = HashMap::new();
        rows.iter().filter(|row| supplied(row.0)).for_each(|row| *there.entry(scale(list.rows, row.1)).or_default() += 1);
        let (mut missing, mut places) = (0, Vec::new());
        for same in list.entries.chunk_by(|a, b| a.0 == b.0) {
            let lost = same.len().saturating_sub(there.get(&same[0].0).copied().unwrap_or(0));
            missing += lost as u64;
            // The table can have a pair two times, and the user can have added a deleted one again.
            if lost > 0 && !present.contains(&same[0].0) {
                places.push(same[0].0);
            }
        }
        if missing == gaps {
            return Ok((list.rows, places));
        }
    }
    Ok(none)
}

/// The place of a pair in a list with this number of rows. Two pairs can have one place.
pub fn place_of(rows: u64, first: &str, second: &str) -> u64 {
    place(rows, first, second)
}

/// The list and the marks that a database carries. A damaged list has no effect, and damaged marks have no effect. A list
/// or marks of a later version give the error `NEWER`.
fn carried(db: &Connection, schema: &str) -> Result<Option<Carried>> {
    if !regular(db, schema)? {
        return Ok(None);
    }
    let (list, marks) = (parts(db, schema, &format!("part<{MARKS}"))?, parts(db, schema, &format!("part>={MARKS}"))?);
    let (list, marks) = (list.as_deref().map(unseal).transpose()?.flatten(), marks.as_deref().map(unseal).transpose()?.flatten());
    // The first format had the marks directly after the list, and no number.
    let read = |packed, sealed| List::read(packed).map(|list| List { number: if sealed { list.number } else { 0 }, ..list });
    let list = list.and_then(|(packed, sealed)| Some((read(packed, sealed)?, sealed)));
    // Without a list, only marks with a checksum are certain.
    let sealed = list.as_ref().is_none_or(|list| list.1);
    let marks = marks.filter(|marks| marks.1 == sealed).map_or(Vec::new(), |marks| read_marks(marks.0));
    Ok(Some(Carried { list: list.map(|list| list.0), marks, sealed }))
}

/// The number of the first supplied rows, if the rows agree with it. An import can have replaced them. Then the table
/// `lime_related_base` exists without a list, or rows are missing, or a row has no number. Each supplied row has one.
fn first_rows(db: &Connection, schema: &str) -> Result<Option<i32>> {
    let Some(first) = common::related_rows(db, schema)?.filter(|_| exists(db, schema, TABLE) == Ok(false)) else { return Ok(None) };
    let rows = |rule: &str| common::count(db, &format!("SELECT count(*) FROM {schema}.related WHERE _id BETWEEN 1 AND {first}{rule}"));
    let good = i64::from(rows("")?) * 20 >= i64::from(first) * 19 && rows(" AND coalesce(basescore,0)<=0")? == 0;
    Ok(good.then_some(first))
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
    Ok(carried(db, schema)?.is_some_and(|own| own.list.is_some()))
}

/// The table `related` of this file is from us: it has a list of exactly its rows, or it is exactly a known table. A file
/// without a pair is a different error.
pub fn is_supplied(db: &Connection, schema: &str) -> Result<bool> {
    let rows = Base::all(db, schema)?;
    Ok(rows.list.as_ref().is_some_and(|list| list.rows == 0) || rows.is_in(db, schema)? || known()?.into_iter().any(|list| Some(list) == rows.list))
}

/// The table has the two columns and no other ones.
fn regular(db: &Connection, schema: &str) -> Result<bool> {
    let all = common::count(db, &format!("SELECT count(*) FROM pragma_table_info('{TABLE}','{schema}')"))?;
    Ok(all == 2 && common::columns(db, schema, TABLE, &["part", "data"])?.len() == 2)
}

/// The bytes of these parts. Return `None` for too much data, for a part that is larger than each written one, and for
/// text. SQLite knows the length of a part before it reads the part.
fn parts(db: &Connection, schema: &str, which: &str) -> Result<Option<Vec<u8>>> {
    let wrong = format!(
        "SELECT total(length(data))>{MAX_BYTES} OR total(typeof(data)<>'blob' OR length(data)>{PART})>0 FROM {schema}.{TABLE} WHERE {which}"
    );
    if common::count(db, &wrong)? != 0 {
        return Ok(None);
    }
    let mut data = Vec::new();
    let sql = CString::new(format!("SELECT hex(data) FROM {schema}.{TABLE} WHERE {which} ORDER BY part")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    while stmt.next()? {
        let digits: Vec<_> = stmt.text(0)?.iter().map(|unit| char::from(*unit as u8).to_digit(16).unwrap_or(0) as u8).collect();
        data.extend(digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]));
    }
    Ok(Some(data))
}

impl Base {
    fn of(list: Option<List>) -> Self {
        let (others, marks) = (Vec::new(), Vec::new());
        Self { list, first: 0, others, fits: false, numbered: false, sure: true, mixed: Vec::new(), marks, exact: false, bare: false, unknown: false, better: None }
    }

    /// Find the supplied rows of a database: its own list if it describes the rows, or a known table, or its number of
    /// rows. `new` is the new supplied table of an update, or the table of the target of a merge. The database can have its
    /// rows already.
    pub fn find(db: &Connection, schema: &str, new: Option<&Self>) -> Result<Self> {
        let mut result = Self::of(None);
        let mut tables = Vec::new();
        let own = carried(db, schema)?.and_then(|own| {
            result.marks = own.marks;
            own.list.map(|list| tables.push(list))
        });
        let new = new.and_then(|new| new.list.clone());
        for list in known()?.into_iter().chain(new.clone()) {
            match tables.iter_mut().find(|table| **table == list) {
                Some(table) => table.number = table.number.max(list.number),
                None => tables.push(list),
            }
        }
        let mut rows = Vec::new();
        pairs(db, schema, |_, first, second, base| rows.push((hash(&first, &second), base)))?;
        if own.is_some() && (tables[0].rows < SMALL || tables[0].describes(tables[0].count(&rows, &result)?)) {
            (result.list, result.fits) = (Some(tables.remove(0)), true);
            result.others = tables;
            return Ok(result);
        }
        let counts = tables.iter().map(|list| list.count(&rows, &result)).collect::<Result<Vec<_>>>()?;
        let sure = |i: usize| tables[i].rows >= SMALL && tables[i].describes(counts[i]);
        // For equal numbers of rows, the smaller table has fewer missing pairs.
        let mut best = 0;
        for i in (0..tables.len()).filter(|i| sure(*i) || Some(&tables[*i]) != new.as_ref()) {
            if (counts[i].1, std::cmp::Reverse(tables[i].rows)) > (counts[best].1, std::cmp::Reverse(tables[best].rows)) && counts[i].1 > 0 {
                best = i;
            }
        }
        let first = first_rows(db, schema)?;
        result.numbered = first.is_some();
        match first {
            // The number of a table that the library does not know is better than a similar table.
            Some(first) if !sure(best) || tables[best].rows != first as u64 => result.first = first,
            _ => {
                result.unknown = result.strange(&tables, &rows);
                let known = rows.iter().filter(|row| tables.iter().any(|list| !list.find(row.0).is_empty()));
                result.bare = known.map(|row| if row.1 > 0 { -1 } else { 1 }).sum::<i64>() > 0;
                result.sure = tables[best].describes(counts[best]) || tables[best].describes(tables[best].count_once(&rows));
                let list = tables.remove(best);
                result.mixed = tables.iter().map(|other| result.sure && other.is_beside(&list, &rows)).collect();
                result.list = Some(list);
            }
        }
        result.others = tables;
        Ok(result)
    }

    /// More than 1 in 10 pairs of these tables have a number that none of them has. A user does not edit so many pairs. A
    /// pair without a number says nothing about its table.
    fn strange(&self, tables: &[List], rows: &[(u64, i64)]) -> bool {
        let (mut known, mut strange) = (0, 0);
        for (hash, base) in rows.iter().filter(|row| row.1 > 0 && tables.iter().any(|list| !list.find(row.0).is_empty())) {
            known += 1;
            let marked = || self.mark(*hash).is_some_and(|mark| mark.value == (*base).max(0));
            strange += u64::from(!tables.iter().any(|list| list.has(*hash, *base)) && !marked());
        }
        known >= SMALL && strange * 10 > known
    }

    /// If the table of these rows is not known, a pair that looks edited takes the number of `new`. A pair that `new` does
    /// not have stays as it is. Return the number of such rows.
    pub fn prefer(&mut self, db: &Connection, schema: &str, new: &Self) -> Result<i32> {
        let Some(list) = new.list.as_ref().filter(|_| self.unknown) else { return Ok(0) };
        let mut found = 0;
        pairs(db, schema, |id, first, second, base| {
            let edited = self.kind(id, &first, &second, base) == Kind::Edited;
            found += i32::from(edited && !list.find(hash(&first, &second)).is_empty());
        })?;
        self.better = Some(list.clone());
        Ok(found)
    }

    /// The rows have the numbers of this table already.
    pub fn is_from(&self, new: &Self) -> bool {
        self.list.is_some() && self.list == new.list
    }

    /// The number of the supplied table of these rows. For a mix of tables, it is the largest number. The value 0 means
    /// that the table or its number is not known.
    pub fn number(&self) -> u64 {
        let first = self.list.iter().filter(|_| self.fits || self.sure);
        let mixed = self.others.iter().zip(&self.mixed).filter(|other| *other.1).map(|other| other.0);
        first.chain(mixed).map(|list| list.number).max().unwrap_or(0)
    }

    /// `self` has all rows of the supplied table in `schema`. Take the number of this table.
    pub fn take_number(&mut self, db: &Connection, schema: &str) -> Result<()> {
        let own = match carried(db, schema) {
            Err(NEWER) => None,
            own => own?.and_then(|own| own.list),
        };
        self.take_number_of(own.iter().chain(&known()?));
        Ok(())
    }

    fn take_number_of<'a>(&mut self, lists: impl Iterator<Item = &'a List>) {
        if let Some(own) = &mut self.list {
            own.number = lists.filter(|list| *list == own).map(|list| list.number).fold(own.number, u64::max);
        }
    }

    /// The update is to an older table. If the rows are the same, `self` takes the number that the database knows.
    pub fn is_older(&mut self, old: &Self) -> bool {
        self.take_number_of(old.list.iter());
        let number = self.list.as_ref().map_or(0, |list| list.number);
        number > 0 && number < old.number()
    }

    /// All rows of `related` are supplied.
    pub fn all(db: &Connection, schema: &str) -> Result<Self> {
        Ok(Self::of(Some(list(db, schema, i32::MAX)?)))
    }

    /// The database has no list, but its first rows are the rows of the new table. So the list of the new table is
    /// correct for it, and shows the edits before this call. Without this case, all first rows count as unchanged.
    pub fn use_list_of(&mut self, new: &Self) {
        (self.list, self.first, self.fits, self.sure) = (new.list.clone(), 0, true, true);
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

    /// Write the list and the marks into a database.
    pub fn write(&self, db: &Connection, schema: &str) -> Result<()> {
        let Some(list) = &self.list else { return Ok(()) };
        self.put(db, schema, 0, &list.write()?)?;
        self.write_marks(db, schema)
    }

    fn write_marks(&self, db: &Connection, schema: &str) -> Result<()> {
        self.put(db, schema, MARKS, &if self.marks.is_empty() { Vec::new() } else { write_marks(&self.marks)? })
    }

    /// Replace the parts from `start` with this packed data. The start 0 replaces all parts.
    fn put(&self, db: &Connection, schema: &str, start: i32, packed: &[u8]) -> Result<()> {
        if exists(db, schema, TABLE)? && !regular(db, schema)? {
            run(db, &format!("DROP TABLE {schema}.{TABLE}"))?;
        }
        run(db, &format!("CREATE TABLE IF NOT EXISTS {schema}.{TABLE}(part INTEGER PRIMARY KEY, data BLOB NOT NULL)"))?;
        // A damaged list can also have a part below 0.
        run(db, &format!("DELETE FROM {schema}.{TABLE} WHERE part>={start} OR {start}=0"))?;
        let data = if packed.is_empty() { Vec::new() } else { seal(FORMAT, packed) };
        for (part, data) in (start..).zip(data.chunks(PART)) {
            let digits: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
            run(db, &format!("INSERT INTO {schema}.{TABLE} VALUES({part},x'{digits}')"))?;
        }
        Ok(())
    }

    /// After a merge into `main`: keep the marks of the package for each number that is now in the table. The deletions of
    /// the package have no effect here. A database without a list then has only marks, because its rows can be from
    /// several tables.
    pub fn take_marks(&mut self, db: &Connection, changes: &Changes) -> Result<()> {
        let marks: HashMap<_, _> = changes.marks.iter().filter(|mark| mark.note != Note::Deleted).map(|mark| (mark.place, *mark)).collect();
        if marks.is_empty() {
            return Ok(());
        }
        let mut taken = HashMap::new();
        pairs(db, "main", |_, first, second, base| {
            let hash = hash(&first, &second);
            let same = |mark: &&Mark| mark.value == base.max(0);
            if let Some(mark) = marks.get(&scale(NO_LIST, hash)).filter(same) {
                if self.mark(hash).filter(same).is_none() {
                    taken.insert(mark.place, *mark);
                }
            }
        })?;
        if taken.is_empty() {
            return Ok(());
        }
        self.marks.retain(|mark| mark.rows != NO_LIST || !taken.contains_key(&mark.place));
        self.marks.extend(taken.into_values());
        self.marks.sort_unstable();
        self.write_marks(db, "main")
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
    fn origins(&self, rows: &[(u64, i64)]) -> Result<Vec<usize>> {
        let tables = self.tables();
        if tables.len() < 2 {
            return Ok(vec![0; rows.len()]);
        }
        // Only a pair in several tables shows which of them gave the numbers here. LIME 6 can add the pairs of the new table
        // and also change the numbers of the present pairs. The pairs that only the old table has then keep the old number.
        let shared: Vec<_> = rows.iter().map(|row| tables.iter().filter(|list| !list.find(row.0).is_empty()).count() > 1).collect();
        // For each table, the number of such rows with its number before each row
        let sums: Vec<Vec<u32>> = tables
            .iter()
            .map(|list| {
                again()?;
                let mut sum = 0;
                let equal = rows.iter().zip(&shared).map(|(row, shared)| {
                    sum += u32::from(*shared && list.has(row.0, row.1));
                    sum
                });
                Ok(std::iter::once(0).chain(equal).collect())
            })
            .collect::<Result<_>>()?;
        let origin = |(i, row): (usize, &(u64, i64))| {
            if i % STEP == 0 {
                again()?;
            }
            let (from, to) = (i.saturating_sub(NEAR), (i + NEAR + 1).min(rows.len()));
            let mut possible: Vec<_> = (0..tables.len()).filter(|t| tables[*t].has(row.0, row.1)).collect();
            // LIME 6 calculates a number in the scale of the new table for an edited pair, also if the new table does not have
            // the pair. So the rows near it are more important than the tables that have the pair.
            if possible.is_empty() {
                possible = (0..tables.len()).collect();
            }
            let votes = |t: usize| (sums[t][to] - sums[t][from], !tables[t].find(row.0).is_empty());
            Ok(possible.into_iter().max_by_key(|t| (votes(*t), std::cmp::Reverse(*t))).unwrap_or(0))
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

    /// The database carries this list in the present format, with its number.
    pub fn is_in(&self, db: &Connection, schema: &str) -> Result<bool> {
        let same = |list: &List| self.list.as_ref().is_some_and(|own| own == list && own.number <= list.number);
        Ok(carried(db, schema)?.is_some_and(|own| own.sealed && own.list.as_ref().is_some_and(same)))
    }

    /// The database has no list, and its first rows are these supplied rows.
    pub fn is_numbered(&self, db: &Connection, schema: &str) -> Result<bool> {
        let rows = self.list.as_ref().map(|list| list.rows);
        Ok(!exists(db, schema, TABLE)? && common::related_rows(db, schema)?.map(|rows| rows.max(0) as u64) == rows)
    }

    fn kind(&self, id: i32, first: &str, second: &str, base: i64) -> Kind {
        let hash = hash(first, second);
        if let Some(mark) = self.mark(hash).filter(|mark| mark.value == base.max(0)) {
            return if mark.note == Note::Learned { Kind::Kept } else { Kind::Marked };
        }
        let known = self.list.as_ref().is_some_and(|list| !list.find(hash).is_empty());
        let others = if self.exact && self.fits && known { &[] } else { &self.others[..] };
        let mixed = |i: usize| self.mixed.get(i) == Some(&true);
        let sure = self.sure && self.list.as_ref().is_some_and(|list| list.has(hash, base));
        if (1..=self.first).contains(&id) || sure || others.iter().enumerate().any(|(i, list)| mixed(i) && list.has(hash, base)) {
            Kind::Supplied
        } else if self.list.iter().chain(others).any(|list| list.has(hash, base)) {
            Kind::Kept
        } else if self.tables().iter().all(|list| list.find(hash).is_empty()) {
            Kind::Added
        } else if !self.sure && base <= 0 || self.better.as_ref().is_some_and(|list| !list.find(hash).is_empty()) {
            Kind::Kept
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

/// The rows of each first word
type Groups<T> = HashMap<String, Vec<T>>;
/// One row of the table that takes the data of the user: `_id`, the second word, and `basescore`
type New = (i32, String, i64);

fn present(db: &Connection) -> Result<Groups<New>> {
    let mut result = Groups::new();
    pairs(db, "main", |id, first, second, base| result.entry(first).or_insert_with(Vec::new).push((id, second, base)))?;
    Ok(result)
}

/// The old pairs of each first word. For duplicate rows, the merge uses the same row.
fn old_pairs(db: &Connection, base: &Base) -> Result<Groups<Old>> {
    let mut scores = HashMap::new();
    // An old package has other names for the scores.
    let Some([score, _]) = common::pair_scores(db, "pack")? else { return Ok(HashMap::new()) };
    let sql = format!("SELECT _id,{score} FROM pack.related WHERE typeof({score})='integer' AND {score}>0");
    let mut stmt = db.once(&CString::new(sql).map_err(|_| 1)?)?;
    while stmt.next()? {
        scores.insert(stmt.int(0), stmt.int(1));
    }
    let mut result = Groups::new();
    let mut rows = Vec::new();
    pairs(db, "pack", |_, first, second, number| rows.push((hash(&first, &second), number)))?;
    let mut origins = rows.iter().zip(base.origins(&rows)?);
    pairs(db, "pack", |id, first, second, number| {
        let kind = base.kind(id, &first, &second, number);
        let (hash, origin) = origins.next().map_or((0, 0), |(row, origin)| (row.0, origin));
        let row = Old { id, second, score: scores.get(&id).copied().unwrap_or(0), base: number, kind, hash, origin };
        result.entry(first).or_insert_with(Vec::new).push(row);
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
        let mut new = present(db)?;
        let (deleted, marks) = self.deleted(&old, &new);
        let mut changes = Changes { deleted, placed: Vec::new(), marks };
        let deleted: HashSet<_> = changes.deleted.iter().copied().collect();
        new.values_mut().for_each(|rows| rows.retain(|row| !deleted.contains(&row.0)));
        self.place(&old, &new, None, &own, &mut changes)?;
        Ok(changes)
    }

    /// Find the new numbers and the marks for the edits of a package. `own` describes the database that takes them. Its
    /// supplied table can have another scale: 1 to 725 in LIME 6.1.38, and up to 625,018 in a later one. A raised pair with
    /// its old number would then go behind the others. The merge does not transfer deletions.
    pub fn places(&mut self, db: &Connection, own: &Self) -> Result<Changes> {
        let mut changes = Changes::default();
        if common::columns(db, "pack", "related", &["_id"])?.is_empty() {
            return Ok(changes);
        }
        if self.first > 0 {
            (self.list, self.fits, self.sure) = (Some(list(db, "pack", self.first)?), true, true);
            self.first = 0;
        }
        let target = own.list.as_ref().filter(|_| !own.unknown);
        let tables = self.tables();
        if self.marks.is_empty() && self.sure && self.better.is_none() && target.is_some() && tables.iter().all(|list| Some(*list) == target) {
            return Ok(changes);
        }
        let same: Vec<_> = tables.iter().map(|list| Some(*list) == target).collect();
        let scaled = |row: &Old| same.get(row.origin) == Some(&true);
        self.place(&old_pairs(db, self)?, &present(db)?, Some(target), &scaled, &mut changes)?;
        Ok(changes)
    }

    /// Give each edited pair of the old table a number for its place in the new table, and a mark. `own` is true for a row
    /// that has the scale of the new table. In a merge, the new table can have pairs of the user. `target` is then the list
    /// of its supplied pairs, if it is known.
    fn place(&self, old: &Groups<Old>, new: &Groups<New>, target: Option<Option<&List>>, own: &dyn Fn(&Old) -> bool, changes: &mut Changes) -> Result<()> {
        let tables = self.tables();
        for (number, (first, rows)) in old.iter().enumerate() {
            if number % STEP == 0 {
                again()?;
            }
            let group = new.get(first).map_or(&[][..], Vec::as_slice);
            let mut numbers = HashMap::new();
            group.iter().for_each(|row| _ = numbers.entry(row.1.as_str()).or_insert(row.2));
            let supplied = |second: &str| match target.flatten() {
                Some(list) => list.find(hash(first, second)).first().map(|entry| entry.1),
                None => numbers.get(second).copied(),
            };
            // The old mark is correct for a number that stays.
            let known = |row: &&Old| own(row) && row.kind != Kind::Kept;
            changes.marks.extend(rows.iter().filter(known).filter_map(|row| self.mark(row.hash).filter(|mark| mark.value == row.base)));
            // Without this mark, the pair would look like a supplied one after this update, and the next one could remove it.
            for row in rows.iter().filter(|row| row.kind == Kind::Kept) {
                let value = supplied(&row.second).or((own(row) || row.base <= 0).then_some(row.base));
                changes.marks.extend(value.map(|value| Mark { rows: NO_LIST, place: place(NO_LIST, first, &row.second), note: Note::Learned, value: value.max(0) }));
            }
            // In a merge, the user added this pair without a number, and the new table has it as a supplied pair. An update
            // writes no mark, so such a pair goes away with its table.
            for row in rows.iter().filter(|row| target.is_some() && row.kind == Kind::Added && row.base <= 0) {
                changes.marks.extend(supplied(&row.second).map(|value| Mark { rows: NO_LIST, place: place(NO_LIST, first, &row.second), note: Note::Learned, value: value.max(0) }));
            }
            let zero = |row: &&Old| row.base == 0 && !own(row) && (row.kind == Kind::Marked || row.kind == Kind::Edited && row.score == 0);
            for row in rows.iter().filter(zero) {
                changes.marks.push(Mark { rows: NO_LIST, place: place(NO_LIST, first, &row.second), note: Note::Lowered, value: 0 });
            }
            let edited = |row: &&Old| {
                let stays = match row.kind {
                    Kind::Supplied => row.score > 0,
                    Kind::Kept => true,
                    _ => return row.base > 0,
                };
                row.base > 0 && stays && supplied(&row.second).is_none()
            };
            // LIME 6 can have the pairs of the new table beside the old numbers. There, the largest number of the edit page
            // was the first one, and it is not the first one in the new table.
            let largest = rows.iter().map(|row| row.base).max();
            let first_place = |row: &&Old| {
                row.base == LARGEST && largest == Some(LARGEST) && row.kind > Kind::Kept && group.iter().any(|other| other.1 != row.second && other.2 > LARGEST)
            };
            let (keep, edits): (Vec<_>, Vec<_>) = rows.iter().filter(edited).partition(|row| own(row) && !first_place(row));
            if edits.is_empty() {
                continue;
            }
            // Without a number of a supplied pair in this group, each number of the user is above the others.
            let bare = self.bare && rows.iter().all(|row| row.base <= 0 || row.kind > Kind::Kept);
            let raised = |row: &Old| bare && self.mark(row.hash).is_none();
            let lowered = |row: &Old| row.kind > Kind::Kept && !raised(row) && tables.get(row.origin).is_some_and(|list| self.lowered(list, row.hash, row.base));
            let names: HashSet<_> = keep.iter().chain(&edits).map(|row| row.second.as_str()).collect();
            // A pair of the user with the value 0 has no place. A second merge finds such pairs of the first one.
            let counts = |row: &&New| !names.contains(row.1.as_str()) && (target.is_none() || row.2 > 0 || supplied(&row.1).is_some());
            let mut others: Vec<_> = group.iter().filter(counts).map(|row| row.2).collect();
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
                // In a merge, the value 0 of a pair with a score is not from the user.
                let value = if target.is_some() { value.max(1) } else { value };
                changes.placed.push((first.clone(), row.second.clone(), value));
                let note = match row.kind {
                    Kind::Supplied | Kind::Kept => Note::Learned,
                    _ if lowered(row) => Note::Lowered,
                    _ => Note::Raised,
                };
                changes.marks.push(Mark { rows: NO_LIST, place: place(NO_LIST, first, &row.second), note, value });
            }
        }
        Ok(())
    }

    /// Find the new rows whose pair was in the old supplied table and is not in the old table now. Also return a mark
    /// for each such pair. The new table can be without the pair, and a later one can have it again.
    ///
    /// A row comes if there is a doubt: two new pairs fit one missing entry, or the old table has so few of its
    /// supplied rows that an import probably replaced it. The deletions with a mark do not count for this limit.
    fn deleted(&self, old: &Groups<Old>, new: &Groups<New>) -> (Vec<i32>, Vec<Mark>) {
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

/// Give a generated file the list of all its rows, as scripts/build_related_base.py does.
#[cfg(test)]
pub fn publish(path: &str) {
    publish_number(path, 0);
}

/// The same with the number of the table
#[cfg(test)]
pub fn publish_number(path: &str, number: u64) {
    let db = Connection::open(path, false).unwrap();
    let mut base = Base::all(&db, "main").unwrap();
    base.list.as_mut().unwrap().number = number;
    base.write(&db, "main").unwrap();
}

/// The number of the list in a database, or -1 without a list
#[cfg(test)]
pub fn stored_number(path: &str) -> i64 {
    let own = carried(&Connection::open(path, false).unwrap(), "main").unwrap();
    own.and_then(|own| own.list).map_or(-1, |list| list.number as i64)
}

/// The packed list of generated rows, as d21a50a wrote it
#[cfg(test)]
pub fn packed(rows: &[(String, String, i64)]) -> Vec<u8> {
    List::new(rows).write().unwrap()
}

/// Use generated tables in place of `KNOWN` in this thread.
#[cfg(test)]
pub fn know(tables: &[&[(String, String, i64)]]) {
    GENERATED.set(tables.iter().zip(1..).map(|(rows, number)| List { number, ..List::new(rows) }).collect());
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

    /// Each list here is correct except for one limit.
    #[test]
    fn a_list_from_a_package_has_limits() {
        let packed = |numbers: &mut dyn Iterator<Item = u64>| {
            let mut data = Vec::new();
            numbers.for_each(|number| put(&mut data, number));
            pack(&data).unwrap()
        };
        // The number of rows. Each entry is one place behind the last one.
        let list = |rows: u64| List::read(&packed(&mut std::iter::once(rows).chain((0..rows * 2).map(|_| 1)))).map(|list| list.rows);
        assert_eq!([list(MAX_ROWS), list(MAX_ROWS + 1)], [Some(MAX_ROWS), None]);
        // The entries at one place
        let same = |rows: u64| List::read(&packed(&mut [rows, 5].into_iter().chain((1..rows * 2).map(|_| 0)))).is_some();
        assert_eq!([same(MAX_SAME as u64), same(MAX_SAME as u64 + 1)], [true, false]);
        // The number of marks
        let marks = |count: u64| read_marks(&packed(&mut (0..count * 4).map(|_| 1))).len() as u64;
        assert_eq!([marks(MAX_ROWS), marks(MAX_ROWS + 1)], [MAX_ROWS, 0]);
        // The unpacked bytes
        let zeros = |size: u64| unpack(&pack(&vec![0; size as usize]).unwrap()).is_some();
        assert_eq!([zeros(MAX_BYTES), zeros(MAX_BYTES + 1)], [true, false]);
    }

    /// SQLite must not read a large part, because the text of its digits needs four times the memory.
    #[test]
    fn the_stored_parts_have_limits() {
        let db = Connection::create(":memory:").unwrap();
        let read = |sql: &str| {
            run(&db, &format!("DROP TABLE IF EXISTS {TABLE}")).unwrap();
            run(&db, &format!("CREATE TABLE {TABLE}(part INTEGER PRIMARY KEY, data)")).unwrap();
            run(&db, &format!("INSERT INTO {TABLE} {sql}")).unwrap();
            parts(&db, "main", "part<1000").unwrap().map(|data| data.len())
        };
        assert_eq!(read(&format!("VALUES(0,zeroblob({PART})),(1,x'01')")), Some(PART + 1));
        assert_eq!(read(&format!("VALUES(0,zeroblob({PART}+1))")), None);
        assert_eq!(read("VALUES(0,'text')"), None);
        assert_eq!(read("VALUES(0,NULL)"), None);
        let many = MAX_BYTES as usize / PART + 1;
        assert_eq!(read(&format!("WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{many}) SELECT i,zeroblob({PART}) FROM n")), None);
        assert_eq!(read("SELECT 1,x'' WHERE 0"), Some(0));
    }

    #[test]
    fn a_list_describes_a_table_with_half_of_its_pairs() {
        let list = List { rows: 2000, entries: Vec::new(), number: 0 };
        assert_eq!([(1000, 900), (999, 999), (1000, 899)].map(|counts| list.describes(counts)), [true, false, false]);
    }

    /// The loops over the rows are not in SQLite, so they must ask the host themselves.
    #[test]
    fn the_host_can_stop_a_loop_over_the_rows() {
        unsafe extern "C" fn stop(_: *mut std::ffi::c_void, _: i32, _: u64, _: u64) -> i32 {
            1
        }
        let rows: Vec<_> = (0..STEP as i64 * 2).map(|n| (format!("甲{n}"), "乙".to_string(), n)).collect();
        let hashes: Vec<_> = rows.iter().map(|(first, second, base)| (hash(first, second), *base)).collect();
        let base = Base { others: vec![List::new(&rows[1..])], ..Base::of(Some(List::new(&rows))) };
        let db = Connection::create(":memory:").unwrap();
        run(&db, "CREATE TABLE related(_id INTEGER PRIMARY KEY, pword, cword, score, basescore)").unwrap();
        let count = rows.len();
        run(&db, &format!("WITH n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{count}) INSERT INTO related SELECT i,'甲'||i,'乙',0,i FROM n")).unwrap();
        let work = || {
            [
                base.others[0].count(&hashes, &base).map(|_| ()),
                base.origins(&hashes).map(|_| ()),
                base.sort(&db, "main", "kinds"),
                Base::all(&db, "main").map(|_| ()),
            ]
        };
        assert_eq!(work(), [Ok(()); 4]);
        let _active = crate::progress::Active::new(Some(stop), std::ptr::null_mut());
        assert_eq!(work(), [Err(9); 4]);
    }

    /// scripts/build_related_base.py wrote this list for 甲乙 5, 甲丙 300, and 𠮷字 625018.
    #[test]
    fn the_script_writes_the_same_format() {
        let db = Connection::create(":memory:").unwrap();
        run(&db, "CREATE TABLE related(_id INTEGER PRIMARY KEY, pword, cword, score, basescore)").unwrap();
        run(&db, "INSERT INTO related(pword,cword,score,basescore) VALUES('甲','乙',0,5),('甲','丙',0,300),('𠮷','字',0,625018)").unwrap();
        run(&db, &format!("CREATE TABLE {TABLE}(part INTEGER PRIMARY KEY, data BLOB NOT NULL)")).unwrap();
        assert!(!is_supplied(&db, "main").unwrap());
        run(&db, &format!("INSERT INTO {TABLE} VALUES(0,x'4c524201dcae5dc16c56a23892e1dba6cb8ebd244cf2e8eebf2ea311042cf330fabafd5a637edacf79b88d71f779c65f93d458d7300100')")).unwrap();
        assert!(is_supplied(&db, "main").unwrap());
        assert_eq!(carried(&db, "main").unwrap().unwrap().list.unwrap().number, 0);
        // The same with the number 300
        run(&db, &format!("UPDATE {TABLE} SET data=x'4c5242016ee70cf593a2b4583d12b89bf0fba885ffbcc721196b11c914b7568ca5b83fed637edacf79b88d71f779c65f93d458d7300100ac02'")).unwrap();
        assert!(is_supplied(&db, "main").unwrap());
        assert_eq!(carried(&db, "main").unwrap().unwrap().list.unwrap().number, 300);
        run(&db, "UPDATE related SET basescore=6 WHERE basescore=5").unwrap();
        assert!(!is_supplied(&db, "main").unwrap());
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

    /// DIME can have a learned row of an old supplied table. Its value is not a value of the user. If only the number of
    /// another table shows its origin, the pair stays.
    #[test]
    fn a_row_of_another_supplied_table_has_no_value_of_the_user() {
        let list = |rows: &[(&str, i64)]| List::new(&rows.iter().map(|(word, base)| ("前".into(), word.to_string(), *base)).collect::<Vec<_>>());
        let base = Base { fits: true, others: vec![list(&[("甲", 4), ("丙", 3)])], ..Base::of(Some(list(&[("甲", 900), ("乙", 800)]))) };
        let kind = |word: &str, value: i64| base.kind(1, "前", word, value);
        assert_eq!([kind("甲", 900), kind("甲", 4), kind("丙", 3)], [Kind::Supplied, Kind::Kept, Kind::Kept]);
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
