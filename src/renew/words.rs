//! Give a database in use the English words of the supplied database, in the table `dictionary`.
//!
//! `basescore` is supplied. `score` counts the picks of the user, and this step never changes it. A new word starts with the
//! score 0, and a word that is there stays one row. No row goes away.
//!
//! A supplied database with another list of words has a larger `words_data` in `metadata`. Each part is one short
//! transaction. The number comes at the end, so after a stop the next call does all parts again, with the same result.
use super::{PART, PAUSE, check_seed, number, step, tell};
use crate::common::{self, attach_read_only, run};
use crate::sqlite::{Connection, Result};
use std::ffi::CString;
use std::path::Path;
use std::time::Duration;

const NUMBER: &str = "words_data";
const COLUMNS: [&str; 3] = ["word", "basescore", "score"];

/// Open the database and attach the seed.
fn open(path: &str, seed: &str, read_only: bool) -> Result<Connection> {
    // ATTACH would create a missing file.
    if !Path::new(seed).is_file() {
        return Err(14);
    }
    let db = Connection::open(path, read_only)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    attach_read_only(&db, "seed", seed)?;
    Ok(db)
}

/// The number of the words that the database needs, or `None` if there is nothing to do.
fn wanted(db: &Connection) -> Result<Option<i32>> {
    let new = number(db, "seed", NUMBER)?;
    // A seed without words changes nothing. An empty table gets the words again, whatever the number says.
    let done = new < 1
        || number(db, "main", NUMBER)? >= new
            && common::columns(db, "main", "dictionary", &COLUMNS)?.len() == COLUMNS.len()
            && common::filled(db, "main", "dictionary")?;
    Ok((!done).then_some(new))
}

/// The seed has words that this database does not have yet.
pub fn needed(path: &str, seed: &str) -> Result<bool> {
    Ok(wanted(&open(path, seed, true)?)?.is_some())
}

/// Take the words of the seed. Return false if there is nothing to do. The caller makes sure that no second maintenance
/// task uses the database.
pub fn renew(path: &str, seed: &str) -> Result<bool> {
    renew_parts(path, seed, PART, PAUSE)
}

fn renew_parts(path: &str, seed: &str, part: usize, pause: Duration) -> Result<bool> {
    let mut db = open(path, seed, false)?;
    let Some(new) = wanted(&db)? else { return Ok(false) };
    // Other processes can read until the commit, because no page goes to the file before it.
    db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
    check_seed(&mut db)?;
    db.write(|db| {
        // LIME up to 6.1.15 had a search index with this name. It has no scores.
        if common::columns(db, "main", "dictionary", &COLUMNS)?.len() != COLUMNS.len() {
            run(db, "DROP TABLE IF EXISTS main.dictionary")?;
            common::create_for(db, "dictionary", false)?;
        }
        common::create_for(db, "dictionary", true)?;
        run(db, "CREATE TABLE IF NOT EXISTS main.metadata(key TEXT PRIMARY KEY, value TEXT)")
    })?;
    let total = u64::try_from(common::count(&db, "SELECT count(*) FROM seed.dictionary")?).unwrap_or(0);
    let next = CString::new(format!(
        "SELECT coalesce(max(word),'') FROM (SELECT word FROM seed.dictionary WHERE word>?1 ORDER BY word LIMIT {part})"
    ))
    .map_err(|_| 1)?;
    let mut last: Vec<u16> = Vec::new();
    let mut done = 0;
    loop {
        tell(done, total)?;
        let end = {
            let mut stmt = db.query(&next, &[&last])?;
            if !stmt.next()? {
                break;
            }
            stmt.text(0)?
        };
        if end.is_empty() {
            break;
        }
        common::timed(&mut db, pause, |db| {
            db.execute(
                c"INSERT INTO main.dictionary(word,basescore,score)
                SELECT word,basescore,0 FROM seed.dictionary WHERE word>?1 AND word<=?2
                ON CONFLICT(word) DO UPDATE SET basescore=excluded.basescore WHERE basescore IS NOT excluded.basescore",
                &[&last, &end],
            )
        })?;
        step("words");
        done = total.min(done + part as u64);
        last = end;
    }
    db.write(|db| {
        run(
            db,
            &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('{NUMBER}','{new}')"),
        )
    })?;
    let _ = common::count(&db, "PRAGMA main.wal_checkpoint(TRUNCATE)");
    Ok(true)
}

#[cfg(test)]
mod tests;
