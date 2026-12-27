//! The common file of several devices for the daily sync. docs/DESIGN_MERGE_SYNC.md, sections 3, 4, and 6, has the rules.
//!
//! It has only what the user taught the program: the rows of `ngram` with a use or with an order or a mark of the user, and the decisions with
//! their time, also about the installed and removed input methods. It has no supplied row, no `basescore`, no input table and no setting. So programs with different models and tables can use
//! the same file.
//!
//! A device never exports only its own data: the new file is a copy of the old one plus the data of this device. So the data of a later version
//! stays for the others, and a new or empty device cannot take anything away.
use crate::check::{self, text};
use crate::common::{self, count, exists, run};
use crate::failure::{Code, Result, fail};
use crate::lime_files::{Folder, open, open_live, publish};
use crate::merge::{self, Lines};
use crate::package::{Item, MANIFEST, Reader, Writer};
use crate::progress::{Phase, tell};
use crate::sqlite::Connection;
use crate::sync_state;
use crate::table_decision::{self, Side};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The format of the common file. It has its own number, so a new version of `lime.db` or of the backup does not stop an older program. A new
/// table, column, file or field needs no new number, because a writer keeps what it does not know. Only a change that an older program would
/// damage needs one.
const FORMAT: u64 = 1;
/// A backup has another word here, so no function takes the one for the other.
const KIND: &str = "learned-sync";
const DATABASE: &str = "learned.db";
const TABLES: [&str; 4] = [
    "CREATE TABLE ngram(context TEXT NOT NULL, word TEXT NOT NULL, userscore INTEGER NOT NULL DEFAULT 0, customorder INTEGER,
        PRIMARY KEY(context,word)) WITHOUT ROWID",
    "CREATE TABLE pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL,
        PRIMARY KEY(first, second)) WITHOUT ROWID",
    "CREATE TABLE phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)",
    "CREATE TABLE table_decision(name TEXT PRIMARY KEY, removed INTEGER NOT NULL, time INTEGER NOT NULL) WITHOUT ROWID",
];

/// What a run must do. The numbers are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Merge the common file, and then write what it lacks.
    Full = 0,
    /// Only this device has something new, so it only writes.
    Write = 1,
    /// Nothing is new.
    Stop = 2,
    /// Give the file. The date and the size do not decide.
    Read = 3,
}

impl Step {
    /// The step that a host can give for a write
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Full, Self::Write].into_iter().find(|step| *step as i32 == number)
    }
}

/// The state after the last complete run, as a text. It only saves work. A missing or another text gives a full run.
#[derive(Clone, Debug, PartialEq)]
struct Last {
    /// The random name of the common file
    id: String,
    /// The state of the database, see `sync_state`
    state: String,
    /// The time of the last full run
    since: i32,
}

/// The time between two full runs. A file with an old name and other content is right again after it.
const LONGEST: i32 = 7 * 24 * 3600;
/// The state of a database that no change of this version reached
const NO_STATE: &str = "-";

/// A part of the text of `Last`. A file from another program can have any text there.
fn is_word(text: &str) -> bool {
    (1..=40).contains(&text.len()) && text.bytes().all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
}

fn state(db: &Connection, schema: &str) -> Result<String> {
    Ok(sync_state::get(db, schema)?.filter(|state| is_word(state)).unwrap_or(NO_STATE.into()))
}

impl Last {
    fn read(text: &str) -> Option<Self> {
        let parts: Vec<_> = text.split(' ').collect();
        // After an update of lime-core, the first run is a full one.
        let ["1", version, id, state, since] = parts[..] else { return None };
        let last = Self { id: id.into(), state: state.into(), since: since.parse().ok()? };
        (version == crate::version::lime_core_version().to_string() && is_word(id) && is_word(state)).then_some(last)
    }

    fn write(&self) -> String {
        format!("1 {} {} {} {}", crate::version::lime_core_version(), self.id, self.state, self.since)
    }
}

