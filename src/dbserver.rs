//! Backup and restore of a profile. A restore writes into the live database through SQLite and
//! never replaces the file. The host supplies all paths, so a package cannot select a live file.
use crate::check::*;
use crate::common;
use crate::converter;
pub use crate::failure::{Code, Failure, Result, fail};
use crate::files::{self, Identity};
use crate::lime_package::{self, PREPARED, REPAIRED};
use crate::maintenance::{Lock, lock, updating};
use crate::merge::{self, Learned, Outcome, Target};
use crate::model::{self, Model};
use crate::own_folder::{OwnFolder, remove_old};
use crate::package::{self, Manifest, Reader, Writer};
use crate::renew;
use crate::sync_state;
use crate::sqlite::{Connection, DbCopy};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// Released LIME takes each entry that ends in `lime.db`, `.db`, or `.limedb`. This name prevents that.
const DATABASE: &str = "databases/dime.sqlite";
const DATABASE_ROLE: &str = "database";
const MAX_FILE: u64 = 256 << 20;
/// The number of safety backups after a successful restore.
const SAFETY_BACKUPS: usize = 5;
const LOCK_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
/// The additional wait for an update of the database. On a usual disk, the update is ready after this time.
const UPDATE_WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 15 });
const BUSY_WAIT: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 10 });

/// The time for other tasks to release a database. A test can select a longer time for its child process.
fn busy_wait() -> Duration {
    #[cfg(test)]
    if let Ok(seconds) = std::env::var("LIME_BUSY_WAIT") {
        return Duration::from_secs(seconds.parse().unwrap());
    }
    BUSY_WAIT
}

/// The tests stop the process at each of these places.
fn step(_name: &str) {
    #[cfg(test)]
    tests::step(_name);
}

impl Profile {
    fn folder(&self) -> &Path {
        self.database.parent().unwrap_or(Path::new("."))
    }

    fn lock(&self) -> Result<Lock> {
        fs::create_dir_all(self.folder())?;
        if let Some(lock) = lock(self.folder(), LOCK_WAIT)? {
            return Ok(lock);
        }
        if !updating(self.folder()) {
            return fail(Code::Busy, "maintenance");
        }
        match lock(self.folder(), UPDATE_WAIT)? {
            Some(lock) => Ok(lock),
            None => fail(Code::Updating, "maintenance"),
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

mod own_phrases;
use own_phrases::Joined;

/// A private temporary folder in the data folder. A marker file shows that it is in use.
struct Staging {
    folder: OwnFolder,
    marker: Option<File>,
}

const STAGING: &str = "staging-";
const MARKER: &str = "in-use";
/// The names of the records about new files in other folders, see `Pending`
const PENDING: &str = "pending-";
/// The names of the records about live files that a task moved
const ASIDE: &str = "aside-";
/// The live database at the moment of the replacement
const LATE: &str = "late.db";

/// The private files of the trial versions of DIME 2.0. Their names had no mark. A folder with another file stays.
const OLD: [&str; 15] = [
    "in-use", "lime-core.txt", "backup.db", "backup.db-journal", "proof.db", "proof.db-journal", "late.db", "late.db-journal", "prepared.db", "prepared.db-journal",
    "package/prepared.db", "package/prepared.db-journal", "package/prepared.db-wal", "package/prepared.db-shm", "learning/learning.db",
];

/// Delete the private files of interrupted tasks. They contain words of the user. The caller holds
/// the lock. The file `keep` is the input of a restore. Only a proof in the folder shows that a file is private: a name does not.
fn tidy(profile: &Profile, keep: Option<Identity>) {
    for entry in fs::read_dir(profile.folder()).into_iter().flatten().flatten() {
        let named = entry.file_name().to_str().is_some_and(files::is_staging) && entry.file_type().is_ok_and(|kind| kind.is_dir());
        if !named {
            continue;
        }
        let Some(folder) = OwnFolder::find(&entry.path()) else {
            // Windows refuses to read the marker of a task at work. Then all files stay.
            remove_old(&entry.path(), &OLD);
            continue;
        };
        // After a loss of power, the marker stays. Windows refuses the deletion only for a marker
        // that a task holds.
        let marker = fs::remove_file(folder.file(MARKER));
        if marker.is_ok() || marker.is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            finish(&folder, keep);
        }
    }
}

/// Delete the files of a task. A record stays as long as its file can come back, because the next task needs it.
fn finish(folder: &OwnFolder, keep: Option<Identity>) {
    let is_record = |name: &str| name.starts_with(PENDING) || name.starts_with(ASIDE);
    for entry in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
        let file = entry.file_name();
        let Some(name) = file.to_str().and_then(|name| folder.name(name)).filter(|name| is_record(name)) else { continue };
        // A record that Windows does not give now is for the next task.
        let Ok(record) = fs::read(entry.path()) else { continue };
        let done = if name.starts_with(ASIDE) { files::recover(&record, keep) } else { files::remove_recorded(&record, keep) };
        if done {
            let _ = fs::remove_file(entry.path());
        }
    }
    folder.clear(&is_record);
}

/// A new record is on the disk when this function returns.
fn write_record(path: &Path, paths: &[&Path]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(&files::record(paths)?)?;
    file.sync_all()
}

impl Staging {
    /// The caller holds the lock. Thus no other task creates a folder at the same time.
    fn new(folder: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!("{STAGING}{}-{id}", std::process::id()));
        fs::create_dir(&path)?;
        let mut result = Self { folder: OwnFolder::new(&path)?, marker: None };
        // Windows deletes the marker when the process ends.
        let marker = OpenOptions::new()
            .access_mode(0x4001_0000) // GENERIC_WRITE and DELETE
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(0x0400_0000) // FILE_FLAG_DELETE_ON_CLOSE
            .open(result.file(MARKER))?;
        result.marker = Some(marker);
        Ok(result)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.file(name)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        self.marker = None;
        finish(&self.folder, None);
    }
}

