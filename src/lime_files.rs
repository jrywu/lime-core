//! The C interface for LIME on Android and iOS. Each function gets file paths, does its work in the thread
//! of the caller, and closes each file before it returns.
//!
//! LIME gives private copies. After an error, the copies have no defined content, and LIME deletes them.
//!
//! Safety: the host keeps each input alive until the call returns. The callbacks must not throw.
use crate::bridge;
use crate::check::{self, SCHEMA, text};
use crate::common;
use crate::converter::{self, Learning};
use crate::failure::{Code, Failure, Result, fail};
pub(crate) use crate::ffi::{FileResult, INTERNAL, Utf8};
use crate::first_model;
use crate::lime_package::{self, PREPARED, REPAIRED};
use crate::merge::{self, Line, Outcome};
use crate::own_folder::{self, OwnFolder};
use crate::package::{self, Manifest, Reader, Writer};
use crate::progress::{Active, Callback, Phase, tell};
use crate::renew;
use crate::sqlite::Connection;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

impl Utf8 {
    /// A text that is not empty. `name` is for the error.
    pub(crate) fn text(&self, name: &str) -> Result<&str> {
        match self.bytes().and_then(|bytes| std::str::from_utf8(bytes).ok()) {
            Some(text) if !text.contains('\0') => Ok(text),
            _ => fail(Code::Argument, name),
        }
    }

    /// None for an empty text
    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        let good = !self.data.is_null() && self.size != 0 && self.size <= isize::MAX as usize;
        good.then(|| unsafe { std::slice::from_raw_parts(self.data, self.size) })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.size == 0
    }

    pub(crate) fn path(&self) -> Result<PathBuf> {
        Ok(self.text("path")?.into())
    }
}

type Report = unsafe extern "C" fn(*mut c_void, i32, i32, Utf8, u64, u64, u64, Utf8);

/// The parts and the status values of the report. `lime_files.h` has the same numbers.
const PART_PACKAGE: i32 = 4;
const PART_ROWS: i32 = 5;
const DONE: i32 = 0;
const FAILED: i32 = 1;
const KEPT: i32 = 2;
const IGNORED: i32 = 3;
const ABSENT: i32 = 5;
const PARTIAL: i32 = 6;

struct Reporter {
    report: Option<Report>,
    context: *mut c_void,
}

impl Reporter {
    fn send(&self, part: i32, status: i32, name: &str, counts: [i32; 3], detail: &str) {
        if let Some(report) = self.report {
            let [added, changed, left] = counts.map(|n| n.max(0) as u64);
            unsafe { report(self.context, part, status, Utf8::view(name), added, changed, left, Utf8::view(detail)) };
        }
    }

    fn line(&self, line: &Line, more: &str) {
        let (word, detail) = line.words();
        let status = match line.outcome {
            Outcome::Failed | Outcome::Newer => FAILED,
            Outcome::Ignored => IGNORED,
            Outcome::Kept | Outcome::Converted | Outcome::Older => KEPT,
            Outcome::Missing => ABSENT,
            _ if !line.left.is_empty() => PARTIAL,
            _ => DONE,
        };
        let left = line.left.iter().map(|l| l.0).sum();
        let text = [word, &detail, more].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
        self.send(PART_ROWS, status, &line.table, [line.added, line.changed, left], &text);
    }
}

/// Run one function of the interface.
fn run(
    report: Option<Report>,
    progress: Option<Callback>,
    context: *mut c_void,
    work: impl FnOnce(&Reporter) -> Result<()>,
) -> FileResult {
    let report = Reporter { report, context };
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _active = Active::new(progress, context);
        work(&report)
    }));
    match result {
        Ok(Ok(())) => FileResult { code: 0, sqlite: 0 },
        Ok(Err(Failure { code, sqlite, detail })) => {
            report.send(PART_PACKAGE, FAILED, "", [0; 3], &detail);
            FileResult { code: code as i32, sqlite }
        }
        Err(_) => FileResult { code: INTERNAL, sqlite: 0 },
    }
}

/// A new empty folder in the temporary folder of the host. Drop deletes it. A stopped process leaves its folder, which has words of the
/// user, and the next call with the same parent deletes it.
pub(crate) struct Folder {
    own: OwnFolder,
    /// This process holds a lock on this file as long as it uses the folder.
    in_use: Option<File>,
}

