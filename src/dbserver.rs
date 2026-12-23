//! Backup and restore of a profile. A restore writes into the live database through SQLite and
//! never replaces the file. The host supplies all paths, so a package cannot select a live file.
use crate::common;
use crate::converter;
use crate::files::{self, Identity};
use crate::maintenance::{Lock, lock};
use crate::merge::{self, Learned, Line, Outcome, Target};
use crate::model::{self, Model};
use crate::package::{self, Manifest, Reader, Writer};
use crate::sqlite::{Connection, DbCopy};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Code {
    /// Another backup, restore, or import is active.
    Busy = 1,
    NoDatabase,
    Io,
    DiskFull,
    NotBackup,
    Damaged,
    Newer,
    Unsafe,
    TooLarge,
    /// The database belongs to a different product.
    OtherSchema,
    /// An application kept the database in use.
    DatabaseBusy,
    Sqlite,
    /// The selected file is one of the live files.
    LivePath,
    /// The upgrade needs the supplied database.
    Upgrade,
    /// The live database is damaged, or a restore would refuse it.
    LiveDatabase,
    /// Windows does not permit a change of the live database.
    ReadOnly,
}

#[derive(Debug, PartialEq)]
pub struct Failure {
    pub code: Code,
    pub detail: String,
}

pub type Result<T> = std::result::Result<T, Failure>;

pub fn fail<T>(code: Code, detail: &str) -> Result<T> {
    Err(Failure {
        code,
        detail: detail.to_string(),
    })
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        // ERROR_HANDLE_DISK_FULL, ERROR_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED
        let full = matches!(error.raw_os_error(), Some(39 | 112 | 1295));
        Self {
            code: if full { Code::DiskFull } else { Code::Io },
            detail: error.to_string(),
        }
    }
}

impl From<i32> for Failure {
    fn from(error: i32) -> Self {
        let code = match error & 255 {
            5 | 6 => Code::DatabaseBusy,
            11 | 26 => Code::Damaged,
            13 => Code::DiskFull,
            8 => Code::ReadOnly,
            _ => Code::Sqlite,
        };
        Self {
            code,
            detail: format!("SQLite {error}"),
        }
    }
}

/// The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Database = 0,
    Table,
    Settings,
    /// The automatic backup before a restore.
    Safety,
    Package,
    /// A LIME table in the database, or the learned rows `ngram`, after a merge.
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Done = 0,
    Failed,
    /// The package does not contain this file of the user. The file stays.
    Kept,
    /// The package contains a file that this version does not know.
    Ignored,
    /// The installer supplies this file. The backup does not contain it.
    Supplied,
    /// The part has no data.
    Absent,
    /// The target did not take all rows. The detail has the numbers and the reasons.
    Partial,
}

pub type Report<'a> = &'a mut dyn FnMut(Part, Status, &str, &str);

pub struct Item {
    /// `Table` or `Settings`.
    pub part: Part,
    pub role: String,
    /// The path in the package.
    pub name: String,
    pub path: PathBuf,
}

pub struct Profile {
    pub database: PathBuf,
    /// The former name of the database. It is in use only if `database` does not exist.
    pub legacy: PathBuf,
    /// The supplied database. DIME copies it at the first use.
    pub seed: PathBuf,
    /// The folder for the automatic backups before each restore.
    pub safety: PathBuf,
    /// The folder with the supplied tables.
    pub installed: PathBuf,
    /// SHA-256 values of the tables that earlier releases supplied, in lowercase.
    pub supplied: HashSet<String>,
    pub product: String,
    pub version: String,
    pub items: Vec<Item>,
}

/// The schema name of a database with the LIME tables, and the name of a database with a model only.
const SCHEMA: &str = "common";
const MODEL_SCHEMA: &str = "dime";
/// Released LIME takes each entry that ends in `lime.db`, `.db`, or `.limedb`. This name prevents that.
const DATABASE: &str = "databases/dime.sqlite";
const DATABASE_ROLE: &str = "database";
const MAX_FILE: u64 = 256 << 20;
/// The number of safety backups after a successful restore.
const SAFETY_BACKUPS: usize = 5;
const LOCK_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
const BUSY_WAIT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 10 });

/// The tests stop the process at each of these places.
fn step(_name: &str) {
    #[cfg(test)]
    tests::step(_name);
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().ok_or(Failure {
        code: Code::Io,
        detail: "path".to_string(),
    })
}

impl Profile {
    fn folder(&self) -> &Path {
        self.database.parent().unwrap_or(Path::new("."))
    }

    fn lock(&self) -> Result<Lock> {
        fs::create_dir_all(self.folder())?;
        match lock(self.folder(), LOCK_WAIT)? {
            Some(lock) => Ok(lock),
            None => fail(Code::Busy, "maintenance"),
        }
    }

