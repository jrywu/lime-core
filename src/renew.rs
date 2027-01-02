//! Replace the supplied model rows of a database in use with the rows of a newer supplied database.
//!
//! In `ngram`, a value in `basescore` means that the row is supplied. `userscore` and `customorder` belong to the
//! user, and this step never changes them.
//!
//! The step compares both tables in the order of their keys, one part at a time. It reads a part without a write
//! lock. Then it writes the differences of this part in one short transaction. A stop leaves a mix of old and new
//! scores, which each reader can use. `ngram_data` gets the new number at the end, so the next call finds the
//! remaining differences.
//!
//! The index of 快拼 belongs to one version of the model. The value `quick` in `metadata` goes away before the first
//! change and comes back after the last one, so no session uses an index with other rows.
//!
//! A build without the feature `backup` cannot identify the pairs of the user in `related`, because the list of the
//! supplied pairs needs a hash. Only a merge makes such a list. If a database has it, this build leaves `related` for a
//! build with the feature, and `related_data` in `metadata` keeps the old number of these rows.
use crate::common::{self, NGRAM_SCHEMA, attach_read_only, changed, count, run};
#[cfg(feature = "backup")]
use crate::merge::{self, Line, Outcome};
use crate::sqlite::{Connection, Result};
use std::path::Path;
use std::time::{Duration, Instant};

pub mod supplied;
pub mod table;
pub mod words;

/// The number of supplied rows in one part. A larger part has a longer lock, and a smaller part has more commits.
/// With 4000 rows, the longest lock was about 30 ms on one PC. One part for all rows had a lock of 550 ms.
pub(crate) const PART: usize = 4000;
/// Other processes get the database between two parts. A key waits 30 ms for a lock, and SQLite tries again after at
/// most 10 ms at the start of this time.
pub(crate) const PAUSE: Duration = Duration::from_millis(15);
/// On a slow disk, a write locks the database for a longer time. The pause is two times as long as the last write, so
/// other processes can use the database most of the time. The limit keeps the sum of all pauses below about two
/// minutes, because a model has about 115 parts.
const LONGEST_PAUSE: Duration = Duration::from_secs(1);

pub(crate) fn pause_after(write: Duration, shortest: Duration) -> Duration {
    (write * 2).min(LONGEST_PAUSE).max(shortest)
}

/// The size of the parts and the pauses between them.
///
/// Usually both are fixed. The first model of LIME has no reader that needs the old rows, and a search uses the supplied file until the end, so
/// the work can be faster. On a fast disk, large parts need fewer commits. On a slow disk, a part gets smaller, so that a
/// search waits less than 100 ms for the file.
struct Pace {
    part: usize,
    pause: Duration,
    follows: bool,
    smallest: usize,
    /// The size and the time before the last change to a smaller part
    before: Option<(usize, Duration)>,
}

impl Pace {
    const LARGEST: usize = 20_000;
    const SHORT: Duration = Duration::from_millis(20);
    const LONG: Duration = Duration::from_millis(50);
    /// Another connection gets the file at least for this time.
    const LEAST: Duration = Duration::from_millis(5);

    fn new(part: usize, pause: Duration, follows: bool) -> Self {
        Self { part, pause, follows, smallest: 500, before: None }
    }

    /// Select the next size after a write with this time, and return the pause.
    fn next(&mut self, write: Duration) -> Duration {
        if !self.follows {
            return pause_after(write, self.pause);
        }
        match self.before.take() {
            // The time does not depend on the rows, for example because the disk is slow at each commit. Smaller parts only make
            // the work longer.
            Some((part, time)) if write * 4 > time * 3 => (self.part, self.smallest) = (part, part),
            _ if write > Self::LONG && self.part / 2 >= self.smallest => {
                self.before = Some((self.part, write));
                self.part /= 2;
            }
            _ if write < Self::SHORT => self.part = (self.part * 2).clamp(self.part, Self::LARGEST.max(self.part)),
            _ => {}
        }
        write.clamp(Self::LEAST, LONGEST_PAUSE)
    }

    fn wrote(&mut self, write: Duration) {
        std::thread::sleep(self.next(write));
    }
}

