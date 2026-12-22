//! Generated Dayi shortcuts in the LIME v105 `dayi` table. The host supplies the rows and their version.
//! The version row commits with the data, so an interrupted generation leaves no version.
use crate::model::{Entry, Model, Rows};
use crate::sqlite::{Connection, Result};

/// Every generated version starts with this text. Any other table belongs to the user.
pub const VERSION_PREFIX: &str = "dime-shortcut-";

// These statements match Database/lime.db in LIME v105.
const TABLE: &std::ffi::CStr = c"CREATE TABLE IF NOT EXISTS dayi (_id INTEGER primary key autoincrement,  code text, code3r text, word text, related text, score integer, 'basescore' type integer)";
const INDEX: &std::ffi::CStr = c"CREATE INDEX IF NOT EXISTS [dayi_idx_code] ON [dayi] ([code])";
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
// One statement reads the version and the words from the same snapshot.
const LOOKUP: &std::ffi::CStr = c"SELECT coalesce(d.word,'') FROM im LEFT JOIN dayi d ON d.code=?2
    WHERE im.code='dayi' AND im.title='version' AND im.desc=?1 ORDER BY d._id";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn version(db: &mut Connection) -> Result<Option<Vec<u16>>> {
    let mut stmt = db.query(VERSION, &[])?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

// The caller owns the transaction.
fn fill(
    db: &mut Connection,
    new_version: &[u16],
    source: &[u16],
    rows: &[(&[u16], &[u16])],
) -> Result<()> {
    for sql in [TABLE, INDEX, METADATA] {
        db.execute(sql, &[])?;
    }
    let old = version(db)?;
    if old.as_deref() == Some(new_version) {
        return Ok(()); // Another process finished first.
    }
    let generated = old.is_some_and(|v| v.starts_with(&wide(VERSION_PREFIX)));
    if !generated && db.number(c"SELECT EXISTS(SELECT 1 FROM dayi)")? != 0 {
        return Err(19);
    }
    // Keep learned scores for the mappings that remain.
    let mut learned = Vec::new();
    {
        let mut stmt = db.query(
            c"SELECT code,word,CAST(max(score) AS TEXT) FROM dayi WHERE score<>0 GROUP BY code,word",
            &[],
        )?;
        while stmt.next()? {
            learned.push((stmt.text(0)?, stmt.text(1)?, stmt.text(2)?));
        }
    }
    db.execute(c"DELETE FROM dayi", &[])?;
    for (i, &(code, word)) in rows.iter().enumerate() {
        db.query(
            c"INSERT INTO dayi(_id,code,word,score,basescore) VALUES(CAST(? AS INTEGER),?,?,0,0)",
            &[&wide(&(i + 1).to_string()), code, word],
        )?
        .finish()?;
    }
    for (code, word, score) in &learned {
        db.query(
            c"UPDATE dayi SET score=CAST(? AS INTEGER) WHERE code=? AND word=?",
            &[score, code, word],
        )?
        .finish()?;
    }
    db.execute(c"DELETE FROM im WHERE code='dayi' AND title IN ('source','name','amount','import','version')", &[])?;
    for (title, value) in [
        ("source", source),
        ("name", &wide("大易三碼簡碼")),
        ("amount", &wide(&rows.len().to_string())),
        ("version", new_version),
    ] {
        db.execute(
            c"INSERT INTO im(code,title,desc) VALUES('dayi',?,?)",
            &[&wide(title), value],
        )?;
    }
    db.execute(
        c"INSERT INTO im(code,title,desc) VALUES('dayi','import',datetime('now'))",
        &[],
    )
}

impl Model {
    pub fn dayi_ready(&mut self, wanted: &[u16]) -> bool {
        matches!(version(&mut self.db), Ok(Some(found)) if found == wanted)
    }

    /// Replace the generated rows in one transaction. A failure keeps the previous rows.
    pub fn dayi_store(
        &mut self,
        version: &[u16],
        source: &[u16],
        rows: &[(&[u16], &[u16])],
    ) -> Result<()> {
        if self.read_only {
            return Err(8);
        }
        if !version.starts_with(&wide(VERSION_PREFIX)) {
            return Err(1);
        }
        self.db.write(|db| fill(db, version, source, rows))
    }

    /// Return the words in source order, or None if the table has a different version.
    pub fn dayi_lookup(&mut self, version: &[u16], code: &[u16]) -> Result<Option<Rows>> {
        let mut stmt = self.db.query(LOOKUP, &[version, code])?;
        let mut rows = None;
        while stmt.next()? {
            let words: &mut Rows = rows.get_or_insert_default();
            let word = stmt.text(0)?;
            if !word.is_empty() {
                words.push((word, Entry::default()));
            }
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests;
