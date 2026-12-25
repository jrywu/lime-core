//! The phrases that the user adds in 智慧選字.
//!
//! A phrase is one row of `ngram`. Its context is `@` and the keys of the characters, with one space
//! between them. The mark is in `customorder`, which has the import order of Phrase.cin only in rows with
//! an empty context. DIME 2.0 trial versions wrote the mark 1. Each positive number is thus an added phrase.
//! The graph tests only for a number that is not 0, so each mark of an added phrase gives the same score.
//!
//! A phrase that the user removed has the mark -2. This mark blocks the text for all keys: no search offers it.
use crate::common::{LAST_TIME, clock, current, exists};
#[cfg(feature = "backup")]
use crate::common::TABLES;
use crate::sqlite::{Connection, Result};

/// The mark of an added phrase. The number -3 is an added phrase that a newer correction of the same keys replaced.
/// The model reads such a row without its mark, and it hides the row until the user selects the phrase again.
pub const ADDED: i32 = -1;
/// The mark of a phrase that the user removed
pub const BLOCKED: i32 = -2;
/// The table with the time of the last decision of the user for a phrase with a mark, in seconds since 2020. A merge needs
/// it, because the newer decision wins. A mark of an earlier version has no time and is older than each other one.
pub const TIMES: &str = "phrase_time";
/// The conditions for a row of `ngram`: a phrase that the user added, a phrase that the user removed, and a row with any
/// mark.
#[cfg(feature = "backup")]
pub const IS_ADDED: &str =
    "(substr(context,1,1)='@' AND typeof(customorder)='integer' AND (customorder>0 OR customorder IN (-1,-3)))";
#[cfg(feature = "backup")]
pub const IS_BLOCKED: &str = "(substr(context,1,1)='@' AND typeof(customorder)='integer' AND customorder=-2)";
#[cfg(feature = "backup")]
pub const ANY_MARK: &str = "(substr(context,1,1)='@' AND customorder IS NOT NULL)";

/// SQLite uses this error for a wrong call.
pub const MISUSE: i32 = 21;
/// The number of characters in an added phrase, and in a phrase that the converter takes from LIME. The automatic learning has its
/// own limit.
pub const LENGTH: std::ops::RangeInclusive<usize> = 2..=8;

/// The state of a phrase. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    None = 0,
    Added,
    /// The user removed the phrase. A mark of a later version has this state too.
    Blocked,
}

/// The input method of a key. The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    Phonetic = 0,
    Dayi,
    Array,
    DayiTwoKey,
    /// The own table of a DIME user, and the table `custom` of LIME
    Other,
    /// The table `cj`
    Cangjie,
}

/// The start of a stored key: the method of DIME, the table of LIME, and the prefix. Each other table of LIME has the
/// prefix `#`, its name, and `/`. A phonetic key has no prefix.
///
/// Each table needs its own prefix, because `Model::learn` clears the uses of the other words with the same keys.
const PREFIXES: [(Method, &str, &str); 5] = [
    (Method::Dayi, "dayi", "#d/"),
    (Method::Array, "array", "#a/"),
    (Method::DayiTwoKey, DAYI_TWO_KEY, "#e/"),
    (Method::Other, "custom", "#g/"),
    (Method::Cangjie, "cj", "#c/"),
];
/// The table without a prefix
#[cfg(feature = "backup")]
const PHONETIC: &str = "phonetic";
/// The two-key mode uses the table `dayi`. Its keys have their own name in the C interface.
const DAYI_TWO_KEY: &str = "dayi_two_key";
/// 行列40 of DIME. LIME has no such table, but its lists and packages keep the phrases with the prefix `#array40/`.
#[cfg(feature = "backup")]
const ARRAY40: &str = "array40";