/// The result of one step, in rows
#[derive(Debug, Default)]
#[cfg_attr(not(any(test, feature = "backup")), allow(dead_code))]
pub struct Renewal {
    /// New rows of `ngram`, and rows with a new score
    pub changed: i32,
    /// Old supplied rows of `ngram` that the new model does not have
    pub removed: i32,
    /// The same, but with data of the user
    pub kept: i32,
    /// All pairs of `related` were supplied pairs. This is the number of the new ones.
    pub pairs: Option<i32>,
    /// `related` with pairs of the user
    #[cfg(feature = "backup")]
    pub merged: Option<Line>,
    /// The longest write transaction for `ngram`
    #[allow(dead_code)]
    pub longest: Duration,
}

#[cfg(feature = "backup")]
impl Renewal {
    /// The lines for the report
    pub fn lines(&self) -> Vec<Line> {
        let mut ngram = Line::new("ngram", Outcome::Replaced);
        ngram.changed = self.changed;
        ngram.note(self.removed, "removed");
        ngram.note(self.kept, "kept-for-user");
        let pairs = self.pairs.map(|rows| {
            let mut line = Line::new("related", Outcome::Replaced);
            line.changed = rows;
            line
        });
        std::iter::once(ngram).chain(pairs).chain(self.merged.clone()).collect()
    }
}

/// Tell the host the position in `ngram`. Only a call with a callback can stop.
fn tell(_done: u64, _total: u64) -> Result<()> {
    #[cfg(feature = "backup")]
    crate::progress::tell(crate::progress::Phase::Learning, _done, _total)?;
    Ok(())
}

pub(crate) fn number(db: &Connection, schema: &str, key: &str) -> Result<i32> {
    match count(db, &format!("SELECT CAST(value AS INTEGER) FROM {schema}.metadata WHERE key='{key}'")) {
        Err(1) => Ok(0), // The table or the row does not exist.
        result => result,
    }
}

/// The database has the current form of the model tables.
pub(crate) fn has_model(db: &Connection, schema: &str) -> Result<bool> {
    let known = match count(db, &format!("PRAGMA {schema}.user_version"))? {
        NGRAM_SCHEMA => true,
        // A LIME database without a model has the same number.
        version if common::is_tables(version) => number(db, schema, "ngram_schema")? == NGRAM_SCHEMA,
        _ => false,
    };
    let wanted = common::NGRAM;
    Ok(known && common::columns(db, schema, "ngram", &wanted)?.len() == wanted.len() && common::filled(db, schema, "ngram")?)
}

/// A database of LIME without a model, for example from LIME 6, or from a stopped call
pub(crate) fn accepts_model(db: &Connection) -> Result<bool> {
    let ready = !common::exists(db, "main", "ngram")? || number(db, "main", "ngram_schema")? == NGRAM_SCHEMA;
    Ok(ready && common::is_tables(count(db, "PRAGMA main.user_version")?) && common::exists(db, "main", "related")?)
}

/// The version of the form of the index of 快拼, or 0 without an index
fn index(db: &Connection, schema: &str) -> Result<i32> {
    number(db, schema, "quick")
}

/// The work for this database and this seed
struct Work {
    new: i32,
    old: i32,
    ngram: bool,
    index: bool,
    pairs: bool,
}

/// Open the database and attach the seed.
fn open(path: &str, seed: &str, read_only: bool) -> Result<(Connection, Work)> {
    // ATTACH would create a missing file.
    if !Path::new(seed).is_file() {
        return Err(14);
    }
    let db = Connection::open(path, read_only)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    attach_read_only(&db, "seed", seed)?;
    let (new, old) = (number(&db, "seed", "ngram_data")?, number(&db, "main", "ngram_data")?);
    // An earlier step without the feature `backup` can have left the pairs.
    let left = count(&db, "SELECT count(*) FROM main.metadata WHERE key='related_data'");
    let pairs = if left == Ok(1) { number(&db, "main", "related_data")? } else { old };
    #[cfg(feature = "backup")]
    let pairs = if merge::pairs::is_newer(&db, "main")? { new } else { pairs };
    // An older seed does not change a newer model, and its index does not fit there.
    let missing = new >= old && index(&db, "seed")? != 0 && index(&db, "main")? == 0;
    let work = Work { new, old, ngram: new > old, index: new > old || missing, pairs: new > old || cfg!(feature = "backup") && new > pairs };
    Ok((db, work))
}