/// Copy all pages in one transaction. Try again for a limited time if a file is busy.
fn copy_database(from: &Connection, to: &mut Connection) -> Result<()> {
    copy_after(from, to, || Ok(()))
}

/// `before` runs while the target has its old content and a lock, so no other program can write the target after it. After an
/// error, the target stays.
fn copy_after(from: &Connection, to: &mut Connection, before: impl FnOnce() -> Result<()>) -> Result<()> {
    let end = Instant::now() + busy_wait();
    let mut copy = DbCopy::new(from, to)?;
    let patient = |work: &mut dyn FnMut() -> crate::sqlite::Result<()>| loop {
        match work() {
            Err(5 | 6) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
            result => return result,
        }
    };
    patient(&mut || copy.lock())?;
    before()?;
    patient(&mut || copy.run())?;
    step("database-written");
    Ok(copy.finish()?)
}

/// Find a change of the live database by another program, for example a selection that DIME learned in an application.
struct Watch {
    live: Option<PathBuf>,
    /// The start of the file has the counter of the changes. SQLite raises it with each change, except with a write-ahead log.
    /// DIME never uses this log. Then each database counts as changed.
    header: Vec<u8>,
}

impl Watch {
    fn new(live: Option<&Path>) -> Result<Self> {
        Ok(Self { live: live.map(Path::to_path_buf), header: live.map_or(Ok(Vec::new()), Self::header)? })
    }

    fn header(live: &Path) -> Result<Vec<u8>> {
        let mut header = Vec::new();
        match File::open(live).and_then(|file| file.take(100).read_to_end(&mut header)) {
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => fail(Code::DatabaseBusy, "live database"),
            result => Ok(result.map(|_| header)?),
        }
    }

    /// Bytes 18 and 19 are 2 in a database with a write-ahead log.
    fn has_log(&self) -> bool {
        self.header.get(18) == Some(&2)
    }