const FOLDER: &str = "lime-core-";
const IN_USE: &str = "in-use";
const LIME: &str = "lime.db";
const PACKAGE: &str = "package.limedb";
/// The private files of the versions without a mark in the names
const OLD: [&str; 10] = [
    "package/package.db", "package/package.db-journal", "package/package.db-wal", "package/package.db-shm", IN_USE, LIME, "lime.db-journal", "lime.db-wal",
    "lime.db-shm", PACKAGE,
];
/// A folder without a lock is in use for this time at most.
const LONGEST_WORK: Duration = Duration::from_secs(3600);

impl Folder {
    pub(crate) fn new(parent: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        sweep(parent, SystemTime::now());
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("{FOLDER}{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    let mut folder = Self { own: OwnFolder::new(&path)?, in_use: None };
                    let file = File::create(folder.file(IN_USE))?;
                    // Not each system and each kind of volume has locks. Then the age of the folder decides.
                    let _ = file.try_lock();
                    folder.in_use = Some(file);
                    return Ok(folder);
                }
                // A folder of a stopped process can have this name.
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
    }

    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.own.file(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // Windows does not delete an open file.
        self.in_use = None;
        self.own.clear(&|_| false);
    }
}

/// Delete the folders of stopped processes. An error changes nothing, because the next call tries again. Only the proof in a folder
/// shows that lime-core made it: a name and an age do not.
fn sweep(parent: &Path, now: SystemTime) {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name.to_str().and_then(|name| name.strip_prefix(FOLDER)?.split_once('-')).is_some_and(|(process, id)| digits(process) && digits(id));
        if !ours || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let path = entry.path();
        if let Some(folder) = OwnFolder::find(&path) {
            if !in_use(&path, &folder.file(IN_USE), now) {
                folder.clear(&|_| false);
            }
            continue;
        }
        // Version 0.8 had the file `in-use`. The earlier versions had only the database of the package.
        let marker = path.join(IN_USE);
        if !in_use(&path, &marker, now) {
            own_folder::remove_old(&path, if marker.exists() { &OLD } else { &OLD[..4] });
        }
    }
}

fn in_use(folder: &Path, marker: &Path, now: SystemTime) -> bool {
    match File::open(marker).map(|file| file.try_lock()) {
        Ok(Ok(())) => false,
        Ok(Err(TryLockError::WouldBlock)) => true,
        // The other process did not make the file yet, or this place has no locks.
        _ => fs::metadata(folder).and_then(|data| data.modified()).is_ok_and(|time| now.duration_since(time).unwrap_or_default() < LONGEST_WORK),
    }
}

/// Give a complete file its name. This never replaces a file.
pub(crate) fn publish(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // Another program, for example a virus scanner, can hold a new file for a short time.
        let end = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            match crate::files::move_new(from, to) {
                Err(e) if std::time::Instant::now() < end && !to.exists() && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                result => return result,
            }
        }
    }
    #[cfg(not(windows))]
    match crate::model::rename_new(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(e),
        // Android before version 11, and some volumes
        Err(_) => take_name(from, to),
    }
}