/// The seed has newer rows for this database.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn needed(path: &str, seed: &str) -> Result<bool> {
    let (_, work) = open(path, seed, true)?;
    Ok(work.ngram || work.pairs || work.index)
}

/// Both databases have a model of the current form.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn usable(path: &str, seed: &str) -> Result<bool> {
    let (db, _) = open(path, seed, true)?;
    Ok(has_model(&db, "seed")? && has_model(&db, "main")?)
}

/// Give all supplied rows of the seed to a private copy that lacks them. The uses and the marks of the user stay.
#[cfg(all(windows, feature = "backup"))]
pub fn fill(path: &str, seed: &str) -> Result<()> {
    // ATTACH would create a missing file.
    if !Path::new(seed).is_file() {
        return Err(14);
    }
    let mut db = Connection::open(path, false)?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    attach_read_only(&db, "seed", seed)?;
    if !has_model(&db, "seed")? {
        return Err(1);
    }
    check_seed(&mut db)?;
    let number = number(&db, "seed", "ngram_data")?;
    db.write(|db| {
        // Without this index, the search for the marks of the user reads all rows.
        run(db, "CREATE INDEX IF NOT EXISTS main.imported ON ngram(customorder) WHERE customorder IS NOT NULL")?;
        // A copy can have a few rows of another model.
        run(db, "DELETE FROM main.ngram WHERE basescore IS NOT NULL AND userscore=0 AND customorder IS NULL")?;
        run(db, "UPDATE main.ngram SET basescore=NULL WHERE basescore IS NOT NULL")?;
        run(db, "INSERT INTO main.ngram(context,word,basescore) SELECT context,word,basescore FROM seed.ngram WHERE basescore IS NOT NULL
            ON CONFLICT(context,word) DO UPDATE SET basescore=excluded.basescore")?;
        run(db, &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('ngram_data','{number}')"))
    })
}

/// Replace the supplied rows of `path` if `seed` has a larger `ngram_data`. Return `None` if there is nothing to do.
/// The caller makes sure that no second maintenance task uses the database. Models can stay open.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn renew(path: &str, seed: &str) -> Result<Option<Renewal>> {
    renew_parts(path, seed, PART, PAUSE, false, false)
}

/// The same for a database of LIME, where the user can edit and delete pairs. Each call makes sure that the database has
/// the list of its supplied pairs, so that the next call finds these changes. `leave`: do not touch the table `related`.
#[cfg(feature = "backup")]
pub fn renew_lime(path: &str, seed: &str, leave: bool) -> Result<Option<Renewal>> {
    let result = renew_parts(path, seed, PART, PAUSE, true, leave)?;
    if result.is_none() && !leave && needs_list(path, seed)? {
        let merged = match merge::update_related(path, seed, true) {
            Err(merge::pairs::OLDER) => return Ok(None),
            merged => merged?,
        };
        if merged.as_ref().is_some_and(|line| line.outcome == Outcome::Replaced) {
            return Ok(Some(Renewal { merged, ..Renewal::default() }));
        }
    }
    Ok(result)
}

/// The database started from this seed, and no call wrote the list.
#[cfg(feature = "backup")]
fn needs_list(path: &str, seed: &str) -> Result<bool> {
    let (db, work) = open(path, seed, true)?;
    Ok(work.new == work.old
        && has_model(&db, "main")?
        && common::filled(&db, "seed", "related")?
        && common::filled(&db, "main", "related")?
        && !merge::pairs::is_readable(&db, "main")?)
}

fn renew_parts(path: &str, seed: &str, part: usize, pause: Duration, lime: bool, leave: bool) -> Result<Option<Renewal>> {
    let (mut db, work) = open(path, seed, false)?;
    if !work.ngram && (leave || !work.pairs) && !work.index {
        return Ok(None);
    }
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    // Other processes can read until the commit, because no page goes to the file before it.
    db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
    common::erase_deleted(&mut db)?;
    #[cfg(feature = "backup")]
    db.watch();
    if !has_model(&db, "seed")? {
        return Err(1);
    }
    let empty = !has_model(&db, "main")?;
    let mut pace = Pace::new(part, pause, lime && work.old == 0);
    if empty && !(lime && accepts_model(&db)?) {
        return Err(1);
    }
    check_seed(&mut db)?;
    if empty {
        db.write(|db| common::add_ngram(db).and_then(|()| common::complete(db)))?;
    }
    if work.index && index(&db, "main")? != 0 {
        run(&db, "DELETE FROM main.metadata WHERE key='quick'")?;
    }
    let old_free = count(&db, "PRAGMA main.freelist_count")?;
    let mut result = Renewal::default();
    if work.ngram {
        renew_ngram(&mut db, &mut pace, &mut result)?;
        step("ngram");
    }
    if work.index {
        renew_index(&mut db, &mut pace)?;
        step("index");
    }
    let mut left = false;
    if common::filled(&db, "seed", "related")? && common::exists(&db, "main", "related")? {
        left = leave || !renew_pairs(&mut db, path, seed, part, lime, &mut result)?;
        step("related");
    }
    if old_free != 0 || count(&db, "SELECT count(*) FROM main.metadata WHERE key GLOB 'erase*'")? != 0 {
        erase_free_pages(&mut db, pause)?;
        step("free");
    }
    db.write(|db| {
        if left {
            // The first step that left the pairs wrote the number of these rows.
            run(db, &format!("INSERT OR IGNORE INTO main.metadata(key,value) VALUES('related_data','{}')", work.old))?;
        } else {
            run(db, "DELETE FROM main.metadata WHERE key='related_data'")?;
        }
        run(db, &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('ngram_data','{}')", work.new.max(work.old)))?;
        #[cfg(feature = "backup")]
        crate::first_model::forget(db)?;
        step("number");
        Ok(())
    })?;
    // A database of LIME can have a write-ahead log. Its main file has the old pages until a checkpoint. An open read
    // stops this work, and then a later checkpoint does it.
    let _ = count(&db, "PRAGMA main.wal_checkpoint(TRUNCATE)");
    Ok(Some(result))
}

/// Find a damaged supplied file before the first change. This check does not find a wrong character or score.
fn check_seed(db: &mut Connection) -> Result<()> {
    let mut stmt = db.query(c"PRAGMA seed.integrity_check(1)", &[])?;
    let good = stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?) == "ok";
    drop(stmt);
    if good { check_order(db, "seed") } else { Err(11) }
}

/// The integrity check of SQLite 3.39 and earlier does not find a wrong order of the keys in `ngram`. The renewal reads
/// the rows in this order, so it would stop only after the write of some parts.
fn check_order(db: &Connection, schema: &str) -> Result<()> {
    // With a window of one row, SQLite does not keep all rows in memory. It does so for `lag`.
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM (SELECT context,word,first_value(context) OVER p AS c,first_value(word) OVER p AS w
        FROM {schema}.ngram NOT INDEXED WINDOW p AS (ROWS BETWEEN 1 PRECEDING AND 1 PRECEDING)) WHERE (context,word)<=(c,w))"
    );
    if count(db, &sql)? == 0 { Ok(()) } else { Err(11) }
}

