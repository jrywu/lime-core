//! The change counter for the sync, see docs/DESIGN_MERGE_SYNC.md, section 4. Each change that the sync carries gives the file a new state in
//! the same transaction: a number that goes up, and a random text. So a restored or replaced file never has the state of another content.
//!
//! The state only says if a run has something to do. It never decides which data wins. A file without it gets a full merge.
use crate::common::exists;
use crate::sqlite::{Connection, Result};

/// The user data of this file changed. The caller owns the transaction. A file without `lime_core` is from an earlier version, and it has no
/// state.
pub fn changed(db: &Connection) -> Result<()> {
    let written = db.execute(
        c"INSERT INTO main.lime_core(key,value) VALUES('sync_state','1-'||lower(hex(randomblob(8))))
        ON CONFLICT(key) DO UPDATE SET value=(CAST(value AS INTEGER)%1000000000+1)||'-'||lower(hex(randomblob(8)))",
        &[],
    );
    match written {
        Err(1) if !exists(db, "main", "lime_core")? => Ok(()),
        result => result,
    }
}

/// The rows that the sync carries, as `bridge::copy_live` reads them
#[cfg(feature = "backup")]
const CARRIED: [(&str, &str); 4] = [
    ("ngram", "context,word,userscore,customorder FROM main.ngram WHERE userscore>0 OR customorder IS NOT NULL"),
    ("pair_decision", "first,second,removed,time FROM main.pair_decision"),
    ("phrase_time", "word,time FROM main.phrase_time"),
    (crate::table_decision::TABLE, "name,removed,time FROM main.table_decision"),
];

/// Do the work of a merge and tell if it changed data that the sync carries. A merge of known data changes nothing, and a new state would
/// start a sync on each device. The caller owns the transaction.
#[cfg(feature = "backup")]
pub fn changes(db: &mut Connection, work: impl FnOnce(&mut Connection) -> Result<()>) -> Result<bool> {
    use crate::common::{count, filled, run};
    for (table, rows) in CARRIED {
        run(db, &format!("DROP TABLE IF EXISTS temp.before_{table}"))?;
        if exists(db, "main", table)? {
            run(db, &format!("CREATE TEMP TABLE before_{table} AS SELECT {rows}"))?;
        }
    }
    work(db)?;
    let mut changed = false;
    for (table, rows) in CARRIED {
        let before = format!("temp.before_{table}");
        changed |= if !exists(db, "main", table)? {
            filled(db, "temp", &format!("before_{table}"))?
        } else if !exists(db, "temp", &format!("before_{table}"))? {
            count(db, &format!("SELECT EXISTS(SELECT {rows})"))? != 0
        } else {
            count(db, &format!("SELECT (SELECT count(*) FROM (SELECT {rows}))<>(SELECT count(*) FROM {before})
                OR EXISTS(SELECT {rows} EXCEPT SELECT * FROM {before})"))? != 0
        };
        run(db, &format!("DROP TABLE IF EXISTS {before}"))?;
    }
    Ok(changed)
}

/// The state of the file. None for a file that no change of this version reached.
#[cfg(feature = "backup")]
pub fn get(db: &Connection, schema: &str) -> Result<Option<String>> {
    read(db, schema, "sync_state")
}

/// What the last complete run left: the text of `bridge::Last`, and the date and the size of the common file as the program saw them. They
/// belong to this file on this device. No package has them, so a restored file starts with a full merge.
#[cfg(feature = "backup")]
const LAST: [&str; 2] = ["sync_last", "sync_seen"];

#[cfg(feature = "backup")]
pub fn last(db: &Connection) -> Result<[Option<String>; 2]> {
    Ok([read(db, "main", LAST[0])?, read(db, "main", LAST[1])?])
}

/// The run is complete. This is no change of the user data.
#[cfg(feature = "backup")]
pub fn set_last(db: &mut Connection, values: [&str; 2]) -> Result<()> {
    crate::common::run(db, "CREATE TABLE IF NOT EXISTS main.lime_core(key TEXT PRIMARY KEY, value TEXT)")?;
    for (key, value) in LAST.into_iter().zip(values) {
        let [key, value] = [key, value].map(|text| text.encode_utf16().collect::<Vec<_>>());
        db.query(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES(?,?)", &[&key, &value])?.finish()?;
    }
    Ok(())
}

/// Take the values of the last run out of a copy for a package.
#[cfg(feature = "backup")]
pub fn forget_last(db: &Connection) -> Result<()> {
    if exists(db, "main", "lime_core")? {
        crate::common::run(db, &format!("DELETE FROM main.lime_core WHERE key IN ('{}','{}')", LAST[0], LAST[1]))?;
    }
    Ok(())
}

#[cfg(feature = "backup")]
fn read(db: &Connection, schema: &str, key: &str) -> Result<Option<String>> {
    if !exists(db, schema, "lime_core")? {
        return Ok(None);
    }
    let sql = format!("SELECT value FROM {schema}.lime_core WHERE key='{key}' AND typeof(value)='text'");
    let mut stmt = db.once(&std::ffi::CString::new(sql).map_err(|_| 1)?)?;
    Ok(if stmt.next()? { Some(String::from_utf16_lossy(&stmt.text(0)?)) } else { None })
}
