//! The one place that reads the words and the marks of the table `ngram`. All searches and the next words use it.
//!
//! `basescore` is the score of the model. `userscore` and `customorder` belong to the user. The mark -3 is an added phrase that
//! a newer correction replaced. A reader sees such a row as a row without a mark, and `scan` leaves it out if it has no score.
//! No reader sees a row with the mark -2 of a removed phrase, or with a mark of a later version.
use crate::entry::{Entry, Result, Rows};
use crate::phrases::ADDED;
use crate::selection::character;
use crate::sqlite::{Connection, Statement};
use std::collections::HashSet;
use std::ffi::CStr;
#[cfg(feature = "continuous")]
use std::{collections::HashMap, ffi::CString, sync::OnceLock};

#[cfg(test)]
mod tests;

const EXACT: &CStr = c"SELECT basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context=? AND word=?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";
// The order is the one of the table, and a session can read a view with two parts in place of the table (see `first_model`).
const FOLLOWING: &CStr = c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context=?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3 AND (userscore>0 OR basescore IS NOT NULL)) ORDER BY word";
const RANGE: &CStr = c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context='' AND word>? AND word<?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3 AND (userscore>0 OR basescore IS NOT NULL)) ORDER BY word";
// The marks are in the rows with keys. The first two statements use the index on `customorder` and leave out Phrase.cin.
const BLOCKED: &CStr = c"SELECT word FROM ngram WHERE customorder=-2 AND substr(context,1,1)='@'";
const MARKED: &CStr = c"SELECT word FROM ngram WHERE customorder=-1 AND substr(context,1,1)='@'";
const PLACED: &CStr = c"SELECT word FROM ngram WHERE customorder>0 AND substr(context,1,1)='@'";
/// This statement reads all words, so the session keeps the result.
#[cfg(all(feature = "backup", feature = "continuous"))]
const LEARNED: &CStr = c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context=''
    AND (userscore<>0 OR customorder IS NOT NULL) AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";

/// The words in a range. An `OR` of two ranges would read all words.
#[cfg(feature = "continuous")]
const RARE: &CStr = c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context='' AND word>=? AND word<?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";

/// `ngram` uses these signs at the start of a context or a word for other data.
const SIGNS: [u16; 5] = [b'@' as u16, b'~' as u16, b'*' as u16, b'+' as u16, b'-' as u16];
/// The start `!#e/` of a phrase that the user replaced in the two-key mode. A table can have other text after `!`.
const REPLACED: [u16; 4] = [b'!' as u16, b'#' as u16, b'e' as u16, b'/' as u16];

pub type Words = HashSet<Vec<u16>>;

/// Does this text start with a sign that is for other data?
pub(crate) fn reserved(text: &[u16]) -> bool {
    text.first().is_some_and(|ch| SIGNS.contains(ch)) || text.starts_with(&REPLACED)
}

/// The start and the end of a sentence have such a context, for example `^^`. A user can also type these signs, so they are never
/// the first text of a pair.
#[cfg_attr(not(feature = "backup"), allow(dead_code))]
pub(crate) fn boundary(context: &[u16]) -> bool {
    context == [b'^' as u16; 2] || context == [b'$' as u16; 2] || context.starts_with(&[b'^' as u16, b'#' as u16])
}

/// The three values of a row, from this column on
pub fn entry(stmt: &Statement<'_>, column: i32) -> Entry {
    Entry { base: stmt.base(column), uses: stmt.int(column + 1), order: stmt.int(column + 2) }
}

fn rows(mut stmt: Statement<'_>) -> Result<Rows> {
    let mut rows = Vec::new();
    while stmt.next()? {
        rows.push((stmt.text(0)?, entry(&stmt, 1)));
    }
    Ok(rows)
}

fn words(mut stmt: Statement<'_>) -> Result<Words> {
    let mut words = Words::new();
    while stmt.next()? {
        words.insert(stmt.text(0)?);
    }
    Ok(words)
}

