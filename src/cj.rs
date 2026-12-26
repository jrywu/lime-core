//! The 倉頡 table `cj` of a common database. The seed supplies its rows, so this module never fills it.
//!
//! `basescore` holds the supplied order. A row with a `basescore` below 0 is an added row: the table got it later, and it must
//! not take the place of another row. The selections of the user are in `ngram`, with the context `@#cj/` and the code: see
//! `uses::order`. DIME 2.0 counted them in the column `score`, and `take_places` copies these numbers.
use crate::common;
use crate::model::Model;
use crate::ngram;
use crate::reader::{self, Order, Source};
use crate::selection::single;
use crate::sqlite::{Connection, Result};
use crate::{maintenance, uses};
use std::path::Path;
use std::time::Duration;

/// The search methods. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    /// One code in the supplied order. 智慧選字 uses it, so a selection does not change a sentence. An added row is not in the
    /// result if 智慧選字 could prefer it to another row of the code.
    Supplied = 0,
    /// One code. The selections of the user come first.
    Exact,
    /// A code pattern, sorted by code. `*` matches any text and `?` matches one character. The added rows come last.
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

/// `lime_model_learn` counts a selection for a pair with this start: `^#c/` and the code, and the word.
pub(crate) const PICK: [u16; 4] = [b'^' as u16, b'#' as u16, b'c' as u16, b'/' as u16];

/// Count one selection. The caller owns the transaction. An older database without the table, a table that an upgrade still
/// fills, and a word that the table does not have are not errors.
pub(crate) fn pick(db: &mut Connection, code: &[u16], word: &[u16]) -> Result<()> {
    if !common::exists(db, "main", "cj")? || common::is_unfinished(db, "cj")? {
        return Ok(());
    }
    if !db.query(c"SELECT 1 FROM main.cj WHERE code=? AND word=?", &[code, word])?.next()? {
        return Ok(());
    }
    uses::add(db, &uses::order("cj", code), word, 1)
}

/// The rows with more selections in the column `score` than in `ngram`
const BEHIND: &str = "FROM main.cj AS t WHERE typeof(score)='integer' AND score>0 AND code<>'' AND typeof(word)='text' AND word<>''
    AND min(score,1000000)>coalesce((SELECT userscore FROM main.ngram WHERE context='@#cj/'||t.code AND word=t.word),0)";

/// Copy the selections of DIME 2.0 into `ngram`. The larger number counts, so a second call changes nothing. A user can go back
/// to DIME 2.0 and come again, so each upgrade makes this check. Return false if there was nothing to do.
pub(crate) fn take_places(path: &str) -> Result<bool> {
    let behind = |db: &Connection| -> Result<bool> {
        Ok(common::is_common(db)? && common::exists(db, "main", "cj")? && common::count(db, &format!("SELECT EXISTS(SELECT 1 {BEHIND})"))? != 0)
    };
    if !behind(&Connection::open(path, true)?)? {
        return Ok(false);
    }
    let Ok(Some(_lock)) = maintenance::lock(Path::new(path).parent().unwrap_or(Path::new("")), Duration::ZERO) else {
        return Err(5);
    };
    let mut db = Connection::open(path, false)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.write(|db| {
        common::run(
            db,
            &format!(
                "INSERT INTO main.ngram(context,word,userscore) SELECT '@#cj/'||code,word,max(min(score,1000000)) {BEHIND} GROUP BY code,word
                ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore WHERE excluded.userscore>userscore"
            ),
        )
    })?;
    Ok(true)
}

impl Model {
    /// Tell if the table has all its rows. An older personal database does not have the table, and an upgrade fills it in
    /// many transactions.
    pub fn cj_ready(&mut self) -> bool {
        self.db.number(c"SELECT EXISTS(SELECT 1 FROM cj)") == Ok(1) && common::is_unfinished(&self.db, "cj") == Ok(false)
    }

    /// Visit the rows in the order of the search. Codes are in lowercase. The host asks `cj_ready` first, so a key does not
    /// need this check again.
    pub fn cj_rows(&mut self, search: Search, text: &[u16], mut visit: impl FnMut(i32, &[u16], &[u16])) -> Result<()> {
        let supplied = search == Search::Supplied;
        let (search, order) = match search {
            Search::Supplied => (reader::Search::Exact, Order::Table),
            Search::Exact => (reader::Search::Exact, Order::Selected),
            Search::Codes => (reader::Search::Codes, Order::Selected),
            Search::Pattern => (reader::Search::Pattern, Order::Selected),
            Search::Word => (reader::Search::Word, Order::Table),
        };
        let source = Source::new("cj", order, false).unwrap();
        if supplied {
            return self.cj_supplied(&source, text, visit);
        }
        reader::one(&mut self.db, &source, search, text, &mut |row| {
            visit(row.id, row.code, row.word);
            true
        })?;
        Ok(())
    }

    /// 智慧選字 selects with the language model. It can prefer an added row only if the model knows the word. Also, a phrase
    /// ends at a code that has only marks, such as 、, or characters that `selection` does not know. A Chinese character in
    /// this list would join the text on both sides. Such rows are left out, except if the code has no other row.
    /// The selections change nothing here, so a count from a phone cannot change a sentence.
    fn cj_supplied(&mut self, source: &Source, text: &[u16], mut visit: impl FnMut(i32, &[u16], &[u16])) -> Result<()> {
        let (mut others, mut chinese, mut added) = (false, false, Vec::new());
        reader::one(&mut self.db, source, reader::Search::Exact, text, &mut |row| {
            if row.base < 0 {
                added.push((row.id, row.code.to_vec(), row.word.to_vec()));
            } else {
                others = true;
                chinese |= single(row.word);
                visit(row.id, row.code, row.word);
            }
            true
        })?;
        for (id, code, word) in added {
            let joins = !chinese && single(&word);
            if !others || !joins && ngram::exact(&mut self.db, &[], &word)?.base <= -100.0 {
                visit(id, &code, &word);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
