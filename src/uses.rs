//! The one learning function: each program counts a use of the user here, in `ngram.userscore`. docs/ONE_LEARNING_RULE.md has
//! the rules. The context of the row shows the kind of the use:
//! - An empty context is a phrase.
//! - Chinese characters are the first word of a pair. It can also be another text that the user committed, for example 3C.
//! - `@#table/code` is the place in the list of a code in one table, with the full name of the table. It is for normal typing.
//!
//! The caller knows if the user made a decision. The first result of a list confirms the usual text and teaches nothing, so the
//! caller does not report it. The search in 智慧選字 has more rows with keys, see `Model::learn`.
//!
//! The next words of DIME:
//! - A pick from the list counts in the usual rows: the word for a completion, and the pair for a next word. LIME and 智慧選字 use
//!   these rows too, see `picked`.
//! - A text that the user typed after another one counts in a row with the context `@>` and the first text, see `typed`. Only the
//!   next words read it. 智慧選字 takes each used pair as a strong correction, and typed text is no correction.
//!
//! A text of a pair can start with a sign of the other rows, for example @home. `ngram::context_of` and `ngram::word_of` give its form in
//! the file. The functions here get and give the texts as the user sees them. Only `count` gets a row as it is in the file.
#[cfg(feature = "backup")]
use crate::common;
use crate::chinese;
use crate::next;
use crate::ngram::{context_of, storable, word_of};
use crate::pairs;
use crate::phrases::blocked;
use crate::sqlite::{Connection, Result};

/// The start of the context for the place in a list. The name of the table and the code follow. A pair never has such a
/// context, because `ngram::reserved` refuses it.
pub const ORDER: &str = "@#";
/// The context for the places in the list of this code
pub fn order(table: &str, code: &[u16]) -> Vec<u16> {
    format!("{ORDER}{table}/").encode_utf16().chain(code.iter().copied()).collect()
}

/// Can this be the full name of a table? A shorter name is a prefix of 智慧選字, for example `@#c/ab`, see `phrases::PREFIXES`.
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
/// The correction of one character has the prefix again without a code, see `correction`. So it is no place.
pub fn place(context: &[u16]) -> Option<(String, Vec<u16>)> {
    let text = context.strip_prefix(&[b'@' as u16, b'#' as u16])?;
    let end = text.iter().position(|&ch| ch == u16::from(b'/'))?;
    let table = String::from_utf16(&text[..end]).ok()?;
    let second: Vec<u16> = format!(" #{table}/").encode_utf16().collect();
    let good = is_name(&table) && !text.windows(second.len()).any(|part| part == second);
    good.then(|| (table, text[end + 1..].to_vec()))
}

/// The context of one corrected character in 智慧選字. `keys` is `@` and the key of the unit. With a short prefix, this is the context:
/// `@#c/ab`. With the full name of a table, `@#cj5/ab` is the place in the list of this code. So the correction gets the prefix of the table
/// one more time, as a second key without a code: `@#cj5/ab #cj5/`. Each test for a place refuses this form, also in an earlier version. A
/// correction thus never changes the counts of the list, and `selection::corrected_character` reads both forms.
pub fn correction(mut keys: Vec<u16>) -> Vec<u16> {
    if let Some((table, _)) = place(&keys) {
        keys.extend(format!(" #{table}/").encode_utf16());
    }
    keys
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

/// The start of the context of a typed pair. A picked pair has it only if its first text starts as an internal row, see `ngram::context_of`. The
/// rows of 智慧選字 for the key `>` of 注音 have the context `@>` alone, or `@>`, a space, and the next key.
pub const TYPED: [u16; 2] = crate::ngram::TEXT;

/// The context of the texts that the user typed after this one
pub fn typed_after(first: &[u16]) -> Vec<u16> {
    [&TYPED, first].concat()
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
        // A row of another kind is no pair.
        let Some((first, second)) = pairs::of_row(context, word) else { return Ok(false) };
        let there = switches.pairs && db.query(c"SELECT 1 FROM main.ngram WHERE context=? AND word=?", &[context, word])?.next()?;
        // The host gives only texts of its lists, so each one counts, for example OK, 3C, or an emoji. A text of punctuation only starts and
        // ends no new pair. A deleted pair stays away until the user adds it.
        let new = next::is_word(first) && next::is_word(second);
        switches.pairs && !pairs::is_removed(db, first, second)? && (there || new || pairs::is_added(db, first, second)?)
    };
    if allowed {
        add(db, context, word, 1)?;
    }
    Ok(allowed)
}

