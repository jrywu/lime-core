//! The one learning function: each program counts a use of the user here, in `ngram.userscore`. docs/ONE_LEARNING_RULE.md has
//! the rules. The context of the row shows the kind of the use:
//! - An empty context is a phrase.
//! - Chinese characters are the first word of a pair. It can also be another text that the user committed, for example 3C.
//! - `@#table/code` is the place in the list of a code in one table, with the full name of the table. It is for normal typing.
//!
//! The caller knows if the user made a decision. The first result of a list confirms the usual text and teaches nothing, so the
//! caller does not report it. The search in 智慧選字 has more rows with keys, see `Model::learn`.
#[cfg(feature = "backup")]
use crate::common;
#[cfg(feature = "backup")]
use crate::pairs;
#[cfg(feature = "backup")]
use crate::phrases::{blocked, ideograph};
use crate::sqlite::{Connection, Result};

/// The start of the context for the place in a list. The name of the table and the code follow. A pair never has such a
/// context, because `ngram::reserved` refuses it.
pub const ORDER: &str = "@#";
/// The context for the places in the list of this code
pub fn order(table: &str, code: &[u16]) -> Vec<u16> {
    format!("{ORDER}{table}/").encode_utf16().chain(code.iter().copied()).collect()
}

/// Can this be the full name of a table? A shorter name is a prefix of 智慧選字, for example `@#c/ab`, see `phrases::PREFIXES`.
#[cfg(feature = "backup")]
pub fn is_name(table: &str) -> bool {
    table.len() > 1 && table.bytes().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_')
}

/// A table that this version knows. The host can change only the places of these tables.
#[cfg(feature = "backup")]
pub fn is_table(name: &str) -> bool {
    common::TABLES.contains(&name) || name == common::ARRAY40
}

/// The table and the code of a place, or None for another context. This function and `IS_PLACE` are the only test for it.
///
/// A phrase with its keys in a table without a short prefix starts in the same way: `@#cj5/ab #cj5/cd`. It has a second key with
/// the prefix of the table, and a place has not. A space alone says nothing, because a code of 注音 can have one. In a row, the
/// place has only `userscore`. A mark in `customorder` is always a decision about a phrase, also with one key.
#[cfg(feature = "backup")]
pub fn place(context: &[u16]) -> Option<(String, Vec<u16>)> {
    let text = context.strip_prefix(&[b'@' as u16, b'#' as u16])?;
    let end = text.iter().position(|&ch| ch == u16::from(b'/'))?;
    let table = String::from_utf16(&text[..end]).ok()?;
    let second: Vec<u16> = format!(" #{table}/").encode_utf16().collect();
    let good = is_name(&table) && !text.windows(second.len()).any(|part| part == second);
    good.then(|| (table, text[end + 1..].to_vec()))
}

/// The same test in SQL, for the column `context`
#[cfg(feature = "backup")]
pub const IS_PLACE: &str = "(substr(context,1,2)='@#' AND instr(context,'/')>4 AND substr(context,3,instr(context,'/')-3) NOT GLOB '*[^a-z0-9_]*'
    AND instr(context,' '||substr(context,2,instr(context,'/')-1))=0)";

/// The switches of the user. A switch that is off keeps the learned rows, but nothing new counts. The added and removed phrases
/// do not depend on the switches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Switches {
    /// 啟動選取排序: the places in the lists
    pub order: bool,
    /// 自動學習新詞. If it is off, a phrase counts only if the table, the model, or the learning has it.
    pub phrases: bool,
    /// 啟動自建關聯字: the pairs of two words
    pub pairs: bool,
}

impl Switches {
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ON: Self = Self { order: true, phrases: true, pairs: true };
}

/// Add uses to a row. The caller owns the transaction. A row without uses gets one at the first call.
pub fn add(db: &mut Connection, context: &[u16], word: &[u16], uses: i32) -> Result<()> {
    let uses: Vec<_> = uses.to_string().encode_utf16().collect();
    db.query(
        c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,min(CAST(? AS INTEGER),1000000))
        ON CONFLICT(context,word) DO UPDATE SET userscore=min(userscore+excluded.userscore,1000000)",
        &[context, word, &uses],
    )?
    .finish()
}

/// Count one use if the rules allow it, and return true. The number of pairs has no limit. `known` is true if the host found the phrase in its table or in the model. The caller
/// owns the transaction.
#[cfg(feature = "backup")]
pub fn count(db: &mut Connection, context: &[u16], word: &[u16], known: bool, switches: Switches) -> Result<bool> {
    let allowed = if context.is_empty() {
        !blocked(db, word)? && (switches.phrases || known || is_known(db, word)?)
    } else if place(context).is_some() {
        switches.order
    } else {
        let there = switches.pairs && db.query(c"SELECT 1 FROM main.ngram WHERE context=? AND word=?", &[context, word])?.next()?;
        // The user typed the two words, so a new pair never has a digit, a sign, or Latin text. A deleted pair stays away until
        // the user adds it.
        switches.pairs && !pairs::is_removed(db, context, word)? && (there || chinese(word) || pairs::is_added(db, context, word)?)
    };
    if allowed {
        add(db, context, word, 1)?;
    }
    Ok(allowed)
}

/// The user did not want this phrase, although it was the first result for the keys. It keeps half of its uses, rounded down.
/// So one correction is enough after one accidental pick, also if the model does not have the accidental phrase, and a large count
/// of LIME 6 does not hide a new phrase for a long time. On iOS, a copy of the app brings the larger count
/// back, because the exchange never lowers a count.
#[cfg(feature = "backup")]
pub fn reject(db: &mut Connection, word: &[u16]) -> Result<()> {
    db.query(c"UPDATE main.ngram SET userscore=userscore/2 WHERE context='' AND word=? AND userscore>0", &[word])?.finish()
}

#[cfg(feature = "backup")]
fn chinese(text: &[u16]) -> bool {
    char::decode_utf16(text.iter().copied()).all(|ch| ch.is_ok_and(ideograph))
}

/// The database has the phrase: a row of the model, a use, an import, or a mark of the user.
#[cfg(feature = "backup")]
fn is_known(db: &mut Connection, word: &[u16]) -> Result<bool> {
    let row = db.query(c"SELECT 1 FROM main.ngram WHERE context='' AND word=? AND (userscore>0 OR customorder>0 OR basescore IS NOT NULL)", &[word])?.next()?;
    Ok(row || db.query(c"SELECT 1 FROM main.ngram WHERE customorder<0 AND substr(context,1,1)='@' AND word=?", &[word])?.next()?)
}

#[cfg(all(test, feature = "backup"))]
mod tests;
