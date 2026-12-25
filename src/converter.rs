//! The converter for old LIME learning: scores of phrase rows and `related` pairs become learned rows
//! of `ngram`. It never changes the LIME rows.
//!
//! The rules use the largest score of a phrase, because one use can raise several rows. Thus a second
//! run changes no count. It would bring back a phrase that the user deleted, so an identity in both
//! files prevents it.
use crate::common::{self, TABLES};
use crate::phrases::LENGTH;
use crate::sqlite::{Connection, Result};
use std::collections::HashMap;
use std::ffi::CString;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

/// The version of the rules. The identity contains it as information. A new version does not start the
/// converter again, because a second run brings back deleted phrases. Version 1 left out phrases of five and more characters.
const RULES: i32 = 2;
/// The model uses the same limit for its own learning.
pub const LIMIT: i32 = 1_000_000;
/// `ngram` uses these signs at the start of a context or a word for other data.
const SIGNS: [u16; 5] = [b'@' as u16, b'~' as u16, b'*' as u16, b'+' as u16, b'-' as u16];
/// The start `!#e/` of a phrase that the user replaced in the two-key mode. A table can have other text after `!`.
const REPLACED: [u16; 4] = [b'!' as u16, b'#' as u16, b'e' as u16, b'/' as u16];
/// The only supplied phrases with a score in the packages of LIME: code, word, and score. They are in
/// `scj.limedb`, which a user can import into each table.
const SUPPLIED: [(&str, &str, i32); 2] = [("zxaa", "2000", 500), ("zxqe", "2000", 500)];

/// The numbers for the report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub phrases: usize,
    pub pairs: usize,
    /// Rows with one character. Their order stays in the tables.
    pub characters: usize,
    /// Rows with more characters than `phrases::LENGTH`. DIME cannot use them.
    pub long: usize,
    /// Rows that start with a reserved sign.
    pub signs: usize,
}

impl Counts {
    /// The numbers for the report
    pub fn words(&self) -> String {
        let Self { phrases, pairs, characters, long, signs } = self;
        format!("phrases={phrases} pairs={pairs} characters={characters} long={long} signs={signs}")
    }
}

/// The context and the word.
type Key = (Vec<u16>, Vec<u16>);

/// Learned rows with the largest score of each phrase and each pair.
#[derive(Default)]
pub struct Learning {
    rows: HashMap<Key, i32>,
    skipped: Counts,
}

/// The number of Unicode characters, or None for text that `ngram` cannot hold.
fn characters(text: &[u16]) -> Option<usize> {
    let mut count = 0;
    for ch in char::decode_utf16(text.iter().copied()) {
        if ch.ok()? == '\0' {
            return None;
        }
        count += 1;
    }
    Some(count)
}

fn reserved(text: &[u16]) -> bool {
    text.first().is_some_and(|ch| SIGNS.contains(ch)) || text.starts_with(&REPLACED)
}

impl Learning {
    fn raise(&mut self, context: &[u16], word: &[u16], score: i32) {
        let value = self.rows.entry((context.to_vec(), word.to_vec())).or_default();
        *value = score.min(LIMIT).max(*value);
    }

    /// Add a row of a table. The host calls this function if lime-core cannot open the LIME database.
    pub fn phrase(&mut self, code: &[u16], word: &[u16], score: i32) {
        let same = |text: &str, found: &[u16]| text.encode_utf16().eq(found.iter().copied());
        let supplied = SUPPLIED.iter().find(|(c, w, _)| same(c, code) && same(w, word));
        let score = score.saturating_sub(supplied.map_or(0, |s| s.2));
        if score <= 0 {
            return;
        }
        match characters(word) {
            None | Some(0) => {}
            Some(1) => self.skipped.characters += 1,
            Some(count) if !LENGTH.contains(&count) => self.skipped.long += 1,
            Some(_) if reserved(word) => self.skipped.signs += 1,
            Some(_) => self.raise(&[], word, score),
        }
    }

    /// Add a row of `related`.
    pub fn pair(&mut self, first: &[u16], second: &[u16], score: i32) {
        if score <= 0 || [first, second].into_iter().any(|text| matches!(characters(text), None | Some(0))) {
            return;
        }
        if reserved(first) || reserved(second) {
            self.skipped.signs += 1;
        } else {
            self.raise(first, second, score);
        }
    }

    /// Read a LIME database. The number of columns is different on Android and iOS.
    pub fn read(db: &Connection) -> Result<Self> {
        let mut result = Self::default();
        for table in TABLES {
            // `<table>_user` is an old copy of learned rows. It counts only if its table has no rows.
            let user = format!("{table}_user");
            let name = if common::filled(db, "main", table)? { table } else { &user };
            if common::columns(db, "main", name, &["code", "word", "score"])?.len() < 3 {
                continue;
            }
            // The limit is above LIMIT, so the subtraction of a supplied score stays correct.
            let sql = format!(
                "SELECT coalesce(code,''),word,min(score,2000000) FROM main.[{name}]
                WHERE typeof(score)='integer' AND score>0 AND typeof(word)='text'"
            );
            let sql = CString::new(sql).map_err(|_| 1)?;
            let mut stmt = db.once(&sql)?;
            while stmt.next()? {
                result.phrase(&stmt.text(0)?, &stmt.text(1)?, stmt.int(2));
            }
        }
        if let Some([score, _]) = common::pair_scores(db, "main")? {
            let sql = format!(
                "SELECT pword,cword,min({score},1000000) FROM main.related
                WHERE typeof({score})='integer' AND {score}>0 AND typeof(pword)='text' AND typeof(cword)='text'"
            );
            let sql = CString::new(sql).map_err(|_| 1)?;
            let mut stmt = db.once(&sql)?;
            while stmt.next()? {
                result.pair(&stmt.text(0)?, &stmt.text(1)?, stmt.int(2));
            }
        }
        Ok(result)
    }

