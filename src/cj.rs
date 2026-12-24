//! The 倉頡 table `cj` of a common database. The seed supplies its rows, so this module never fills it.
//!
//! `basescore` holds the supplied order. `score` counts the selections of the user, as in LIME.
use crate::model::Model;
use crate::sqlite::{Connection, Result};
use std::ffi::CStr;

/// The search methods. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    /// One code in the supplied order. 智慧選字 uses it, so `score` does not change a sentence.
    Supplied = 0,
    /// One code. The selections of the user come first.
    Exact,
    /// A code pattern, sorted by code. `*` matches any text and `?` matches one character.
    Codes,
    /// A code pattern, with the most common characters first.
    Pattern,
    /// All codes of a word
    Word,
}

impl Search {
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Supplied, Self::Exact, Self::Codes, Self::Pattern, Self::Word].into_iter().find(|s| *s as i32 == number)
    }
}

macro_rules! select {
    ($condition:literal, $first:literal) => {
        concat!(
            "SELECT _id,code,word FROM cj WHERE ",
            $condition,
            " ORDER BY ",
            $first,
            "coalesce(basescore,0) DESC,_id\0"
        )
    };
}
const SUPPLIED: &str = select!("code=?1", "");
const EXACT: &str = select!("code=?1", "coalesce(score,0) DESC,");
const WORD: &str = select!("word=?1 AND code<>''", "");
const CODES: &str = select!("code>=?1 AND code<?2 AND code GLOB ?3", "code,coalesce(score,0) DESC,");
const RANGE: &str = select!("code>=?1 AND code<?2 AND code GLOB ?3", "coalesce(score,0) DESC,");
// The unary plus prevents a search on the code index. A pattern without a prefix reads the complete table.
const ALL_CODES: &str = select!("+code GLOB ?1", "code,coalesce(score,0) DESC,");
const SCAN: &str = select!("+code GLOB ?1", "coalesce(score,0) DESC,");

fn sql(text: &'static str) -> &'static CStr {
    CStr::from_bytes_with_nul(text.as_bytes()).unwrap()
}

/// `lime_model_learn` raises the score of a row for a pair with this start: `^#c/` and the code, and the word.
pub(crate) const PICK: [u16; 4] = [b'^' as u16, b'#' as u16, b'c' as u16, b'/' as u16];

/// Raise the score of the selected row by 1. The caller owns the transaction. An older database without the table, a table
/// that an upgrade still fills, and a word that the table does not have are not errors.
pub(crate) fn pick(db: &mut Connection, code: &[u16], word: &[u16]) -> Result<()> {
    if db.number(c"SELECT count(*) FROM sqlite_master WHERE type='table' AND name='cj'")? == 0 || crate::common::is_unfinished(db, "cj")? {
        return Ok(());
    }
    db.query(
        c"UPDATE cj SET score=coalesce(score,0)+1 WHERE _id=(SELECT _id FROM cj WHERE code=? AND word=?
            ORDER BY coalesce(score,0) DESC,coalesce(basescore,0) DESC,_id LIMIT 1) AND coalesce(score,0)<2147483647",
        &[code, word],
    )?
    .finish()
}

impl Model {
    /// Tell if the table has all its rows. An older personal database does not have the table, and an upgrade fills it in
    /// many transactions.
    pub fn cj_ready(&mut self) -> bool {
        self.db.number(c"SELECT EXISTS(SELECT 1 FROM cj)") == Ok(1) && crate::common::is_unfinished(&self.db, "cj") == Ok(false)
    }

    /// Visit the rows in the order of the search. Codes are in lowercase.
    pub fn cj_rows(&mut self, search: Search, text: &[u16], mut visit: impl FnMut(i32, &[u16], &[u16])) -> Result<()> {
        let wild = |ch: &u16| *ch == b'*' as u16 || *ch == b'?' as u16;
        let prefix = &text[..text.iter().position(wild).unwrap_or(text.len())];
        let end = [prefix, &[0xdbff, 0xdfff]].concat();
        let glob: Vec<_> = String::from_utf16_lossy(text).replace('[', "[[]").encode_utf16().collect();
        let mut stmt = match search {
            Search::Supplied => self.db.query(sql(SUPPLIED), &[text])?,
            Search::Exact => self.db.query(sql(EXACT), &[text])?,
            Search::Word => self.db.query(sql(WORD), &[text])?,
            Search::Codes if prefix.is_empty() => self.db.query(sql(ALL_CODES), &[&glob])?,
            Search::Pattern if prefix.is_empty() => self.db.query(sql(SCAN), &[&glob])?,
            Search::Codes => self.db.query(sql(CODES), &[prefix, &end, &glob])?,
            Search::Pattern => self.db.query(sql(RANGE), &[prefix, &end, &glob])?,
        };
        while stmt.next()? {
            visit(stmt.int(0), &stmt.text(1)?, &stmt.text(2)?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
