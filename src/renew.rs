//! Replace the supplied model rows of a database in use with the rows of a newer supplied database.
//!
//! In `ngram`, a value in `basescore` means that the row is supplied. `userscore` and `customorder` belong to the
//! user, and this step never changes them.
//!
//! The step compares both tables in the order of their keys, one part at a time. It reads a part without a write
//! lock. Then it writes the differences of this part in one short transaction. A stop leaves a mix of old and new
//! scores, which each reader can use. `ngram_data` gets the new number at the end, so the next call finds the
//! remaining differences.
use crate::common::{self, NGRAM_SCHEMA, VERSION, changed, count, run};
use crate::merge::{self, Line, Outcome};
use crate::progress::{Phase, tell};
use crate::sqlite::{Connection, Result};
use std::path::Path;
use std::time::{Duration, Instant};

/// The number of supplied rows in one part. A larger part has a longer lock, and a smaller part has more commits.
/// With 4000 rows, the longest lock was about 30 ms on one PC. One part for all rows had a lock of 550 ms.
const PART: usize = 4000;
/// Other processes get the database between two parts. A key waits 30 ms for a lock, and SQLite tries again after at
/// most 10 ms at the start of this time.
const PAUSE: Duration = Duration::from_millis(15);

/// The result of one step
#[derive(Debug)]
pub struct Renewal {
    pub lines: Vec<Line>,
    /// The longest write transaction for `ngram`
    #[allow(dead_code)]
    pub longest: Duration,
}

fn number(db: &Connection, schema: &str, key: &str) -> Result<i32> {
    match count(db, &format!("SELECT CAST(value AS INTEGER) FROM {schema}.metadata WHERE key='{key}'")) {
        Err(1) => Ok(0), // The table or the row does not exist.
        result => result,
    }
}

/// The database has the current form of the model tables.
fn has_model(db: &Connection, schema: &str) -> Result<bool> {
    let known = match count(db, &format!("PRAGMA {schema}.user_version"))? {
        NGRAM_SCHEMA => true,
        // A LIME database without a model has the same number.
        VERSION => number(db, schema, "ngram_schema")? == NGRAM_SCHEMA,
        _ => false,
    };
    let wanted = ["context", "word", "basescore", "userscore", "customorder"];
    Ok(known && common::columns(db, schema, "ngram", &wanted)?.len() == wanted.len() && common::filled(db, schema, "ngram")?)
}

/// Replace the supplied rows of `path` if `seed` has a larger `ngram_data`. Return `None` if there is nothing to do.
/// The caller makes sure that no second maintenance task uses the database. Models can stay open.
pub fn renew(path: &str, seed: &str) -> Result<Option<Renewal>> {
    renew_parts(path, seed, PART, PAUSE)
}

