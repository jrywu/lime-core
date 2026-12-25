//! The 倉頡 table `cj` of a common database. The seed supplies its rows, so this module never fills it.
//!
//! `basescore` holds the supplied order. `score` counts the selections of the user, as in LIME. A row with a `basescore`
//! below 0 is an added row: the table got it later, and it must not take the place of another row.
use crate::model::Model;
use crate::reader::{self, Order, Source};
use crate::selection::single;
use crate::sqlite::{Connection, Result};

/// The search methods. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    /// One code in the supplied order. 智慧選字 uses it, so `score` does not change a sentence. An added row is not in the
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
    /// this list would join the text on both sides. Such rows are left out, except if the code has no other row, or if the
    /// user selected the word with this code.
    fn cj_supplied(&mut self, source: &Source, text: &[u16], mut visit: impl FnMut(i32, &[u16], &[u16])) -> Result<()> {
        let (mut others, mut chinese, mut added) = (false, false, Vec::new());
        reader::one(&mut self.db, source, reader::Search::Exact, text, &mut |row| {
            if row.base < 0 {
                added.push((row.id, row.score, row.code.to_vec(), row.word.to_vec()));
            } else {
                others = true;
                chinese |= single(row.word);
                visit(row.id, row.code, row.word);
            }
            true
        })?;
        for (id, score, code, word) in added {
            let joins = !chinese && single(&word);
            if !others || score > 0 || !joins && self.lookup(&[], &word)?.base <= -100.0 {
                visit(id, &code, &word);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