/// Give a file its name on a volume without a second name for a file. A new empty file takes the name first, and this fails if
/// another file has it. So the rename replaces only this empty file.
#[cfg(any(test, not(windows)))]
fn take_name(from: &Path, to: &Path) -> std::io::Result<()> {
    File::create_new(to)?;
    let empty = || to.symlink_metadata().is_ok_and(|file| file.is_file() && file.len() == 0);
    if !empty() {
        // Another program used the name after this function.
        return Err(ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to).inspect_err(|_| {
        if empty() {
            let _ = fs::remove_file(to);
        }
    })
}

/// Open a private copy. The journal is one file that SQLite deletes after each transaction.
pub(crate) fn open(path: &Path) -> Result<Connection> {
    let mut db = Connection::open(text(path)?, false)?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    // Android has no folder for temporary files of SQLite.
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    set_journal(&mut db)?;
    db.watch();
    Ok(db)
}

fn set_journal(db: &mut Connection) -> Result<()> {
    if db.delete_journal()? { Ok(()) } else { fail(Code::DatabaseBusy, "journal") }
}

fn number(db: &Connection, sql: &std::ffi::CStr) -> Result<i32> {
    Ok(db.number(sql)?)
}

/// This version can use the database.
fn check_database(db: &Connection) -> Result<()> {
    if number(db, c"PRAGMA user_version")? > common::VERSION {
        return fail(Code::Newer, "database");
    }
    if !common::exists(db, "main", "related")? {
        return fail(Code::OtherSchema, "database");
    }
    // A LIME 6 database has no such table. The first conversion makes it.
    if common::exists(db, "main", "ngram")? {
        match common::ngram_schema(db)? {
            common::NGRAM_SCHEMA => {}
            schema if schema > common::NGRAM_SCHEMA => return fail(Code::Newer, "ngram"),
            _ => return fail(Code::OtherSchema, "ngram"),
        }
    }
    Ok(())
}

/// Open the live database. Other connections of this SQLite library can use it at the same time, and its journal mode stays.
pub(crate) fn open_live(path: &Path) -> Result<Connection> {
    let mut db = Connection::open(text(path)?, false)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    db.execute(c"PRAGMA trusted_schema=OFF", &[])?;
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    common::erase_deleted(&mut db)?;
    db.watch();
    check_database(&db)?;
    Ok(db)
}

fn beside(path: &Path, side: &str) -> bool {
    let mut name = path.as_os_str().to_os_string();
    name.push(side);
    Path::new(&name).exists()
}

/// SQLite has no file with data next to this database.
///
/// The library of Apple systems keeps an empty log and its index after a change of the mode from WAL to DELETE. SQLite takes an
/// empty log as a missing one, so it never deletes these two files. They have no data.
fn closed(path: &Path) -> Result<()> {
    let mut header = [0; 20];
    let _ = File::open(path)?.read(&mut header)?;
    let log = {
        let mut name = path.as_os_str().to_os_string();
        name.push("-wal");
        fs::metadata(name).map_or(0, |file| file.len())
    };
    let unused = header[18] == 1 && log == 0;
    if beside(path, "-journal") || !unused && ["-wal", "-shm"].iter().any(|side| beside(path, side)) {
        return fail(Code::DatabaseBusy, "SQLite did not close a file.");
    }
    Ok(())
}

/// Finish the work of a stopped process in the live database, so that a copy of this one file is complete.
fn settle(path: &Path) -> Result<()> {
    if !path.is_file() {
        return fail(Code::NoDatabase, "database");
    }
    let mut db = Connection::open(text(path)?, false)?;
    db.execute(c"PRAGMA busy_timeout=100", &[])?;
    // The lock shows if another connection reads or writes. SQLite rolls back a hot journal before it gives the lock.
    // Without a write, this transaction changes no byte.
    db.execute(c"BEGIN EXCLUSIVE", &[])?;
    db.execute(c"ROLLBACK", &[])?;
    let log = {
        let mut stmt = db.query(c"PRAGMA journal_mode", &[])?;
        stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?) == "wal"
    };
    if log {
        // The last connection deletes the log when it closes. The mode stays.
        db.delete_log_at_close();
        if number(&db, c"PRAGMA wal_checkpoint(TRUNCATE)")? != 0 {
            return fail(Code::DatabaseBusy, "log");
        }
        if beside(path, "-journal") {
            // Only a change of the mode deletes an old journal. The mode WAL comes back.
            set_journal(&mut db)?;
            db.query(c"PRAGMA journal_mode=WAL", &[])?.finish()?;
        }
    } else if beside(path, "-journal") {
        set_journal(&mut db)?;
    }
    db.close()?;
    closed(path)
}

fn update_learning(database: &Path, report: &Reporter) -> Result<()> {
    let mut db = open_live(database)?;
    if number(&db, c"PRAGMA user_version")? < common::VERSION {
        db.close()?;
        return convert(database, report);
    }
    tell(Phase::Learning, 0, 1)?;
    common::complete_open(&mut db)?;
    let found = converter::update(&mut db)?;
    let mut line = Line::new("ngram", Outcome::Merged);
    (line.added, line.changed) = (found.added, found.changed);
    line.leave(found.left, "only-in-tables");
    tell(Phase::Learning, 1, 1)?;
    db.close()?;
    report.line(&line, "");
    Ok(())
}

fn convert(database: &Path, report: &Reporter) -> Result<()> {
    tell(Phase::Learning, 0, 1)?;
    let mut db = open_live(database)?;
    let mut line = Line::new("ngram", Outcome::Merged);
    let more = match converter::convert(&mut db)? {
        Some((counts, added, changed)) => {
            (line.added, line.changed) = (added, changed);
            counts.words()
        }
        None => {
            line.outcome = Outcome::Converted;
            // A file below 105 waits, and it can lack the table of the learned rows.
            if common::exists(&db, "main", "ngram")? {
                line.leave(Learning::read(&db)?.behind(&mut db)?, "only-in-tables");
            }
            String::new()
        }
    };
    tell(Phase::Learning, 1, 1)?;
    db.close()?;
    report.line(&line, &more);
    Ok(())
}

