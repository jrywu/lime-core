//! The decisions of the user about pairs of texts: the pairs that the user deleted from the next words, and the pairs that the
//! user added without a use. docs/DESIGN_NEXT_WORD.md, section 10, has the rules.
//!
//! The table `pair_decision` has one row for each such pair, with the last decision and its time. The uses of a pair are in
//! `ngram`, as before. Only the next words read this table, so the conversion of keys does not depend on it.
use crate::common::{exists, run};
#[cfg(feature = "backup")]
use crate::common::{self, LAST_TIME};
#[cfg(feature = "backup")]
use crate::ngram::{self, context_of, first_of, storable, text_of, word_of};
use crate::sqlite::{Connection, Result};
#[cfg(feature = "backup")]
use crate::uses::TYPED;
#[cfg(feature = "backup")]
use std::borrow::Cow;

pub const TABLE: &str = "pair_decision";
/// A supplied pair that the user restored, without adding the pair.
const RESTORED: i32 = 2;
/// The normal form of a time in SQL. An unknown time is older than each other time.
const TIME: &str = "CASE WHEN typeof(time)='integer' THEN max(0,min(time,1073741824)) ELSE 0 END";

/// One row of the table
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub first: Vec<u16>,
    pub second: Vec<u16>,
    pub removed: bool,
    pub restored: bool,
    pub time: i32,
}

fn wide(number: i32) -> Vec<u16> {
    number.to_string().encode_utf16().collect()
}

/// The file can keep the two texts, and the first one is in the form of `first`. A search finds no pair with another first text.
#[cfg(feature = "backup")]
pub fn valid(one: &[u16], second: &[u16]) -> bool {
    storable(one) && storable(second) && first(one) == one
}

/// The first text of a pair for a text that the user committed. The next words after 3C店 are the words after 店, so a text with a
/// Chinese character at its end gives only the Chinese characters there, at most `next::CONTEXT`. A search looks for the same end, so it finds each
/// pair. Each other text stays complete, with each length.
#[cfg(feature = "backup")]
pub fn first(committed: &[u16]) -> &[u16] {
    let end = crate::selection::tail(committed, crate::next::CONTEXT);
    if end.is_empty() { committed } else { end }
}

/// The columns `context` and `word` of `ngram` for a picked pair
#[cfg(feature = "backup")]
pub fn row<'a>(first: &'a [u16], second: &'a [u16]) -> (Cow<'a, [u16]>, Cow<'a, [u16]>) {
    (context_of(first), word_of(second))
}

/// The two texts of a pair in these columns, also of a typed pair. `None` is a row of another kind.
#[cfg(feature = "backup")]
pub fn of_row<'a>(context: &'a [u16], word: &'a [u16]) -> Option<(&'a [u16], &'a [u16])> {
    if context.is_empty() { None } else { first_of(context).zip(text_of(word)) }
}

/// The two texts of a pair that the host gives. A decision can have each text, because a merge takes all of them. The user must be able
/// to change such a decision, so its texts stay as they are. A new pair has the rules of `first` and `valid`.
#[cfg(feature = "backup")]
pub fn texts<'a>(db: &mut Connection, given: &'a [u16], second: &[u16], added: bool) -> Result<Option<&'a [u16]>> {
    if !added && find(db, given, second)?.is_some() {
        return Ok(Some(given));
    }
    Ok(Some(first(given)).filter(|first| valid(first, second)))
}

/// Create the table. The caller owns the transaction.
fn create(db: &Connection) -> Result<()> {
    run(
        db,
        "CREATE TABLE IF NOT EXISTS main.pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL,
        PRIMARY KEY(first, second)) WITHOUT ROWID",
    )
}

/// The second texts with a decision after this text. True is a deleted pair, and false is an added one.
pub fn after(db: &mut Connection, first: &[u16]) -> Result<Vec<(Vec<u16>, bool)>> {
    let mut read = || {
        let mut stmt = db.query(c"SELECT second,removed FROM main.pair_decision WHERE first=? AND removed IN (0,1)", &[first])?;
        let mut found = Vec::new();
        while stmt.next()? {
            found.push((stmt.text(0)?, stmt.int(1) == 1));
        }
        Ok(found)
    };
    // Most files have no table, and then there is no decision. Each other error is an error, also for a table in another form.
    match read() {
        Err(1) if !exists(db, "main", TABLE)? => Ok(Vec::new()),
        result => result,
    }
}