    /// Copy the live database if another program changed it after `new`. The caller holds the lock of SQLite for writes, so the
    /// file is complete.
    fn keep_change(&self, live: &Path, target: &Path) -> Result<bool> {
        let now = Self::new(Some(live))?;
        if now.has_log() {
            // Only SQLite knows the content of the log. It permits readers during a change.
            copy_database(&Connection::open(text(live)?, true)?, &mut Connection::create(text(target)?)?)?;
        } else if now.live == self.live && now.header == self.header {
            return Ok(false);
        } else {
            fs::copy(live, target)?;
            File::options().write(true).open(target)?.sync_all()?;
        }
        Ok(true)
    }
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
        let end = Instant::now() + busy_wait();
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

/// What a package has. The usual backup has all data of the user, and also the supplied rows of the model, so that DIME can use the database
/// without another file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    /// For several devices: without the supplied rows of the model, and with the supplied tables of 行列 and 注音, see `common::SHARED`
    pub shared: bool,
    pub without_settings: bool,
}

impl Options {
    /// None for an option that this version does not know
    pub fn from_number(number: u32) -> Option<Self> {
        (number < 4).then_some(Self { shared: number & 1 != 0, without_settings: number & 2 != 0 })
    }
}

/// Copy the database of the profile. Return the schema version, or None if no database exists.
/// `exact` refuses a database that a restore refuses. The safety backup keeps it, because it is the
/// only copy. The code `LiveDatabase` means that SQLite cannot read the live database.
fn snapshot(profile: &Profile, live: Option<&Path>, target: &Path, exact: bool, shared: bool) -> Result<Option<(i32, bool)>> {
    match copy_live(profile, live, target, exact, shared) {
        Err(Failure { code: Code::Damaged, detail, .. }) if live.is_some() => fail(Code::LiveDatabase, &detail),
        result => result,
    }
}

fn copy_live(
    profile: &Profile,
    live: Option<&Path>,
    target: &Path,
    exact: bool,
    shared: bool,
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
        Ok(version) => {
            // A reader of the package must not use a part of a table.
            common::remove_unfinished(&mut copy)?;
            common::remove_supplied(&mut copy, shared)?;
            if shared {
                copy.write(crate::lime_files::remove_model)?;
            }
            crate::first_model::forget(&copy)?;
            sync_state::forget_last(&copy)?;
            // The copy also has the deleted rows of the live database. The package must not contain their text.
            match copy.execute(c"VACUUM", &[]) {
                Err(e) if e & 255 == 13 => return Err(e.into()),
                _ => Ok(Some((version, true))),
            }
        }
        Err(e) if exact => fail(Code::Damaged, &e.detail),
        Err(_) => Ok(Some((copy.number(c"PRAGMA user_version").unwrap_or(0), false))),
    }
}

/// The state of a live file when a task saw it last. A task replaces the file only in this state.
#[derive(Clone, Debug, PartialEq)]
enum Seen {
    Missing,
    /// The hash of the content that is in the safety backup, or that the installer supplies
    Content(String),
    /// A file with a size and a time. This is sufficient for a large file.
    File(Identity, u64, SystemTime),
}

impl Seen {
    fn new(path: &Path) -> io::Result<Self> {
        match File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::Missing),
            file => Self::of(&file?),
        }
    }

    fn of(file: &File) -> io::Result<Self> {
        let data = file.metadata()?;
        Ok(Self::File(files::identity(file)?, data.len(), data.modified()?))
    }

    fn same(&self, file: &mut File) -> Result<bool> {
        Ok(match self {
            Self::Missing => false,
            Self::Content(sha) => package::copy(file, &mut io::sink(), MAX_FILE)?.1 == *sha,
            Self::File(..) => Self::of(file)? == *self,
        })
    }
}

/// The detail for a live file that another program changed. The file stays.
const CHANGED: &str = "changed";

/// A new file next to its target. Drop deletes it if it did not get its final name.
struct Pending {
    path: Option<PathBuf>,
    /// Other tasks cannot delete the file while this handle is open.
    guard: Option<File>,
    /// The path for a record about the old file, and the path for a record if the old file is not necessary and Windows does not delete it
    aside: PathBuf,
    left: PathBuf,
}