/// Count one use of a word in the lists of all its codes in the table, as LIME 6 on Android. `context` is the place that the user
/// picked, and n is its count. Each row of the table with this word gets the count max(own count, n) + 1, at most 1,000,000. Return the
/// contexts and the numbers that they got. The caller owns the transaction.
///
/// Only LIME on the phones uses it. On a desktop, the learning never moves a row of an input table.
#[cfg(feature = "backup")]
pub fn count_word(db: &mut Connection, context: &[u16], word: &[u16], switches: Switches) -> Result<Vec<(Vec<u16>, i32)>> {
    let Some((table, _)) = place(context).filter(|_| switches.order) else { return Ok(Vec::new()) };
    if !common::exists(db, "main", &table)? {
        return Ok(Vec::new());
    }
    // The name is in the list of the tables, so it is safe here.
    let live = crate::common::live(db, "main", &table)?;
    let sql = std::ffi::CString::new(format!("SELECT DISTINCT code FROM main.[{table}] WHERE word=? AND code<>''{live}")).map_err(|_| 1)?;
    let mut contexts = Vec::new();
    let mut stmt = db.query(&sql, &[word])?;
    while stmt.next()? {
        contexts.push(order(&table, &stmt.text(0)?));
    }
    drop(stmt);
    // The keys of a phrase are no code.
    contexts.retain(|one| place(one).is_some());
    let shown = uses_of(db, context, word)?;
    let mut counted = Vec::new();
    for one in contexts {
        let own = uses_of(db, &one, word)?;
        let more = own.max(shown).saturating_add(1).min(1_000_000) - own;
        if more > 0 {
            add(db, &one, word, more)?;
            counted.push((one, more));
        }
    }
    Ok(counted)
}

/// The number of uses in a row
#[cfg(feature = "backup")]
fn uses_of(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<i32> {
    let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &[context, word])?;
    Ok(if stmt.next()? { stmt.int(0).max(0) } else { 0 })
}

/// The typed pairs have a first text of one character and one of two characters. The second one makes the list much better.
const TYPED_ENDS: usize = 2;

/// An error for a text that the file cannot keep, so the host sees that nothing counts. An empty text only has nothing to count.
fn keeps(texts: &[&[u16]]) -> Result<()> {
    if texts.iter().all(|text| text.is_empty() || storable(text)) { Ok(()) } else { Err(crate::phrases::MISUSE) }
}

/// Count one use of `word` directly after `before`. The host gives the texts of its lists only, whatever their characters are, and no
/// text that the user typed letter by letter. `last` is the number of characters of the last commit, or 0 if the host does not know it.
///
/// Without a Chinese character at the end of `before`, the first text is the complete last commit, for example OK. `next::weighed`
/// searches with the same text. Without `last`, such an end can be a text that the user typed letter by letter, so it counts nothing.
///
/// A pair that the user deleted counts nothing. The caller owns the transaction.
pub fn typed(db: &mut Connection, before: &[u16], last: usize, word: &[u16]) -> Result<bool> {
    keeps(&[next::end(before, last), word])?;
    if !next::is_word(word) {
        return Ok(false);
    }
    let firsts = match next::commit(before, last) {
        Some(first) if next::is_word(first) => vec![first],
        _ => (1..=TYPED_ENDS).map(|characters| next::end(before, characters)).take_while(|first| !first.is_empty() && chinese::all(first)).collect(),
    };
    let mut counted = false;
    for first in firsts {
        if pairs::is_removed(db, first, word)? {
            break;
        }
        add(db, &typed_after(first), &word_of(word), 1)?;
        counted = true;
    }
    Ok(counted)
}

/// Count the pick of a next word with this kind, see `next::Next`. `first` is the end of the text that the result continues. The
/// caller does not report the first result of a list, because it only confirms the order. The caller owns the transaction.
///
/// A result that is both kinds counts as a next word, because the first text is then a word of its own.
pub fn picked(db: &mut Connection, first: &[u16], word: &[u16], kind: i32) -> Result<bool> {
    keeps(&[first, word])?;
    if first.is_empty() || word.is_empty() || pairs::is_removed(db, first, word)? {
        return Ok(false);
    }
    if kind & next::FOLLOWING != 0 {
        add(db, &context_of(first), &word_of(word), 1)?;
        return Ok(true);
    }
    // Only the complete phrase goes into the file, for example 卡拉-OK. A list has completions only after a Chinese character, so no phrase of a
    // list has a reserved start.
    let whole = [first, word].concat();
    let allowed = kind & next::COMPLETION != 0 && !crate::ngram::reserved(&whole) && !blocked(db, &whole)?;
    if allowed {
        add(db, &[], &whole, 1)?;
    }
    Ok(allowed)
}

/// The user did not want this phrase, although it was the first result for the keys. It keeps half of its uses, rounded down.
/// So one correction is enough after one accidental pick, also if the model does not have the accidental phrase, and a large count
/// of LIME 6 does not hide a new phrase for a long time. On iOS, the keyboard sends the rejection to the app, see `Kind::Reject` in
/// src/learn.rs.
#[cfg(feature = "backup")]
pub fn reject(db: &mut Connection, word: &[u16]) -> Result<()> {
    db.query(c"UPDATE main.ngram SET userscore=userscore/2 WHERE context='' AND word=? AND userscore>0", &[word])?.finish()
}

/// The database has the phrase: a row of the model, a use, an import, or a mark of the user. A word that the user learned stays
/// known after `reject` took its last use.
#[cfg(feature = "backup")]
fn is_known(db: &mut Connection, word: &[u16]) -> Result<bool> {
    let row = db.query(c"SELECT 1 FROM main.ngram WHERE context='' AND word=? AND (userscore>0 OR customorder IS NULL OR customorder>0 OR basescore IS NOT NULL)", &[word])?.next()?;
    Ok(row || db.query(c"SELECT 1 FROM main.ngram WHERE customorder<0 AND substr(context,1,1)='@' AND word=?", &[word])?.next()?)
}

#[cfg(test)]
pub(crate) mod any_text;
#[cfg(test)]
mod next_tests;
#[cfg(all(test, feature = "backup"))]
mod tests;