/// The decision about this pair and its time.
pub fn find_state(db: &mut Connection, first: &[u16], second: &[u16]) -> Result<Option<(bool, bool, i32)>> {
    if !exists(db, "main", TABLE)? {
        return Ok(None);
    }
    let sql = std::ffi::CString::new(format!("SELECT removed,{TIME} FROM main.pair_decision WHERE first=? AND second=?")).map_err(|_| 1)?;
    let mut stmt = db.query(&sql, &[first, second])?;
    Ok(if stmt.next()? {
        let state = stmt.int(0);
        Some((state == 1, state == RESTORED, stmt.int(1)))
    } else {
        None
    })
}

/// The decision about this pair and its time, without its display state.
pub fn find(db: &mut Connection, first: &[u16], second: &[u16]) -> Result<Option<(bool, i32)>> {
    Ok(find_state(db, first, second)?.map(|(removed, _, time)| (removed, time)))
}

/// The user deleted this pair, so nothing counts a use of it.
pub fn is_removed(db: &mut Connection, first: &[u16], second: &[u16]) -> Result<bool> {
    Ok(find(db, first, second)?.is_some_and(|last| last.0))
}

/// The user explicitly added this pair.
#[cfg(feature = "backup")]
pub fn is_added(db: &mut Connection, first: &[u16], second: &[u16]) -> Result<bool> {
    Ok(find_state(db, first, second)?.is_some_and(|(removed, restored, _)| !removed && !restored))
}

/// Write a decision that the user makes now. `always` false: only change a deleted pair. Return true after a change. The caller
/// owns the transaction.
///
/// The last decision can have this second or a time in the future, as in `phrases::keep_time`. This one then gets the next second.
#[cfg(feature = "backup")]
pub fn decide(db: &mut Connection, first: &[u16], second: &[u16], removed: bool, always: bool) -> Result<bool> {
    let last = find_state(db, first, second)?;
    if !always && last.is_none_or(|last| last.0 == removed && !last.1) {
        return Ok(false);
    }
    let (now, last) = (common::clock(), last.map_or(0, |last| last.2).max(crate::learn::cleared_time(db)?));
    let time = if last >= now { last.saturating_add(1).min(LAST_TIME) } else { now };
    set(db, &Decision { first: first.into(), second: second.into(), removed, restored: false, time })?;
    Ok(true)
}

/// Restore one deleted pair. State 2 syncs as an allow, without appearing user-added.
#[cfg(feature = "backup")]
pub fn restore(db: &mut Connection, first: &[u16], second: &[u16]) -> Result<bool> {
    let Some((true, _, last)) = find_state(db, first, second)? else { return Ok(false) };
    let now = common::clock().max(crate::learn::cleared_time(db)?);
    let time = if last >= now { last.saturating_add(1).min(LAST_TIME) } else { now };
    set(db, &Decision { first: first.into(), second: second.into(), removed: false, restored: true, time })?;
    Ok(true)
}

#[cfg(feature = "backup")]
fn set(db: &mut Connection, one: &Decision) -> Result<()> {
    create(db)?;
    db.query(
        c"INSERT OR REPLACE INTO main.pair_decision(first,second,removed,time) VALUES(?,?,CAST(? AS INTEGER),CAST(? AS INTEGER))",
        &[&one.first, &one.second, &wide(if one.removed { 1 } else if one.restored { RESTORED } else { 0 }), &wide(one.time)],
    )?
    .finish()
}

/// Keep the pairs that the user made in the table of LIME. Their time is not known, so each later decision wins, and a present one
/// stays. The caller owns the transaction.
#[cfg(feature = "backup")]
pub fn keep<'a>(db: &mut Connection, pairs: impl Iterator<Item = &'a (Vec<u16>, Vec<u16>)>) -> Result<()> {
    add_old(db, pairs, false)
}

