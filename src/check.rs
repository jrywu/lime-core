//! Checks for the databases and the files of a package. A package is untrusted data.
use crate::common;
use crate::failure::{Code, Failure, Result, fail};
use crate::package::{self, Manifest, Reader};
use crate::sqlite::Connection;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// The schema name of a database with the LIME tables, and the name of a database with a model only.
pub const SCHEMA: &str = "common";
pub const MODEL_SCHEMA: &str = "dime";

/// Check the version numbers of a package before the work starts.
pub fn check_version(manifest: &Manifest) -> Result<()> {
    let lime = manifest.product == package::LIME;
    // The safety backup of an older DIME 2 nightly has these numbers for a file of version 106.
    if !lime && manifest.schema == MODEL_SCHEMA && manifest.schema_version == common::VERSION && manifest.ngram_schema == common::VERSION {
        return Ok(());
    }
    let last = match manifest.schema.as_str() {
        SCHEMA => common::VERSION,
        // The trial version writes this name for each database, also for a common database.
        MODEL_SCHEMA if !lime && common::is_tables(manifest.schema_version) => common::VERSION,
        MODEL_SCHEMA if !lime => common::NGRAM_SCHEMA,
        package::LIME_SCHEMA if lime => common::VERSION,
        _ => return fail(Code::OtherSchema, "schema"),
    };
    if manifest.schema_version > last || manifest.ngram_schema > common::NGRAM_SCHEMA {
        return fail(Code::Newer, "database");
    }
    Ok(())
}

pub fn text(path: &Path) -> Result<&str> {
    path.to_str().ok_or(Failure {
        code: Code::Argument,
        sqlite: 0,
        detail: "path".to_string(),
    })
}

/// UTC in the form 2026-12-23T01:02:03Z.
pub fn now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = ((seconds / 86400) as i64, seconds % 86400);
    // The civil calendar from the number of days. A year starts in March here.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

pub fn check(reader: &Reader, file: &package::Item, output: &mut dyn io::Write) -> Result<()> {
    let entry = reader.entries.iter().find(|e| e.name == file.path);
    let Some(entry) = entry else {
        return fail(Code::Damaged, &file.path);
    };
    if reader.extract(entry, output)? != file.sha256 {
        return fail(Code::Damaged, &file.path);
    }
    Ok(())
}

/// The first bytes of a rollback journal with content
#[cfg_attr(not(windows), allow(dead_code))]
pub const JOURNAL_START: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

/// Tell if SQLite can repair the private copy of a package with this rollback journal.
///
/// The end of a journal can have the name of a super-journal. SQLite then reads and deletes files with this name,
/// and it can be the name of any file. Thus a journal with such an end is refused. SQLite tests the same 8 bytes.
/// The other parts of a journal have no name. They change only pages of the database. The header has the size of
/// the repaired database, and SQLite makes the file as large as this number. A page that the interrupted change cut
/// off is in the journal, so a correct number is not larger than both files.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn safe_journal(path: &Path, database: &Path) -> Result<bool> {
    let mut file = File::open(path)?;
    let mut header = [0; 28];
    let size = file.metadata()?.len();
    if size < header.len() as u64 {
        return Ok(false);
    }
    file.read_exact(&mut header)?;
    let mut end = [0; 8];
    file.seek(SeekFrom::End(-8))?;
    file.read_exact(&mut end)?;
    let number = |at: usize| u64::from(u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]));
    // The number 0 means the page size of the database, which is at most 65,536.
    let page = if number(24) == 0 { 65_536 } else { number(24) };
    Ok(header[..8] == JOURNAL_START && end != JOURNAL_START && number(16) * page <= fs::metadata(database)?.len() + size + page)
}

pub fn unpack(reader: &Reader, file: &package::Item, path: &Path) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir(folder)?;
    }
    check(reader, file, &mut File::create_new(path)?)
}

pub fn intact(db: &mut Connection) -> Result<bool> {
    let mut stmt = db.query(c"PRAGMA integrity_check(1)", &[])?;
    Ok(stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?) == "ok")
}

pub fn check_file(db: &mut Connection) -> Result<()> {
    check_pages(db)?;
    check_objects(db, false)
}

pub fn check_pages(db: &mut Connection) -> Result<()> {
    // SQL in the schema must not call functions with side effects.
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    if intact(db)? { Ok(()) } else { fail(Code::Damaged, "integrity") }
}

