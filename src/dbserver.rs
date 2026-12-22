//! Backup and restore of a profile. A restore writes into the live database through SQLite and
//! never replaces the file. The host supplies all paths, so a package cannot select a live file.
use crate::maintenance::{Lock, lock};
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
    /// The place of the automatic backup before a restore.
    pub safety: PathBuf,
    /// The folder with the supplied tables.
    pub installed: PathBuf,
    /// SHA-256 values of the tables that earlier releases supplied, in lowercase.
    pub supplied: HashSet<String>,
    pub product: String,
    pub version: String,
    pub items: Vec<Item>,
}

const SCHEMA: &str = "dime";
const SCHEMA_VERSION: i32 = 3;
const DATABASE: &str = "databases/dime.db";
const DATABASE_ROLE: &str = "database";
const MAX_FILE: u64 = 256 << 20;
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

impl Staging {
    /// The caller holds the lock. Thus no other task creates a folder at the same time.
    fn new(folder: &Path) -> Result<Self> {
        // An interrupted task leaves its folder. It contains words of the user.
        for entry in fs::read_dir(folder)?.flatten() {
            let old = entry.file_name().to_string_lossy().starts_with(STAGING);
            if old && !entry.path().join("in-use").exists() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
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
            .open(result.path.join("in-use"))?;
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

fn intact(db: &mut Connection) -> Result<bool> {
    let mut stmt = db.query(c"PRAGMA integrity_check(1)", &[])?;
    Ok(stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?) == "ok")
}

/// Copy the database of the profile. Return the schema version, or None if no database exists.
/// `exact` refuses a damaged database. The safety backup keeps it, because it is the only copy.
fn snapshot(profile: &Profile, target: &Path, exact: bool) -> Result<Option<(i32, bool)>> {
    let source = match profile.live() {
        Some(path) => Connection::open(text(path)?, false)?,
        None if profile.seed.is_file() => Connection::open(text(&profile.seed)?, true)?,
        None => return Ok(None),
    };
    source.execute(c"PRAGMA busy_timeout=1000", &[])?;
    let mut copy = Connection::create(text(target)?)?;
    copy_database(&source, &mut copy)?;
    let good = intact(&mut copy).unwrap_or(false);
    if exact && !good {
        return fail(Code::Damaged, "live database");
    }
    Ok(Some((copy.number(c"PRAGMA user_version").unwrap_or(0), good)))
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
struct Pending(Option<PathBuf>);

impl Pending {
    fn new(target: &Path) -> Result<(Self, File)> {
        let mut name = target.as_os_str().to_owned();
        name.push(format!(".{}.tmp", std::process::id()));
        let path = PathBuf::from(name);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        Ok((Self(Some(path)), file))
    }

    fn publish(mut self, target: &Path) -> io::Result<()> {
        let Some(path) = &self.0 else {
            return Ok(());
        };
        // An antivirus program or an application can hold the file for a short time.
        let end = Instant::now() + Duration::from_secs(2);
        while let Err(error) = fs::rename(path, target) {
            if Instant::now() < end && matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            // Windows can permit a new name for an open file. The old file goes away later.
            let old = aside(target);
            if fs::rename(target, &old).is_err() {
                return Err(error);
            }
            if let Err(error) = fs::rename(path, target) {
                let _ = fs::rename(&old, target);
                return Err(error);
            }
            let _ = fs::remove_file(&old);
        }
        self.0 = None;
        Ok(())
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

fn aside(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(".old");
    PathBuf::from(name)
}

/// The caller holds the lock. `exact` is false for the safety backup.
fn write_package(
    profile: &Profile,
    staging: &Staging,
    output: &Path,
    exact: bool,
    report: Report,
) -> Result<()> {
    let database = staging.file("backup.db");
    let Some((version, good)) = snapshot(profile, &database, exact)? else {
        return fail(Code::NoDatabase, "database");
    };
    step("backup-copied");
    let (pending, file) = Pending::new(output)?;
    let mut writer = Writer::new(file);
    let mut files = Vec::new();
    let mut add = |name: &str, role: &str, input: &mut dyn Read| -> Result<()> {
        let (size, sha256) = writer.add(name, input)?;
        files.push(package::Item {
            path: name.to_string(),
            role: role.to_string(),
            size,
            sha256,
        });
        Ok(())
    };
    add(DATABASE, DATABASE_ROLE, &mut File::open(&database)?)?;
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
    let manifest = Manifest {
        product: profile.product.clone(),
        platform: "windows".to_string(),
        version: profile.version.clone(),
        created: now(),
        database: DATABASE.to_string(),
        schema: SCHEMA.to_string(),
        schema_version: version,
        files,
    };
    writer.add(package::MANIFEST, &mut &manifest.write()[..])?;
    writer.finish()?;
    step("backup-written");
    // Read the package again. Report success only for a package that a restore accepts.
    let Some(path) = &pending.0 else {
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
    pending.publish(output)?;
    Ok(())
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
    let same = |path: &Path| {
        let full = |p: &Path| std::path::absolute(p).map(|p| p.as_os_str().to_ascii_lowercase());
        matches!((full(path), full(output)), (Ok(a), Ok(b)) if a == b)
    };
    let mut live = [&profile.database, &profile.legacy, &profile.seed]
        .into_iter()
        .chain(profile.items.iter().map(|i| &i.path));
    if live.any(|p| same(p)) {
        return fail(Code::LivePath, "output");
    }
    let staging = Staging::new(profile.folder())?;
    write_package(profile, &staging, output, true, report)?;
    report(Part::Package, Status::Done, &output.to_string_lossy(), "");
    Ok(())
}

/// A package that passed all checks. The live data did not change yet.
pub struct Prepared {
    profile: Profile,
    staging: Staging,
    /// The index in `profile.items` and the unpacked file.
    items: Vec<(usize, PathBuf)>,
    ignored: Vec<String>,
    pub manifest: Manifest,
}

const PREPARED: &str = "prepared.db";

/// Check a database from a package and upgrade an older version.
fn prepare_database(path: &Path, manifest: &Manifest, seed: &Path) -> Result<()> {
    let mut db = Connection::open(text(path)?, false)?;
    // SQL in the schema of a package must not call functions with side effects.
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    // The check changes no data. The live database keeps its rollback journal.
    db.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
    if !intact(&mut db)? {
        return fail(Code::Damaged, "integrity");
    }
    let other = db.number(
        c"SELECT count(*) FROM sqlite_master WHERE type NOT IN ('table','index') OR sql LIKE 'CREATE VIRTUAL%'",
    )?;
    let utf8 = {
        let mut stmt = db.query(c"PRAGMA encoding", &[])?;
        stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?) == "UTF-8"
    };
    let tables = db.number(
        c"SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('ngram','metadata')",
    )?;
    let version = db.number(c"PRAGMA user_version")?;
    if version > SCHEMA_VERSION {
        return fail(Code::Newer, "database");
    }
    if other != 0 || !utf8 || tables != 2 || version < 1 {
        return fail(Code::OtherSchema, "tables");
    }
    if version != manifest.schema_version {
        return fail(Code::Damaged, "version");
    }
    let columns = db
        .query(c"SELECT context,word,basescore,userscore,customorder FROM ngram LIMIT 0", &[])
        .and_then(|mut s| s.finish());
    let keys = db.query(c"SELECT key,value FROM metadata LIMIT 0", &[]).and_then(|mut s| s.finish());
    if columns.is_err() || keys.is_err() {
        return fail(Code::OtherSchema, "columns");
    }
    drop(db);
    if version < SCHEMA_VERSION {
        let model = Model::open(text(path)?, text(seed)?, false, false)?;
        if model.db.number(c"PRAGMA user_version") != Ok(SCHEMA_VERSION) {
            return fail(Code::Upgrade, "database");
        }
    }
    Ok(())
}

impl Prepared {
    /// Unpack and check a package. This function does not change the live data.
    pub fn open(profile: Profile, input: &Path) -> Result<Self> {
        let _lock = profile.lock()?;
        let reader = Reader::open(File::open(input)?)?;
        let manifest = Manifest::read(&reader)?;
        if manifest.schema != SCHEMA {
            return fail(Code::OtherSchema, "schema");
        }
        if manifest.schema_version > SCHEMA_VERSION {
            return fail(Code::Newer, "database");
        }
        let staging = Staging::new(profile.folder())?;
        let (mut items, mut ignored) = (Vec::new(), Vec::new());
        for (i, file) in manifest.files.iter().enumerate() {
            if file.path == manifest.database {
                check(&reader, file, &mut File::create_new(staging.file(PREPARED))?)?;
                continue;
            }
            // The role selects the live file. The path in the package has no effect.
            let known = profile.items.iter().position(|item| item.role == file.role);
            let Some(index) = known.filter(|_| file.size <= MAX_FILE) else {
                check(&reader, file, &mut io::sink())?;
                ignored.push(file.path.clone());
                continue;
            };
            let target = staging.file(&format!("file-{i}"));
            check(&reader, file, &mut File::create_new(&target)?)?;
            items.push((index, target));
        }
        prepare_database(&staging.file(PREPARED), &manifest, &profile.seed)?;
        step("restore-prepared");
        Ok(Self {
            profile,
            staging,
            items,
            ignored,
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
        for name in &self.ignored {
            report(Part::Package, Status::Ignored, name, "");
        }
    }

    /// Change the live data. An error means that the database did not change. The report contains
    /// the result for each table and each settings file.
    pub fn apply(&mut self, report: Report) -> Result<()> {
        let profile = &self.profile;
        let _lock = profile.lock()?;
        let safety = {
            let staging = Staging::new(profile.folder())?;
            if let Some(parent) = profile.safety.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut damaged = false;
            let result = write_package(profile, &staging, &profile.safety, false, &mut |_, _, _, detail| {
                damaged |= !detail.is_empty();
            });
            result.map(|_| damaged)
        };
        let name = profile.safety.to_string_lossy();
        match safety {
            Ok(damaged) => {
                let detail = if damaged { "damaged" } else { "" };
                report(Part::Safety, Status::Done, &name, detail);
            }
            // A computer without a database has no learning to keep.
            Err(Failure { code: Code::NoDatabase, .. }) => report(Part::Safety, Status::Absent, "", ""),
            Err(e) => {
                report(Part::Safety, Status::Failed, &name, &e.detail);
                return Err(e);
            }
        }
        step("safety-written");
        self.restore_database()?;
        report(Part::Database, Status::Done, DATABASE, "");
        step("database-restored");
        // An error in one file does not cancel the others.
        for part in [Part::Table, Part::Settings] {
            for (index, source) in &self.items {
                let item = &profile.items[*index];
                if item.part != part {
                    continue;
                }
                match replace(source, item, &profile.installed) {
                    Ok(()) => report(part, Status::Done, &item.name, ""),
                    Err(e) => report(part, Status::Failed, &item.name, &e.detail),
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
        for name in &self.ignored {
            report(Part::Package, Status::Ignored, name, "");
        }
        Ok(())
    }

    fn restore_database(&self) -> Result<()> {
        let path = self.staging.file(PREPARED);
        let mut staged = Connection::open(text(&path)?, false)?;
        let live = match self.profile.live() {
            Some(path) => path,
            None => {
                // Publish a complete first copy. This does not replace a file.
                model::set_generation(&mut staged, 1)?;
                drop(staged);
                step("first-database");
                model::initialize(&self.profile.database, &path)?;
                staged = Connection::open(text(&path)?, false)?;
                &self.profile.database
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
                // A restore can repair a damaged database.
                Err(11) => break 0,
                result => break result?,
            }
        };
        // Only the holder of the lock changes this number, so the live database never had it.
        model::set_generation(&mut staged, old.max(0) + 1)?;
        step("generation-staged");
        copy_database(&staged, &mut db)
    }
}

/// Put a new file in the place of a live file. The live file stays complete at each moment.
fn replace(source: &Path, item: &Item, installed: &Path) -> Result<()> {
    if let Some(parent) = item.path.parent() {
        fs::create_dir_all(parent)?;
    }
    let _ = fs::remove_file(aside(&item.path));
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