/// Find out what a run must do, and give the text for `done` if the run stops here. `bridge` is None before the program reads the file. `seen`
/// has the date and the size of the file as the program sees them without a download, or an empty text.
pub fn check(database: &Path, bridge: Option<&Path>, seen: &str) -> Result<(Step, String)> {
    // An unreadable file or a file of a later version is an error for each step.
    let id = bridge.map(Bridge::read).transpose()?.map(|bridge| bridge.id);
    let db = Connection::open(text(database)?, true)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    let [last, last_seen] = sync_state::last(&db)?;
    let now = common::clock();
    let known = last.and_then(|text| Last::read(&text)).filter(|last| (0..LONGEST).contains(&now.saturating_sub(last.since)));
    let Some(last) = known else { return Ok((Step::Full, String::new())) };
    let state = state(&db, "main")?;
    let step = match id {
        Some(id) if id != last.id => Step::Full,
        // The state is missing or not readable.
        _ if state == NO_STATE && last.state != NO_STATE => Step::Full,
        Some(_) if state == last.state => Step::Stop,
        Some(_) => Step::Write,
        None if state == last.state && !seen.is_empty() && last_seen.as_deref() == Some(seen) => Step::Stop,
        None => Step::Read,
    };
    Ok((step, last.write()))
}

/// The run is complete: the common file is at its place. `last` is the text of `write` or `check`.
pub fn done(database: &Path, last: &str, seen: &str) -> Result<()> {
    if Last::read(last).is_none() || seen.len() > 1000 {
        return fail(Code::Argument, "last");
    }
    let mut db = open_live(database)?;
    if sync_state::last(&db)? != [Some(last.to_string()), Some(seen.to_string())] {
        db.write(|db| sync_state::set_last(db, [last, seen]))?;
    }
    Ok(db.close()?)
}

/// Merge the common file into the live database, in one transaction. If the file has nothing new, no row and no state changes.
pub fn merge(database: &Path, bridge: &Path, folder: &Folder) -> Result<Lines> {
    let pack = folder.file("learned.db");
    Bridge::read(bridge)?.database(&pack)?;
    let mut db = open_live(database)?;
    if !exists(&db, "main", "ngram")? {
        return fail(Code::OtherSchema, "ngram");
    }
    let lines = merge::merge_learned(&mut db, text(&pack)?, Side::program())?.0;
    db.close()?;
    Ok(lines)
}

/// What the common file got from this device
pub struct Written {
    /// False: the old file has all data of this device, so there is no new file.
    pub changed: bool,
    /// The text for `done`
    pub last: String,
    pub lines: Lines,
}

/// Write the new common file. `bridge` is a private copy of the old one, or None for the first file. `output` must not exist. After an error,
/// or if nothing is new, there is no output.
pub fn write(database: &Path, bridge: Option<&Path>, step: Step, output: &Path, folder: &Folder) -> Result<Written> {
    if output.symlink_metadata().is_ok() {
        return Err(std::io::Error::from(ErrorKind::AlreadyExists).into());
    }
    let (own, base, before) = (folder.file("own.db"), folder.file("base.db"), folder.file("before.db"));
    let old = bridge.map(Bridge::read).transpose()?;
    let (state, since) = take_own(database, step, &own)?;
    match &old {
        Some(old) => old.database(&base)?,
        None => create(&base)?.close()?,
    }
    fs::copy(&base, &before)?;
    let mut db = open(&base)?;
    common::erase_deleted(&mut db)?;
    let (lines, _) = merge::merge_learned(&mut db, text(&own)?, Side::File)?;
    db.close()?;
    let mut last = Last { id: String::new(), state, since };
    let changed = match &old {
        Some(old) if is_word(&old.id) && !differs(&base, &before)? => {
            last.id = old.id.clone();
            false
        }
        _ => {
            last.id = new_id()?;
            old.unwrap_or_default().write(&last.id, &base, output, folder)?;
            true
        }
    };
    Ok(Written { changed, last: last.write(), lines })
}

/// Copy the learned data of the attached database `live`. Return its state.
fn copy_live(db: &Connection) -> Result<String> {
    if !exists(db, "live", "ngram")? {
        return fail(Code::OtherSchema, "ngram");
    }
    let state = state(db, "live")?;
    run(
        db,
        "INSERT INTO main.ngram(context,word,userscore,customorder) SELECT context,word,userscore,customorder FROM live.ngram
        WHERE (userscore>0 OR customorder IS NOT NULL) AND context IS NOT NULL AND word IS NOT NULL AND userscore IS NOT NULL",
    )?;
    for (table, columns) in [("pair_decision", "first,second,removed,time"), ("phrase_time", "word,time"), (table_decision::TABLE, "name,removed,time")] {
        if exists(db, "live", table)? {
            run(db, &format!("INSERT INTO main.{table}({columns}) SELECT {columns} FROM live.{table}"))?;
        }
    }
    Ok(state)
}