fn renew_parts(path: &str, seed: &str, part: usize, pause: Duration) -> Result<Option<Renewal>> {
    // ATTACH would create a missing file.
    if !Path::new(seed).is_file() {
        return Err(14);
    }
    let mut db = Connection::open(path, false)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    // Other processes can read until the commit, because no page goes to the file before it.
    db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
    db.watch();
    merge::attach(&db, "seed", seed)?;
    let new = number(&db, "seed", "ngram_data")?;
    if new <= number(&db, "main", "ngram_data")? {
        return Ok(None);
    }
    if !has_model(&db, "seed")? || !has_model(&db, "main")? {
        return Err(1);
    }
    let (line, longest) = renew_ngram(&mut db, part, pause)?;
    let mut lines = vec![line];
    step("ngram");
    let mut pairs = false;
    if common::filled(&db, "seed", "related")? && common::exists(&db, "main", "related")? {
        lines.extend(merge::update_related(path, seed)?);
        pairs = true;
        step("related");
    }
    db.write(|db| {
        if pairs {
            run(db, "INSERT OR REPLACE INTO main.metadata(key,value) SELECT key,value FROM seed.metadata WHERE key='related_rows'")?;
        }
        run(db, &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('ngram_data','{new}')"))?;
        step("number");
        Ok(())
    })?;
    Ok(Some(Renewal { lines, longest }))
}

fn renew_ngram(db: &mut Connection, part: usize, pause: Duration) -> Result<(Line, Duration)> {
    let mut line = Line::new("ngram", Outcome::Replaced);
    let mut longest = Duration::ZERO;
    let total = count(db, "SELECT count(*) FROM seed.ngram")? as u64;
    for name in ["put", "gone"] {
        run(db, &format!("CREATE TEMP TABLE {name}(context TEXT, word TEXT, basescore REAL, PRIMARY KEY(context,word)) WITHOUT ROWID"))?;
    }
    // No row has an empty word, so each key is after this start.
    let (mut start, mut done) = ([Vec::new(), Vec::new()], 0);
    loop {
        tell(Phase::Learning, done.min(total), total)?;
        let limit: Vec<_> = (part - 1).to_string().encode_utf16().collect();
        let end = {
            let mut stmt = db.query(
                c"SELECT context,word FROM seed.ngram WHERE (context,word)>(?,?) ORDER BY context,word LIMIT 1 OFFSET CAST(? AS INTEGER)",
                &[&start[0], &start[1], &limit],
            )?;
            if stmt.next()? { Some([stmt.text(0)?, stmt.text(1)?]) } else { None }
        };
        let find = |db: &mut Connection, all, bounded| {
            let mut values: Vec<&[u16]> = vec![&start[0], &start[1]];
            values.extend(end.iter().flatten().map(Vec::as_slice));
            db.query(if end.is_some() { bounded } else { all }, &values)?.finish()
        };
        // The part after the last bound has no end.
        find(
            db,
            c"INSERT INTO temp.put SELECT s.context,s.word,s.basescore FROM seed.ngram AS s LEFT JOIN main.ngram AS m
            ON m.context=s.context AND m.word=s.word WHERE (s.context,s.word)>(?,?)
            AND s.basescore IS NOT NULL AND m.basescore IS NOT s.basescore",
            c"INSERT INTO temp.put SELECT s.context,s.word,s.basescore FROM seed.ngram AS s LEFT JOIN main.ngram AS m
            ON m.context=s.context AND m.word=s.word WHERE (s.context,s.word)>(?,?) AND (s.context,s.word)<=(?,?)
            AND s.basescore IS NOT NULL AND m.basescore IS NOT s.basescore",
        )?;
        find(
            db,
            c"INSERT INTO temp.gone SELECT context,word,basescore FROM main.ngram AS m WHERE (context,word)>(?,?)
            AND basescore IS NOT NULL
            AND NOT EXISTS(SELECT 1 FROM seed.ngram AS s WHERE s.context=m.context AND s.word=m.word AND s.basescore IS NOT NULL)",
            c"INSERT INTO temp.gone SELECT context,word,basescore FROM main.ngram AS m WHERE (context,word)>(?,?) AND (context,word)<=(?,?)
            AND basescore IS NOT NULL
            AND NOT EXISTS(SELECT 1 FROM seed.ngram AS s WHERE s.context=m.context AND s.word=m.word AND s.basescore IS NOT NULL)",
        )?;
        let put = count(db, "SELECT count(*) FROM temp.put")?;
        let gone = count(db, "SELECT count(*) FROM temp.gone")?;
        if put + gone != 0 {
            step("read");
            let begin = Instant::now();
            // Learning can come between the read and this transaction. It never changes `basescore`, and the
            // statements look at the user values of this moment.
            let mut removed = 0;
            db.write(|db| {
                run(db, "INSERT INTO main.ngram(context,word,basescore) SELECT context,word,basescore FROM temp.put WHERE 1
                    ON CONFLICT(context,word) DO UPDATE SET basescore=excluded.basescore")?;
                run(db, "UPDATE main.ngram SET basescore=NULL WHERE (context,word) IN (SELECT context,word FROM temp.gone)")?;
                removed = changed(db, "DELETE FROM main.ngram WHERE (context,word) IN (SELECT context,word FROM temp.gone)
                    AND userscore=0 AND customorder IS NULL")?;
                Ok(())
            })?;
            longest = longest.max(begin.elapsed());
            line.changed += put;
            line.note(removed, "removed");
            line.note(gone - removed, "kept-for-user");
            run(db, "DELETE FROM temp.put")?;
            run(db, "DELETE FROM temp.gone")?;
            step("part");
            std::thread::sleep(pause);
        }
        done += part as u64;
        match end {
            Some(end) => start = end,
            None => break,
        }
    }
    tell(Phase::Learning, total, total)?;
    Ok((line, longest))
}

/// The tests stop the process at each of these places.
fn step(_name: &str) {
    #[cfg(test)]
    tests::step(_name);
}

#[cfg(test)]
pub(crate) mod tests;