/// The same for the supplied pairs that the user deleted there
#[cfg(feature = "backup")]
pub fn hide<'a>(db: &mut Connection, pairs: impl Iterator<Item = &'a (Vec<u16>, Vec<u16>)>) -> Result<()> {
    add_old(db, pairs, true)
}

#[cfg(feature = "backup")]
fn add_old<'a>(db: &mut Connection, pairs: impl Iterator<Item = &'a (Vec<u16>, Vec<u16>)>, removed: bool) -> Result<()> {
    let mut pairs = pairs.peekable();
    if pairs.peek().is_none() {
        return Ok(());
    }
    create(db)?;
    let mut stmt = db.once(c"INSERT OR IGNORE INTO main.pair_decision(first,second,removed,time) VALUES(?,?,CAST(? AS INTEGER),0)")?;
    let removed = wide(removed.into());
    for (first, second) in pairs {
        stmt.again(&[first, second, &removed])?;
    }
    Ok(())
}

/// All decisions of the file, in the order of the pairs
#[cfg(feature = "backup")]
pub fn all(db: &mut Connection) -> Result<Vec<Decision>> {
    if !exists(db, "main", TABLE)? {
        return Ok(Vec::new());
    }
    let sql = std::ffi::CString::new(format!(
        "SELECT first,second,removed,{TIME} FROM main.pair_decision WHERE removed IN (0,1,2) ORDER BY first,second"
    ));
    let mut stmt = db.query(&sql.map_err(|_| 1)?, &[])?;
    let mut found = Vec::new();
    while stmt.next()? {
        let state = stmt.int(2);
        found.push(Decision { first: stmt.text(0)?, second: stmt.text(1)?, removed: state == 1, restored: state == RESTORED, time: stmt.int(3) });
    }
    Ok(found)
}

/// A part of a long list of texts ends after this number of UTF-16 units, because the keyboard of iOS has little memory. A longer text is a part of its
/// own, so a part is never empty and no text is cut.
#[cfg(feature = "backup")]
pub const PART: usize = 1 << 19;

/// The first decisions after this pair with this time or a later one, in the order of the pairs, and true if more can follow
#[cfg(feature = "backup")]
pub fn part(db: &mut Connection, since: i32, after: &[Vec<u16>; 2], limit: usize) -> Result<(Vec<Decision>, bool)> {
    if !exists(db, "main", TABLE)? {
        return Ok((Vec::new(), false));
    }
    let sql = std::ffi::CString::new(format!(
        "SELECT first,second,removed,{TIME} FROM main.pair_decision WHERE removed IN (0,1,2) AND {TIME}>=CAST(? AS INTEGER) AND (first,second)>(?,?)
        ORDER BY first,second LIMIT CAST(? AS INTEGER)"
    ));
    let mut stmt = db.query(&sql.map_err(|_| 1)?, &[&wide(since), &after[0], &after[1], &limit.to_string().encode_utf16().collect::<Vec<_>>()])?;
    let (mut found, mut size) = (Vec::new(), 0);
    while size < PART && stmt.next()? {
        let state = stmt.int(2);
        let one = Decision { first: stmt.text(0)?, second: stmt.text(1)?, removed: state == 1, restored: state == RESTORED, time: stmt.int(3) };
        size += one.first.len() + one.second.len();
        found.push(one);
    }
    let more = found.len() == limit || size >= PART;
    Ok((found, more))
}

/// Take decisions of another file. For each pair, the later time wins, and with equal times the deletion. Return the number of
/// changes. The caller owns the transaction.
#[cfg(feature = "backup")]
pub fn take(db: &mut Connection, list: &[Decision]) -> Result<usize> {
    let mut changes = 0;
    for one in list {
        let current = find_state(db, &one.first, &one.second)?;
        let incoming_rank = if one.removed { 2 } else if one.restored { 0 } else { 1 };
        if current.is_none_or(|(removed, restored, time)| {
            let current_rank = if removed { 2 } else if restored { 0 } else { 1 };
            (one.time, incoming_rank) > (time, current_rank)
        }) {
            set(db, one)?;
            changes += 1;
        }
    }
    Ok(changes)
}

