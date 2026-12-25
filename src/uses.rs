//! The one learning function: each program counts a use of the user here, in `ngram.userscore`. docs/ONE_LEARNING_RULE.md has
//! the rules. The context of the row shows the kind of the use:
//! - An empty context is a phrase.
//! - Chinese characters are the first word of a pair. It can also be another text that the user committed, for example 3C.
//! - `@#table/code` is the place in the list of a code in one table, with the full name of the table. It is for normal typing.
//!
//! The caller knows if the user made a decision. The first result of a list confirms the usual text and teaches nothing, so the
//! caller does not report it. The search in 智慧選字 has more rows with keys, see `Model::learn`.
#[cfg(feature = "backup")]
use crate::pairs;
#[cfg(feature = "backup")]
use crate::phrases::{blocked, ideograph};
use crate::sqlite::{Connection, Result};

/// The start of the context for the place in a list. The name of the table and the code follow. A pair never has such a
/// context, because `ngram::reserved` refuses it.
pub const ORDER: &str = "@#";
/// The largest number of pairs that only the user has. If there are more, the pairs with the fewest uses leave first.
#[cfg(feature = "backup")]
pub const PAIRS: i32 = 20_000;

/// The context for the places in the list of this code
pub fn order(table: &str, code: &[u16]) -> Vec<u16> {
    format!("{ORDER}{table}/").encode_utf16().chain(code.iter().copied()).collect()
}

pub fn is_order(context: &[u16]) -> bool {
    context.starts_with(&[b'@' as u16, b'#' as u16])
}

/// SQL: a row for the place in a list. A reset keeps it, as it always kept the scores in the tables, because it is the order that
/// the user made. `@#c/` with one letter is a correction in 智慧選字 of DIME.
pub const IS_ORDER: &str = "context GLOB '@#[a-z][a-z0-9_]*/*'";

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

/// What `count` did
#[cfg(feature = "backup")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Done {
    Nothing,
    Counted,
    /// The file has a new pair, so `limit` can be necessary.
    NewPair,
}

/// Count one use if the rules allow it. `known` is true if the host found the phrase in its table or in the model. The caller
/// owns the transaction.
#[cfg(feature = "backup")]
pub fn count(db: &mut Connection, context: &[u16], word: &[u16], known: bool, switches: Switches) -> Result<Done> {
    let mut done = Done::Counted;
    let allowed = if context.is_empty() {
        !blocked(db, word)? && (switches.phrases || known || is_known(db, word)?)
    } else if is_order(context) {
        switches.order
    } else {
        let there = switches.pairs && db.query(c"SELECT 1 FROM main.ngram WHERE context=? AND word=?", &[context, word])?.next()?;
        if !there {
            done = Done::NewPair;
        }
        // The user typed the two words, so a new pair never has a digit, a sign, or Latin text. A deleted pair stays away until
        // the user adds it.
        switches.pairs && !pairs::is_removed(db, context, word)? && (there || chinese(word) || pairs::is_added(db, context, word)?)
    };
    if !allowed {
        return Ok(Done::Nothing);
    }
    add(db, context, word, 1)?;
    Ok(done)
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

/// Keep only this number of pairs that the model does not have. The function reads the complete table, so call it only after many
/// new pairs. The caller owns the transaction.
#[cfg(feature = "backup")]
pub fn limit(db: &mut Connection, pairs: i32) -> Result<()> {
    let pairs: Vec<_> = pairs.to_string().encode_utf16().collect();
    // The first word of a pair can also be LINE or 3C. Each other kind of row has one of these signs, see `pairs::is_context`.
    // A word with such a sign has keys, for example a correction after a word (`@#e/k2:`). It is no pair.
    db.execute(
        c"DELETE FROM main.ngram WHERE (context,word) IN (SELECT context,word FROM main.ngram
            WHERE context<>'' AND substr(context,1,1) NOT IN ('@','~','*','+','-') AND context NOT GLOB '!#e/*'
            AND context NOT IN ('^^','$$') AND context NOT GLOB '^#*'
            AND substr(word,1,1) NOT IN ('@','~','*','+','-') AND word NOT GLOB '!#e/*' AND basescore IS NULL AND customorder IS NULL AND userscore>0
            ORDER BY userscore DESC,context,word LIMIT -1 OFFSET CAST(? AS INTEGER))",
        &[&pairs],
    )
}

#[cfg(all(test, feature = "backup"))]
mod tests;