fn merge(database: &Path, package: &Path, temp: &Path, report: &Reporter) -> Result<()> {
    let reader = Reader::open(File::open(package)?)?;
    let manifest = match Manifest::of_released_lime(&reader)? {
        Some(manifest) => manifest,
        None => Manifest::read(&reader)?,
    };
    let lime = manifest.product == package::LIME;
    check::check_version(&manifest)?;
    if manifest.database.is_empty() {
        return fail(Code::NoDatabase, "package");
    }
    let total = manifest.files.iter().map(|f| f.size).sum();
    tell(Phase::Package, 0, total)?;
    let folder = Folder::new(temp)?;
    let pack = folder.file(PREPARED);
    // The settings of a package and the table files of DIME have no use in a merge.
    let mut ignored = Vec::new();
    for file in &manifest.files {
        if file.path == manifest.database {
            check::unpack(&reader, file, &pack)?;
        } else if !lime || !lime_package::unpack(&reader, file, &folder.own)? {
            check::check(&reader, file, &mut std::io::sink())?;
            ignored.push((file.path.clone(), ""));
        }
    }
    let learned = if lime {
        let (learned, journal) = lime_package::read(&folder.own, &manifest)?;
        ignored.extend(journal);
        Some(learned)
    } else {
        let mut db = Connection::open(text(&pack)?, false)?;
        db.watch();
        check::check_objects(&mut db, false)?;
        db.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
        check::check_for_merge(&mut db)?;
        if check::inspect(&mut db)? != manifest.schema_version {
            return fail(Code::Damaged, "version");
        }
        db.close()?;
        None
    };
    let mut db = open(database)?;
    check_database(&db)?;
    // The merge puts learned rows of DIME into the tables. A later conversion would take them for old learning and
    // bring back deleted phrases. Thus the conversion always comes first.
    let converted = converter::convert(&mut db)?;
    // No restored file has the path of the supplied file. The next `lime_model_renew` writes it again.
    first_model::forget_if(&mut db, |_| true)?;
    let mut lines = match &learned {
        Some(learned) => merge::join_lime(&mut db, text(&pack)?, learned)?,
        None => merge::merge_into_lime(&mut db, text(&pack)?)?,
    };
    db.close()?;
    closed(database)?;
    let mut counts = String::new();
    if let (Some((found, added, changed)), Some(line)) = (converted, lines.first_mut()) {
        line.added += added;
        line.changed += changed;
        counts = found.words();
    }
    for line in &lines {
        report.line(line, if line.table == "ngram" { &counts } else { "" });
    }
    for (name, detail) in &ignored {
        report.send(PART_PACKAGE, if *detail == REPAIRED { DONE } else { IGNORED }, name, [0; 3], detail);
    }
    Ok(())
}

fn update_related(lime: &Path, supplied: &Path, report: &Reporter) -> Result<()> {
    if lime == supplied {
        return fail(Code::Argument, "The paths are equal.");
    }
    let db = open(lime)?;
    if number(&db, c"PRAGMA user_version")? > common::VERSION {
        return fail(Code::Newer, "database");
    }
    check_list(&db)?;
    db.close()?;
    let mut db = Connection::open(text(supplied)?, true)?;
    check::check_objects(&mut db, false)?;
    check::check_pages(&mut db)?;
    // The rows of `supplied` count as supplied, so a pair of the user in it would lose its protection.
    if merge::pairs::is_supplied(&db, "main").map(|ours| !ours)? {
        return fail(Code::Argument, "no-list");
    }
    db.close()?;
    let Some(line) = merge::update_related(text(lime)?, text(supplied)?, true)? else {
        return fail(Code::OtherSchema, "related");
    };
    report.line(&line, "");
    Ok(())
}

/// A later version wrote the list of the supplied pairs, so this version changes nothing.
fn check_list(db: &Connection) -> Result<()> {
    if merge::pairs::is_newer(db, "main")? { fail(Code::Newer, merge::pairs::TABLE) } else { Ok(()) }
}