/// The row of one word. A word without a row has the default values.
pub fn exact(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<Entry> {
    let mut stmt = db.query(EXACT, &[context, word])?;
    Ok(if stmt.next()? { entry(&stmt, 0) } else { Entry::default() })
}

/// Read the rows of many texts. One statement for some texts takes a tenth of the time of one statement for each text. `visit` gets the place
/// of the text and the row. The first column is the text.
#[cfg(feature = "continuous")]
fn together(db: &mut Connection, sql: fn(&str) -> String, cache: &OnceLock<[CString; 2]>, texts: &[&[u16]], mut visit: impl FnMut(usize, &Statement<'_>) -> Result<()>) -> Result<()> {
    const SIZES: [usize; 2] = [8, 64];
    let statements = cache.get_or_init(|| SIZES.map(|size| CString::new(sql(&format!("(?{})", ",?".repeat(size - 1)))).expect("the text has no zero")));
    let mut start = 0;
    while start < texts.len() {
        let one = usize::from(texts.len() - start > SIZES[0]);
        let texts = &texts[start..texts.len().min(start + SIZES[one])];
        // The other places have the last text again.
        let values: Vec<_> = (0..SIZES[one]).map(|i| texts[i.min(texts.len() - 1)]).collect();
        let mut stmt = db.query(&statements[one], &values)?;
        let mut last = 0;
        while stmt.next()? {
            let text = stmt.view(0);
            // The rows of one text come one after the other.
            if texts[last] != text {
                last = texts.iter().position(|one| *one == text).ok_or(1)?;
            }
            visit(start + last, &stmt)?;
        }
        start += texts.len();
    }
    Ok(())
}

/// The same as `exact` for many words without a context. Each word is there one time.
#[cfg(feature = "continuous")]
pub fn exact_all(db: &mut Connection, words: &[&[u16]]) -> Result<Vec<Entry>> {
    static SQL: OnceLock<[CString; 2]> = OnceLock::new();
    let sql = |list: &str| format!("SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context='' AND word IN {list}
        AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)");
    let mut found = vec![Entry::default(); words.len()];
    // Most characters of a large table are rare, and the model has nearly none of them. One read of their range takes the time of a few words.
    let is_rare = |word: &[u16]| matches!(word.first(), Some(0x3400..=0x4dbf | 0xd800..=0xdfff));
    let (rare, usual): (Vec<usize>, Vec<usize>) = (0..words.len()).partition(|&i| is_rare(words[i]));
    if !rare.is_empty() {
        let places: HashMap<&[u16], usize> = rare.iter().map(|&i| (words[i], i)).collect();
        // CJK Extension A, and the characters outside the first plane of Unicode
        for range in [[&[0x3400][..], &[0x4dc0]], [&[0xd800, 0xdc00], &[0xdbff, 0xdfff, 0xdbff, 0xdfff]]] {
            let mut stmt = db.query(RARE, &range)?;
            while stmt.next()? {
                if let Some(&place) = places.get(stmt.view(0)) {
                    found[place] = entry(&stmt, 1);
                }
            }
        }
    }
    let words: Vec<_> = usual.iter().map(|&i| words[i]).collect();
    together(db, sql, &SQL, &words, |place, stmt| {
        found[usual[place]] = entry(stmt, 1);
        Ok(())
    })?;
    Ok(found)
}

/// The same as `scan` for many contexts. Each one is there one time.
#[cfg(feature = "continuous")]
pub fn scan_all(db: &mut Connection, contexts: &[&[u16]]) -> Result<Vec<Rows>> {
    static SQL: OnceLock<[CString; 2]> = OnceLock::new();
    let sql = |list: &str| format!("SELECT context,word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context IN {list}
        AND (customorder IS NULL OR customorder>=-1 OR customorder=-3 AND (userscore>0 OR basescore IS NOT NULL)) ORDER BY context,word");
    let mut found = vec![Rows::new(); contexts.len()];
    together(db, sql, &SQL, contexts, |place, stmt| {
        found[place].push((stmt.text(1)?, entry(stmt, 2)));
        Ok(())
    })?;
    Ok(found)
}

/// Without a context, the words that start with `head` and are longer. With a context, all words after it.
pub fn scan(db: &mut Connection, context: &[u16], head: &[u16]) -> Result<Rows> {
    if context.is_empty() {
        let end = [head, &[0xdbff, 0xdfff]].concat();
        rows(db.query(RANGE, &[head, &end])?)
    } else {
        rows(db.query(FOLLOWING, &[context])?)
    }
}

/// The phrases that the user removed. A single character always stays, because the tables have it.
pub fn blocked(db: &mut Connection) -> Result<Words> {
    let mut words = words(db.query(BLOCKED, &[])?)?;
    words.retain(|word| character(word) != word);
    Ok(words)
}

/// The phrases that the user added. A trial version of DIME wrote a place, which is a positive number. `placed` tells if
/// these phrases count too.
pub fn added(db: &mut Connection, placed: bool) -> Result<Words> {
    let mut found = words(db.query(MARKED, &[])?)?;
    if placed {
        found.extend(words(db.query(PLACED, &[])?)?);
    }
    Ok(found)
}

/// Put the mark of the added phrases into the result of a scan without a context. The mark is in the row with the keys, and
/// the phrase can be without a row for the text only.
pub fn include(rows: &mut Rows, added: &Words, head: &[u16]) {
    let mut added: HashSet<_> = added.iter().filter(|word| word.len() > head.len() && word.starts_with(head)).collect();
    if added.is_empty() {
        return;
    }
    for (word, entry) in rows.iter_mut() {
        if added.remove(word) && entry.order == 0 {
            entry.order = ADDED;
        }
    }
    rows.extend(added.into_iter().map(|word| (word.clone(), Entry { order: ADDED, ..Entry::default() })));
}

/// The words that the user selected or added, from the rows without a context
#[cfg(all(feature = "backup", feature = "continuous"))]
pub fn learned(db: &mut Connection) -> Result<Rows> {
    let mut rows = rows(db.query(LEARNED, &[])?)?;
    rows.retain(|(_, entry)| entry.uses != 0 || entry.order != 0);
    Ok(rows)
}
