//! Give the supplied table `cj` of DIME the rows of another supplied version.
//!
//! The row `version` of `cj` in `im` names the version of the rows. `score` belongs to the user, and this step never
//! changes it. The selections in `ngram` stay too. A row without a selection that the new version does not have is an old
//! supplied row, so it goes away.
//!
//! The candidates with one code and with equal base scores follow `_id`. So each supplied row gets the `_id` of the seed.
//! The rows that only the user has come after them.
//!
//! Each part is one short transaction. After a stop, each row has its old or its new values, and `version` is still the
//! old one. The next call finds the remaining differences.
//! The step changes only a table that a supplied file of DIME gave: its version starts with `lime-core-cj-` and does not
//! end with `-lime`, the mark of a download file of LIME. Any other `cj` is a table that the user selected. It stays as it
//! is. The step never reads or writes `cj5`, `lime_cj`, and `lime_cj5`.
use super::{PART, PAUSE, check_seed, pause_after, step};
use crate::common::{self, attach_read_only, changed, count, run};
use crate::sqlite::{Connection, Result};
use std::path::Path;
use std::time::{Duration, Instant};

/// More than one row for the version is not the form of a supplied table.
const DIFFERENT: &str = "SELECT count(*)=1 AND min(m.desc GLOB 'lime-core-cj-*' AND m.desc NOT GLOB '*-lime') AND min(m.desc<>s.desc)
    FROM main.im AS m, seed.im AS s WHERE m.code='cj' AND m.title='version' AND s.code='cj' AND s.title='version'
    AND s.desc GLOB 'lime-core-cj-*' AND s.desc NOT GLOB '*-lime'";

/// Open the database and attach the seed. Return `None` if there is nothing to do.
fn open(path: &str, seed: &str, read_only: bool) -> Result<Option<Connection>> {
    // ATTACH would create a missing file.
    if !Path::new(seed).is_file() {
        return Err(14);
    }
    let db = Connection::open(path, read_only)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    attach_read_only(&db, "seed", seed)?;
    for schema in ["seed", "main"] {
        if !common::exists(&db, schema, "im")? || !common::filled(&db, schema, "cj")? {
            return Ok(None);
        }
    }
    // The result is NULL if a version is missing, and the number is then 0.
    Ok((count(&db, DIFFERENT)? == 1).then_some(db))
}

/// The seed has another version of the table.
pub fn needed(path: &str, seed: &str) -> Result<bool> {
    Ok(open(path, seed, true)?.is_some())
}

/// Take the rows of the seed if its version is different. Return false if there is nothing to do.
/// The caller makes sure that no second maintenance task uses the database. Models can stay open.
pub fn renew(path: &str, seed: &str) -> Result<bool> {
    renew_parts(path, seed, PART, PAUSE)
}

pub(super) fn renew_parts(path: &str, seed: &str, part: usize, pause: Duration) -> Result<bool> {
    let Some(mut db) = open(path, seed, false)? else { return Ok(false) };
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    // Other processes can read until the commit, because no page goes to the file before it.
    db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
    common::erase_deleted(&mut db)?;
    check_seed(&mut db)?;
    run(&db, "CREATE TEMP TABLE put(_id INTEGER PRIMARY KEY, own INTEGER)")?;
    // The rows in the place of another row, in their old order. The new `_id` is `free` and the number in this table.
    run(&db, "CREATE TEMP TABLE away(number INTEGER PRIMARY KEY, own INTEGER)")?;
    for first in (0..count(&db, "SELECT max(_id) FROM seed.cj")?).step_by(part) {
        // `own` is the row of this database, or NULL for a new pair.
        let find = format!(
            "INSERT OR IGNORE INTO temp.put SELECT s._id,m._id FROM seed.cj AS s LEFT JOIN main.cj AS m ON m.code=s.code AND m.word=s.word
            WHERE s._id>{first} AND s._id<={first}+{part}
            AND (m._id IS NULL OR m._id<>s._id OR m.basescore IS NOT s.basescore OR m.code3r IS NOT s.code3r OR m.related IS NOT s.related)"
        );
        if changed(&db, &find)? == 0 {
            continue;
        }
        write(&mut db, pause, |db| {
            // First move all rows with another place out of the way, because two rows cannot have the same `_id`.
            run(db, "INSERT INTO temp.away(own) SELECT _id FROM main.cj WHERE _id IN (SELECT _id FROM temp.put UNION SELECT own FROM temp.put)
                AND _id NOT IN (SELECT _id FROM temp.put WHERE own=_id) ORDER BY _id")?;
            let free = count(db, "SELECT max((SELECT max(_id) FROM main.cj),(SELECT max(_id) FROM seed.cj))")?;
            run(db, &format!("UPDATE temp.put SET own={free}+(SELECT number FROM temp.away AS a WHERE a.own=temp.put.own) WHERE own<>_id"))?;
            run(db, &format!("UPDATE main.cj SET _id={free}+(SELECT number FROM temp.away AS a WHERE a.own=main.cj._id)
                WHERE _id IN (SELECT own FROM temp.away)"))?;
            run(db, "UPDATE main.cj SET (_id,code3r,related,basescore)=(SELECT s._id,s.code3r,s.related,s.basescore
                FROM temp.put AS p JOIN seed.cj AS s ON s._id=p._id WHERE p.own=main.cj._id)
                WHERE _id IN (SELECT own FROM temp.put WHERE own IS NOT NULL)")?;
            run(db, "INSERT INTO main.cj(_id,code,code3r,word,related,score,basescore) SELECT _id,code,code3r,word,related,0,basescore
                FROM seed.cj WHERE _id IN (SELECT _id FROM temp.put WHERE own IS NULL) ORDER BY _id")
        })?;
        run(&db, "DELETE FROM temp.put")?;
        run(&db, "DELETE FROM temp.away")?;
        step("table");
    }
    // A changed or removed row of the user stays.
    let unmarked = if common::columns(&db, "main", "cj", &["userversion"])?.is_empty() { "" } else { "AND userversion IS NULL" };
    run(&db, &format!("INSERT INTO temp.put(_id) SELECT _id FROM main.cj AS m WHERE coalesce(score,0)=0 {unmarked}
        AND NOT EXISTS(SELECT 1 FROM seed.cj AS s WHERE s.code=m.code AND s.word=m.word)"))?;
    step("old rows");
    write(&mut db, Duration::ZERO, |db| {
        // The user can have selected one of these rows in the meantime.
        run(db, &format!("DELETE FROM main.cj WHERE _id IN (SELECT _id FROM temp.put) AND coalesce(score,0)=0 {unmarked}
            AND NOT EXISTS(SELECT 1 FROM main.ngram AS n WHERE n.context='@#cj/'||main.cj.code AND n.word=main.cj.word AND n.userscore>0)"))?;
        // The keyboard of the row `keyboard` can be a choice of the user.
        run(db, "UPDATE main.im SET desc=(SELECT s.desc FROM seed.im AS s WHERE s.code='cj' AND s.title=main.im.title)
            WHERE code='cj' AND title IN (SELECT title FROM seed.im WHERE code='cj' AND title<>'keyboard')")?;
        step("version");
        Ok(())
    })?;
    let _ = count(&db, "PRAGMA main.wal_checkpoint(TRUNCATE)");
    Ok(true)
}

/// Write one part, and then give other processes time for the database.
fn write(db: &mut Connection, pause: Duration, work: impl FnOnce(&mut Connection) -> Result<()>) -> Result<()> {
    let begin = Instant::now();
    db.write(work)?;
    if !pause.is_zero() {
        std::thread::sleep(pause_after(begin.elapsed(), pause));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