fn renew_model(database: &Path, supplied: &Path, options: u32, report: &Reporter) -> Result<()> {
    if options & !WITHOUT_RELATED != 0 {
        return fail(Code::Argument, "options");
    }
    if database == supplied {
        return fail(Code::Argument, "The paths are equal.");
    }
    let db = Connection::open(text(database)?, false)?;
    db.execute(c"PRAGMA busy_timeout=1000", &[])?;
    if number(&db, c"PRAGMA user_version")? > common::VERSION {
        return fail(Code::Newer, "database");
    }
    if options & WITHOUT_RELATED == 0 {
        check_list(&db)?;
    }
    db.close()?;
    // A search needs the model from now on, and the checks need some time.
    let mut db = open_live(database)?;
    // The new list of `related` hides which pairs the user deleted from the old one.
    converter::Deleted::keep(&mut db)?;
    first_model::tell(&mut db, text(supplied)?)?;
    db.close()?;
    let result = renew_checked(database, supplied, options, report);
    // The supplied file or the live file is not usable. After each other error, the next call continues, and the searches still have the
    // supplied file.
    if result.as_ref().is_err_and(|error| matches!(error.code, Code::OtherSchema | Code::Damaged | Code::Unsafe | Code::NotBackup)) {
        let _ = open_live(database).and_then(|db| Ok(first_model::forget(&db)?));
    }
    result
}

fn renew_checked(database: &Path, supplied: &Path, options: u32, report: &Reporter) -> Result<()> {
    let mut db = Connection::open(text(supplied)?, true)?;
    check::check_objects(&mut db, false)?;
    check::check_pages(&mut db)?;
    // A supplied file always has a model with a number. Without this check, an empty file would look like one without news.
    if !renew::has_model(&db, "main")? || common::ngram_data(&db)? < 1 {
        return fail(Code::OtherSchema, "ngram");
    }
    db.close()?;
    match renew::renew_lime(text(database)?, text(supplied)?, options & WITHOUT_RELATED != 0) {
        Ok(renewal) => renewal.iter().flat_map(renew::Renewal::lines).for_each(|line| report.line(&line, "")),
        Err(1) => return fail(Code::OtherSchema, "ngram"),
        Err(e) => return Err(e.into()),
    }
    // A file of an earlier version can lack tables of the common schema.
    common::complete_file(text(database)?)?;
    // The English words. The scores of the user stay.
    renew::words::renew(text(database)?, text(supplied)?)?;
    let mut db = open_live(database)?;
    converter::Deleted::hide(&mut db)?;
    db.close()?;
    Ok(())
}

/// Take the supplied rows of the model and its index out of the copy for a package. All data of the user stays. The caller owns the transaction.
pub(crate) fn remove_model(db: &mut Connection) -> crate::sqlite::Result<()> {
    if common::exists(db, "main", "ngram")? {
        crate::forget::write_scores(db)?;
        common::run(db, "DELETE FROM main.ngram WHERE userscore=0 AND customorder IS NULL")?;
        common::run(db, "UPDATE main.ngram SET basescore=NULL WHERE basescore IS NOT NULL")?;
    }
    if common::exists(db, "main", "metadata")? {
        common::run(db, "DELETE FROM main.metadata WHERE key IN ('ngram_data','quick')")?;
    }
    for table in ["quick", "quick_keys"] {
        common::run(db, &format!("DROP TABLE IF EXISTS main.{table}"))?;
    }
    Ok(())
}

/// Write a copy of the live database without the supplied rows of the model, its index, and the state of the exchange on iOS. The copy is of one
/// moment, also while other connections write. `lime_model_renew` brings the supplied rows back.
pub(crate) fn copy_of_user(database: &Path, copy: &Path) -> Result<()> {
    let db = open_live(database)?;
    let path: Vec<_> = text(copy)?.encode_utf16().collect();
    db.execute(c"VACUUM main INTO ?", &[&path])?;
    db.close()?;
    let mut db = open(copy)?;
    db.write(|db| {
        remove_model(db)?;
        // The path of a file on this device
        first_model::forget(db)?;
        crate::sync_state::forget_last(db)?;
        // A restore starts a new generation. The exchange on iOS then begins again, and it needs no old state.
        for table in ["learn_waiting", "learn_decided", "learn_rejected", "learn_taken", "learn_changed", "learn_files"] {
            common::run(db, &format!("DROP TABLE IF EXISTS main.{table}"))?;
        }
        Ok(())
    })?;
    db.execute(c"VACUUM", &[])?;
    db.close()?;
    closed(copy)
}

