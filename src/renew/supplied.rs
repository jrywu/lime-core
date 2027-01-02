//! Give a personal database the supplied input tables of 行列 and 注音.
//!
//! These tables have no data of the user, so a new version replaces all rows. The row `version` in `im` names the version
//! of the rows. During the work, the table is in `unfinished_tables`, and a program uses its own copy of the rows. Each
//! part is one short transaction. After a stop, the next call continues.
//!
//! An earlier restore can have put the tables of a LIME user into the database. Such a table does not have the version of a
//! supplier. It gets its second name from `KEPT_INPUT`, for example `lime_array`, and no row changes.
use super::{PART, PAUSE, check_seed, step};
use crate::common::{self, KEPT_INPUT, attach_read_only, run};
use crate::sqlite::{Connection, Result};
use std::path::Path;
use std::time::Duration;

/// The small and the important tables come first, so that a program can use them early.
const SUPPLIED: [&str; 10] = [
    "phonetic_symbol", "array_special", "array_shortcode", "array", "phonetic", "array40", "array_phrase", "array_ext_b",
    "array_ext_cd", "array_ext_ej",
];

/// The version of a supplied table, or `None` for a table without rows, or of a user
fn version(db: &Connection, schema: &str, table: &str) -> Result<Option<Vec<u16>>> {
    if !common::exists(db, schema, "im")? || !common::filled(db, schema, table)? {
        return Ok(None);
    }
    let start = common::supplier(table).ok_or(1)?;
    let sql = format!(
        "SELECT min(desc) FROM {schema}.im WHERE code='{table}' AND title='version'
        HAVING count(*)=1 AND min(desc GLOB '{start}*' AND desc NOT GLOB '*-lime')"
    );
    let mut stmt = db.once(&std::ffi::CString::new(sql).map_err(|_| 1)?)?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

/// The tables that need rows
fn tables(db: &Connection) -> Result<Vec<&'static str>> {
    let mut result = Vec::new();
    if !common::is_common(db)? {
        return Ok(result);
    }
    for table in SUPPLIED {
        let Some(new) = version(db, "seed", table)? else { continue };
        if common::is_removed(db, table)? {
            continue;
        }
        let ready = version(db, "main", table)?.as_ref() == Some(&new) && !common::is_unfinished(db, table)?;
        // Without a free name, the table of the user stays, and the program uses its own copy of the rows.
        if !ready && !(is_of_user(db, table)? && kept_name(db, table)?.is_none()) {
            result.push(table);
        }
    }
    Ok(result)
}

fn is_of_user(db: &Connection, table: &str) -> Result<bool> {
    Ok(KEPT_INPUT.iter().any(|k| k.0 == table)
        && !common::is_unfinished(db, table)?
        && common::filled(db, "main", table)?
        && version(db, "main", table)?.is_none()
        // Only marked rows can be left of a supplied table, see `common::remove_supplied`.
        && common::count(db, &format!("SELECT EXISTS(SELECT 1 FROM main.[{table}] WHERE 1{})", unmarked(db, table)?))? != 0)
}

fn unmarked(db: &Connection, table: &str) -> Result<&'static str> {
    Ok(if common::columns(db, "main", table, &["userversion"])?.is_empty() { "" } else { " AND userversion IS NULL" })
}

/// The free name for a table of the user
fn kept_name(db: &Connection, table: &str) -> Result<Option<&'static str>> {
    let Some((_, kept)) = KEPT_INPUT.into_iter().find(|k| k.0 == table) else { return Ok(None) };
    Ok((!common::filled(db, "main", kept)?).then_some(kept))
}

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

/// The seed has another version of a table.
pub fn needed(path: &str, seed: &str) -> Result<bool> {
    Ok(!tables(&open(path, seed, true)?)?.is_empty())
}

/// Take the tables of the seed that are missing or have another version. Return false if there is nothing to do.
/// The caller makes sure that no second maintenance task uses the database. Models can stay open.
pub fn renew(path: &str, seed: &str) -> Result<bool> {
    renew_parts(path, seed, PART, PAUSE)
}

pub(super) fn renew_parts(path: &str, seed: &str, part: usize, pause: Duration) -> Result<bool> {
    let mut db = open(path, seed, false)?;
    let work = tables(&db)?;
    if work.is_empty() {
        return Ok(false);
    }
    // Other processes can read until the commit, because no page goes to the file before it.
    db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
    common::erase_deleted(&mut db)?;
    check_seed(&mut db)?;
    for table in work {
        // The marked rows wait in this table until the new rows are complete.
        let marks = format!("main.marks_{table}");
        common::timed(&mut db, pause, |db| {
            common::save_marks(db, ("main", table), &marks, ["code", "word"]).or_else(|e| if common::exists(db, "main", table)? { Err(e) } else { Ok(()) })?;
            if is_of_user(db, table)? {
                keep(db, table, kept_name(db, table)?.ok_or(5)?)?;
            }
            if common::exists(db, "main", table)? && !common::has_columns(db, table)? {
                // An empty table of an earlier version of this program lacks a column, for example `position`.
                run(db, &format!("DROP TABLE main.[{table}]"))?;
            }
            common::create_for(db, table, false)?;
            common::mark_unfinished(db, table, true)?;
            step("supplied");
            Ok(())
        })?;
        common::fill_table(&mut db, table, part, pause)?;
        common::timed(&mut db, pause, |db| common::create_for(db, table, true))?;
        common::timed(&mut db, pause, |db| {
            common::copy_info(db, table)?;
            common::apply_marks(db, &marks, table, ["code", "word"])?;
            common::mark_unfinished(db, table, false)?;
            step("supplied-version");
            Ok(())
        })?;
    }
    let _ = common::count(&db, "PRAGMA main.wal_checkpoint(TRUNCATE)");
    Ok(true)
}

/// Give the table of a LIME user its second name.
fn keep(db: &Connection, table: &str, kept: &str) -> Result<()> {
    run(db, &format!("DROP TABLE IF EXISTS main.[{kept}]"))?;
    // SQLite does not rename an index with its table. The new table needs these names.
    for index in ["code", "code3r", "word"] {
        run(db, &format!("DROP INDEX IF EXISTS main.[{table}_idx_{index}]"))?;
    }
    run(db, &format!("ALTER TABLE main.[{table}] RENAME TO [{kept}]"))?;
    run(db, &format!("CREATE INDEX IF NOT EXISTS main.[{kept}_idx_code] ON [{kept}](code)"))?;
    run(db, &format!("DELETE FROM main.im WHERE code='{kept}'"))?;
    run(db, &format!("UPDATE main.im SET code='{kept}' WHERE code='{table}'"))
}

#[cfg(test)]
mod tests;