/// Check the encoding and the kinds of objects. SQL in a package must not run. LIME up to version 6.1.15
/// has its English words in a search index with the name `dictionary`.
pub fn check_objects(db: &mut Connection, lime: bool) -> Result<()> {
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    let other = db.number(
        c"SELECT count(*) FROM sqlite_master WHERE type NOT IN ('table','index') OR (sql LIKE 'CREATE VIRTUAL%'
            AND NOT (name='emoji_fts' AND (sql LIKE '% USING fts4%' OR sql LIKE '% USING fts5%'))
            AND NOT (name='dictionary' AND sql LIKE '% USING fts3%'))",
    )?;
    let words = c"SELECT count(*) FROM sqlite_master WHERE name='dictionary' AND sql LIKE 'CREATE VIRTUAL%'";
    let other = other + if lime { 0 } else { db.number(words)? };
    let mut stmt = db.query(c"PRAGMA encoding", &[])?;
    if other != 0 || !stmt.next()? || String::from_utf16_lossy(&stmt.text(0)?) != "UTF-8" {
        return fail(Code::OtherSchema, "tables");
    }
    Ok(())
}

/// Prepare the private copy of a package for a merge. A merge does not use the search indexes, and a damaged
/// index must not stop it. LIME makes its own.
pub fn check_for_merge(db: &mut Connection) -> Result<()> {
    check_objects(db, true)?;
    let _ = db.execute(c"DROP TABLE IF EXISTS emoji_fts", &[]);
    let search = c"SELECT count(*) FROM sqlite_master WHERE name='dictionary' AND sql LIKE 'CREATE VIRTUAL%'";
    if db.number(search)? != 0 {
        let _ = db.execute(c"DROP TABLE dictionary", &[]);
    }
    check_pages(db)
}

/// Check that a restore accepts this database. Return the schema version. This changes no data.
pub fn inspect(db: &mut Connection) -> Result<i32> {
    let objects = match check_file(db) {
        // A newer version can have other objects. Its number has priority.
        Err(e) if e.code == Code::OtherSchema => Err(e),
        result => Ok(result?),
    };
    let tables = db.number(
        c"SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('ngram','metadata')",
    )?;
    let version = db.number(c"PRAGMA user_version")?;
    let common = common::is_tables(version);
    if version > common::NGRAM_SCHEMA && !common || common && common::ngram_schema(db)? > common::NGRAM_SCHEMA {
        return fail(Code::Newer, "database");
    }
    objects?;
    if tables != 2 || version < 1 || common && !common::is_common(db)? {
        return fail(Code::OtherSchema, "tables");
    }
    let columns = db
        .query(c"SELECT context,word,basescore,userscore,customorder FROM ngram LIMIT 0", &[])
        .and_then(|mut s| s.finish());
    let keys = db.query(c"SELECT key,value FROM metadata LIMIT 0", &[]).and_then(|mut s| s.finish());
    if columns.is_err() || keys.is_err() {
        return fail(Code::OtherSchema, "columns");
    }
    Ok(version)
}

/// The filled LIME tables with their version and source, in the order of their names.
pub fn describe_tables(path: &Path) -> Result<Vec<package::Table>> {
    let mut db = Connection::open(text(path)?, true)?;
    let mut result = Vec::new();
    let kept = common::KEPT.into_iter().map(|(_, kept)| kept).chain(common::EXTRA);
    for name in common::TABLES.into_iter().chain(kept).chain(["related"]) {
        let rows = if common::exists(&db, "main", name)? { common::count(&db, &format!("SELECT count(*) FROM [{name}] WHERE 1{}", common::live(&db, "main", name)?))? } else { 0 };
        if rows == 0 {
            continue;
        }
        let mut info = |title: &str| -> Result<String> {
            let [name, title] = [name, title].map(|s| s.encode_utf16().collect::<Vec<_>>());
            let mut stmt = db.query(c"SELECT coalesce(desc,'') FROM im WHERE code=? AND title=?", &[&name, &title])?;
            Ok(if stmt.next()? { String::from_utf16_lossy(&stmt.text(0)?) } else { String::new() })
        };
        let (version, source) = (info("version")?, info("source")?);
        result.push(package::Table { name: name.to_string(), rows, version, source });
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}
