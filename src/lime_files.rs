//! The C interface for LIME on Android and iOS. Each function gets file paths, does its work in the thread
//! of the caller, and closes each file before it returns.
//!
//! LIME gives private copies. After an error, the copies have no defined content, and LIME deletes them.
//!
//! Safety: the host keeps each input alive until the call returns. The callbacks must not throw.
use crate::check::{self, SCHEMA, text};
use crate::common;
use crate::converter::{self, Learning};
use crate::failure::{Code, Failure, Result, fail};
use crate::merge::{self, Line, Outcome};
use crate::package::{self, Manifest, Reader, Writer};
use crate::progress::{Active, Callback, Phase, tell};
use crate::renew;
use crate::sqlite::Connection;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// UTF-8 text with its length in bytes. A null pointer with the length 0 is an empty text.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Utf8 {
    pub(crate) data: *const u8,
    pub(crate) size: usize,
}

impl Utf8 {
    pub(crate) fn view(text: &str) -> Self {
        Self { data: text.as_ptr(), size: text.len() }
    }

    /// A text that is not empty. `name` is for the error.
    pub(crate) fn text(&self, name: &str) -> Result<&str> {
        if self.data.is_null() || self.size == 0 || self.size > isize::MAX as usize {
            return fail(Code::Argument, name);
        }
        match std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data, self.size) }) {
            Ok(text) if !text.contains('\0') => Ok(text),
            _ => fail(Code::Argument, name),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.size == 0
    }

    pub(crate) fn path(&self) -> Result<PathBuf> {
        Ok(self.text("path")?.into())
    }
}

type Report = unsafe extern "C" fn(*mut c_void, i32, i32, Utf8, u64, u64, u64, Utf8);

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct FileResult {
    pub code: i32,
    pub sqlite: i32,
}

pub(crate) const INTERNAL: i32 = 100;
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

/// A new empty folder in the temporary folder of the host. Drop deletes it.
struct Folder(PathBuf);

