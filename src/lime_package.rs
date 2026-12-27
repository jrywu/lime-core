//! The files of a LIME package in the private folder of a task. DIME and LIME read each package of LIME with these functions.
//!
//! LIME 6 writes no manifest, and its package can have a filled rollback journal. The test versions of LIME 7 wrote the learning into a
//! second database. A package of LIME 7 has one database.
use crate::check::{self, JOURNAL_START, check_for_merge, inspect, safe_journal, text};
use crate::common;
use crate::failure::{Code, Result, fail};
use crate::merge::Learned;
use crate::own_folder::OwnFolder;
use crate::package::{self, Item, Manifest, Reader};
use crate::sqlite::Connection;
use std::fs::{self, File};
use std::io::Read;

/// Each database of a package gets its own new folder. SQLite uses files next to a database, and a rollback
/// journal can contain the path of any file. Thus the only other file of a package that goes into these folders
/// is a rollback journal without such a path.
pub const PREPARED: &str = "package/prepared.db";
pub const LEARNING: &str = "learning/learning.db";
/// The details for a rollback journal with content: SQLite used it to repair the copy of the package, or it did not
/// get the journal.
pub const REPAIRED: &str = "repaired";
pub const INTERRUPTED: &str = "interrupted-change";

/// The rollback journal of a package before the check
pub const JOURNAL: &str = "journal";

/// Give the rollback journal to SQLite if it is safe, or delete it. Return the detail for the report.
fn give_journal(folder: &OwnFolder) -> Result<&'static str> {
    let path = folder.file(JOURNAL);
    let mut start = Vec::new();
    File::open(&path)?.take(8).read_to_end(&mut start)?;
    if safe_journal(&path, &folder.file(PREPARED))? {
        fs::rename(&path, folder.file(&format!("{PREPARED}-journal")))?;
        return Ok(REPAIRED);
    }
    fs::remove_file(path)?;
    // A journal without content belongs to a complete database.
    Ok(if start == JOURNAL_START { INTERRUPTED } else { "" })
}

/// Check the files of a LIME package and read their learning.
fn prepare(folder: &OwnFolder, manifest: &Manifest) -> Result<Learned> {
    let mut db = Connection::open(text(&folder.file(PREPARED))?, false)?;
    db.watch();
    check_for_merge(&mut db)?;
    db.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
    let version = db.number(c"PRAGMA user_version")?;
    if version > common::VERSION {
        return fail(Code::Newer, "database");
    }
    // A package of released LIME has no version outside the database.
    if manifest.schema != package::LIME_SCHEMA && version != manifest.schema_version {
        return fail(Code::Damaged, "version");
    }
    let mut known = 0;
    for table in common::TABLES.into_iter().chain(["related"]) {
        known += i32::from(common::exists(&db, "main", table)?);
    }
    if known == 0 {
        return fail(Code::OtherSchema, "tables");
    }
    // The learning can be in the same database.
    if common::ngram_schema(&db)? > common::NGRAM_SCHEMA {
        return fail(Code::Newer, "learning");
    }
    let path = folder.file(LEARNING);
    let path = if path.is_file() { Some(text(&path)?) } else { None };
    if let Some(path) = path {
        let mut model = Connection::open(path, false)?;
        model.watch();
        model.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
        if inspect(&mut model)? < common::NGRAM_SCHEMA {
            return fail(Code::OtherSchema, "learning");
        }
    }
    Ok(Learned::read(&mut db, path)?)
}

/// Unpack a file of a package of LIME into the private folder. Return false for a file without data of a database.
pub fn unpack(reader: &Reader, file: &Item, folder: &OwnFolder) -> Result<bool> {
    match file.role.as_str() {
        package::LEARNING => check::unpack(reader, file, &folder.file(LEARNING))?,
        // SQLite sees this file only after a check. The report says if LIME did not complete a change.
        package::JOURNAL => check::check(reader, file, &mut File::create_new(folder.file(JOURNAL))?)?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// Check the unpacked files and read their learning. If the package has a journal, the result also has its name and the detail for the
/// report.
pub fn read(folder: &OwnFolder, manifest: &Manifest) -> Result<(Learned, Option<(String, &'static str)>)> {
    let journal = match manifest.files.iter().find(|file| file.role == package::JOURNAL) {
        Some(file) => Some((file.path.clone(), give_journal(folder)?)),
        None => None,
    };
    let learned = prepare(folder, manifest).map_err(|mut e| {
        // Without this text, the user cannot see that LIME did not complete a change.
        if let Some((name, detail)) = journal.as_ref().filter(|journal| !journal.1.is_empty()) {
            e.detail = format!("{} {name} {detail}", e.detail);
        }
        e
    })?;
    Ok((learned, journal))
}
