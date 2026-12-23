//! The Dayi table in the LIME v105 `dayi` table. The host supplies the rows and their version.
//! The native rows are first, in source order. The generated shortcuts follow them.
//! The version row commits with the data, so an interrupted import leaves no version.
use crate::maintenance;
use crate::model::{self, Model};
use crate::sqlite::{Connection, Result};

/// Every version from the host starts with this text. Any other table belongs to the user.
pub use crate::common::WINDOWS_DAYI as VERSION_PREFIX;
/// The former table held only the shortcuts. The next import replaces it.
const SHORTCUT_PREFIX: &str = "dime-shortcut-";

// These statements match Database/lime.db in LIME v105.
const TABLE: &std::ffi::CStr = c"CREATE TABLE IF NOT EXISTS dayi (_id INTEGER primary key autoincrement,  code text, code3r text, word text, related text, score integer, 'basescore' type integer)";
const INDEX: &std::ffi::CStr = c"CREATE INDEX IF NOT EXISTS [dayi_idx_code] ON [dayi] ([code])";
// LIME v105 has no index on this column in `dayi`. The name follows `phonetic_idx_code3r`.
const SHORT_INDEX: &std::ffi::CStr = c"CREATE INDEX IF NOT EXISTS [dayi_idx_code3r] ON [dayi] ([code3r])";
const METADATA: &std::ffi::CStr = c"CREATE TABLE IF NOT EXISTS \"im\" (
\"_id\"  INTEGER PRIMARY KEY AUTOINCREMENT,
\"code\"  text,
\"title\"  text,
\"desc\"  text,
\"keyboard\"  TEXT,
\"disable\"  boolean,
\"selkey\"  TEXT,
\"endkey\"  TEXT,
\"spacestyle\"  TEXT
)";
const VERSION: &std::ffi::CStr = c"SELECT desc FROM im WHERE code='dayi' AND title='version'";

// One statement reads the version, the row ranges and the rows from the same snapshot.
// `native` counts the source rows. `amount` also counts the shortcuts. Later rows belong to the user.
// The unary plus keeps the search on the code index.
macro_rules! select {
    ($condition:literal) => {
        concat!(
            "SELECT d._id,d.code,d.word FROM im v
            JOIN im n ON n.code='dayi' AND n.title='native'
            JOIN im a ON a.code='dayi' AND a.title='amount'
            LEFT JOIN dayi d ON ",
            $condition,
            " WHERE v.code='dayi' AND v.title='version' AND v.desc=?1 ORDER BY d._id\0"
        )
    };
}
const EXACT: &str = select!("d.code=?2 AND +d._id<=CAST(n.desc AS INTEGER)");
const SHORTCUT: &str = select!(
    "d.code=?2 AND +d._id>CAST(n.desc AS INTEGER) AND +d._id<=CAST(a.desc AS INTEGER)"
);
const RANGE: &str = select!(
    "d.code>=?2 AND d.code<?3 AND d.code GLOB ?4 AND +d._id<=CAST(n.desc AS INTEGER)"
);
const SCAN: &str = select!("+d.code GLOB ?2 AND d._id<=CAST(n.desc AS INTEGER)");
const WORD: &str = select!("d.word=?2 AND d._id<=CAST(n.desc AS INTEGER)");

// The version is not part of the search, because a profile with a Dayi.cin does not read the source.
// The user rows are included. The shortcuts have no two-key code.
const TWO_KEYS: &str = concat!(
    "SELECT v.desc,coalesce(d.word,'') FROM im v LEFT JOIN dayi d ON d.code3r=?1
    WHERE v.code='dayi' AND v.title='version' ORDER BY d._id",
    "\0"
);

