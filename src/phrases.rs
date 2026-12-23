//! The phrases that the user adds in 智慧選字.
//!
//! A phrase is one row of `ngram`. Its context is `@` and the keys of the characters, with one space
//! between them. The mark is in `customorder`, which has the import order of Phrase.cin only in rows with
//! an empty context. DIME 2.0 trial versions wrote the mark 1. Each positive number is thus an added phrase.
//! The graph tests only for a number that is not 0, so each mark gives the same score.
use crate::common::current;
use crate::sqlite::{Connection, Result};

/// The mark that this version writes. The number -2 is reserved for a blocked phrase.
pub const ADDED: i32 = -1;
/// The conditions for a row of `ngram`: a phrase that the user added, and a row with any mark.
#[cfg(feature = "backup")]
pub const IS_ADDED: &str =
    "(substr(context,1,1)='@' AND typeof(customorder)='integer' AND (customorder>0 OR customorder=-1))";
#[cfg(feature = "backup")]
pub const ANY_MARK: &str = "(substr(context,1,1)='@' AND customorder IS NOT NULL)";

/// SQLite uses this error for a wrong call.
pub const MISUSE: i32 = 21;
/// The number of characters in an added phrase. The automatic learning has its own limit.
const LENGTH: std::ops::RangeInclusive<usize> = 2..=8;

/// The state of a phrase. The values are a part of the C interface. The value 2 is reserved for a blocked
/// phrase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    None = 0,
    Added,
}

/// The input method of a key. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    Phonetic = 0,
    Dayi,
    Array,
    DayiTwoKey,
    Other,
}

/// The start of a stored key. A phonetic key has no prefix.
const PREFIXES: [(Method, &str); 4] =
    [(Method::Dayi, "#d/"), (Method::Array, "#a/"), (Method::DayiTwoKey, "#e/"), (Method::Other, "#g/")];

impl Method {
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Phonetic, Self::Dayi, Self::Array, Self::DayiTwoKey, Self::Other].into_iter().find(|m| *m as i32 == number)
    }

    fn of(key: &str) -> Self {
        PREFIXES.iter().find(|(_, prefix)| key.starts_with(prefix)).map_or(Self::Phonetic, |p| p.0)
    }

    fn prefix(self) -> &'static str {
        PREFIXES.iter().find(|p| p.0 == self).map_or("", |p| p.1)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    Add,
    Remove,
}

/// The option of a change: also count one use of the phrase, or take this use back. The value is a part of the
/// C interface.
const COUNT_USE: i32 = 1;

#[derive(Debug, PartialEq)]
pub struct Phrase {
    context: Vec<u16>,
    word: Vec<u16>,
}

/// A phrase in the list. The keys have their prefixes, so the host can give the units back.
#[derive(Debug, PartialEq)]
pub struct Listed {
    pub method: Method,
    pub units: Vec<(String, String)>,
}