    /// The database in use, or None before the first use.
    fn live(&self) -> Option<&Path> {
        [&self.database, &self.legacy]
            .into_iter()
            .find(|p| p.is_file())
            .map(PathBuf::as_path)
    }

    /// The installer supplies this content now, or an earlier release supplied it.
    fn supplied(&self, item: &Item, sha: &str) -> bool {
        if self.supplied.contains(sha) {
            return true;
        }
        let Some(name) = item.path.file_name() else {
            return false;
        };
        File::open(self.installed.join(name))
            .map_err(Failure::from)
            .and_then(|mut file| package::copy(&mut file, &mut io::sink(), MAX_FILE))
            .is_ok_and(|(_, found)| found == sha)
    }
}

/// A private temporary folder in the data folder. A marker file shows that it is in use.
struct Staging {
    path: PathBuf,
    marker: Option<File>,
}

const STAGING: &str = "staging-";
const MARKER: &str = "in-use";

/// Delete the private files of interrupted tasks. They contain words of the user. The caller holds
/// the lock. The file `keep` is the input of a restore.
fn tidy(profile: &Profile, keep: Option<Identity>) {
    for entry in fs::read_dir(profile.folder()).into_iter().flatten().flatten() {
        if !entry.file_name().to_str().is_some_and(files::is_staging) {
            continue;
        }
        // After a loss of power, the marker stays. Windows refuses the deletion only for a marker
        // that a task holds.
        let marker = fs::remove_file(entry.path().join(MARKER));
        if marker.is_ok() || marker.is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    files::sweep(&profile.safety, keep, |name| files::read_safety_name(name).is_some());
    for item in &profile.items {
        files::recover(&item.path);
    }
    let folders: HashSet<_> = profile.items.iter().filter_map(|i| i.path.parent()).collect();
    for folder in folders {
        files::sweep(folder, keep, |name| {
            profile.items.iter().any(|i| i.path.file_name().is_some_and(|n| n == name))
        });
    }
}

impl Staging {
    /// The caller holds the lock. Thus no other task creates a folder at the same time.
    fn new(folder: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!("{STAGING}{}-{id}", std::process::id()));
        fs::create_dir(&path)?;
        let mut result = Self { path, marker: None };
        // Windows deletes the marker when the process ends.
        let marker = OpenOptions::new()
            .access_mode(0x4001_0000) // GENERIC_WRITE and DELETE
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(0x0400_0000) // FILE_FLAG_DELETE_ON_CLOSE
            .open(result.path.join(MARKER))?;
        result.marker = Some(marker);
        Ok(result)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        self.marker = None;
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Copy all pages in one transaction. Try again for a limited time if a file is busy.
fn copy_database(from: &Connection, to: &mut Connection) -> Result<()> {
    let end = Instant::now() + BUSY_WAIT;
    let mut copy = DbCopy::new(from, to)?;
    loop {
        match copy.run() {
            Err(5 | 6) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(e.into()),
            Ok(()) => break,
        }
    }
    step("database-written");
    Ok(copy.finish()?)
}

/// The files of a damaged live database. While this value exists, no application can open them for
/// a change.
struct Seized(Vec<(PathBuf, File)>);

/// The additions to the name of a database file. SQLite can apply an old journal to a new
/// database, so all these files go away together.
const SIDES: [&str; 3] = ["-shm", "-wal", "-journal"];

impl Seized {
    fn new(live: &Path, staging: &Staging) -> Result<Self> {
        let database = Self::hold(live)?;
        // An application can have repaired the file after the first error. Prove the damage again.
        let proof = Connection::open(text(live)?, true).map_err(Failure::from).and_then(|source| {
            let mut copy = Connection::create(text(&staging.file("proof.db"))?)?;
            Ok(DbCopy::new(&source, &mut copy)?.run()?)
        });
        match proof {
            Err(Failure { code: Code::Damaged, .. }) => {}
            Err(e) => return Err(e),
            Ok(()) => return fail(Code::DatabaseBusy, "live database"),
        }
        let mut result = vec![(live.to_path_buf(), database)];
        for side in SIDES {
            let path = files::append(live, side);
            if path.exists() {
                let file = Self::hold(&path)?;
                result.push((path, file));
            }
        }
        Ok(Self(result))
    }

    /// Open a file only if no application can write it.
    fn hold(path: &Path) -> Result<File> {
        let end = Instant::now() + BUSY_WAIT;
        loop {
            // FILE_SHARE_READ and FILE_SHARE_DELETE. The second one permits a new name.
            match OpenOptions::new().read(true).share_mode(5).open(path) {
                Ok(file) => return Ok(file),
                Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => {
                    if Instant::now() >= end {
                        return fail(Code::DatabaseBusy, "live database");
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Move the files to the staging folder. The database is the last one, because a stop must not
    /// leave a journal without its database.
    fn move_away(&self, staging: &Staging) -> Result<Vec<(PathBuf, PathBuf)>> {
        let mut moved = Vec::new();
        for (i, (path, _)) in self.0.iter().enumerate().rev() {
            let target = staging.file(&format!("damaged-{i}"));
            if let Err(e) = files::move_new(path, &target) {
                Self::put_back(&moved);
                return Err(e.into());
            }
            moved.push((path.clone(), target));
        }
        Ok(moved)
    }

    fn put_back(moved: &[(PathBuf, PathBuf)]) {
        for (path, target) in moved.iter().rev() {
            // A journal must not come next to a different database.
            if files::move_new(target, path).is_err() {
                return;
            }
        }
    }
}

fn intact(db: &mut Connection) -> Result<bool> {
    let mut stmt = db.query(c"PRAGMA integrity_check(1)", &[])?;
    Ok(stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?) == "ok")
}

/// Copy the database of the profile. Return the schema version, or None if no database exists.
/// `exact` refuses a database that a restore refuses. The safety backup keeps it, because it is the
/// only copy. The code `LiveDatabase` means that SQLite cannot read the live database.
fn snapshot(profile: &Profile, target: &Path, exact: bool) -> Result<Option<(i32, bool)>> {
    let live = profile.live();
    match copy_live(profile, live, target, exact) {
        Err(Failure { code: Code::Damaged, detail }) if live.is_some() => fail(Code::LiveDatabase, &detail),
        result => result,
    }
}

fn copy_live(
    profile: &Profile,
    live: Option<&Path>,
    target: &Path,
    exact: bool,
) -> Result<Option<(i32, bool)>> {
    let source = match live {
        Some(path) => {
            // A connection for writes can delete the write-ahead log. Find a damaged header first.
            let probe = Connection::open(text(path)?, true)
                .and_then(|db| db.number(c"PRAGMA schema_version"));
            if let Err(e) = probe
                && matches!(e & 255, 11 | 26)
            {
                return Err(e.into());
            }
            Connection::open(text(path)?, false)?
        }
        None if profile.seed.is_file() => Connection::open(text(&profile.seed)?, true)?,
        None => return Ok(None),
    };
    source.execute(c"PRAGMA busy_timeout=1000", &[])?;
    let mut copy = Connection::create(text(target)?)?;
    copy_database(&source, &mut copy)?;
    match inspect(&mut copy) {
        Ok(version) => Ok(Some((version, true))),
        Err(e) if exact => fail(Code::Damaged, &e.detail),
        Err(_) => Ok(Some((copy.number(c"PRAGMA user_version").unwrap_or(0), false))),
    }
}

/// UTC in the form 2026-12-23T01:02:03Z.
fn now() -> String {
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

/// A new file next to its target. Drop deletes it if it did not get its final name.
struct Pending {
    path: Option<PathBuf>,
    /// Other tasks cannot delete the file while this handle is open.
    guard: Option<File>,
}

impl Pending {
    fn new(target: &Path) -> Result<(Self, File)> {
        let path = files::append(target, &format!(".{}.tmp", std::process::id()));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        // FILE_SHARE_READ and FILE_SHARE_WRITE, without FILE_SHARE_DELETE
        let guard = OpenOptions::new().read(true).share_mode(3).open(&path);
        let mut result = Self { path: Some(path), guard: None };
        result.guard = Some(guard?);
        Ok((result, file))
    }

    /// Give the file a name that no other file has.
    fn publish_new(mut self, target: impl Fn(u32) -> PathBuf, first: u32) -> io::Result<PathBuf> {
        self.guard = None;
        let Some(path) = &self.path else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let end = Instant::now() + Duration::from_secs(2);
        let mut number = first;
        loop {
            let target = target(number);
            match files::move_new(path, &target) {
                Ok(()) => {
                    self.path = None;
                    return Ok(target);
                }
                Err(_) if target.exists() => number += 1,
                Err(e) if Instant::now() < end && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn publish(mut self, target: &Path) -> io::Result<()> {
        self.guard = None;
        let Some(path) = &self.path else {
            return Ok(());
        };
        // An antivirus program or an application can hold the file for a short time.
        let end = Instant::now() + Duration::from_secs(2);
        while let Err(error) = fs::rename(path, target) {
            if Instant::now() < end && matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            // Windows can permit a new name for an open or read-only file.
            let old = files::aside(target);
            if files::move_new(target, &old).is_err() {
                return Err(error);
            }
            step("file-aside");
            if let Err(error) = fs::rename(path, target) {
                let _ = fs::rename(&old, target);
                return Err(error);
            }
            let _ = fs::remove_file(&old);
            break;
        }
        self.path = None;
        Ok(())
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.guard = None;
        if let Some(path) = &self.path {
            let _ = fs::remove_file(path);
        }
    }
}

/// A checked package without its final name.
struct Package {
    pending: Pending,
    good: bool,
    /// The package contains these files without a change.
    seized: Option<Seized>,
}

/// The caller holds the lock. `exact` is false for the safety backup. That package also keeps the
/// files of a live database that SQLite cannot read.
fn write_package(
    profile: &Profile,
    staging: &Staging,
    output: &Path,
    exact: bool,
    report: Report,
) -> Result<Package> {
    let database = staging.file("backup.db");
    let (version, good, seized) = match (snapshot(profile, &database, exact), profile.live()) {
        (Ok(Some((version, good))), _) => (version, good, None),
        (Ok(None), _) => return fail(Code::NoDatabase, "database"),
        (Err(Failure { code: Code::LiveDatabase, .. }), Some(live)) if !exact => {
            (0, false, Some(Seized::new(live, staging)?))
        }
        (Err(e), _) => return Err(e),
    };
    step("backup-copied");
    let (pending, file) = Pending::new(output)?;
    let mut writer = Writer::new(file);
    let mut files = Vec::new();
    let mut add = |name: &str, role: &str, input: &mut dyn Read| -> Result<()> {
        let (size, sha256) = writer.add(name, input, true)?;
        files.push(package::Item {
            path: name.to_string(),
            role: role.to_string(),
            size,
            sha256,
        });
        Ok(())
    };
    if let Some(Seized(files)) = &seized {
        for (path, file) in files {
            let side = SIDES.iter().find(|s| path.to_string_lossy().ends_with(**s)).unwrap_or(&"");
            add(&format!("{DATABASE}{side}"), &format!("{DATABASE_ROLE}{side}"), &mut &*file)?;
        }
    } else {
        add(DATABASE, DATABASE_ROLE, &mut File::open(&database)?)?;
    }
    let detail = if good { "" } else { "damaged" };
    report(Part::Database, Status::Done, DATABASE, detail);
    for item in &profile.items {
        // Read the file one time. The package and the comparison then use the same content.
        let mut data = Vec::new();
        match File::open(&item.path) {
            Ok(mut file) => package::copy(&mut file, &mut data, MAX_FILE)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        let (_, sha) = package::copy(&mut &data[..], &mut io::sink(), MAX_FILE)?;
        if item.part == Part::Table && profile.supplied(item, &sha) {
            report(item.part, Status::Supplied, &item.name, "");
            continue;
        }
        add(&item.name, &item.role, &mut &data[..])?;
        report(item.part, Status::Done, &item.name, "");
    }
    let common = version == common::VERSION;
    let tables = if good && common { describe_tables(&database)? } else { Vec::new() };
    let checked = if good { Some(Connection::open(text(&database)?, true)?) } else { None };
    let manifest = Manifest {
        product: profile.product.clone(),
        platform: "windows".to_string(),
        version: profile.version.clone(),
        created: now(),
        database: DATABASE.to_string(),
        schema: if common { SCHEMA } else { MODEL_SCHEMA }.to_string(),
        schema_version: version,
        ngram_schema: if common { common::NGRAM_SCHEMA } else { version },
        model: true,
        ngram_data: checked.as_ref().map_or(Ok(0), common::ngram_data)?,
        converter: checked.as_ref().map_or(Ok(String::new()), converter::identity)?,
        tables,
        files,
    };
    writer.add(package::MANIFEST, &mut &manifest.write()[..], true)?;
    writer.finish()?;
    step("backup-written");
    // Read the package again. Report success only for a package that a restore accepts.
    let Some(path) = &pending.path else {
        return fail(Code::Io, "package");
    };
    let reader = Reader::open(File::open(path)?)?;
    if Manifest::read(&reader)? != manifest {
        return fail(Code::Damaged, package::MANIFEST);
    }
    for file in &manifest.files {
        check(&reader, file, &mut io::sink())?;
    }
    drop(reader);
    step("backup-checked");
    Ok(Package { pending, good, seized })
}

/// The filled LIME tables with their version and source, in the order of their names.
fn describe_tables(path: &Path) -> Result<Vec<package::Table>> {
    let mut db = Connection::open(text(path)?, true)?;
    let mut result = Vec::new();
    let kept = common::KEPT.into_iter().chain(common::EXTRA).map(|(a, b)| if b.starts_with("lime_") { b } else { a });
    for name in common::TABLES.into_iter().chain(kept).chain(["related"]) {
        let rows = if common::exists(&db, "main", name)? { common::count(&db, &format!("SELECT count(*) FROM [{name}]"))? } else { 0 };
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

fn check(reader: &Reader, file: &package::Item, output: &mut dyn io::Write) -> Result<()> {
    let entry = reader.entries.iter().find(|e| e.name == file.path);
    let Some(entry) = entry else {
        return fail(Code::Damaged, &file.path);
    };
    if reader.extract(entry, output)? != file.sha256 {
        return fail(Code::Damaged, &file.path);
    }
    Ok(())
}

/// Write a package with the whole database, the settings, and the tables of the user.
pub fn backup(profile: &Profile, output: &Path, report: Report) -> Result<()> {
    let _lock = profile.lock()?;
    // A link in another folder can also lead to a live file.
    let mut live = [&profile.database, &profile.legacy, &profile.seed]
        .into_iter()
        .chain(profile.items.iter().map(|i| &i.path));
    let folders: HashSet<_> = [profile.folder(), &profile.safety]
        .into_iter()
        .chain(profile.items.iter().filter_map(|i| i.path.parent()))
        .collect();
    if folders.into_iter().any(|f| files::inside(output, f)) || live.any(|p| files::same(p, output)) {
        return fail(Code::LivePath, "output");
    }
    tidy(profile, None);
    files::recover(output);
    if let Some(folder) = output.parent() {
        files::sweep(folder, None, |name| {
            name.ends_with(".limedb") || output.file_name().is_some_and(|n| n == name)
        });
    }
    let staging = Staging::new(profile.folder())?;
    write_package(profile, &staging, output, true, report)?.pending.publish(output)?;
    report(Part::Package, Status::Done, &output.to_string_lossy(), "");
    Ok(())
}

/// A package that passed all checks. The live data did not change yet.
pub struct Prepared {
    profile: Profile,
    staging: Staging,
    /// The index in `profile.items` and the unpacked file.
    items: Vec<(usize, PathBuf)>,
    /// The files that the restore does not use, with a detail
    ignored: Vec<(String, &'static str)>,
    /// The learning of a LIME package. The restore then merges the package.
    learned: Option<Learned>,
    /// The selected file. A restore never deletes it.
    input: Identity,
    pub manifest: Manifest,
}

/// Each database of a package gets its own new folder. SQLite uses files next to a database, and a rollback
/// journal can contain the path of any file. Thus no other file of a package goes into these folders.
const PREPARED: &str = "package/prepared.db";
const LEARNING: &str = "learning/learning.db";
/// The first bytes of a rollback journal with content
const JOURNAL_START: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

fn unpack(reader: &Reader, file: &package::Item, path: &Path) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir(folder)?;
    }
    check(reader, file, &mut File::create_new(path)?)
}

/// Check a database from a package and upgrade an older version.
fn prepare_database(path: &Path, manifest: &Manifest, seed: &Path) -> Result<()> {
    let mut db = Connection::open(text(path)?, false)?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    // The check changes no data. The live database keeps its rollback journal.
    db.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
    let version = inspect(&mut db)?;
    if version != manifest.schema_version {
        return fail(Code::Damaged, "version");
    }
    drop(db);
    if version != common::VERSION && common::is_common_file(text(seed)?) {
        return match common::upgrade_private(text(path)?, text(seed)?) {
            Ok(_) => Ok(()),
            Err(e) if e & 255 == 13 => Err(e.into()),
            Err(_) => fail(Code::Upgrade, "database"),
        };
    }
    if version < common::NGRAM_SCHEMA {
        let model = Model::open(text(path)?, text(seed)?, false, false)?;
        if model.db.number(c"PRAGMA user_version") != Ok(common::NGRAM_SCHEMA) {
            return fail(Code::Upgrade, "database");
        }
    }
    Ok(())
}

/// Check the files of a LIME package and read their learning.
fn prepare_lime(staging: &Staging, manifest: &Manifest) -> Result<Learned> {
    let mut db = Connection::open(text(&staging.file(PREPARED))?, false)?;
    check_objects(&mut db, true)?;
    // A merge does not use these search indexes, and a damaged index must not stop it. LIME makes its own.
    let _ = db.execute(c"DROP TABLE IF EXISTS emoji_fts", &[]);
    let search = c"SELECT count(*) FROM sqlite_master WHERE name='dictionary' AND sql LIKE 'CREATE VIRTUAL%'";
    if db.number(search)? != 0 {
        let _ = db.execute(c"DROP TABLE dictionary", &[]);
    }
    check_pages(&mut db)?;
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
    let path = staging.file(LEARNING);
    let path = if path.is_file() { Some(text(&path)?) } else { None };
    if let Some(path) = path {
        let mut model = Connection::open(path, false)?;
        model.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
        if inspect(&mut model)? < common::NGRAM_SCHEMA {
            return fail(Code::OtherSchema, "learning");
        }
    }
    Ok(Learned::read(&db, path)?)
}

fn check_file(db: &mut Connection) -> Result<()> {
    check_pages(db)?;
    check_objects(db, false)
}

fn check_pages(db: &mut Connection) -> Result<()> {
    // SQL in the schema must not call functions with side effects.
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    if intact(db)? { Ok(()) } else { fail(Code::Damaged, "integrity") }
}

/// Check the encoding and the kinds of objects. SQL in a package must not run. LIME up to version 6.1.15
/// has its English words in a search index with the name `dictionary`.
fn check_objects(db: &mut Connection, lime: bool) -> Result<()> {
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

/// Check that a restore accepts this database. Return the schema version. This changes no data.
fn inspect(db: &mut Connection) -> Result<i32> {
    let objects = match check_file(db) {
        // A newer version can have other objects. Its number has priority.
        Err(e) if e.code == Code::OtherSchema => Err(e),
        result => Ok(result?),
    };
    let tables = db.number(
        c"SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('ngram','metadata')",
    )?;
    let version = db.number(c"PRAGMA user_version")?;
    let common = version == common::VERSION;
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

impl Prepared {
    /// Unpack and check a package. This function does not change the live data.
    pub fn open(profile: Profile, input: &Path) -> Result<Self> {
        let _lock = profile.lock()?;
        let file = File::open(input)?;
        let input = files::identity(&file)?;
        let reader = Reader::open(file)?;
        let manifest = match Manifest::of_released_lime(&reader)? {
            Some(manifest) => manifest,
            None => Manifest::read(&reader)?,
        };
        let lime = manifest.product == package::LIME;
        let last = match manifest.schema.as_str() {
            SCHEMA => common::VERSION,
            // The trial version writes this name for each database, also for a common database.
            MODEL_SCHEMA if !lime && manifest.schema_version == common::VERSION => common::VERSION,
            MODEL_SCHEMA if !lime => common::NGRAM_SCHEMA,
            package::LIME_SCHEMA if lime => common::VERSION,
            _ => return fail(Code::OtherSchema, "schema"),
        };
        if manifest.schema_version > last || manifest.ngram_schema > common::NGRAM_SCHEMA {
            return fail(Code::Newer, "database");
        }
        tidy(&profile, Some(input));
        let staging = Staging::new(profile.folder())?;
        let (mut items, mut ignored) = (Vec::new(), Vec::new());
        for (i, file) in manifest.files.iter().enumerate() {
            if file.path == manifest.database {
                unpack(&reader, file, &staging.file(PREPARED))?;
                continue;
            }
            if lime && file.role == package::LEARNING {
                unpack(&reader, file, &staging.file(LEARNING))?;
                continue;
            }
            if lime && file.role == package::JOURNAL {
                // SQLite must never see this file. The report says if LIME did not complete a change.
                let path = staging.file("journal");
                check(&reader, file, &mut File::create_new(&path)?)?;
                let mut start = Vec::new();
                File::open(&path)?.take(8).read_to_end(&mut start)?;
                fs::remove_file(path)?;
                ignored.push((file.path.clone(), if start == JOURNAL_START { "interrupted-change" } else { "" }));
                continue;
            }
            // The role selects the live file. The path in the package has no effect.
            let known = profile.items.iter().position(|item| item.role == file.role);
            let Some(index) = known.filter(|_| file.size <= MAX_FILE) else {
                check(&reader, file, &mut io::sink())?;
                ignored.push((file.path.clone(), ""));
                continue;
            };
            let target = staging.file(&format!("file-{i}"));
            check(&reader, file, &mut File::create_new(&target)?)?;
            items.push((index, target));
        }
        let learned = if lime {
            Some(prepare_lime(&staging, &manifest)?)
        } else {
            prepare_database(&staging.file(PREPARED), &manifest, &profile.seed)?;
            None
        };
        step("restore-prepared");
        Ok(Self {
            profile,
            staging,
            items,
            ignored,
            learned,
            input,
            manifest,
        })
    }

    /// List the content of the package without a change.
    pub fn describe(&self, report: Report) {
        let m = &self.manifest;
        report(Part::Package, Status::Done, &m.created, &format!("{} {}", m.product, m.version));
        report(Part::Database, Status::Done, &m.database, "");
        for (index, _) in &self.items {
            let item = &self.profile.items[*index];
            report(item.part, Status::Done, &item.name, "");
        }
        for (name, detail) in &self.ignored {
            report(Part::Package, Status::Ignored, name, detail);
        }
    }

    /// Write a new safety backup with the date and time in its name.
    fn write_safety(&self) -> Result<(PathBuf, Package)> {
        let profile = &self.profile;
        let folder = &profile.safety;
        fs::create_dir_all(folder)?;
        let staging = Staging::new(profile.folder())?;
        let stamp = files::stamp();
        let target = folder.join(files::safety_name(&stamp, 1));
        let mut package = write_package(profile, &staging, &target, false, &mut |_, _, _, _| ())?;
        // A deleted name must not come back, because the names show the age.
        let used = files::safety_backups(folder).into_iter().filter(|((s, _), _)| *s == stamp);
        let next = used.map(|((_, n), _)| n + 1).max().unwrap_or(1);
        let pending = std::mem::replace(&mut package.pending, Pending { path: None, guard: None });
        let path = pending.publish_new(|n| folder.join(files::safety_name(&stamp, n)), next)?;
        Ok((path, package))
    }

    /// Delete old safety backups after a successful restore.
    fn delete_old_safety(&self, current: Option<&Path>) {
        let mut all = files::safety_backups(&self.profile.safety);
        all.retain(|(_, path)| Some(path.as_path()) != current);
        let keep = SAFETY_BACKUPS - usize::from(current.is_some());
        for (_, path) in all.iter().rev().skip(keep) {
            files::remove(path, Some(self.input));
        }
    }

    /// Change the live data. An error means that the database did not change. The report contains
    /// the result for each table and each settings file.
    pub fn apply(&mut self, report: Report) -> Result<()> {
        let profile = &self.profile;
        let _lock = profile.lock()?;
        tidy(profile, Some(self.input));
        let (safety, seized) = match self.write_safety() {
            Ok((path, package)) => {
                let detail = if package.good { "" } else { "damaged" };
                report(Part::Safety, Status::Done, &path.to_string_lossy(), detail);
                (Some(path), package.seized)
            }
            // A computer without a database has no learning to keep.
            Err(Failure { code: Code::NoDatabase, .. }) => {
                report(Part::Safety, Status::Absent, "", "");
                (None, None)
            }
            Err(e) => {
                report(Part::Safety, Status::Failed, &profile.safety.to_string_lossy(), &e.detail);
                return Err(e);
            }
        };
        step("safety-written");
        match &seized {
            None if self.learned.is_some() => self.merge_database(report)?,
            // The damaged database has no learning that a merge can keep. A DIME backup can replace it.
            Some(_) if self.learned.is_some() => return fail(Code::LiveDatabase, "live database"),
            None => self.restore_database(profile.live())?,
            Some(files) => {
                let moved = files.move_away(&self.staging)?;
                step("damaged-moved");
                // The new database gets the current name, also after the damage of `Phrase.db`.
                if let Err(e) = self.restore_database(None) {
                    Seized::put_back(&moved);
                    return Err(e);
                }
            }
        }
        drop(seized);
        report(Part::Database, Status::Done, &self.manifest.database, "");
        step("database-restored");
        let mut complete = true;
        // An error in one file does not cancel the others.
        for part in [Part::Table, Part::Settings] {
            for (index, source) in &self.items {
                let item = &profile.items[*index];
                if item.part != part {
                    continue;
                }
                match replace(source, item, &profile.installed) {
                    Ok(()) => report(part, Status::Done, &item.name, ""),
                    Err(e) => {
                        complete = false;
                        report(part, Status::Failed, &item.name, &e.detail);
                    }
                }
                step(&format!("file-{}", item.role));
            }
        }
        for (index, item) in profile.items.iter().enumerate() {
            if item.part != Part::Table || self.items.iter().any(|(i, _)| *i == index) {
                continue;
            }
            let content = File::open(&item.path)
                .map_err(Failure::from)
                .and_then(|mut file| package::copy(&mut file, &mut io::sink(), MAX_FILE));
            if content.is_ok_and(|(_, sha)| !profile.supplied(item, &sha)) {
                report(item.part, Status::Kept, &item.name, "");
            }
        }
        for (name, detail) in &self.ignored {
            report(Part::Package, Status::Ignored, name, detail);
        }
        if complete {
            self.delete_old_safety(safety.as_deref());
        }
        Ok(())
    }

    /// Merge a LIME package into the live database in one transaction. The generation stays, because the
    /// learning of an open composition stays correct.
    fn merge_database(&self, report: Report) -> Result<()> {
        let (profile, Some(learned)) = (&self.profile, &self.learned) else {
            return Ok(());
        };
        let live = match profile.live() {
            Some(live) => live,
            None => {
                model::initialize(&profile.database, &profile.seed)?;
                &profile.database
            }
        };
        let end = Instant::now() + BUSY_WAIT;
        let busy = |e: &i32| matches!(e & 255, 5 | 6) && Instant::now() < end;
        loop {
            match common::upgrade_private(text(live)?, text(&profile.seed)?) {
                Err(e) if busy(&e) => std::thread::sleep(Duration::from_millis(5)),
                Err(e) if matches!(e & 255, 5 | 6 | 8 | 13) => return Err(e.into()),
                Err(_) => return fail(Code::Upgrade, "live database"),
                Ok(_) => break,
            }
        }
        let mut db = Connection::open(text(live)?, false)?;
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
        // This connection reads tables of the package.
        db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
        // Applications can read until the commit.
        db.query(c"PRAGMA cache_spill=OFF", &[])?.finish()?;
        #[cfg(test)]
        tests::limit(&db);
        merge::attach(&db, "pack", text(&self.staging.file(PREPARED))?)?;
        if let Some(path) = &learned.model {
            merge::attach(&db, "model", path)?;
        }
        let lines = loop {
            let mut lines = Vec::new();
            let result = db.write(|db| {
                let mut line = Line::new("ngram", Outcome::Merged);
                if learned.model.is_some() {
                    line = merge::merge_model(db, "model")?;
                }
                line.leave(learned.behind, "only-in-tables");
                if let Some(rows) = &learned.rows {
                    rows.write(db)?;
                }
                step("learning-merged");
                lines = vec![line];
                lines.extend(merge::merge_tables(db, Target::Dime)?);
                step("tables-merged");
                Ok(())
            });
            match result {
                Err(e) if busy(&e) => std::thread::sleep(Duration::from_millis(5)),
                result => break result.map(|_| lines)?,
            }
        };
        let counts = learned.rows.as_ref().map(|rows| rows.counts()).unwrap_or_default();
        let detail = format!(
            "phrases={} pairs={} characters={} long={} signs={}",
            counts.phrases, counts.pairs, counts.characters, counts.long, counts.signs
        );
        for line in &lines {
            let (status, word) = match line.outcome {
                Outcome::Failed => (Status::Failed, "other-columns"),
                Outcome::Ignored => (Status::Ignored, "unknown-table"),
                Outcome::Kept => (Status::Kept, "not-in-package"),
                Outcome::Missing => (Status::Absent, ""),
                _ if !line.left.is_empty() => (Status::Partial, "partial"),
                Outcome::Added => (Status::Done, "added"),
                Outcome::Merged => (Status::Done, "merged"),
                Outcome::Replaced => (Status::Done, "replaced"),
            };
            let mut text = vec![word.to_string()];
            if line.unused {
                text.push("unused".to_string());
            }
            text.extend(line.left.iter().map(|(rows, reason)| format!("{reason}={rows}")));
            if line.table == "ngram" {
                text.push(detail.clone());
            }
            report(Part::Rows, status, &line.table, text.join(" ").trim());
        }
        Ok(())
    }

    fn restore_database(&self, live: Option<&Path>) -> Result<()> {
        let path = self.staging.file(PREPARED);
        let mut staged = Connection::open(text(&path)?, false)?;
        let live = match live {
            Some(path) => path,
            None => {
                // Publish a complete first copy. This does not replace a file.
                let database = &self.profile.database;
                model::set_generation(&mut staged, unused_generation())?;
                drop(staged);
                step("first-database");
                match files::move_new(&path, database) {
                    Ok(()) => return Ok(()),
                    // DIME can make its first copy at the same time. Then write into that copy.
                    Err(_) if database.is_file() => {}
                    Err(e) => return Err(e.into()),
                }
                staged = Connection::open(text(&path)?, false)?;
                database
            }
        };
        let mut db = Connection::open(text(live)?, false)?;
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        #[cfg(test)]
        tests::limit(&db);
        let end = Instant::now() + BUSY_WAIT;
        let old = loop {
            match model::generation(&mut db) {
                Err(5 | 6) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
                // A restore can repair a damaged database. Its last number is not known.
                Err(e) if matches!(e & 255, 11 | 26) => break unused_generation(),
                result => break result?,
            }
        };
        // Only the holder of the lock changes this number, so the live database never had it.
        model::set_generation(&mut staged, old + 1)?;
        step("generation-staged");
        copy_database(&staged, &mut db)
    }
}

/// A generation from the clock, for a database without a known last generation. It is larger than
/// each number that restores and imports count from zero. The value is in seconds since 2020.
fn unused_generation() -> i32 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    time.saturating_sub(1_577_836_800).clamp(1, 1 << 30) as i32
}

/// Put a new file in the place of a live file. The live file stays complete at each moment.
fn replace(source: &Path, item: &Item, installed: &Path) -> Result<()> {
    if let Some(parent) = item.path.parent() {
        fs::create_dir_all(parent)?;
    }
    let (pending, mut file) = Pending::new(&item.path)?;
    io::copy(&mut File::open(source)?, &mut file)?;
    // DIME copies a supplied table over the table of the user if the supplied file is newer.
    let mut time = SystemTime::now();
    if let Some(name) = item.path.file_name()
        && let Ok(supplied) = fs::metadata(installed.join(name)).and_then(|m| m.modified())
    {
        time = time.max(supplied + Duration::from_secs(2));
    }
    file.set_modified(time)?;
    file.sync_all()?;
    drop(file);
    step("file-written");
    Ok(pending.publish(&item.path)?)
}

#[cfg(test)]
pub(crate) mod tests;