fn sql(text: &'static str) -> &'static std::ffi::CStr {
    std::ffi::CStr::from_bytes_with_nul(text.as_bytes()).unwrap()
}

/// The search methods. Only `Shortcut` returns generated rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    Exact,
    Shortcut,
    /// `*` matches any text and `?` matches one character.
    Pattern,
    Word,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// The table belongs to the user, or the database is not available.
    Reserved,
    /// The table is missing or has a different version.
    Outdated,
    Ready,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The two-key code for `code3r`: the first key and the last key. A code with one or two keys stays
/// the same. The result is empty for a row that does not have one character. SQL then writes NULL.
pub(crate) fn short_code(code: &[u16], word: &[u16]) -> Vec<u16> {
    let chars = |text: &[u16]| char::decode_utf16(text.iter().copied()).count();
    if chars(word) != 1 {
        return Vec::new();
    }
    if chars(code) <= 2 {
        return code.to_vec();
    }
    let text = String::from_utf16_lossy(code);
    let ends = [text.chars().next(), text.chars().next_back()];
    wide(&ends.into_iter().flatten().collect::<String>())
}

fn version(db: &mut Connection) -> Result<Option<Vec<u16>>> {
    let mut stmt = db.query(VERSION, &[])?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

/// The rule number in a version from the host, for example 2 in `dime-dayi-2-...`.
/// The former shortcut table has rule 0. A table of the user has no rule.
fn rule(version: &[u16]) -> Option<u32> {
    let version = String::from_utf16_lossy(version);
    if version.starts_with(SHORTCUT_PREFIX) {
        return Some(0);
    }
    let number = version.strip_prefix(VERSION_PREFIX)?;
    let end = number.find(|c: char| !c.is_ascii_digit()).unwrap_or(number.len());
    Some(number[..end].parse().unwrap_or(0))
}

fn exists(db: &Connection, name: &std::ffi::CStr) -> Result<bool> {
    Ok(db.number(name)? != 0)
}

fn state(db: &mut Connection, current: impl Fn(&[u16]) -> bool) -> Result<State> {
    let table = exists(db, c"SELECT count(*) FROM sqlite_master WHERE type='table' AND name='dayi'")?;
    let metadata = exists(db, c"SELECT count(*) FROM sqlite_master WHERE type='table' AND name='im'")?;
    let found = if metadata { version(db)? } else { None };
    // An empty table needs an import, also if its version is current.
    if !table || !exists(db, c"SELECT EXISTS(SELECT 1 FROM dayi)")? {
        return Ok(State::Outdated);
    }
    Ok(match found {
        Some(found) if current(&found) => State::Ready,
        Some(found) if rule(&found).is_some() => State::Outdated,
        _ => State::Reserved,
    })
}

/// The content of a new table. The first `native` rows are the source rows.
pub struct Import<'a> {
    pub version: &'a [u16],
    /// Titles and values for the `im` table.
    pub metadata: &'a [(&'a [u16], &'a [u16])],
    pub rows: &'a [(&'a [u16], &'a [u16])],
    pub native: usize,
}

// The caller owns the transaction.
fn fill(db: &mut Connection, import: &Import) -> Result<()> {
    match state(db, |found| found == import.version)? {
        State::Ready => return Ok(()), // Another process finished first.
        State::Reserved => return Err(19),
        State::Outdated => {}
    }
    for sql in [TABLE, METADATA] {
        db.execute(sql, &[])?;
    }
    // Keep learned scores for the mappings that remain. Keep all rows that the user added.
    let mut kept = Vec::new();
    {
        let mut stmt = db.query(
            c"SELECT code,word,CAST(coalesce(max(score),0) AS TEXT),max(_id>coalesce((SELECT CAST(desc AS INTEGER) FROM im
                WHERE code='dayi' AND title='amount'),0)) FROM dayi WHERE code IS NOT NULL AND word IS NOT NULL
                GROUP BY code,word HAVING max(score)<>0 OR max(_id)>coalesce((SELECT CAST(desc AS INTEGER) FROM im
                WHERE code='dayi' AND title='amount'),0)",
            &[],
        )?;
        while stmt.next()? {
            kept.push((stmt.text(0)?, stmt.text(1)?, stmt.text(2)?, stmt.int(3) != 0));
        }
    }
    db.execute(c"DELETE FROM dayi", &[])?;
    // One sort for the complete index is faster than one insertion for each row.
    db.execute(c"DROP INDEX IF EXISTS dayi_idx_code", &[])?;
    db.execute(c"DROP INDEX IF EXISTS dayi_idx_code3r", &[])?;
    for (i, &(code, word)) in import.rows.iter().enumerate() {
        // The row of the full code already gives the two-key code of a shortcut.
        let short = if i < import.native { short_code(code, word) } else { Vec::new() };
        db.query(
            c"INSERT INTO dayi(_id,code,code3r,word,score,basescore) VALUES(CAST(? AS INTEGER),?,nullif(?,''),?,0,0)",
            &[&wide(&(i + 1).to_string()), code, &short, word],
        )?
        .finish()?;
    }
    db.execute(INDEX, &[])?;
    for (code, word, score, added) in &kept {
        db.query(
            c"UPDATE dayi SET score=CAST(? AS INTEGER) WHERE code=? AND word=?",
            &[score, code, word],
        )?
        .finish()?;
        if *added {
            db.query(
                c"INSERT INTO dayi(code,word,score,basescore,code3r) SELECT ?1,?2,CAST(?3 AS INTEGER),0,nullif(?4,'')
                    WHERE NOT EXISTS(SELECT 1 FROM dayi WHERE code=?1 AND word=?2)",
                &[code, word, score, &short_code(code, word)],
            )?
            .finish()?;
        }
    }
    db.execute(SHORT_INDEX, &[])?;
    let (native, amount) = (import.native.to_string(), import.rows.len().to_string());
    let (native, amount) = (wide(&native), wide(&amount));
    let titles = [wide("native"), wide("amount"), wide("version")];
    let values = [&native[..], &amount[..], import.version];
    let fields = titles.iter().map(|t| &t[..]).zip(values);
    for (title, value) in import.metadata.iter().copied().chain(fields) {
        db.execute(c"DELETE FROM im WHERE code='dayi' AND title=?", &[title])?;
        db.execute(
            c"INSERT INTO im(code,title,desc) VALUES('dayi',?,?)",
            &[title, value],
        )?;
    }
    db.execute(c"DELETE FROM im WHERE code='dayi' AND title='import'", &[])?;
    db.execute(
        c"INSERT INTO im(code,title,desc) VALUES('dayi','import',datetime('now'))",
        &[],
    )?;
    // A table import and a restore change the generation. Earlier learning is then out of date.
    let next = model::generation(db)?.saturating_add(1);
    model::set_generation(db, next)
}