impl Pending {
    /// The folder of the task gets a record about the file, so the next task can delete it after a stop.
    fn new(target: &Path, staging: &Staging) -> Result<(Self, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = files::beside(target, "tmp");
        write_record(&staging.file(&format!("{PENDING}{id}")), &[&path])?;
        step("pending-recorded");
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
        step("pending-created");
        let mut result = Self { path: Some(path.clone()), guard: None, aside: staging.file(&format!("{ASIDE}{id}")), left: staging.file(&format!("{PENDING}{id}-old")) };
        // FILE_SHARE_READ and FILE_SHARE_WRITE, without FILE_SHARE_DELETE
        result.guard = Some(OpenOptions::new().read(true).share_mode(3).open(&path)?);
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

    /// Replace the target if it is still in the state `seen`. Another program can write the target at the same time, and its data must
    /// not get lost.
    fn publish(mut self, target: &Path, seen: &Seen) -> Result<()> {
        self.guard = None;
        let Some(path) = &self.path else {
            return Ok(());
        };
        // An antivirus program or an application can hold the file for a short time.
        let end = Instant::now() + Duration::from_secs(2);
        let busy = |e: &io::Error| Instant::now() < end && matches!(e.raw_os_error(), Some(5 | 32 | 33));
        loop {
            // FILE_SHARE_READ and FILE_SHARE_DELETE: no program can write the file from the comparison to the replacement.
            let mut held = match OpenOptions::new().read(true).share_mode(5).open(target) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => match files::move_new(path, target) {
                    Ok(()) => break,
                    Err(_) if target.exists() => return fail(Code::Io, CHANGED),
                    Err(e) if busy(&e) => {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                },
                Err(e) if busy(&e) => {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            if !seen.same(&mut held)? || files::identify(target).ok() != files::identity(&held).ok() {
                return fail(Code::Io, CHANGED);
            }
            let Err(error) = fs::rename(path, target) else { break };
            if busy(&error) {
                drop(held);
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            // Windows can permit a new name for an open or read-only file.
            let old = files::beside(target, "dime-old");
            write_record(&self.aside, &[&old, target])?;
            let moved = files::move_new(target, &old);
            step("file-aside");
            let ours = files::identify(&old).ok() == files::identity(&held).ok();
            drop(held);
            let result = match moved {
                Ok(()) if ours => files::move_new(path, target),
                Ok(()) => Err(io::Error::other(CHANGED)),
                Err(_) => Err(error),
            };
            if result.is_ok() {
                // The safety backup has the content.
                files::remove(&old, None);
                if old.exists() && write_record(&self.left, &[&old]).is_ok() {
                    let _ = fs::remove_file(&self.aside);
                }
            }
            // After an error, this brings the old file back. The staging folder keeps the record if that is not possible now.
            if fs::read(&self.aside).is_ok_and(|record| files::recover(&record, None)) {
                let _ = fs::remove_file(&self.aside);
            }
            result?;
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
    /// The state of each file of the profile. The package has its content.
    seen: Vec<Seen>,
}

/// The path of the database in a package that has none
const NO_DATABASE: &str = "";

/// The caller holds the lock. `exact` is false for the safety backup. That package also keeps the
/// files of a live database that SQLite cannot read. Without a database, it still keeps the tables and the settings.
fn write_package(
    profile: &Profile,
    live: Option<&Path>,
    staging: &Staging,
    output: &Path,
    exact: bool,
    options: Options,
    report: Report,
) -> Result<Package> {
    let database = staging.file("backup.db");
    let (version, good, seized) = match (snapshot(profile, live, &database, exact, options.shared), live) {
        (Ok(Some((version, good))), _) => (version, good, None),
        (Ok(None), _) if exact || !profile.items.iter().any(|item| item.path.exists()) => {
            return fail(Code::NoDatabase, "database");
        }
        (Ok(None), _) => (0, true, None),
        (Err(Failure { code: Code::LiveDatabase, .. }), Some(live)) if !exact => {
            (0, false, Some(Seized::new(live, staging)?))
        }
        (Err(e), _) => return Err(e),
    };
    step("backup-copied");
    let (pending, file) = Pending::new(output, staging)?;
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
    } else if database.exists() {
        add(DATABASE, DATABASE_ROLE, &mut File::open(&database)?)?;
    }
    let has_database = seized.is_some() || database.exists();
    let detail = if good { "" } else { "damaged" };
    report(Part::Database, if has_database { Status::Done } else { Status::Absent }, DATABASE, detail);
    let mut seen = Vec::new();
    for item in &profile.items {
        if options.without_settings && item.part == Part::Settings {
            seen.push(Seen::Missing);
            continue;
        }
        // Read the file one time. The package and the comparison then use the same content.
        let mut data = Vec::new();
        match File::open(&item.path) {
            Ok(mut file) => package::copy(&mut file, &mut data, MAX_FILE)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                seen.push(Seen::Missing);
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let (_, sha) = package::copy(&mut &data[..], &mut io::sink(), MAX_FILE)?;
        seen.push(Seen::Content(sha.clone()));
        if item.part == Part::Table && profile.supplied(item, &sha) {
            report(item.part, Status::Supplied, &item.name, "");
            continue;
        }
        add(&item.name, &item.role, &mut &data[..])?;
        report(item.part, Status::Done, &item.name, "");
    }
    let common = common::is_tables(version);
    let tables = if good && common { describe_tables(&database)? } else { Vec::new() };
    let checked = if good && has_database { Some(Connection::open(text(&database)?, true)?) } else { None };
    let manifest = Manifest {
        product: profile.product.clone(),
        platform: "windows".to_string(),
        version: profile.version.clone(),
        created: now(),
        database: if has_database { DATABASE } else { NO_DATABASE }.to_string(),
        schema: if common { SCHEMA } else { MODEL_SCHEMA }.to_string(),
        schema_version: version,
        ngram_schema: if common { common::NGRAM_SCHEMA } else { version },
        model: has_database && !options.shared,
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
    Ok(Package { pending, good, seized, seen })
}

/// Write a package with the database, the settings, and the tables of the user.
pub fn backup(profile: &Profile, output: &Path, options: Options, report: Report) -> Result<()> {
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
    let seen = Seen::new(output)?;
    let staging = Staging::new(profile.folder())?;
    write_package(profile, profile.live(), &staging, output, true, options, report)?.pending.publish(output, &seen)?;
    report(Part::Package, Status::Done, &output.to_string_lossy(), "");
    Ok(())
}

/// A package that passed all checks. The live data did not change yet.
pub struct Prepared {
    profile: Profile,
    staging: Staging,
    /// The index in `profile.items` and the unpacked file.
    items: Vec<(usize, PathBuf)>,
    /// The files that the restore does not write to the profile, with a detail
    ignored: Vec<(String, &'static str)>,
    /// The learning of a LIME package. The restore then merges the package.
    learned: Option<Learned>,
    /// The selected file. A restore never deletes it.
    input: Identity,
    pub manifest: Manifest,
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
    // An upgrade adds a part of the supplied rows, so this check is before it.
    let supplied = manifest.model && db.number(c"SELECT EXISTS(SELECT 1 FROM ngram WHERE basescore IS NOT NULL)")? != 0;
    drop(db);
    upgrade_copy(path, seed, version)?;
    if supplied { Ok(()) } else { supply_model(path, seed) }
}

fn upgrade_copy(path: &Path, seed: &Path, version: i32) -> Result<()> {
    if !common::is_tables(version) && common::is_common_file(text(seed)?) {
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

/// Smart selection needs the supplied rows of the model. A package can lack them, for example if another program made it for DIME.
/// Then the copy of the package gets the rows of the installed database.
fn supply_model(path: &Path, seed: &Path) -> Result<()> {
    match renew::fill(text(path)?, text(seed)?) {
        Ok(()) => step("model-supplied"),
        Err(e) if e & 255 == 13 => return Err(e.into()),
        Err(_) => return fail(Code::Upgrade, "supplied model"),
    }
    Ok(())
}

/// The detail for a table file or the settings in a package that a merge does not take
const NOT_MERGED: &str = "not-merged";

/// The status of a file in `Prepared::ignored`
fn file_status(detail: &str) -> Status {
    if detail == REPAIRED { Status::Done } else { Status::Ignored }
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
        check_version(&manifest)?;
        tidy(&profile, Some(input));
        let staging = Staging::new(profile.folder())?;
        let (mut items, mut ignored) = (Vec::new(), Vec::new());
        for (i, file) in manifest.files.iter().enumerate() {
            if file.path == manifest.database {
                unpack(&reader, file, &staging.file(PREPARED))?;
                continue;
            }
            if lime && lime_package::unpack(&reader, file, &staging.folder)? {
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
            let (learned, journal) = lime_package::read(&staging.folder, &manifest)?;
            ignored.extend(journal);
            Some(learned)
        } else if manifest.database == NO_DATABASE {
            None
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

    fn has_database(&self) -> bool {
        self.manifest.database != NO_DATABASE
    }

    /// List the content of the package without a change.
    pub fn describe(&self, report: Report) {
        let m = &self.manifest;
        report(Part::Package, Status::Done, &m.created, &format!("{} {}", m.product, m.version));
        report(Part::Database, if self.has_database() { Status::Done } else { Status::Absent }, &m.database, "");
        for (index, _) in &self.items {
            let item = &self.profile.items[*index];
            report(item.part, Status::Done, &item.name, "");
        }
        for (name, detail) in &self.ignored {
            report(Part::Package, file_status(detail), name, detail);
        }
    }

    /// Write a new safety backup of `live` with the date and time in its name.
    fn write_safety(&self, live: Option<&Path>) -> Result<(PathBuf, Package)> {
        let profile = &self.profile;
        let folder = &profile.safety;
        fs::create_dir_all(folder)?;
        let staging = Staging::new(profile.folder())?;
        let stamp = files::stamp();
        let target = folder.join(files::safety_name(&stamp, 1));
        let mut package = write_package(profile, live, &staging, &target, false, Options::default(), &mut |_, _, _, _| ())?;
        // A deleted name must not come back, because the names show the age.
        let used = files::safety_backups(folder).into_iter().filter(|((s, _), _)| *s == stamp);
        let next = used.map(|((_, n), _)| n + 1).max().unwrap_or(1);
        let pending = std::mem::replace(&mut package.pending, Pending { path: None, guard: None, aside: PathBuf::new(), left: PathBuf::new() });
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
        self.write(self.learned.is_none(), report)
    }

    /// Merge the learning of the package into the live database. The tables and the settings of the user stay.
    pub fn merge(&mut self, report: Report) -> Result<()> {
        if !self.has_database() {
            return fail(Code::NoDatabase, "package");
        }
        self.write(false, report)
    }

    /// A LIME package has no file of the user for DIME, so only a restore of a DIME package writes them.
    fn write(&mut self, replace_all: bool, report: Report) -> Result<()> {
        let profile = &self.profile;
        let _lock = profile.lock()?;
        tidy(profile, Some(self.input));
        let watch = Watch::new(profile.live());
        let mut say = |path: &Path, good: bool| {
            report(Part::Safety, Status::Done, &path.to_string_lossy(), if good { "" } else { "damaged" });
        };
        let mut safety = match self.write_safety(profile.live()) {
            Ok((path, package)) => Some((path, package)),
            // This computer has no data to keep.
            Err(Failure { code: Code::NoDatabase, .. }) => None,
            Err(e) => {
                report(Part::Safety, Status::Failed, &profile.safety.to_string_lossy(), &e.detail);
                return Err(e);
            }
        };
        step("safety-written");
        let seized = safety.as_mut().and_then(|(_, package)| package.seized.take());
        // The user can need the path also after an error. A complete copy can take the place of this one.
        let (mut late, mut failed) = (None, None);
        let mut keep = |copy: &Path| match self.write_safety(Some(copy)) {
            Ok(one) => {
                late = Some(one);
                Ok(())
            }
            Err(e) => {
                failed = Some(e.detail.clone());
                Err(e)
            }
        };
        let result = if replace_all { self.replace_database(watch?, seized.as_ref(), &mut keep) } else { Ok(()) };
        if let Some((path, package)) = &safety {
            if late.is_some() && seized.is_none() {
                files::remove(path, Some(self.input));
            } else {
                say(path, package.good);
            }
        }
        if let Some((path, package)) = &late {
            say(path, package.good);
        }
        if let Some(detail) = failed {
            report(Part::Safety, Status::Failed, &profile.safety.to_string_lossy(), &detail);
        }
        let (safety, seen) = late.or(safety).map_or((None, Vec::new()), |(path, package)| (Some(path), package.seen));
        if safety.is_none() {
            report(Part::Safety, Status::Absent, "", "");
        }
        result?;
        if !replace_all {
            // The damaged database has no learning that a merge can keep. A DIME backup can replace it.
            if seized.is_some() {
                return fail(Code::LiveDatabase, "live database");
            }
            // A merge keeps each change of another program.
            self.merge_database(report)?;
        }
        drop(seized);
        report(Part::Database, if self.has_database() { Status::Done } else { Status::Absent }, &self.manifest.database, "");
        step("database-restored");
        let mut complete = true;
        if !replace_all {
            complete = self.merge_files(report);
        }
        // An error in one file does not cancel the others.
        for part in [Part::Table, Part::Settings] {
            for (index, source) in &self.items {
                let item = &profile.items[*index];
                if !replace_all || item.part != part {
                    continue;
                }
                match replace(source, item, &profile.installed, &self.staging, seen.get(*index).unwrap_or(&Seen::Missing)) {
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
            if !replace_all || item.part != Part::Table || self.items.iter().any(|(i, _)| *i == index) {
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
            report(Part::Package, file_status(detail), name, detail);
        }
        if complete {
            self.delete_old_safety(safety.as_deref());
        }
        Ok(())
    }

    /// Merge the files of the package: 自建詞庫 gets the missing lines. The other files stay, and the report names each one that is
    /// different here. The user can take it with a restore. Return false if a file failed.
    fn merge_files(&self, report: Report) -> bool {
        let mut complete = true;
        for (number, (index, source)) in self.items.iter().enumerate() {
            let item = &self.profile.items[*index];
            match self.merge_file(number, item, source) {
                Ok((status, detail)) => report(item.part, status, &item.name, &detail),
                Err(e) => {
                    complete = false;
                    report(item.part, Status::Failed, &item.name, &e.detail);
                }
            }
            step(&format!("file-{}", item.role));
        }
        complete
    }

    fn merge_file(&self, number: usize, item: &Item, source: &Path) -> Result<(Status, String)> {
        let other = fs::read(source)?;
        let own = match fs::read(&item.path) {
            Ok(data) => Some(data),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if own.as_ref() == Some(&other) {
            return Ok((Status::Kept, String::new()));
        }
        Ok(match own_phrases::join(&item.role, own.as_deref(), &other) {
            Joined::Same => (Status::Kept, String::new()),
            Joined::No => (Status::Ignored, NOT_MERGED.to_string()),
            Joined::New(data, count) => {
                let merged = self.staging.file(&format!("merged-{number}"));
                fs::write(&merged, data)?;
                // The new content has each line that this comparison finds, so no line of the user gets lost.
                let seen = match &own {
                    Some(own) => Seen::Content(package::copy(&mut &own[..], &mut io::sink(), MAX_FILE)?.1),
                    None => Seen::Missing,
                };
                replace(&merged, item, &self.profile.installed, &self.staging, &seen)?;
                (Status::Done, format!("added {count}"))
            }
        })
    }

    /// Merge the package into the live database in one transaction. The generation stays, because the
    /// learning of an open composition stays correct.
    fn merge_database(&self, report: Report) -> Result<()> {
        let (profile, learned) = (&self.profile, self.learned.as_ref());
        let prepared = self.staging.file(PREPARED);
        if learned.is_none() {
            // An earlier version of DIME had the selections of 倉頡 in another place.
            common::upgrade_private(text(&prepared)?, text(&profile.seed)?)?;
        }
        let live = match profile.live() {
            Some(live) => live,
            None => {
                model::initialize(&profile.database, &profile.seed)?;
                &profile.database
            }
        };
        let end = Instant::now() + busy_wait();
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
        merge::attach(&db, "pack", text(&prepared)?)?;
        let model = learned.and_then(|learned| learned.model.as_deref());
        if let Some(path) = model {
            merge::attach(&db, "model", path)?;
        }
        let lines = loop {
            let mut lines = Vec::new();
            let result = db.write(|db| {
                let changed = sync_state::changes(db, |db| {
                    if let Some(learned) = learned {
                        lines = vec![merge::merge_learning(db, learned)?];
                        step("learning-merged");
                        lines.extend(merge::merge_tables(db, Target::Dime)?);
                    } else {
                        lines = merge::join_dime(db)?;
                    }
                    Ok(())
                })?;
                if model.is_some() {
                    merge::unknown_tables(db, "model", &mut lines)?;
                }
                if changed {
                    sync_state::changed(db)?;
                }
                step("tables-merged");
                Ok(())
            });
            match result {
                Err(e) if busy(&e) => std::thread::sleep(Duration::from_millis(5)),
                result => break result.map(|_| lines)?,
            }
        };
        let counts = learned.map(|learned| learned.rows.as_ref().map(|rows| rows.counts()).unwrap_or_default());
        for line in &lines {
            let status = match line.outcome {
                Outcome::Failed | Outcome::Newer => Status::Failed,
                Outcome::Ignored => Status::Ignored,
                Outcome::Kept | Outcome::Converted | Outcome::Older => Status::Kept,
                Outcome::Missing => Status::Absent,
                _ if !line.left.is_empty() => Status::Partial,
                _ => Status::Done,
            };
            let (word, mut detail) = line.words();
            if line.table == "ngram"
                && let Some(counts) = &counts
            {
                detail = format!("{detail} {}", counts.words());
            }
            report(Part::Rows, status, &line.table, format!("{word} {}", detail.trim()).trim());
        }
        Ok(())
    }

    /// Another program can change the live database after `watch`, for example with a selection of the user. The safety copy does not
    /// have this change. Then `keep` gets a copy of the database from the moment before the replacement. If `keep` fails, the live
    /// database does not change.
    fn replace_database(&self, watch: Watch, seized: Option<&Seized>, keep: &mut dyn FnMut(&Path) -> Result<()>) -> Result<()> {
        // A safety copy without a database brings the tables and the settings back. The database stays.
        if !self.has_database() {
            return Ok(());
        }
        let Some(files) = seized else {
            return self.restore_database(self.profile.live(), &watch, keep);
        };
        let moved = files.move_away(&self.staging)?;
        step("damaged-moved");
        // The new database gets the current name, also after the damage of `Phrase.db`.
        let result = self.restore_database(None, &watch, keep);
        if result.is_err() {
            Seized::put_back(&moved);
        }
        result
    }

    fn restore_database(&self, live: Option<&Path>, watch: &Watch, keep: &mut dyn FnMut(&Path) -> Result<()>) -> Result<()> {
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
                    // DIME can make its first copy at the same time. Then write into that copy. It can already have learning.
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
        let end = Instant::now() + busy_wait();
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
        copy_after(&staged, &mut db, || {
            let late = self.staging.file(LATE);
            if watch.keep_change(live, &late)? {
                step("late-copied");
                // The package is complete and on the disk before the first byte of the live database changes.
                keep(&late)?;
            }
            Ok(())
        })
    }
}

/// A generation from the clock, for a database without a known last generation. It is larger than
/// each number that restores and imports count from zero. The value is in seconds since 2020.
fn unused_generation() -> i32 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    time.saturating_sub(1_577_836_800).clamp(1, 1 << 30) as i32
}

/// Put a new file in the place of a live file. The live file stays complete at each moment.
fn replace(source: &Path, item: &Item, installed: &Path, staging: &Staging, seen: &Seen) -> Result<()> {
    if let Some(parent) = item.path.parent() {
        fs::create_dir_all(parent)?;
    }
    let (pending, mut file) = Pending::new(&item.path, staging)?;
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
    pending.publish(&item.path, seen)
}

#[cfg(test)]
pub(crate) mod tests;