/// The largest value of `erase_free_pages`. A write transaction with one value is short.
const ERASED: i64 = 1_000_000;

/// Pages that were free before this step can have old text, because an earlier version did not erase it. Use all of
/// them for values with zeros. The deletion writes zeros too. After a stop, the next call removes the values.
fn erase_free_pages(db: &mut Connection, pause: Duration) -> Result<()> {
    let short = |db: &mut Connection, sql: &str| -> Result<()> {
        let begin = Instant::now();
        db.write(|db| run(db, sql))?;
        std::thread::sleep(pause_after(begin.elapsed(), pause));
        Ok(())
    };
    loop {
        let size = i64::from(count(db, "PRAGMA main.freelist_count")?) * i64::from(count(db, "PRAGMA main.page_size")?);
        if size == 0 {
            break;
        }
        short(db, &format!("INSERT INTO main.metadata(key,value) SELECT 'erase '||(1+(SELECT count(*) FROM main.metadata
            WHERE key GLOB 'erase*')),zeroblob({})", size.min(ERASED)))?;
        step("erase");
    }
    while count(db, "SELECT count(*) FROM main.metadata WHERE key GLOB 'erase*'")? != 0 {
        short(db, "DELETE FROM main.metadata WHERE key=(SELECT max(key) FROM main.metadata WHERE key GLOB 'erase*')")?;
    }
    Ok(())
}