#[cfg_attr(not(windows), allow(dead_code))] // Only DIME uses the numbers of the methods.
impl Method {
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Phonetic, Self::Dayi, Self::Array, Self::DayiTwoKey, Self::Other, Self::Cangjie]
            .into_iter()
            .find(|m| *m as i32 == number)
    }

    fn of(key: &str) -> Self {
        PREFIXES.iter().find(|p| key.starts_with(p.2)).map_or(Self::Phonetic, |p| p.0)
    }

    /// The key of the input method without the prefix
    fn code(key: &str) -> &str {
        PREFIXES.iter().find_map(|p| key.strip_prefix(p.2)).unwrap_or(key)
    }

    fn prefix(self) -> &'static str {
        PREFIXES.iter().find(|p| p.0 == self).map_or("", |p| p.2)
    }
}

/// A table of LIME
#[cfg(feature = "backup")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Table(&'static str);

#[cfg(feature = "backup")]
impl Table {
    fn all() -> impl Iterator<Item = Self> {
        TABLES.into_iter().chain([DAYI_TWO_KEY, ARRAY40]).map(Self)
    }

    /// Only the known names are tables.
    pub fn named(name: &str) -> Option<Self> {
        Self::all().find(|table| table.0 == name)
    }

    pub fn name(self) -> &'static str {
        self.0
    }

    fn prefix(self) -> String {
        match PREFIXES.iter().find(|p| p.1 == self.0) {
            Some(known) => known.2.to_string(),
            None if self.0 == PHONETIC => String::new(),
            None => format!("#{}/", self.0),
        }
    }

    /// The table of a stored key. The result is None for a prefix that this version does not know.
    pub fn of(key: &str) -> Option<Self> {
        let prefix = start(key).unwrap_or("");
        Self::all().find(|table| table.prefix() == prefix)
    }

    /// The keys in lowercase and without the prefix of this table. The result is None if a key has the prefix of
    /// another table.
    fn bare(self, units: &[(String, String)]) -> Option<Vec<(String, String)>> {
        let prefix = self.prefix();
        let bare = |(key, character): &(String, String)| {
            let key = key.to_ascii_lowercase();
            let code = match key.strip_prefix(&prefix) {
                Some(code) if !prefix.is_empty() => code,
                _ if start(&key).is_some() => return None,
                _ => &key,
            };
            Some((code.to_string(), character.clone()))
        };
        units.iter().map(bare).collect()
    }

    fn context(self, bare: &[(String, String)]) -> Vec<u16> {
        let prefix = self.prefix();
        let keys: Vec<_> = bare.iter().map(|(code, _)| format!("{prefix}{code}")).collect();
        format!("@{}", keys.join(" ")).encode_utf16().collect()
    }
}

/// The prefix of a key, also a prefix of a later version: `#`, a name, and `/`.
#[cfg(feature = "backup")]
fn start(key: &str) -> Option<&str> {
    let end = key.find('/')?;
    let name = key[..end].strip_prefix('#')?;
    let good = !name.is_empty() && name.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'));
    good.then_some(&key[..=end])
}

#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    /// Only DIME uses it. LIME adds a phrase with `learn::Change`.
    #[cfg_attr(not(windows), allow(dead_code))]
    Add,
    Remove,
}

/// The option of a change: also count one use of the phrase, or take this use back. The value is a part of the
/// C interface.
pub(crate) const COUNT_USE: i32 = 1;

#[derive(Debug, PartialEq)]
pub struct Phrase {
    /// The context of the row. A stored phrase can have a second possible context.
    contexts: Vec<Vec<u16>>,
    word: Vec<u16>,
}

/// A phrase in the list. The keys have their prefixes, so the host can give the units back.
#[derive(Debug, PartialEq)]
pub struct Listed {
    #[cfg_attr(not(windows), allow(dead_code))]
    pub method: Method,
    pub units: Vec<(String, String)>,
}