/// The time of the last decision in the file
#[cfg(feature = "backup")]
pub fn last_time(db: &mut Connection) -> Result<i32> {
    if !exists(db, "main", TABLE)? {
        return Ok(0);
    }
    common::count(db, &format!("SELECT coalesce(max({TIME}),0) FROM main.{TABLE}"))
}

/// Remove the decisions from before this time that the attached file does not have. The caller owns the transaction.
#[cfg(feature = "backup")]
pub fn drop_missing(db: &Connection, from: &str, before: i32) -> Result<()> {
    if !exists(db, "main", TABLE)? {
        return Ok(());
    }
    let missing = if exists(db, from, TABLE)? { format!("AND (first,second) NOT IN (SELECT first,second FROM {from}.{TABLE})") } else { String::new() };
    run(db, &format!("DELETE FROM main.{TABLE} WHERE {TIME}<{before} {missing}"))
}

/// The context is the first text of a pair, or of a typed pair, see `uses::typed`. The other rows of `ngram` have no context or another
/// sign at its start.
#[cfg(feature = "backup")]
pub fn is_context(context: &[u16]) -> bool {
    context.len() > TYPED.len() && context.starts_with(&TYPED) || !context.is_empty() && !ngram::reserved(context) && !ngram::boundary(context)
}

/// Forget the uses of all pairs, also of the typed ones, and the pairs that the user added up to this time. A pair that the user deleted stays away, and
/// the model does not change. The caller owns the transaction.
#[cfg(feature = "backup")]
pub fn clear(db: &mut Connection, until: i32) -> Result<()> {
    // The number of pairs has no limit, and the keyboard of iOS has little memory. So read them in parts.
    let mut last = [Vec::new(), Vec::new()];
    while exists(db, "main", "ngram")? {
        let mut found = Vec::new();
        let (mut size, mut stmt) = (0, db.query(
            c"SELECT context,word FROM main.ngram WHERE (context,word)>(?,?) AND context<>'' AND substr(context,1,1) NOT IN ('@','~','*','+','-')
            AND (userscore<>0 OR customorder>=-1 OR customorder=-3) ORDER BY context,word LIMIT 4000",
            &[&last[0], &last[1]],
        )?);
        while size < PART && stmt.next()? {
            let pair = [stmt.text(0)?, stmt.text(1)?];
            size += pair[0].len() + pair[1].len();
            found.push(pair);
        }
        drop(stmt);
        for [first, second] in found.iter().filter(|pair| of_row(&pair[0], &pair[1]).is_some_and(|(first, second)| valid(first, second))) {
            db.query(c"DELETE FROM main.ngram WHERE context=? AND word=? AND basescore IS NULL", &[first, second])?.finish()?;
            db.query(c"UPDATE main.ngram SET userscore=0,customorder=NULL WHERE context=? AND word=?", &[first, second])?.finish()?;
        }
        let Some(pair) = found.pop() else { break };
        last = pair;
    }
    // The typed pairs, and the pairs whose first text has a reserved start. `?` is the character after `>`. The context `@>` alone is a correction of
    // 智慧選字 for the key `>` of 注音. A mark is always a decision about a phrase.
    if exists(db, "main", "ngram")? {
        run(db, "DELETE FROM main.ngram WHERE context>'@>' AND context<'@?' AND customorder IS NULL")?;
    }
    if exists(db, "main", TABLE)? {
        run(db, &format!("DELETE FROM main.{TABLE} WHERE removed IN (0,2) AND {TIME}<={until}"))?;
    }
    Ok(())
}

/// The result of `merge`
#[cfg(feature = "backup")]
#[derive(Debug, Default, PartialEq)]
pub struct Merged {
    pub added: i32,
    pub changed: i32,
    /// The rows that are not usable
    pub left: i32,
}