/// The supplied pairs are the first rows of `related`. Return their number if the table has exactly these rows and no
/// user changed or used one of them. Each supplied row has a number, and rows of an import can be without one.
fn supplied_pairs(db: &Connection, schema: &str) -> Result<Option<i32>> {
    // A merge writes this table before it changes the first row.
    if common::exists(db, schema, "lime_related_base")? {
        return Ok(None);
    }
    let Some(rows) = common::related_rows(db, schema)? else { return Ok(None) };
    let other = format!("SELECT EXISTS(SELECT 1 FROM {schema}.related WHERE _id<1 OR _id>{rows} OR score IS NOT 0 OR coalesce(basescore,0)<=0)");
    let all = format!("SELECT count(*) FROM {schema}.related");
    Ok((count(db, &other)? == 0 && count(db, &all)? == rows).then_some(rows))
}

/// Replace the pairs. Return false if this build cannot do it, or if a later version wrote the list of the pairs.
fn renew_pairs(db: &mut Connection, _path: &str, _seed: &str, part: usize, lime: bool, result: &mut Renewal) -> Result<bool> {
    #[cfg(feature = "backup")]
    if merge::pairs::is_newer(db, "main")? {
        return Ok(false);
    }
    // A user of LIME can have changed a pair, and the rows alone do not show it.
    let old = if lime { None } else { supplied_pairs(db, "main")? };
    let new = supplied_pairs(db, "seed")?;
    let (Some(old), Some(new)) = (old, new) else {
        #[cfg(feature = "backup")]
        {
            result.merged = match merge::update_related(_path, _seed, lime) {
                // The model is newer, but the pairs are not.
                Err(merge::pairs::OLDER) => {
                    result.merged = Some(Line::new("related", Outcome::Older));
                    return Ok(true);
                }
                merged => merged?,
            };
            // The list of the new pairs is in the database now. The number is for a version without it.
            run(db, "INSERT OR REPLACE INTO main.metadata(key,value) VALUES('related_rows',(SELECT count(*) FROM seed.related))")?;
        }
        return Ok(cfg!(feature = "backup"));
    };
    // An upgrade can have added the new pairs already.
    let mut different = old != new;
    for first in (0..new).step_by(part) {
        if different {
            break;
        }
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM seed.related AS s LEFT JOIN main.related AS m ON m._id=s._id
            WHERE s._id>{first} AND s._id<={first}+{part} AND (m.pword IS NOT s.pword OR m.cword IS NOT s.cword OR m.basescore IS NOT s.basescore))"
        );
        different = count(db, &sql)? != 0;
    }
    if different {
        db.write(|db| {
            // Only a merge adds other rows, and it needs the lock of the caller.
            common::save_marks(db, ("main", "related"), "temp.marks", ["pword", "cword"])?;
            run(db, "DELETE FROM main.related")?;
            run(db, "INSERT INTO main.related(_id,pword,cword,score,basescore) SELECT _id,pword,cword,0,basescore FROM seed.related ORDER BY _id")?;
            common::apply_marks(db, "temp.marks", "related", ["pword", "cword"])?;
            step("replace");
            run(db, &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('related_rows','{new}')"))
        })?;
        result.pairs = Some(new);
    }
    Ok(true)
}

