//! The supplied rows of `related`. A comparison with them finds the pairs of the user and the supplied pairs that
//! the user edited. The number of a row says nothing about this.
//!
//! LIME changes only `score` when it learns. The edit page of Android writes only `basescore`. Thus a supplied row
//! is unchanged if its two words and its `basescore` are in the list.
//!
//! The library has the list of the table that LIME released up to now. A database with other supplied rows carries
//! its list in `lime_related_base`. scripts/build_related_base.py explains the format. A list has no text.
use crate::common::{self, exists, run};
use crate::sqlite::{Connection, Result};
use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use sha2::{Digest, Sha256};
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

/// The meaning of a row. The values are in a temporary table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Supplied = 0,
    /// The user or LIME added the pair.
    Added,
    /// A supplied pair with another `basescore`
    Edited,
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
}

fn place(rows: u64, first: &str, second: &str) -> u64 {
    let hash = Sha256::new().chain_update(first).chain_update([0]).chain_update(second).finalize();
    let hash = hash[..8].iter().fold(0, |value, byte| value << 8 | u64::from(*byte));
    (u128::from(hash) * u128::from(rows * 256) >> 64) as u64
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
        let mut packed = Vec::new();
        DeflateEncoder::new(&data[..], Compression::best()).read_to_end(&mut packed).map_err(|_| 1)?;
        Ok(packed)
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
    if common::columns(db, schema, TABLE, &["part", "data"])?.len() < 2 {
        return Ok(None);
    }
    let mut data = Vec::new();
    let sql = CString::new(format!("SELECT hex(data) FROM {schema}.{TABLE} ORDER BY part")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    while stmt.next()? {
        let digits: Vec<_> = stmt.text(0)?.iter().map(|unit| char::from(*unit as u8).to_digit(16).unwrap_or(0) as u8).collect();
        data.extend(digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]));
        if data.len() as u64 > MAX_BYTES {
            return Ok(None);
        }
    }
    Ok(List::read(&data))
}

impl Base {
    /// Find the supplied rows of a database: its own list, or its number of rows, or the table of released LIME.
    pub fn find(db: &Connection, schema: &str) -> Result<Self> {
        let released = List::read(RELEASED).ok_or(1)?;
        let mut result = Self { list: carried(db, schema)?, first: 0, others: Vec::new(), old: 0 };
        if result.list.is_none() {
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
        Ok(Self { list: Some(list(db, schema, i32::MAX)?), first: 0, others: Vec::new(), old: 0 })
    }

    /// Also know the unchanged rows of a new supplied table.
    pub fn and(mut self, other: &Self) -> Self {
        self.others.extend(other.list.clone());
        self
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
        for (part, data) in list.write()?.chunks(PART).enumerate() {
            let digits: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
            run(db, &format!("INSERT INTO {schema}.{TABLE} VALUES({part},x'{digits}')"))?;
        }
        Ok(())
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
        let equal = |found: &[(u64, i64)]| found.iter().any(|entry| entry.1 == base.max(0));
        let found = self.list.as_ref().map_or(&[][..], |list| list.find(first, second));
        if (1..=self.first).contains(&id) || equal(found) || self.others.iter().any(|list| equal(list.find(first, second))) {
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

/// Give a generated database the list of its supplied rows: two words and `basescore`.
#[cfg(test)]
pub fn carry(path: &str, rows: &[(&str, &str, i64)]) {
    let rows: Vec<_> = rows.iter().map(|(first, second, base)| (first.to_string(), second.to_string(), *base)).collect();
    let base = Base { list: Some(List::new(&rows)), first: 0, others: Vec::new(), old: 0 };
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
        assert!(wrong < 40, "{wrong}");
        // A package can have each content.
        for end in 0..packed.len().min(200) {
            assert_eq!(List::read(&packed[..end]), None);
        }
        assert_eq!(List::read(b"text"), None);
    }

    /// DIME can have a learned row of an old supplied table. Its value is not a value of the user.
    #[test]
    fn a_row_of_another_supplied_table_has_no_value_of_the_user() {
        let list = |rows: &[(&str, i64)]| List::new(&rows.iter().map(|(word, base)| ("前".into(), word.to_string(), *base)).collect::<Vec<_>>());
        let base = Base { list: Some(list(&[("甲", 900), ("乙", 800)])), first: 0, others: vec![list(&[("甲", 4), ("丙", 3)])], old: 0 };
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
        let base = Base { list: Some(list), first: 0, others: Vec::new(), old: 0 };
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