    /// Write the rows into `ngram`. The caller owns the transaction. `basescore` and `customorder` stay.
    /// Return the numbers of new and of changed rows.
    pub fn write(&self, db: &mut Connection) -> Result<(i32, i32)> {
        let numbers = |db: &Connection| -> Result<[i32; 2]> {
            Ok([db.number(c"SELECT count(*) FROM main.ngram")?, db.number(c"SELECT total_changes()")?])
        };
        let before = numbers(db)?;
        for ((context, word), score) in &self.rows {
            let score: Vec<_> = score.to_string().encode_utf16().collect();
            db.query(
                c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,CAST(? AS INTEGER))
                ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore WHERE excluded.userscore>userscore",
                &[context, word, &score],
            )?
            .finish()?;
        }
        let after = numbers(db)?;
        let added = after[0] - before[0];
        Ok((added, after[1] - before[1] - added))
    }

    /// The number of rows with a larger score than in `ngram`. Released LIME learned them after the
    /// conversion, or the user deleted them in `ngram`.
    pub fn behind(&self, db: &mut Connection) -> Result<i32> {
        let mut result = 0;
        for (key, score) in &self.rows {
            result += i32::from(is_behind(db, key, *score)?);
        }
        Ok(result)
    }

    /// Keep only the rows with a larger score than in `ngram`.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn keep_behind(&mut self, db: &mut Connection) -> Result<()> {
        let mut rows = HashMap::new();
        for (key, score) in self.rows.drain() {
            if is_behind(db, &key, score)? {
                rows.insert(key, score);
            }
        }
        self.rows = rows;
        Ok(())
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn len(&self) -> i32 {
        self.rows.len() as i32
    }

    pub fn counts(&self) -> Counts {
        let phrases = self.rows.keys().filter(|(context, _)| context.is_empty()).count();
        Counts { phrases, pairs: self.rows.len() - phrases, ..self.skipped }
    }
}

fn is_behind(db: &mut Connection, (context, word): &Key, score: i32) -> Result<bool> {
    let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &[context, word])?;
    Ok(!stmt.next()? || stmt.int(0) < score)
}

fn read_identity(db: &Connection, table: &str) -> Result<Option<Vec<u16>>> {
    if !common::exists(db, "main", table)? {
        return Ok(None);
    }
    let sql = format!("SELECT value FROM main.{table} WHERE key='lime_learning' AND value IS NOT NULL");
    let sql = CString::new(sql).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

/// The learning file has the learning of this LIME database.
pub fn converted(lime: &Connection, learning: &Connection) -> Result<bool> {
    let found = read_identity(lime, LIME_TABLE)?;
    Ok(found.is_some() && found == read_identity(learning, "metadata")?)
}

/// The identity of the conversion in a database with `ngram`.
pub fn identity(db: &Connection) -> Result<String> {
    Ok(read_identity(db, "metadata")?.map_or(String::new(), |t| String::from_utf16_lossy(&t)))
}

/// A random value. `RandomState` gets its keys from the system.
fn new_identity() -> Vec<u16> {
    let part = || {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        hasher.write_u32(std::process::id());
        hasher.finish()
    };
    format!("{RULES}-{:016x}{:016x}", part(), part()).encode_utf16().collect()
}

/// The table for the identity in `lime.db`. Released LIME ignores it.
const LIME_TABLE: &str = "lime_core";

/// Convert the learning of a LIME installation one time. LIME has two files, so one transaction for both
/// is not possible. The identity in `lime.db` is the last step, and a stop before it repeats the work.
/// Return None if both files have the same identity. DIME has one file and does not use this function.
pub fn convert(lime: &mut Connection, learning: &mut Connection) -> Result<Option<(Counts, i32, i32)>> {
    if converted(lime, learning)? {
        return Ok(None);
    }
    let rows = Learning::read(lime)?;
    let identity = new_identity();
    let mut written = (0, 0);
    learning.write(|db| {
        written = rows.write(db)?;
        db.execute(c"INSERT OR REPLACE INTO main.metadata(key,value) VALUES('lime_learning',?)", &[&identity])
    })?;
    #[cfg(test)]
    tests::step("learning");
    lime.write(|db| {
        db.execute(c"CREATE TABLE IF NOT EXISTS main.lime_core(key TEXT PRIMARY KEY, value TEXT)", &[])?;
        db.execute(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES('lime_learning',?)", &[&identity])
    })?;
    Ok(Some((rows.counts(), written.0, written.1)))
}

#[cfg(test)]
mod tests;