/// Replace the index of 快拼 with the one of the seed. The database has no value `quick` before it. Without an index in the
/// seed, the tables go away.
fn renew_index(db: &mut Connection, pace: &mut Pace) -> Result<()> {
    let form = index(db, "seed")?;
    for (table, key, value) in [("quick", "code", "words"), ("quick_keys", "word", "keys")] {
        if form == 0 {
            db.write(|db| run(db, &format!("DROP TABLE IF EXISTS main.{table}")))?;
            continue;
        }
        run(db, &format!("CREATE TABLE IF NOT EXISTS main.{table}({key} TEXT PRIMARY KEY, {value} TEXT NOT NULL) WITHOUT ROWID"))?;
        let sql = |text: String| std::ffi::CString::new(text).map_err(|_| 1);
        let end = sql(format!("SELECT {key} FROM seed.{table} WHERE {key}>? ORDER BY {key} LIMIT 1 OFFSET CAST(? AS INTEGER)"))?;
        // The last part has no end. A text is always smaller than a blob.
        let new = format!("FROM seed.{table} AS s WHERE {key}>?1 AND {key}<=coalesce(nullif(?2,''),x'')
            AND NOT EXISTS(SELECT 1 FROM main.{table} AS m WHERE m.{key}=s.{key} AND m.{value}=s.{value})");
        let old = format!("FROM main.{table} WHERE {key}>?1 AND {key}<=coalesce(nullif(?2,''),x'')
            AND {key} NOT IN (SELECT {key} FROM seed.{table} WHERE {key}>?1 AND {key}<=coalesce(nullif(?2,''),x''))");
        let find = sql(format!("SELECT EXISTS(SELECT 1 {new}) OR EXISTS(SELECT 1 {old})"))?;
        let put = sql(format!("INSERT OR REPLACE INTO main.{table}({key},{value}) SELECT {key},{value} {new}"))?;
        let remove = sql(format!("DELETE {old}"))?;
        let mut start = Vec::new();
        loop {
            let last = {
                let limit: Vec<_> = (pace.part - 1).to_string().encode_utf16().collect();
                let mut stmt = db.once(&end)?;
                stmt.bind(&[&start, &limit])?;
                if stmt.next()? { stmt.text(0)? } else { Vec::new() }
            };
            let different = {
                let mut stmt = db.once(&find)?;
                stmt.bind(&[&start, &last])?;
                stmt.next()? && stmt.int(0) != 0
            };
            if different {
                let begin = Instant::now();
                db.write(|db| {
                    db.execute(&remove, &[&start, &last])?;
                    db.execute(&put, &[&start, &last])
                })?;
                let write = begin.elapsed();
                step("index part");
                pace.wrote(write);
            }
            if last.is_empty() {
                break;
            }
            start = last;
        }
    }
    if form == 0 {
        return Ok(());
    }
    run(db, &format!("INSERT OR REPLACE INTO main.metadata(key,value) VALUES('quick','{form}')"))
}

fn renew_ngram(db: &mut Connection, pace: &mut Pace, result: &mut Renewal) -> Result<()> {
    let total = count(db, "SELECT count(*) FROM seed.ngram")? as u64;
    for name in ["put", "gone"] {
        run(db, &format!("CREATE TEMP TABLE {name}(context TEXT, word TEXT, basescore REAL, PRIMARY KEY(context,word)) WITHOUT ROWID"))?;
    }
    // No row has an empty word, so each key is after this start.
    let (mut start, mut done) = ([Vec::new(), Vec::new()], 0);
    loop {
        tell(done.min(total), total)?;
        let part = pace.part;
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
            let write = begin.elapsed();
            result.longest = result.longest.max(write);
            result.changed += put;
            result.removed += removed;
            result.kept += gone - removed;
            run(db, "DELETE FROM temp.put")?;
            run(db, "DELETE FROM temp.gone")?;
            step("part");
            pace.wrote(write);
        }
        done += part as u64;
        match end {
            Some(end) => start = end,
            None => break,
        }
    }
    tell(total, total)
}

/// The tests stop the process at each of these places.
fn step(_name: &str) {
    #[cfg(test)]
    tests::step(_name);
}

#[cfg(test)]
pub(crate) mod tests;