/// The same for the table of an attached file. The result is `None` if this file has no table with rows. The caller owns the
/// transaction.
#[cfg(feature = "backup")]
pub fn merge(db: &Connection, from: &str) -> Result<Option<Merged>> {
    if !common::filled(db, from, TABLE)? {
        return Ok(None);
    }
    let rows = common::count(db, &format!("SELECT count(*) FROM {from}.{TABLE}"))?;
    let names = ["first", "second", "removed", "time"];
    if common::columns(db, from, TABLE, &names)?.len() < names.len() {
        return Ok(Some(Merged { left: rows, ..Merged::default() }));
    }
    create(db)?;
    // A package is untrusted, so a pair can be there two times.
    run(db, "DROP TABLE IF EXISTS temp.decisions")?;
    run(
        db,
        &format!(
            "CREATE TEMP TABLE decisions AS SELECT first,second,CASE rank%3 WHEN 2 THEN 1 WHEN 1 THEN 0 ELSE 2 END AS removed,rank/3 AS time FROM (
                SELECT first,second,max({TIME}*3+CASE removed WHEN 1 THEN 2 WHEN 0 THEN 1 ELSE 0 END) AS rank FROM {from}.{TABLE}
                WHERE typeof(first)='text' AND typeof(second)='text' AND first<>'' AND second<>'' AND typeof(removed)='integer' AND removed IN (0,1,2)
                GROUP BY first,second)"
        ),
    )?;
    let count = |sql: &str| common::count(db, sql);
    let left = rows - count("SELECT count(*) FROM temp.decisions")?;
    let before = count("SELECT count(*) FROM main.pair_decision")?;
    let start = count("SELECT total_changes()")?;
    run(
        db,
        &format!(
            "INSERT INTO main.{TABLE}(first,second,removed,time) SELECT first,second,removed,time FROM temp.decisions WHERE true
            ON CONFLICT(first,second) DO UPDATE SET removed=excluded.removed,time=excluded.time
            WHERE excluded.time*3+CASE excluded.removed WHEN 1 THEN 2 WHEN 0 THEN 1 ELSE 0 END>CASE WHEN typeof({TABLE}.time)='integer' THEN max(0,{TABLE}.time) ELSE 0 END*3+CASE {TABLE}.removed WHEN 1 THEN 2 WHEN 0 THEN 1 ELSE 0 END"
        ),
    )?;
    let all = count("SELECT total_changes()")? - start;
    let added = count("SELECT count(*) FROM main.pair_decision")? - before;
    run(db, "DROP TABLE temp.decisions")?;
    Ok(Some(Merged { added, changed: all - added, left }))
}

/// A pair for the list of the host
#[cfg(feature = "backup")]
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub first: Vec<u16>,
    pub second: Vec<u16>,
    pub uses: i32,
    /// True is a deleted pair, and false is an added one.
    pub removed: Option<bool>,
}

/// All pairs that the user used, added, or deleted, in the order of the pairs
#[cfg(feature = "backup")]
pub fn list(db: &mut Connection) -> Result<Vec<Listed>> {
    let mut found = std::collections::BTreeMap::new();
    for one in all(db)? {
        if one.restored {
            continue;
        }
        found.insert((one.first, one.second), (0, Some(one.removed)));
    }
    // The other rows of `ngram` have a sign at the start of the context. A first text with such a sign has `@>` before it, and so has a typed pair.
    let mut stmt = db.query(
        c"SELECT context,word,userscore FROM main.ngram WHERE context<>'' AND (substr(context,1,1) NOT IN ('@','~','*','+','-') OR substr(context,1,2)='@>')
        AND userscore>0 AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)",
        &[],
    )?;
    while stmt.next()? {
        let (context, word) = (stmt.text(0)?, stmt.text(1)?);
        // The model also has rows for the start and the end of a sentence. A pair that the user only typed is not in the list.
        let pair = of_row(&context, &word).filter(|(first, second)| *context_of(first) == *context && valid(first, second));
        if let Some((first, second)) = pair {
            found.entry((first.to_vec(), second.to_vec())).or_insert((0, None)).0 = stmt.int(2);
        }
    }
    Ok(found.into_iter().map(|((first, second), (uses, removed))| Listed { first, second, uses, removed }).collect())
}

#[cfg(all(test, feature = "backup"))]
mod tests;
