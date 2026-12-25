//! The decisions of the user about pairs of texts: the pairs that the user deleted from the next words, and the pairs that the
//! user added without a use. docs/DESIGN_NEXT_WORD.md, section 10, has the rules.
//!
//! This branch only reads and merges the table. The common line of lime-core has the functions that write a decision.
//!
//! The table `pair_decision` has one row for each such pair, with the last decision and its time. The uses of a pair are in
//! `ngram`, as before. Only the next words read this table, so the conversion of keys does not depend on it.
#[cfg(feature = "backup")]
use crate::common;
use crate::common::exists;
#[cfg(feature = "backup")]
use crate::common::run;
use crate::sqlite::{Connection, Result};

pub const TABLE: &str = "pair_decision";
/// The normal form of a time in SQL. An unknown time is older than each other time.
#[cfg(feature = "backup")]
const TIME: &str = "CASE WHEN typeof(time)='integer' THEN max(0,min(time,1073741824)) ELSE 0 END";

/// Create the table. The caller owns the transaction.
#[cfg(feature = "backup")]
fn create(db: &Connection) -> Result<()> {
    run(
        db,
        "CREATE TABLE IF NOT EXISTS main.pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL,
        PRIMARY KEY(first, second)) WITHOUT ROWID",
    )
}

/// The second texts with a decision after this text. True is a deleted pair, and false is an added one.
#[cfg(windows)]
pub fn after(db: &mut Connection, first: &[u16]) -> Result<Vec<(Vec<u16>, bool)>> {
    let mut read = || {
        let mut stmt = db.query(c"SELECT second,removed FROM main.pair_decision WHERE first=? AND removed IN (0,1)", &[first])?;
        let mut found = Vec::new();
        while stmt.next()? {
            found.push((stmt.text(0)?, stmt.int(1) != 0));
        }
        Ok(found)
    };
    // The error 1 shows that the file has no table. Most files have none.
    read().or_else(|error| if error == 1 { Ok(Vec::new()) } else { Err(error) })
}

/// The user deleted this pair, so nothing counts a use of it.
#[cfg(windows)]
pub fn is_removed(db: &mut Connection, first: &[u16], second: &[u16]) -> Result<bool> {
    if !exists(db, "main", TABLE)? {
        return Ok(false);
    }
    db.query(c"SELECT 1 FROM main.pair_decision WHERE first=? AND second=? AND removed=1", &[first, second])?.next()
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
            "CREATE TEMP TABLE decisions AS SELECT first,second,rank%2 AS removed,rank/2 AS time FROM (
                SELECT first,second,max({TIME}*2+removed) AS rank FROM {from}.{TABLE}
                WHERE typeof(first)='text' AND typeof(second)='text' AND first<>'' AND second<>'' AND typeof(removed)='integer' AND removed IN (0,1)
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
            WHERE excluded.time*2+excluded.removed>CASE WHEN typeof({TABLE}.time)='integer' THEN max(0,{TABLE}.time) ELSE 0 END*2+{TABLE}.removed"
        ),
    )?;
    let all = count("SELECT total_changes()")? - start;
    let added = count("SELECT count(*) FROM main.pair_decision")? - before;
    run(db, "DROP TABLE temp.decisions")?;
    Ok(Some(Merged { added, changed: all - added, left }))
}

#[cfg(all(test, windows, feature = "backup"))]
mod tests;