/// Copy the learned data of this device into a private file, from one moment. Return the state of this moment and the time of the last full
/// run. A word that the user learns after it has another state, and the next run takes it.
fn take_own(database: &Path, step: Step, own: &Path) -> Result<(String, i32)> {
    // This check is not in the transaction. The version of a file never changes back.
    open_live(database)?.close()?;
    let mut db = create(own)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    common::attach_read_only(&db, "live", text(database)?)?;
    let mut since = common::clock();
    let mut state = Ok(String::new());
    db.write(|db| {
        state = copy_live(db);
        Ok(())
    })?;
    let state = state?;
    db.close()?;
    // Only a full run starts the time again.
    if step == Step::Write {
        let [last, _] = sync_state::last(&Connection::open(text(database)?, true)?)?;
        since = last.and_then(|text| Last::read(&text)).map_or(0, |last| last.since);
    }
    Ok((state, since))
}

fn create(path: &Path) -> Result<Connection> {
    let mut db = Connection::create(text(path)?)?;
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    db.write(|db| TABLES.iter().try_for_each(|table| run(db, table)))?;
    Ok(db)
}

/// A new random name, from the random numbers of SQLite. It says nothing about the content.
fn new_id() -> Result<String> {
    let db = Connection::open(":memory:", false)?;
    let mut stmt = db.once(c"SELECT lower(hex(randomblob(16)))")?;
    Ok(if stmt.next()? { String::from_utf16_lossy(&stmt.text(0)?) } else { String::new() })
}

/// Is a row of one database not in the other one? An old file of a trial version has no `table_decision`. The merge makes it only for a row.
fn differs(new: &Path, old: &Path) -> Result<bool> {
    let db = open(new)?;
    common::attach_read_only(&db, "old", text(old)?)?;
    for table in ["ngram", "pair_decision", "phrase_time", table_decision::TABLE] {
        if !exists(&db, "old", table)? {
            if common::filled(&db, "main", table)? {
                return Ok(true);
            }
            continue;
        }
        let number = |schema: &str| count(&db, &format!("SELECT count(*) FROM {schema}.{table}"));
        let new = format!("SELECT EXISTS(SELECT * FROM main.{table} EXCEPT SELECT * FROM old.{table})");
        if number("main")? != number("old")? || count(&db, &new)? != 0 {
            return Ok(true);
        }
    }
    db.close()?;
    Ok(false)
}

/// A common file. The manifest has the format, the random name and the list of the files, and nothing about the devices or the content.
#[derive(Default)]
struct Bridge {
    reader: Option<Reader>,
    /// The complete manifest. It can have fields of a later version.
    manifest: Map<String, Value>,
    id: String,
    files: Vec<Item>,
}

impl Bridge {
    /// Read the list of the files and the random name. The data of the files stays packed.
    fn read(path: &Path) -> Result<Self> {
        let reader = Reader::open(File::open(path)?)?;
        let Some(entry) = reader.entries.iter().find(|entry| entry.name == MANIFEST) else { return fail(Code::NotBackup, MANIFEST) };
        if entry.size > 1 << 20 {
            return fail(Code::TooLarge, MANIFEST);
        }
        let mut data = Vec::new();
        reader.extract(entry, &mut data)?;
        let Ok(Value::Object(manifest)) = serde_json::from_slice(&data) else { return fail(Code::Damaged, MANIFEST) };
        let value = |name: &str| manifest.get(name).unwrap_or(&Value::Null);
        if value("kind").as_str() != Some(KIND) {
            return fail(Code::NotBackup, "kind");
        }
        match value("format").as_u64() {
            Some(FORMAT) => {}
            Some(format) if format > FORMAT => return fail(Code::Newer, "format"),
            _ => return fail(Code::Damaged, "format"),
        }
        let mut files = Vec::new();
        for file in value("files").as_array().map_or(&[][..], Vec::as_slice) {
            let text = |name: &str| file[name].as_str().unwrap_or("").to_string();
            files.push(Item { path: text("path"), role: String::new(), size: file["size"].as_u64().unwrap_or(u64::MAX), sha256: text("sha256") });
        }
        // The list and the ZIP file must have the same files.
        let listed: HashSet<_> = files.iter().map(|file| (file.path.as_str(), file.size)).collect();
        let packed = reader.entries.iter().filter(|entry| entry.name != MANIFEST).map(|entry| (entry.name.as_str(), entry.size)).collect();
        if listed != packed || listed.len() != files.len() || !files.iter().any(|file| file.path == DATABASE) {
            return fail(Code::Damaged, MANIFEST);
        }
        let id = value("id").as_str().unwrap_or("").to_string();
        Ok(Self { reader: Some(reader), manifest, id, files })
    }