impl Model {
    pub fn dayi_state(&mut self, wanted: &[u16]) -> State {
        state(&mut self.db, |found| found == wanted).unwrap_or(State::Reserved)
    }

    /// Check only the rule number. The host then does not need its source text.
    /// A table with a newer rule is ready.
    pub fn dayi_rule(&mut self, wanted: u32) -> State {
        state(&mut self.db, |found| rule(found) >= Some(wanted)).unwrap_or(State::Reserved)
    }

    /// Replace the table in one transaction. A failure keeps the previous rows.
    pub fn dayi_store(&mut self, import: &Import) -> Result<()> {
        if self.read_only {
            return Err(8);
        }
        if !import.version.starts_with(&wide(VERSION_PREFIX)) || import.native > import.rows.len() {
            return Err(1);
        }
        // A backup or a restore has priority. The host tries again later.
        let wait = std::time::Duration::from_millis(30);
        let Ok(Some(_lock)) = maintenance::lock(&self.folder, wait) else {
            return Err(5);
        };
        self.db.write(|db| fill(db, import))
    }

    /// Visit the characters of a two-key code. Each character appears one time, at its first row.
    /// Return false if the table does not have this rule or a newer rule.
    pub fn dayi_two_keys(
        &mut self,
        wanted: u32,
        code: &[u16],
        mut visit: impl FnMut(&[u16]),
    ) -> Result<bool> {
        let mut stmt = self.db.query(sql(TWO_KEYS), &[code])?;
        let mut found: Vec<Vec<u16>> = Vec::new();
        let mut current = false;
        while stmt.next()? {
            if !current && rule(&stmt.text(0)?) < Some(wanted) {
                return Ok(false);
            }
            current = true;
            let word = stmt.text(1)?; // empty if no row matches
            if !word.is_empty() && !found.contains(&word) {
                visit(&word);
                found.push(word);
            }
        }
        Ok(current)
    }

    /// Visit the rows in source order. Return false if the table has a different version.
    /// Codes are in lowercase.
    pub fn dayi_rows(
        &mut self,
        version: &[u16],
        search: Search,
        text: &[u16],
        mut visit: impl FnMut(i32, &[u16], &[u16]),
    ) -> Result<bool> {
        let wild = |ch: &u16| *ch == b'*' as u16 || *ch == b'?' as u16;
        let prefix = &text[..text.iter().position(wild).unwrap_or(text.len())];
        let end = [prefix, &[0xdbff, 0xdfff]].concat();
        let glob = String::from_utf16_lossy(text).replace('[', "[[]");
        let glob = wide(&glob);
        let mut stmt = match search {
            Search::Exact => self.db.query(sql(EXACT), &[version, text])?,
            Search::Shortcut => self.db.query(sql(SHORTCUT), &[version, text])?,
            Search::Word => self.db.query(sql(WORD), &[version, text])?,
            Search::Pattern if prefix.is_empty() => self.db.query(sql(SCAN), &[version, &glob])?,
            Search::Pattern => self.db.query(sql(RANGE), &[version, prefix, &end, &glob])?,
        };
        let mut current = false;
        while stmt.next()? {
            current = true;
            let id = stmt.int(0); // 0 if no row matches
            if id > 0 {
                visit(id, &stmt.text(1)?, &stmt.text(2)?);
            }
        }
        Ok(current)
    }
}

#[cfg(test)]
mod tests;