/// The same characters as in the graph.
fn ideograph(ch: char) -> bool {
    matches!(ch, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{323af}')
}

impl Phrase {
    /// Join the units: a key and one character for each. A key with a prefix keeps it. Return None if the
    /// units cannot be a phrase.
    pub fn new(method: Method, units: &[(String, String)]) -> Option<Self> {
        if !LENGTH.contains(&units.len()) {
            return None;
        }
        let (mut context, mut word) = (String::new(), String::new());
        for (key, character) in units {
            let mut chars = character.chars();
            let single = chars.next().is_some_and(ideograph) && chars.next().is_none();
            if !single || key.is_empty() || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return None;
            }
            context.push(if context.is_empty() { '@' } else { ' ' });
            if Method::of(key) == Method::Phonetic {
                context.push_str(method.prefix());
            }
            context.push_str(&key.to_ascii_lowercase());
            word.push_str(character);
        }
        Some(Self { context: context.encode_utf16().collect(), word: word.encode_utf16().collect() })
    }

    pub fn state(&self, db: &mut Connection) -> Result<State> {
        state(db, &self.context, &self.word)
    }

    /// Add or remove the phrase in one transaction. Return the state before the change.
    /// `options` has only the bit COUNT_USE. The use counts only if the state changes.
    pub fn change(&self, db: &mut Connection, change: Change, options: i32, expected: i32) -> Result<State> {
        if options & !COUNT_USE != 0 {
            return Err(MISUSE);
        }
        let mut before = State::None;
        db.write(|db| {
            current(db, expected)?;
            before = match change {
                Change::Add => add(db, &self.context, &self.word)?,
                Change::Remove => self.remove(db)?,
            };
            match (change, before) {
                (Change::Add, State::None) if options == COUNT_USE => self.count_use(db),
                (Change::Remove, State::Added) if options == COUNT_USE => self.take_use(db),
                _ => Ok(()),
            }
        })?;
        Ok(before)
    }

    /// A use has the same row as in the automatic learning: the text without its keys.
    fn count_use(&self, db: &mut Connection) -> Result<()> {
        db.execute(
            c"INSERT INTO ngram(context,word,userscore) VALUES('',?,1)
            ON CONFLICT(context,word) DO UPDATE SET userscore=min(userscore+1,1000000)",
            &[&self.word],
        )
    }

    fn take_use(&self, db: &mut Connection) -> Result<()> {
        db.execute(c"UPDATE ngram SET userscore=userscore-1 WHERE context='' AND word=? AND userscore>0", &[&self.word])?;
        db.execute(
            c"DELETE FROM ngram WHERE context='' AND word=? AND basescore IS NULL AND userscore=0 AND customorder IS NULL",
            &[&self.word],
        )
    }

    /// Take back the mark. The scores stay. Delete the row only if it has no other data.
    fn remove(&self, db: &mut Connection) -> Result<State> {
        let before = self.state(db)?;
        let row: &[&[u16]] = &[&self.context, &self.word];
        // This statement runs in each case, so a read-only database always gives an error.
        db.execute(
            c"UPDATE ngram SET customorder=NULL WHERE context=? AND word=? AND (customorder>0 OR customorder=-1)",
            row,
        )?;
        if before == State::Added {
            db.execute(c"DELETE FROM ngram WHERE context=? AND word=? AND basescore IS NULL AND userscore=0", row)?;
        }
        Ok(before)
    }
}

fn state(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<State> {
    let mut stmt = db.query(
        c"SELECT 1 FROM ngram WHERE context=? AND word=? AND (customorder>0 OR customorder=-1)",
        &[context, word],
    )?;
    Ok(if stmt.next()? { State::Added } else { State::None })
}

/// Mark a phrase. The caller owns the transaction. The scores stay.
pub fn add(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<State> {
    let before = state(db, context, word)?;
    let mark: Vec<_> = ADDED.to_string().encode_utf16().collect();
    db.execute(
        c"INSERT INTO ngram(context,word,customorder) VALUES(?,?,CAST(? AS INTEGER))
        ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder",
        &[context, word, &mark],
    )?;
    Ok(before)
}

/// All added phrases, sorted by their keys. A row without one key for each character is not a phrase.
pub fn list(db: &mut Connection) -> Result<Vec<Listed>> {
    let mut stmt = db.query(
        c"SELECT context,word FROM ngram WHERE context>='@' AND context<'A' AND (customorder>0 OR customorder=-1)
        ORDER BY context,word",
        &[],
    )?;
    let mut result = Vec::new();
    while stmt.next()? {
        let (context, word) = (String::from_utf16_lossy(&stmt.text(0)?), String::from_utf16_lossy(&stmt.text(1)?));
        let keys: Vec<_> = context[1..].split(' ').collect();
        if keys.len() == word.chars().count() && LENGTH.contains(&keys.len()) {
            result.push(Listed {
                method: Method::of(keys[0]),
                units: keys.iter().map(|k| k.to_string()).zip(word.chars().map(String::from)).collect(),
            });
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