    fn unpack(&self, name: &str, path: &Path) -> Result<()> {
        let file = self.files.iter().find(|file| file.path == name);
        let (Some(reader), Some(file)) = (&self.reader, file) else { return fail(Code::Damaged, name) };
        check::check(reader, file, &mut File::create_new(path)?)
    }

    /// Unpack and check the database. The file is untrusted.
    fn database(&self, path: &Path) -> Result<()> {
        tell(Phase::Package, 0, self.files.iter().map(|file| file.size).sum())?;
        self.unpack(DATABASE, path)?;
        let mut db = Connection::open(text(path)?, false)?;
        db.watch();
        check::check_file(&mut db)?;
        db.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
        for (table, columns) in [
            ("ngram", &["context", "word", "userscore", "customorder"][..]),
            ("pair_decision", &["first", "second", "removed", "time"]),
            ("phrase_time", &["word", "time"]),
            (table_decision::TABLE, &["name", "removed", "time"]),
        ] {
            // A trial version wrote a file without it.
            if table == table_decision::TABLE && !exists(&db, "main", table)? {
                continue;
            }
            if common::columns(&db, "main", table, columns)?.len() != columns.len() {
                return fail(Code::Damaged, table);
            }
        }
        Ok(db.close()?)
    }

    /// Write a new file with this database. Each other file and each field of the old one stays.
    fn write(self, id: &str, database: &Path, output: &Path, folder: &Folder) -> Result<()> {
        let mut inputs = vec![(DATABASE.to_string(), database.to_path_buf())];
        for (i, file) in self.files.iter().enumerate().filter(|(_, file)| file.path != DATABASE) {
            let path = folder.file(&format!("file-{i}"));
            self.unpack(&file.path, &path)?;
            inputs.push((file.path.clone(), path));
        }
        let ready: PathBuf = folder.file("ready.limesync");
        let file = File::options().read(true).write(true).create_new(true).open(&ready)?;
        let mut writer = Writer::new(file.try_clone()?);
        let mut files = Vec::new();
        for (name, path) in inputs {
            let (size, sha256) = writer.add(&name, &mut File::open(path)?, true)?;
            // A file can have fields of a later version too.
            let old = self.manifest.get("files").and_then(Value::as_array).into_iter().flatten().find(|file| file["path"] == name.as_str());
            let mut item = old.cloned().unwrap_or_else(|| json!({}));
            (item["path"], item["size"], item["sha256"]) = (name.into(), size.into(), sha256.into());
            files.push(item);
        }
        let mut manifest = self.manifest;
        for (name, value) in [("format", FORMAT.into()), ("kind", KIND.into()), ("id", id.into()), ("files", files.into())] {
            manifest.insert(name.into(), value);
        }
        let data = serde_json::to_vec_pretty(&Value::Object(manifest)).unwrap_or_default();
        writer.add(MANIFEST, &mut &data[..], true)?;
        writer.finish()?;
        // Read the file again before it gets its name.
        let check = Self::read(&ready)?;
        check.files.iter().enumerate().try_for_each(|(i, file)| check.unpack(&file.path, &folder.file(&format!("check-{i}"))))?;
        drop(check);
        file.sync_all()?;
        drop(file);
        Ok(publish(&ready, output)?)
    }
}

#[cfg(test)]
mod tests;