impl Folder {
    fn new(parent: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("lime-core-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                // A stopped process can leave a folder with this name.
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The two databases of LIME, open for a change
struct Files {
    lime: Connection,
    learning: Connection,
    paths: [PathBuf; 2],
}

/// Open a private copy. The journal is one file that SQLite deletes after each transaction.
fn open(path: &Path) -> Result<Connection> {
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

impl Files {
    fn open(lime: &Path, learning: &Path) -> Result<Self> {
        if lime == learning {
            return fail(Code::Argument, "The paths are equal.");
        }
        let lime_db = open(lime)?;
        let version = number(&lime_db, c"PRAGMA user_version")?;
        if version > common::VERSION {
            return fail(Code::Newer, "database");
        }
        if !common::exists(&lime_db, "main", "related")? {
            return fail(Code::OtherSchema, "database");
        }
        // The first conversion makes the learning file.
        if !learning.exists() {
            let mut db = Connection::create(text(learning)?)?;
            set_journal(&mut db)?;
            db.write(common::create_learning)?;
        }
        let mut learning_db = open(learning)?;
        if check::inspect(&mut learning_db)? != common::NGRAM_SCHEMA {
            return fail(Code::OtherSchema, "learning");
        }
        Ok(Self { lime: lime_db, learning: learning_db, paths: [lime.into(), learning.into()] })
    }

    /// Close both files. Another SQLite library can open them after this call.
    fn close(self) -> Result<()> {
        let paths = self.paths;
        self.lime.close()?;
        self.learning.close()?;
        paths.iter().try_for_each(|path| closed(path))
    }
}

fn beside(path: &Path, side: &str) -> bool {
    let mut name = path.as_os_str().to_os_string();
    name.push(side);
    Path::new(&name).exists()
}

/// SQLite has no file next to this database.
fn closed(path: &Path) -> Result<()> {
    if ["-journal", "-wal", "-shm"].iter().any(|side| beside(path, side)) {
        return fail(Code::DatabaseBusy, "SQLite did not close a file.");
    }
    Ok(())
}

/// Finish the work of a stopped process in the live learning file, so that a copy of this one file is complete.
fn settle(path: &Path) -> Result<()> {
    if !path.is_file() {
        return fail(Code::NoDatabase, "learning");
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

fn update_learning(lime: &Path, learning: &Path, report: &Reporter) -> Result<()> {
    let files = Files::open(lime, learning)?;
    let ready = converter::converted(&files.lime, &files.learning)?;
    files.close()?;
    if !ready {
        return convert(lime, learning, report);
    }
    tell(Phase::Learning, 0, 1)?;
    let mut files = Files::open(lime, learning)?;
    let found = converter::update(&mut files.lime, &mut files.learning)?;
    let mut line = Line::new("ngram", Outcome::Merged);
    (line.added, line.changed) = (found.added, found.changed);
    line.leave(found.left, "only-in-tables");
    tell(Phase::Learning, 1, 1)?;
    files.close()?;
    report.line(&line, "");
    Ok(())
}

fn convert(lime: &Path, learning: &Path, report: &Reporter) -> Result<()> {
    tell(Phase::Learning, 0, 1)?;
    let mut files = Files::open(lime, learning)?;
    let mut line = Line::new("ngram", Outcome::Merged);
    let more = match converter::convert(&mut files.lime, &mut files.learning)? {
        Some((counts, added, changed)) => {
            (line.added, line.changed) = (added, changed);
            counts.words()
        }
        None => {
            line.outcome = Outcome::Converted;
            line.leave(Learning::read(&files.lime)?.behind(&mut files.learning)?, "only-in-tables");
            String::new()
        }
    };
    tell(Phase::Learning, 1, 1)?;
    files.close()?;
    report.line(&line, &more);
    Ok(())
}

fn merge(lime: &Path, learning: &Path, package: &Path, temp: &Path, report: &Reporter) -> Result<()> {
    let reader = Reader::open(File::open(package)?)?;
    if Manifest::of_released_lime(&reader)?.is_some() {
        return fail(Code::SameProduct, package::LIME);
    }
    let manifest = Manifest::read(&reader)?;
    if manifest.product == package::LIME {
        return fail(Code::SameProduct, package::LIME);
    }
    check::check_version(&manifest)?;
    let total = manifest.files.iter().map(|f| f.size).sum();
    tell(Phase::Package, 0, total)?;
    let folder = Folder::new(temp)?;
    let pack = folder.0.join("package/package.db");
    for file in &manifest.files {
        if file.path == manifest.database {
            check::unpack(&reader, file, &pack)?;
        } else {
            check::check(&reader, file, &mut std::io::sink())?;
        }
    }
    let mut db = Connection::open(text(&pack)?, false)?;
    db.watch();
    check::check_objects(&mut db, false)?;
    db.query(c"PRAGMA journal_mode=DELETE", &[])?.finish()?;
    check::check_for_merge(&mut db)?;
    if check::inspect(&mut db)? != manifest.schema_version {
        return fail(Code::Damaged, "version");
    }
    db.close()?;
    let mut files = Files::open(lime, learning)?;
    // The merge puts learned rows of DIME into the tables. A later conversion would take them for old learning and
    // bring back deleted phrases. Thus the conversion always comes first.
    let converted = converter::convert(&mut files.lime, &mut files.learning)?;
    let mut lines = merge::merge_into_lime(&mut files.lime, &mut files.learning, text(&pack)?)?;
    files.close()?;
    let mut counts = String::new();
    if let (Some((found, added, changed)), Some(line)) = (converted, lines.first_mut()) {
        line.added += added;
        line.changed += changed;
        counts = found.words();
    }
    for line in &lines {
        report.line(line, if line.table == "ngram" { &counts } else { "" });
    }
    // The settings and the table files of DIME have no use in LIME.
    for file in manifest.files.iter().filter(|f| f.path != manifest.database) {
        report.send(PART_PACKAGE, IGNORED, &file.path, [0; 3], "");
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

fn renew_model(database: &Path, supplied: &Path, report: &Reporter) -> Result<()> {
    if database == supplied {
        return fail(Code::Argument, "The paths are equal.");
    }
    let db = open(database)?;
    if number(&db, c"PRAGMA user_version")? > common::VERSION {
        return fail(Code::Newer, "database");
    }
    check_list(&db)?;
    db.close()?;
    let mut db = Connection::open(text(supplied)?, true)?;
    check::check_objects(&mut db, false)?;
    check::check_pages(&mut db)?;
    db.close()?;
    match renew::renew_lime(text(database)?, text(supplied)?) {
        Ok(renewal) => renewal.iter().flat_map(renew::Renewal::lines).for_each(|line| report.line(&line, "")),
        Err(1) => return fail(Code::OtherSchema, "ngram"),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

fn write(lime: &Path, learning: &Path, settings: Option<&Path>, output: &Path, report: &Reporter) -> Result<()> {
    if [Some(lime), Some(learning), settings].contains(&Some(output)) {
        return fail(Code::Argument, "The paths are equal.");
    }
    let files = Files::open(lime, learning)?;
    let version = number(&files.lime, c"PRAGMA user_version")?;
    let ngram_schema = common::NGRAM_SCHEMA;
    let converter = if converter::converted(&files.lime, &files.learning)? { converter::identity(&files.learning)? } else { String::new() };
    files.close()?;
    let tables = check::describe_tables(lime)?;
    // LIME finds the database by its name. Released LIME for iOS refuses an entry with a high compression ratio.
    let mut inputs = vec![
        ("databases/lime.db", "database", lime, true),
        ("databases/learning.sqlite", package::LEARNING, learning, false),
    ];
    if let Some(settings) = settings {
        inputs.push(("preferences/lime_prefs.json", "settings", settings, true));
    }
    let mut total = 0;
    for input in &inputs {
        total += fs::metadata(input.2)?.len();
    }
    // The function writes each file and reads it again.
    tell(Phase::Package, 0, 2 * total)?;
    // Never replace a file. The host selects a new name.
    let file = OpenOptions::new().read(true).write(true).create_new(true).open(output)?;
    let result = (|| {
        let mut writer = Writer::new(file);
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
        let reader = Reader::open(File::open(output)?)?;
        if Manifest::read(&reader)? != manifest {
            return fail(Code::Damaged, package::MANIFEST);
        }
        for file in &manifest.files {
            check::check(&reader, file, &mut std::io::sink())?;
            report.send(PART_PACKAGE, DONE, &file.path, [0; 3], "");
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_convert_files(
    lime: Utf8,
    learning: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| convert(&lime.path()?, &learning.path()?, report))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_settle(learning: Utf8) -> FileResult {
    run(None, None, std::ptr::null_mut(), |_| settle(&learning.path()?))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_update(
    lime: Utf8,
    learning: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| update_learning(&lime.path()?, &learning.path()?, report))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_merge_files(
    lime: Utf8,
    learning: Utf8,
    package: Utf8,
    temp: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| {
        merge(&lime.path()?, &learning.path()?, &package.path()?, &temp.path()?, report)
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
    run(report, progress, context, |report| renew_model(&database.path()?, &supplied.path()?, report))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_package_write(
    lime: Utf8,
    learning: Utf8,
    settings: Utf8,
    output: Utf8,
    progress: Option<Callback>,
    report: Option<Report>,
    context: *mut c_void,
) -> FileResult {
    run(report, progress, context, |report| {
        let settings = if settings.size == 0 { None } else { Some(settings.path()?) };
        write(&lime.path()?, &learning.path()?, settings.as_deref(), &output.path()?, report)
    })
}

#[cfg(test)]
mod tests;