/// The same characters as in the graph.
pub(crate) fn ideograph(ch: char) -> bool {
    matches!(ch, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{323af}')
}

/// A key and one Chinese character for each unit. `code` gives the key without its prefix.
fn valid(units: &[(String, String)], code: impl Fn(&str) -> &str) -> bool {
    units.iter().all(|(key, _)| !code(key).is_empty()) && fits(units)
}

/// As `valid`, but a key can be empty
fn fits(units: &[(String, String)]) -> bool {
    LENGTH.contains(&units.len())
        && units.iter().all(|(key, character)| {
            let mut chars = character.chars();
            let single = chars.next().is_some_and(ideograph) && chars.next().is_none();
            single && !key.chars().any(|c| c.is_whitespace() || c.is_control())
        })
}

fn text(units: &[(String, String)]) -> Vec<u16> {
    units.iter().flat_map(|u| u.1.encode_utf16()).collect()
}

/// The context with the exact keys of the units
fn exact(units: &[(String, String)]) -> Vec<u16> {
    let keys: Vec<_> = units.iter().map(|u| u.0.as_str()).collect();
    format!("@{}", keys.join(" ")).encode_utf16().collect()
}

/// Join the keys. A key with a prefix keeps it.
#[cfg_attr(not(windows), allow(dead_code))]
fn join(method: Method, units: &[(String, String)]) -> Vec<u16> {
    let mut context = String::new();
    for (key, _) in units {
        context.push(if context.is_empty() { '@' } else { ' ' });
        if Method::of(key) == Method::Phonetic {
            context.push_str(method.prefix());
        }
        context.push_str(&key.to_ascii_lowercase());
    }
    context.encode_utf16().collect()
}

impl Phrase {
    /// A new phrase: a key and one Chinese character for each unit. Return None if the units cannot be a phrase.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn new(method: Method, units: &[(String, String)]) -> Option<Self> {
        valid(units, Method::code).then(|| Self { contexts: vec![join(method, units)], word: text(units) })
    }

    /// As `new`, for a table of LIME. A key with the prefix of another table is not possible.
    #[cfg(feature = "backup")]
    pub fn new_in(table: Table, units: &[(String, String)]) -> Option<Self> {
        let bare = table.bare(units)?;
        valid(&bare, |key| key).then(|| Self { contexts: vec![table.context(&bare)], word: text(units) })
    }

    /// As `new_in`, for a phrase that the user removes. A key can be empty, because a row of the table can have a code that
    /// does not show the keys of each character. The mark blocks the text, and nothing reads its keys.
    #[cfg(feature = "backup")]
    pub fn removed_in(table: Table, units: &[(String, String)]) -> Option<Self> {
        let bare = table.bare(units)?;
        fits(&bare).then(|| Self { contexts: vec![table.context(&bare)], word: text(units) })
    }

    /// A phrase that can be in the file. It accepts each phrase of the list, also a phrase of an earlier version
    /// that `new` refuses. The units of the list have the exact text of the row.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn stored(method: Method, units: &[(String, String)]) -> Option<Self> {
        let word = text(units);
        let first = units.first()?;
        let mut contexts = vec![join(method, units)];
        if Method::of(&first.0) == method {
            contexts.insert(0, exact(units));
            contexts.dedup();
        }
        (!word.is_empty()).then_some(Self { contexts, word })
    }

    /// As `stored`, for a table of LIME. No table is for a phrase of the list with an unknown prefix.
    #[cfg(feature = "backup")]
    pub fn stored_in(table: Option<Table>, units: &[(String, String)]) -> Option<Self> {
        let word = text(units);
        let mut contexts = Vec::new();
        if Table::of(&units.first()?.0) == table {
            contexts.push(exact(units));
        }
        if let Some(table) = table
            && let Some(bare) = table.bare(units)
        {
            contexts.push(table.context(&bare));
            contexts.dedup();
        }
        (!word.is_empty() && !contexts.is_empty()).then_some(Self { contexts, word })
    }

    /// The context and the text of a new phrase
    #[cfg(feature = "backup")]
    pub fn row(&self) -> (&[u16], &[u16]) {
        (&self.contexts[0], &self.word)
    }

    pub fn state(&self, db: &mut Connection) -> Result<State> {
        Ok(self.find(db)?.1)
    }

    /// The context of the row with a mark, and its state.
    fn find(&self, db: &mut Connection) -> Result<(&[u16], State)> {
        let mut result = (&self.contexts[0][..], State::None);
        for context in &self.contexts {
            let state = state(db, context, &self.word)?;
            if state != State::None {
                result = (context, state);
                break;
            }
        }
        Ok(result)
    }

    /// Add or remove the phrase in one transaction. Return the state before the change.
    /// `options` has only the bit COUNT_USE. The use counts only if the state changes. The caller makes the phrase
    /// with `new` for an add.
    pub fn change(&self, db: &mut Connection, change: Change, options: i32, expected: i32) -> Result<State> {
        if options & !COUNT_USE != 0 {
            return Err(MISUSE);
        }
        let mut before = State::None;
        db.write(|db| {
            current(db, expected)?;
            before = match change {
                Change::Add => add(db, &self.contexts[0], &self.word)?,
                Change::Remove => self.remove(db)?,
            };
            match (change, before) {
                (Change::Add, State::None | State::Blocked) if options == COUNT_USE => self.count_use(db),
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
        let (context, before) = self.find(db)?;
        let row: &[&[u16]] = &[context, &self.word];
        // This statement runs in each case, so a read-only database always gives an error.
        db.execute(
            c"UPDATE ngram SET customorder=NULL WHERE context=? AND word=? AND (customorder>0 OR customorder IN (-1,-3))",
            row,
        )?;
        if before == State::Added {
            db.execute(c"DELETE FROM ngram WHERE context=? AND word=? AND basescore IS NULL AND userscore=0", row)?;
            // The text of a phrase without a mark does not stay in the table of the times.
            if exists(db, "main", TIMES)? {
                db.query(
                    c"DELETE FROM main.phrase_time WHERE word=?1 AND NOT EXISTS(SELECT 1 FROM main.ngram
                    WHERE customorder IS NOT NULL AND substr(context,1,1)='@' AND word=?1)",
                    &[&self.word],
                )?
                .finish()?;
            }
        }
        Ok(before)
    }
}

/// The user removed this phrase, with these or with other keys.
pub(crate) fn blocked(db: &mut Connection, word: &[u16]) -> Result<bool> {
    db.query(c"SELECT 1 FROM main.ngram WHERE customorder=-2 AND substr(context,1,1)='@' AND word=?", &[word])?.next()
}

/// Remove the marks of the user from all rows of this word. `only` 0: each mark.
pub(crate) fn clear_marks(db: &mut Connection, word: &[u16], only: i32) -> Result<()> {
    let only: Vec<_> = only.to_string().encode_utf16().collect();
    db.query(
        c"DELETE FROM main.ngram WHERE customorder IS NOT NULL AND substr(context,1,1)='@' AND word=?1 AND basescore IS NULL
        AND userscore=0 AND CAST(?2 AS INTEGER) IN (0,customorder)",
        &[word, &only],
    )?
    .finish()?;
    db.query(
        c"UPDATE main.ngram SET customorder=NULL WHERE customorder IS NOT NULL AND substr(context,1,1)='@' AND word=?1
        AND CAST(?2 AS INTEGER) IN (0,customorder)",
        &[word, &only],
    )?
    .finish()
}

/// Keep the present time for this decision of the user. The caller owns the transaction.
///
/// The last decision can have a time in the future, because it came in a merge from a computer with a wrong clock. This
/// decision is newer, so it gets the next second. Otherwise the same backup wins again. The same applies to two decisions in one
/// second, because with equal times the removal wins.
pub(crate) fn keep_time(db: &mut Connection, word: &[u16]) -> Result<()> {
    let (now, last) = (clock(), time(db, "main", word)?);
    set_time(db, word, if last >= now { last.saturating_add(1).min(LAST_TIME) } else { now })
}

/// The time of the last decision about this phrase in `main` or in the attached copy `app`, at most `LAST_TIME`. 0: unknown.
pub(crate) fn time(db: &mut Connection, schema: &str, word: &[u16]) -> Result<i32> {
    if !exists(db, schema, TIMES)? {
        return Ok(0);
    }
    let sql = match schema {
        "main" => c"SELECT max(0,min(time,1073741824)) FROM main.phrase_time WHERE word=? AND typeof(time)='integer'",
        _ => c"SELECT max(0,min(time,1073741824)) FROM app.phrase_time WHERE word=? AND typeof(time)='integer'",
    };
    let mut stmt = db.query(sql, &[word])?;
    Ok(if stmt.next()? { stmt.int(0) } else { 0 })
}

/// Write the time of a decision from another file. 0 removes the time. The caller owns the transaction.
pub(crate) fn set_time(db: &mut Connection, word: &[u16], time: i32) -> Result<()> {
    if time == 0 {
        return match exists(db, "main", TIMES)? {
            true => db.query(c"DELETE FROM main.phrase_time WHERE word=?", &[word])?.finish(),
            false => Ok(()),
        };
    }
    db.execute(c"CREATE TABLE IF NOT EXISTS main.phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)", &[])?;
    let time: Vec<_> = time.to_string().encode_utf16().collect();
    db.query(c"INSERT OR REPLACE INTO main.phrase_time(word,time) VALUES(?,CAST(? AS INTEGER))", &[word, &time])?.finish()
}

/// The state of the row with these keys. A removal is for all keys, so it gives the state too.
pub(crate) fn state(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<State> {
    if blocked(db, word)? {
        return Ok(State::Blocked);
    }
    let mut stmt = db.query(
        c"SELECT customorder>0 OR customorder IN (-1,-3) FROM ngram WHERE context=? AND word=? AND customorder<>0",
        &[context, word],
    )?;
    Ok(match stmt.next()?.then(|| stmt.int(0)) {
        None => State::None,
        Some(0) => State::Blocked,
        Some(_) => State::Added,
    })
}

/// Add a phrase and keep the time. The caller owns the transaction.
pub fn add(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<State> {
    let before = mark(db, context, word)?;
    keep_time(db, word)?;
    Ok(before)
}

/// Mark a phrase. It is not blocked after that. The scores stay.
pub(crate) fn mark(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<State> {
    let before = state(db, context, word)?;
    clear_marks(db, word, BLOCKED)?;
    let mark: Vec<_> = ADDED.to_string().encode_utf16().collect();
    db.execute(
        c"INSERT INTO ngram(context,word,customorder) VALUES(?,?,CAST(? AS INTEGER))
        ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder",
        &[context, word, &mark],
    )?;
    Ok(before)
}

/// The largest number of units that the C interface takes.
pub const UNITS: usize = 64;

/// All added phrases, sorted by their keys. A merge by version 0.5.0 can leave a removal with other keys. Such a phrase is
/// removed, so it is not in the list. A row without one key for each character is one unit with all its
/// keys and its complete text. `Phrase::stored` accepts each phrase of the list.
pub fn list(db: &mut Connection) -> Result<Vec<Listed>> {
    let mut stmt = db.query(
        c"SELECT context,word FROM ngram WHERE context>='@' AND context<'A' AND (customorder>0 OR customorder IN (-1,-3))
        AND word NOT IN (SELECT word FROM ngram WHERE customorder=-2 AND substr(context,1,1)='@') ORDER BY context,word",
        &[],
    )?;
    let mut result = Vec::new();
    while stmt.next()? {
        let (context, word) = (String::from_utf16_lossy(&stmt.text(0)?), String::from_utf16_lossy(&stmt.text(1)?));
        if word.is_empty() {
            continue;
        }
        let keys: Vec<_> = context[1..].split(' ').map(String::from).collect();
        let units = if keys.len() == word.chars().count() && keys.len() <= UNITS {
            keys.into_iter().zip(word.chars().map(String::from)).collect()
        } else {
            vec![(context[1..].to_string(), word)]
        };
        result.push(Listed { method: Method::of(&context[1..]), units });
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