fn write(database: &Path, settings: Option<&Path>, output: &Path, report: &Reporter) -> Result<()> {
    if [Some(database), settings].contains(&Some(output)) {
        return fail(Code::Argument, "The paths are equal.");
    }
    let Some(parent) = output.parent() else { return fail(Code::Argument, "path") };
    // Never replace a file. The host selects a new name.
    if output.symlink_metadata().is_ok() {
        return Err(std::io::Error::from(ErrorKind::AlreadyExists).into());
    }
    let folder = Folder::new(parent)?;
    let lime = &folder.file(LIME);
    copy_of_user(database, lime)?;
    let db = Connection::open(text(lime)?, true)?;
    let version = number(&db, c"PRAGMA user_version")?;
    let ngram_schema = common::ngram_schema(&db)?;
    let converter = if converter::converted(&db)? { converter::identity(&db)? } else { String::new() };
    db.close()?;
    let tables = check::describe_tables(lime)?;
    // LIME finds the database by its name. Released LIME for iOS refuses an entry with a high compression ratio.
    let mut inputs = vec![("databases/lime.db", "database", lime.as_path(), true)];
    if let Some(settings) = settings {
        inputs.push(("preferences/lime_prefs.json", "settings", settings, true));
    }
    let mut total = 0;
    for input in &inputs {
        total += fs::metadata(input.2)?.len();
    }
    // The function writes each file and reads it again.
    tell(Phase::Package, 0, 2 * total)?;
    // The package gets its name when it is complete, so a stop leaves no file that looks like a backup.
    let package = &folder.file(PACKAGE);
    let file = OpenOptions::new().read(true).write(true).create_new(true).open(package)?;
    let mut writer = Writer::new(file.try_clone()?);
    let mut items = Vec::new();
    for (name, role, path, pack) in inputs {
        let (size, sha256) = writer.add(name, &mut File::open(path)?, pack)?;
        items.push(package::Item { path: name.into(), role: role.into(), size, sha256 });
    }
    let manifest = Manifest {
        product: package::LIME.into(),
        platform: std::env::consts::OS.into(),
        version: String::new(),
        created: check::now(),
        database: "databases/lime.db".into(),
        schema: SCHEMA.into(),
        schema_version: version,
        ngram_schema,
        ngram_data: 0,
        model: false,
        converter,
        tables,
        files: items,
    };
    writer.add(package::MANIFEST, &mut &manifest.write()[..], true)?;
    writer.finish()?;
    // Report success only for a package that a restore can read.
    let reader = Reader::open(File::open(package)?)?;
    if Manifest::read(&reader)? != manifest {
        return fail(Code::Damaged, package::MANIFEST);
    }
    for file in &manifest.files {
        check::check(&reader, file, &mut std::io::sink())?;
    }
    drop(reader);
    // Without this, a loss of power could leave an empty file with the final name.
    file.sync_all()?;
    drop(file);
    publish(package, output)?;
    for file in &manifest.files {
        report.send(PART_PACKAGE, DONE, &file.path, [0; 3], "");
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_convert_files(
    database: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| convert(&database.path()?, report))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_settle(database: Utf8) -> FileResult {
    run(None, None, std::ptr::null_mut(), |_| settle(&database.path()?))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_update(
    database: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| update_learning(&database.path()?, report))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_merge_files(
    database: Utf8,
    package: Utf8,
    temp: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| {
        merge(&database.path()?, &package.path()?, &temp.path()?, report)
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_bridge_merge(
    database: Utf8,
    file: Utf8,
    temp: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| {
        for line in bridge::merge(&database.path()?, &file.path()?, &Folder::new(&temp.path()?)?)? {
            report.line(&line, "");
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_bridge_write(
    database: Utf8,
    old: Utf8,
    output: Utf8,
    temp: Utf8,
    bridge: *mut Bridge,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| {
        let (bridge, step) = unsafe { Bridge::given(bridge) }?;
        let (database, output) = (database.path()?, output.path()?);
        let old = if old.is_empty() { None } else { Some(old.path()?) };
        if database == output || old.as_ref().is_some_and(|old| *old == database || *old == output) {
            return fail(Code::Argument, "The paths are equal.");
        }
        let written = bridge::write(&database, old.as_deref(), step, &output, &Folder::new(&temp.path()?)?)?;
        for line in &written.lines {
            report.line(line, "");
        }
        bridge.set(step, written.changed, &written.last);
        Ok(())
    })
}

/// The state of one run of the sync. The header describes the fields.
#[repr(C)]
pub struct Bridge {
    step: i32,
    changed: i32,
    last: [u8; 192],
}

impl Bridge {
    /// The struct of the host and its step
    pub(crate) unsafe fn given<'a>(bridge: *mut Self) -> Result<(&'a mut Self, bridge::Step)> {
        let Some(bridge) = (unsafe { bridge.as_mut() }) else { return fail(Code::Argument, "bridge") };
        let Some(step) = bridge::Step::from_number(bridge.step) else { return fail(Code::Argument, "step") };
        (bridge.changed, bridge.last) = (0, [0; 192]);
        Ok((bridge, step))
    }

    pub(crate) fn set(&mut self, step: bridge::Step, changed: bool, last: &str) {
        (self.step, self.changed, self.last) = (step as i32, changed.into(), [0; 192]);
        self.last[..last.len()].copy_from_slice(last.as_bytes());
    }

    #[cfg(test)]
    pub(crate) fn new(step: bridge::Step) -> Self {
        Self { step: step as i32, changed: 9, last: [7; 192] }
    }

    #[cfg(test)]
    pub(crate) fn changed(&self) -> bool {
        self.changed == 1
    }

    #[cfg(test)]
    pub(crate) fn step(&self) -> bridge::Step {
        use bridge::Step::*;
        [Full, Write, Stop, Read][self.step as usize]
    }

    pub(crate) fn last(&self) -> &str {
        let end = self.last.iter().position(|&ch| ch == 0).unwrap_or(0);
        std::str::from_utf8(&self.last[..end]).unwrap_or("")
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_bridge_check(database: Utf8, file: Utf8, seen: Utf8, bridge: *mut Bridge) -> FileResult {
    run(None, None, std::ptr::null_mut(), |_| {
        let Some(bridge) = (unsafe { bridge.as_mut() }) else { return fail(Code::Argument, "bridge") };
        bridge.set(bridge::Step::Full, false, "");
        let file = if file.is_empty() { None } else { Some(file.path()?) };
        let seen = if seen.is_empty() { "" } else { seen.text("seen")? };
        let (step, last) = bridge::check(&database.path()?, file.as_deref(), seen)?;
        bridge.set(step, false, &last);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_bridge_done(database: Utf8, seen: Utf8, bridge: *const Bridge) -> FileResult {
    run(None, None, std::ptr::null_mut(), |_| {
        let Some(bridge) = (unsafe { bridge.as_ref() }) else { return fail(Code::Argument, "bridge") };
        let seen = if seen.is_empty() { "" } else { seen.text("seen")? };
        bridge::done(&database.path()?, bridge.last(), seen)
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_data_changed(database: Utf8) -> FileResult {
    run(None, None, std::ptr::null_mut(), |_| {
        let mut db = open_live(&database.path()?)?;
        db.write(|db| crate::sync_state::changed(db))?;
        Ok(db.close()?)
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_table_decide(database: Utf8, table: Utf8, removed: i32) -> FileResult {
    run(None, None, std::ptr::null_mut(), |_| {
        let (database, table) = (database.path()?, table.text("table")?);
        if !crate::uses::is_table(table) || !matches!(removed, 0 | 1) {
            return fail(Code::Argument, "table");
        }
        let mut db = open_live(&database)?;
        db.write(|db| crate::table_decision::decide(db, table, removed != 0))?;
        db.close()?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_related_update(
    lime: Utf8,
    supplied: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| update_related(&lime.path()?, &supplied.path()?, report))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_model_renew(
    database: Utf8,
    supplied: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| renew_model(&database.path()?, &supplied.path()?, 0, report))
}

/// An option of `lime_model_renew_with`: the supplied rows of `related` stay out, and the table does not change.
const WITHOUT_RELATED: u32 = 1;

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_model_renew_with(
    database: Utf8,
    supplied: Utf8,
    options: u32,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| renew_model(&database.path()?, &supplied.path()?, options, report))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_package_write(
    database: Utf8,
    settings: Utf8,
    output: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| {
        let settings = if settings.size == 0 { None } else { Some(settings.path()?) };
        write(&database.path()?, settings.as_deref(), &output.path()?, report)
    })
}

#[cfg(test)]
mod tests;
