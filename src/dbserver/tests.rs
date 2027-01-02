use super::*;
use crate::model::{ANY_GENERATION, OUTDATED, generation, set_generation};
use crate::package::Entry;
use std::cell::Cell;
use std::io::{Seek, SeekFrom, Write};
use std::process::{Child, Command, Stdio};

mod common_database;
mod lime_package;
mod bridge;
mod input_tables;
mod merge_backups;
mod shared_file;
mod regression;
mod removed_tables;
mod safety;

thread_local! {
    /// The number of pages that the live database can have. It imitates a full disk.
    static PAGES: Cell<i32> = const { Cell::new(0) };
    static OTHER: Cell<Option<Box<dyn FnMut(&str)>>> = const { Cell::new(None) };
}

/// Run `work` at each step of `task`.
fn with_other<T>(work: impl FnMut(&str) + 'static, task: impl FnOnce() -> T) -> T {
    OTHER.set(Some(Box::new(work)));
    let result = task();
    OTHER.set(None);
    result
}

pub fn limit(db: &Connection) {
    if PAGES.get() != 0 {
        let sql = format!("PRAGMA max_page_count={}\0", PAGES.get());
        let sql = std::ffi::CStr::from_bytes_with_nul(sql.as_bytes()).unwrap();
        db.number(sql).unwrap();
    }
}

/// A child process stops at the step that the parent selects.
pub fn step(name: &str) {
    // The work of another program at this moment. It must not start itself again.
    if let Some(mut work) = OTHER.take() {
        work(name);
        OTHER.set(Some(work));
    }
    if std::env::var("LIME_STOP_AT").is_ok_and(|at| at == name) {
        std::process::abort();
    }
    if std::env::var("LIME_SIGNAL_AT").is_ok() {
        // The line feed in front separates this text from the output of the test program.
        println!("\nstep {name}.");
        let _ = io::stdout().flush();
    }
}

pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let name = format!("lime-備份-{}-{}", std::process::id(), ID.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn database(path: &Path, version: i32, words: &[(&str, i32)]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut db = Connection::create(path.to_str().unwrap()).unwrap();
    db.execute(c"CREATE TABLE ngram(context TEXT NOT NULL,word TEXT NOT NULL,basescore REAL,userscore INTEGER NOT NULL DEFAULT 0,customorder INTEGER,PRIMARY KEY(context,word)) WITHOUT ROWID", &[]).unwrap();
    db.execute(c"CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT)", &[]).unwrap();
    db.execute(c"CREATE TABLE dayi(_id INTEGER primary key autoincrement,code text,code3r text,word text,related text,score integer,basescore integer)", &[]).unwrap();
    db.execute(c"INSERT INTO dayi(code,word) VALUES('a','日'),('b','月')", &[]).unwrap();
    let version = version.to_string();
    db.execute(c"INSERT INTO metadata VALUES('model',?)", &[&wide(&version)]).unwrap();
    let sql = std::ffi::CString::new(format!("PRAGMA user_version={version}")).unwrap();
    db.execute(&sql, &[]).unwrap();
    db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@seed','詞',-1,0,NULL)", &[]).unwrap();
    for (word, uses) in words {
        db.query(
            c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('',?,-2,CAST(? AS INTEGER),NULL)",
            &[&wide(word), &wide(&uses.to_string())],
        )
        .unwrap()
        .finish()
        .unwrap();
    }
}

/// One computer with an installation folder, a data folder, and a settings folder.
struct Computer {
    root: Folder,
}

const OLD_RELEASE: &[u8] = b"table of an earlier release";

impl Computer {
    fn new(words: &[(&str, i32)]) -> Self {
        let root = Folder::new();
        for name in ["installed", "user", "data"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        database(&root.join("installed/lime.db"), 3, &[]);
        if !words.is_empty() {
            database(&root.join("data/lime.db"), 3, words);
        }
        fs::write(root.join("installed/Array.cin"), b"supplied array").unwrap();
        Self { root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn profile(&self) -> Profile {
        let item = |part, role: &str, name: &str, folder: &str| Item {
            part,
            role: role.to_string(),
            name: format!("{folder}/{name}"),
            path: self.path("user").join(name),
        };
        let (_, old) = package::copy(&mut &OLD_RELEASE[..], &mut io::sink(), 100).unwrap();
        Profile {
            database: self.path("data/lime.db"),
            legacy: self.path("data/Phrase.db"),
            seed: self.path("installed/lime.db"),
            safety: self.path("data/Backup"),
            installed: self.path("installed"),
            supplied: HashSet::from([old]),
            product: "DIME".to_string(),
            version: "2.0".to_string(),
            items: vec![
                item(Part::Table, "dayi-main", "Dayi.cin", "tables"),
                item(Part::Table, "array-main", "Array.cin", "tables"),
                item(Part::Table, "phrase", "Phrase.cin", "tables"),
                item(Part::Table, "generic-main", "Generic.cin", "tables"),
                item(Part::Table, "dayi-custom", "DAYI-CUSTOM.txt", "tables"),
                item(Part::Table, "dayi-custom-table", "DAYI-CUSTOM.cin", "tables"),
                item(Part::Settings, "dayi-settings", "DayiConfig.ini", "preferences/windows"),
            ],
        }
    }

    fn write(&self, name: &str, data: &[u8]) {
        fs::write(self.path("user").join(name), data).unwrap();
    }

    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.path("user").join(name)).unwrap()
    }

    fn backup(&self, file: &Path) -> (Result<()>, Vec<String>) {
        let mut lines = Vec::new();
        let result = backup(&self.profile(), file, Options::default(), &mut |p, s, n, d| lines.push(line(p, s, n, d)));
        (result, lines)
    }

    /// The common file of several devices, without the settings
    fn share(&self, file: &Path) {
        backup(&self.profile(), file, Options { shared: true, without_settings: true }, &mut |_, _, _, _| ()).unwrap();
    }

    fn restore(&self, file: &Path) -> (Result<()>, Vec<String>) {
        let mut lines = Vec::new();
        let result = Prepared::open(self.profile(), file)
            .and_then(|mut p| p.apply(&mut |p, s, n, d| lines.push(line(p, s, n, d))));
        (result, lines)
    }

    /// Merge a package into the live database.
    fn merge(&self, file: &Path) -> (Result<()>, Vec<String>) {
        let mut lines = Vec::new();
        let result = Prepared::open(self.profile(), file).and_then(|mut p| p.merge(&mut |p, s, n, d| lines.push(line(p, s, n, d))));
        (result, lines)
    }

    fn uses(&self, word: &str) -> i32 {
        uses(&self.path("data/lime.db"), word)
    }

    fn generation(&self) -> i32 {
        generation(&mut open(&self.path("data/lime.db"))).unwrap()
    }

    /// All files with their content, except the safety backup.
    fn state(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut result = Vec::new();
        for folder in ["data", "user"] {
            for file in fs::read_dir(self.path(folder)).unwrap() {
                let path = file.unwrap().path();
                if path.is_file() {
                    result.push((path.clone(), fs::read(path).unwrap()));
                }
            }
        }
        result.sort();
        result
    }
}

fn line(part: Part, status: Status, name: &str, detail: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap();
    let name = files::read_safety_name(name).map_or(name, |_| "safety.limedb");
    format!("{part:?} {status:?} {name} {detail}").trim_end().to_string()
}

fn open(path: &Path) -> Connection {
    Connection::open(path.to_str().unwrap(), false).unwrap()
}

fn uses(path: &Path, word: &str) -> i32 {
    let mut db = open(path);
    let mut stmt = db
        .query(c"SELECT userscore FROM ngram WHERE context='' AND word=?", &[&wide(word)])
        .unwrap();
    if stmt.next().unwrap() { stmt.int(0) } else { -1 }
}

fn code<T>(result: Result<T>) -> Code {
    result.err().expect("the operation must fail").code
}

#[test]
fn backup_and_restore_on_a_second_computer() {
    let first = Computer::new(&[("天氣", 40), ("甲", 1)]);
    first.write("Dayi.cin", b"my table");
    first.write("DayiConfig.ini", b"FontSize = 20\nFutureOption = 1\nFontFaceName = No Such Font\n");
    set_generation(&mut open(&first.path("data/lime.db")), 9).unwrap();
    let file = first.path("copy.limedb");
    let (result, lines) = first.backup(&file);
    result.unwrap();
    assert_eq!(
        lines,
        [
            "Database Done dime.sqlite",
            "Table Done Dayi.cin",
            "Settings Done DayiConfig.ini",
            "Package Done copy.limedb"
        ]
    );

    let second = Computer::new(&[("天氣", 2), ("乙", 5)]);
    second.write("Dayi.cin", b"other table");
    second.write("Phrase.cin", b"phrases of the second computer");
    second.write("Array.cin", b"supplied array");
    let before = SystemTime::now();
    let (result, lines) = second.restore(&file);
    result.unwrap();
    assert_eq!(
        lines,
        [
            "Safety Done safety.limedb",
            "Database Done dime.sqlite",
            "Table Done Dayi.cin",
            "Settings Done DayiConfig.ini",
            "Table Kept Phrase.cin",
        ]
    );
    assert_eq!((second.uses("天氣"), second.uses("甲"), second.uses("乙")), (40, 1, -1));
    assert_eq!(second.generation(), 1);
    for name in ["Dayi.cin", "DayiConfig.ini"] {
        assert_eq!(second.read(name), first.read(name));
    }
    assert_eq!(second.read("Phrase.cin"), b"phrases of the second computer");
    let time = fs::metadata(second.path("user/Dayi.cin")).unwrap().modified().unwrap();
    assert!(time + Duration::from_secs(1) > before);

    // The safety backup is a normal package. It brings the earlier state back.
    let safety = second.path("data/Backup").join(&names(&second.path("data/Backup"))[0]);
    second.restore(&safety).0.unwrap();
    assert_eq!((second.uses("天氣"), second.uses("甲"), second.uses("乙")), (2, -1, 5));
    assert_eq!(second.read("Dayi.cin"), b"other table");
    assert_eq!(second.generation(), 2);
    assert_eq!(names(&second.path("data")), ["Backup", "lime.db"]);
    assert_eq!(names(&second.path("data/Backup")).len(), 2);
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn the_package_has_no_supplied_file_and_no_path() {
    let computer = Computer::new(&[("天氣", 40)]);
    computer.write("Array.cin", b"supplied array");
    computer.write("Phrase.cin", OLD_RELEASE);
    computer.write("TableTextServiceDaYi.txt", b"Windows table");
    computer.write("debug.txt", b"log");
    let file = computer.path("one.limedb");
    let (result, lines) = computer.backup(&file);
    result.unwrap();
    assert!(lines.contains(&"Table Supplied Array.cin".to_string()));
    assert!(lines.contains(&"Table Supplied Phrase.cin".to_string()));
    let reader = Reader::open(File::open(&file).unwrap()).unwrap();
    let names: Vec<_> = reader.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["databases/dime.sqlite", "manifest.json"]);
    let mut manifest = Vec::new();
    reader.extract(&reader.entries[1], &mut manifest).unwrap();
    let manifest = String::from_utf8(manifest).unwrap();
    for text in [":\\", "Users", &std::env::var("USERNAME").unwrap_or("Users".into())] {
        assert!(!manifest.contains(text), "{text}");
    }
    // The database in the package has all rows.
    let copy = computer.path("copy.db");
    reader.extract(&reader.entries[0], &mut File::create(&copy).unwrap()).unwrap();
    let live = open(&computer.path("data/lime.db"));
    for sql in [c"SELECT count(*) FROM ngram", c"SELECT count(*) FROM dayi", c"SELECT count(*) FROM metadata"] {
        assert_eq!(open(&copy).number(sql), live.number(sql));
    }
    // A changed table belongs to the user.
    computer.write("Array.cin", b"supplied array with a change");
    let (_, lines) = computer.backup(&file);
    assert!(lines.contains(&"Table Done Array.cin".to_string()));
}

/// The table import of released LIME for iOS takes the first entry with one of these endings.
#[test]
fn no_entry_looks_like_a_table_of_lime() {
    let computer = Computer::new(&[("天氣", 40)]);
    for name in ["Dayi.cin", "Array.cin", "Phrase.cin", "DayiConfig.ini"] {
        computer.write(name, b"data of the user");
    }
    let file = computer.path("one.limedb");
    // SQLite can add a file next to a damaged database, so the count is a minimum.
    let check = |file: &Path, count: usize| {
        let reader = Reader::open(File::open(file).unwrap()).unwrap();
        assert!(reader.entries.len() >= count);
        for entry in &reader.entries {
            let name = entry.name.to_lowercase();
            assert!(!name.ends_with(".db") && !name.ends_with(".limedb") && !name.contains(".db-"), "{name}");
        }
    };
    computer.backup(&file).0.unwrap();
    check(&file, 6);
    // The safety backup of a damaged database also has the files next to it.
    fs::write(computer.path("data/lime.db"), [0; 8192]).unwrap();
    fs::write(computer.path("data/lime.db-wal"), b"old wal").unwrap();
    computer.restore(&file).0.unwrap();
    let safety = files::safety_backups(&computer.path("data/Backup"));
    check(&safety[0].1, 7);
    for side in SIDES {
        let name = format!("{DATABASE}{side}");
        assert!(!name.ends_with(".db") && !name.contains(".db-"), "{name}");
    }
}

/// Trial 2.0.804 wrote the name `databases/dime.db`.
#[test]
fn a_restore_accepts_the_old_name_of_the_database() {
    let old = Computer::new(&[("天氣", 40)]);
    let data = fs::read(old.path("data/lime.db")).unwrap();
    let mut m = manifest(&data, &[("tables/Dayi.cin", "dayi-main", b"my table")]);
    let name = "databases/dime.db";
    m.database = name.into();
    m.files[0].path = name.into();
    let file = old.path("old.limedb");
    build(&file, &[(name, &data), ("tables/Dayi.cin", b"my table"), (package::MANIFEST, &m.write())]);
    let new = Computer::new(&[("天氣", 1)]);
    let (result, lines) = new.restore(&file);
    result.unwrap();
    // The report has the name in the package.
    assert!(lines.contains(&"Database Done dime.db".to_string()));
    assert_eq!(new.uses("天氣"), 40);
    assert_eq!(new.read("Dayi.cin"), b"my table");
}

/// Build a package from parts. The tests use it for damaged and unsafe packages.
fn build(path: &Path, files: &[(&str, &[u8])]) {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path).unwrap();
    let mut writer = Writer::new(file);
    for (name, data) in files {
        writer.add(name, &mut &data[..], true).unwrap();
    }
    writer.finish().unwrap();
}

fn manifest(database: &[u8], extra: &[(&str, &str, &[u8])]) -> Manifest {
    let item = |path: &str, role: &str, data: &[u8]| {
        let (size, sha256) = package::copy(&mut { data }, &mut io::sink(), u64::MAX).unwrap();
        package::Item { path: path.to_string(), role: role.to_string(), size, sha256 }
    };
    let mut files = vec![item(DATABASE, DATABASE_ROLE, database)];
    files.extend(extra.iter().map(|(path, role, data)| item(path, role, data)));
    Manifest {
        product: "DIME".into(),
        platform: "windows".into(),
        version: "2.0".into(),
        created: now(),
        database: DATABASE.into(),
        schema: MODEL_SCHEMA.into(),
        schema_version: common::NGRAM_SCHEMA,
        ngram_schema: common::NGRAM_SCHEMA,
        ngram_data: 0,
        model: true,
        converter: String::new(),
        tables: Vec::new(),
        files,
    }
}

#[test]
fn refused_packages_change_nothing() {
    let computer = Computer::new(&[("天氣", 40)]);
    computer.write("Dayi.cin", b"my table");
    computer.write("DayiConfig.ini", b"FontSize = 20\n");
    let before = computer.state();
    let folder = Folder::new();
    let file = folder.join("test.limedb");
    let source = folder.join("source.db");
    database(&source, 3, &[("甲", 1)]);
    let good = fs::read(&source).unwrap();
    let table: &[u8] = b"new table";
    let expect = |wanted: Code, what: &str| {
        let (result, lines) = computer.restore(&file);
        assert_eq!(code(result), wanted, "{what}");
        assert!(lines.is_empty(), "{what}");
        assert_eq!(computer.state(), before, "{what}");
    };
    let write = |m: &Manifest, files: &[(&str, &[u8])]| {
        let text = m.write();
        build(&file, &[files, &[(package::MANIFEST, &text)]].concat());
    };
    let base = manifest(&good, &[("tables/Dayi.cin", "dayi-main", table)]);
    let full: &[(&str, &[u8])] = &[(DATABASE, &good), ("tables/Dayi.cin", table)];

    // Damage at each part of the file.
    write(&base, full);
    let bytes = fs::read(&file).unwrap();
    // Each changed byte gives an error, or it has no effect on the content. An example is a date.
    let read = |path: &Path| -> Result<Manifest> {
        let reader = Reader::open(File::open(path)?)?;
        let result = Manifest::read(&reader)?;
        result.files.iter().try_for_each(|f| check(&reader, f, &mut io::sink()))?;
        Ok(result)
    };
    let refused = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for first in 0..8 {
            let (bytes, base, refused, read) = (&bytes, &base, &refused, &read);
            let path = folder.join(&format!("changed-{first}"));
            scope.spawn(move || {
                for position in (first..bytes.len()).step_by(8) {
                    let mut bad = bytes.clone();
                    bad[position] ^= 0x55;
                    fs::write(&path, &bad).unwrap();
                    match read(&path) {
                        Ok(found) => assert_eq!(&found, base, "byte {position}"),
                        Err(_) => _ = refused.fetch_add(1, Ordering::Relaxed),
                    }
                }
            });
        }
    });
    let refused = refused.into_inner();
    assert!(refused > bytes.len() * 3 / 4, "{refused} of {}", bytes.len());
    for length in [bytes.len() - 1, bytes.len() / 2, 100] {
        fs::write(&file, &bytes[..length]).unwrap();
        expect(Code::Damaged, "cut package");
    }
    for data in [&b""[..], b"text", &good] {
        fs::write(&file, data).unwrap();
        expect(Code::NotBackup, "no ZIP file");
    }
    fs::write(&file, [b"data in front ", &bytes[..]].concat()).unwrap();
    expect(Code::Damaged, "data in front of the ZIP file");

    // A table package of LIME has one database and no manifest.
    build(&file, &[("phonetic.db", &good)]);
    expect(Code::NotBackup, "table package");

    let newer = String::from_utf8(base.write()).unwrap();
    for (from, to, wanted) in [
        ("\"format\": 2", "\"format\": 3", Code::Newer),
        ("\"format\": 2", "\"format\": \"x\"", Code::Damaged),
        ("full-backup", "table", Code::NotBackup),
        ("\"schema\": \"dime\"", "\"schema\": \"lime\"", Code::OtherSchema),
        ("\"version\": 3", "\"version\": 4", Code::Newer),
        ("\"version\": 3", "\"version\": 2", Code::Damaged),
        ("dayi-main", "database", Code::Damaged),
        ("tables/Dayi.cin", "tables/Other.cin", Code::Damaged),
    ] {
        let text = newer.replace(from, to);
        assert_ne!(text, newer);
        build(&file, &[full, &[(package::MANIFEST, text.as_bytes())]].concat());
        expect(wanted, to);
    }

    // A changed file with a correct CRC, a file that is not in the list, and a missing file.
    write(&base, &[(DATABASE, &good), ("tables/Dayi.cin", b"bad table")]);
    expect(Code::Damaged, "hash");
    write(&base, &[full, &[("tables/More.cin", table)]].concat());
    expect(Code::Damaged, "extra file");
    write(&base, &full[..1]);
    expect(Code::Damaged, "missing file");

    for name in ["../Dayi.cin", "/Dayi.cin", "C:/Dayi.cin", "a\\b", "a//b", "a/./b", "a/..", "a/", "a./b", "a\u{1}", "nul:x"] {
        write(&manifest(&good, &[(name, "dayi-main", table)]), &[(DATABASE, &good), (name, table)]);
        expect(Code::Unsafe, name);
    }
    write(&base, &[full, &[("TABLES/dayi.cin", table)]].concat());
    expect(Code::Unsafe, "repeated name");

    let many: Vec<String> = (0..package::MAX_FILES + 1).map(|i| format!("f{i}")).collect();
    let many: Vec<(&str, &[u8])> = many.iter().map(|n| (n.as_str(), table)).collect();
    write(&base, &many);
    expect(Code::TooLarge, "number of files");

    // Databases that are not correct, although the package is.
    let check = |change: &dyn Fn(&mut Connection), wanted: Code, what: &str| {
        let path = folder.join("bad.db");
        fs::write(&path, &good).unwrap();
        let mut db = open(&path);
        change(&mut db);
        drop(db);
        let data = fs::read(&path).unwrap();
        write(&manifest(&data, &[]), &[(DATABASE, &data)]);
        expect(wanted, what);
    };
    let run = |sql: &'static std::ffi::CStr| move |db: &mut Connection| db.execute(sql, &[]).unwrap();
    check(&run(c"PRAGMA user_version=4"), Code::Newer, "newer database");
    check(&run(c"PRAGMA user_version=0"), Code::OtherSchema, "no version");
    check(&run(c"DROP TABLE ngram"), Code::OtherSchema, "no table");
    // SQLite before 3.35 has no DROP COLUMN.
    check(&run(c"ALTER TABLE ngram RENAME COLUMN customorder TO other"), Code::OtherSchema, "no column");
    check(&run(c"CREATE VIEW v AS SELECT 1"), Code::OtherSchema, "view");
    check(
        &run(c"CREATE TRIGGER t AFTER INSERT ON ngram BEGIN DELETE FROM ngram; END"),
        Code::OtherSchema,
        "trigger",
    );
    for data in [&b"no database at all, but long enough to be a file"[..], &good[..good.len() / 2]] {
        write(&manifest(data, &[]), &[(DATABASE, data)]);
        expect(Code::Damaged, "damaged database");
    }
    let mut bad = good.clone();
    let end = bad.len();
    bad[end - 4096..].fill(0x5a);
    write(&manifest(&bad, &[]), &[(DATABASE, &bad)]);
    expect(Code::Damaged, "damaged page");
}

#[test]
fn a_small_file_cannot_expand_without_a_limit() {
    let computer = Computer::new(&[("天氣", 40)]);
    let before = computer.state();
    let file = computer.path("bomb.limedb");
    build(&file, &[("a", &vec![0; 1 << 20]), (package::MANIFEST, b"{}")]);
    let good = fs::read(&file).unwrap();
    let find = |data: &[u8]| data.windows(4).position(|w| w == [0x50, 0x4b, 1, 2]).unwrap();
    let start = find(&good);
    // The directory gives a smaller size than the data has.
    let mut bad = good.clone();
    bad[start + 24..start + 28].copy_from_slice(&100u32.to_le_bytes());
    fs::write(&file, &bad).unwrap();
    let reader = Reader::open(File::open(&file).unwrap()).unwrap();
    let mut data = Vec::new();
    let entry: &Entry = &reader.entries[0];
    assert_eq!(code(reader.extract(entry, &mut data)), Code::Damaged);
    assert!(data.len() <= 100);
    drop(reader);
    // The directory gives more data than a package can have.
    bad[start + 24..start + 28].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(&file, &bad).unwrap();
    assert_eq!(code(computer.restore(&file).0), Code::TooLarge);
    // Two names use the same data.
    let second = start + 46 + 1;
    let mut bad = good.clone();
    bad[second + 42..second + 46].fill(0);
    fs::write(&file, &bad).unwrap();
    assert_eq!(code(computer.restore(&file).0), Code::Damaged);
    assert_eq!(computer.state(), before);
}

#[test]
fn an_older_database_gets_the_upgrade_before_the_restore() {
    for version in [1, 2] {
        let old = Computer::new(&[]);
        database(&old.path("data/lime.db"), version, &[("天氣", 40)]);
        let file = old.path("old.limedb");
        old.backup(&file).0.unwrap();
        // The backup keeps the version.
        assert_eq!(open(&old.path("data/lime.db")).number(c"PRAGMA user_version"), Ok(version));
        let new = Computer::new(&[("乙", 5)]);
        new.restore(&file).0.unwrap();
        let live = open(&new.path("data/lime.db"));
        assert_eq!(live.number(c"PRAGMA user_version"), Ok(3));
        assert_eq!(live.number(c"SELECT count(*) FROM ngram WHERE context='@seed'"), Ok(1));
        assert_eq!(new.uses("天氣"), 40);
        // Without the supplied database, no upgrade is possible.
        let state = new.state();
        fs::remove_file(new.path("installed/lime.db")).unwrap();
        assert_eq!(code(new.restore(&file).0), Code::Upgrade);
        assert_eq!(new.state(), state);
    }
}

#[test]
fn the_first_use_and_the_former_name() {
    let first = Computer::new(&[("天氣", 40)]);
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    // A new computer has no personal database.
    let new = Computer::new(&[]);
    let (result, _) = new.restore(&file);
    result.unwrap();
    assert_eq!(new.uses("天氣"), 40);
    assert!(new.generation() > 0);
    // Without a personal and a supplied database, a backup is not possible.
    let empty = Computer::new(&[]);
    fs::remove_file(empty.path("installed/lime.db")).unwrap();
    assert_eq!(code(empty.backup(&empty.path("x.limedb")).0), Code::NoDatabase);
    assert!(!empty.path("x.limedb").exists());
    let (result, lines) = empty.restore(&file);
    result.unwrap();
    assert_eq!(lines[0], "Safety Absent");
    assert_eq!(empty.uses("天氣"), 40);
    // Phrase.db stays in use until DIME renames it.
    let old = Computer::new(&[]);
    database(&old.path("data/Phrase.db"), 3, &[("丙", 7)]);
    old.backup(&old.path("old.limedb")).0.unwrap();
    old.restore(&file).0.unwrap();
    assert!(!old.path("data/lime.db").exists());
    assert_eq!(uses(&old.path("data/Phrase.db"), "天氣"), 40);
    old.restore(&old.path("old.limedb")).0.unwrap();
    assert_eq!(uses(&old.path("data/Phrase.db"), "丙"), 7);
}

#[test]
fn a_write_ahead_database_does_not_change_the_live_mode() {
    let first = Computer::new(&[("天氣", 40)]);
    let source = first.path("wal.db");
    database(&source, 3, &[("甲", 1)]);
    let mut db = open(&source);
    db.query(c"PRAGMA journal_mode=WAL", &[]).unwrap().finish().unwrap();
    drop(db);
    let data = fs::read(&source).unwrap();
    assert_eq!(data[18], 2);
    let file = first.path("wal.limedb");
    let text = manifest(&data, &[]).write();
    build(&file, &[(DATABASE, &data), (package::MANIFEST, &text)]);
    first.restore(&file).0.unwrap();
    assert_eq!(first.uses("甲"), 1);
    assert_eq!(fs::read(first.path("data/lime.db")).unwrap()[18], 1);
}

#[test]
fn a_full_disk_keeps_the_old_database() {
    let computer = Computer::new(&[("天氣", 40)]);
    computer.write("Dayi.cin", b"my table");
    let source = computer.path("big.db");
    database(&source, 3, &[("甲", 1)]);
    let db = open(&source);
    db.execute(c"CREATE TABLE extra AS WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i<2000) SELECT randomblob(1000) AS pad FROM c", &[]).unwrap();
    drop(db);
    let data = fs::read(&source).unwrap();
    let file = computer.path("big.limedb");
    let text = manifest(&data, &[("tables/Dayi.cin", "dayi-main", b"new table")]).write();
    build(&file, &[(DATABASE, &data), ("tables/Dayi.cin", b"new table"), (package::MANIFEST, &text)]);
    let before = computer.state();
    PAGES.set(100);
    let (result, _) = computer.restore(&file);
    PAGES.set(0);
    assert_eq!(code(result), Code::DiskFull);
    assert_eq!(computer.state(), before);
    computer.restore(&file).0.unwrap();
    assert_eq!((computer.uses("甲"), computer.read("Dayi.cin")), (1, b"new table".to_vec()));
    let error = Failure::from(io::Error::from_raw_os_error(112));
    assert_eq!(error.code, Code::DiskFull);
}

#[test]
fn busy_files_and_the_lock() {
    let computer = Computer::new(&[("天氣", 40)]);
    computer.write("Dayi.cin", b"my table");
    computer.write("Phrase.cin", b"my phrases");
    computer.write("DayiConfig.ini", b"FontSize = 20\n");
    let file = computer.path("one.limedb");
    computer.backup(&file).0.unwrap();
    for name in ["Dayi.cin", "Phrase.cin", "DayiConfig.ini"] {
        computer.write(name, b"changed");
    }
    let share = |mode: u32, name: &str| {
        OpenOptions::new().read(true).share_mode(mode).open(computer.path("user").join(name)).unwrap()
    };
    // The first file permits a new name. The second file permits only reads.
    let (renamed, blocked) = (share(7, "Dayi.cin"), share(1, "Phrase.cin"));
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    assert_eq!(computer.read("Dayi.cin"), b"my table");
    assert_eq!(computer.read("Phrase.cin"), b"changed");
    // One failure does not cancel the settings.
    assert_eq!(computer.read("DayiConfig.ini"), b"FontSize = 20\n");
    assert!(lines.iter().any(|l| l.starts_with("Table Failed Phrase.cin")));
    drop((renamed, blocked));
    computer.restore(&file).0.unwrap();
    assert_eq!(computer.read("Phrase.cin"), b"my phrases");
    assert_eq!(names(&computer.path("user")), ["Dayi.cin", "DayiConfig.ini", "Phrase.cin"]);

    // The live files are not a valid target of a backup.
    for path in ["data/lime.db", "data/LIME.DB", "user/dayi.cin", "user/../user/Dayi.cin"] {
        assert_eq!(code(computer.backup(&computer.path(path)).0), Code::LivePath, "{path}");
    }
    let state = computer.state();
    let held = lock(&computer.path("data"), Duration::ZERO).unwrap();
    std::thread::scope(|scope| {
        let backup = scope.spawn(|| code(computer.backup(&computer.path("two.limedb")).0));
        let restore = scope.spawn(|| code(computer.restore(&file).0));
        assert_eq!((backup.join().unwrap(), restore.join().unwrap()), (Code::Busy, Code::Busy));
    });
    drop(held);
    assert_eq!(computer.state(), state);
}

#[test]
fn a_task_during_an_update_of_the_database() {
    let computer = Computer::new(&[("天氣", 3)]);
    let (file, data) = (computer.path("one.limedb"), computer.path("data"));
    computer.backup(&file).0.unwrap();
    let state = computer.state();
    // The update needs more time than the task waits.
    let held = (lock(&data, Duration::ZERO).unwrap(), crate::maintenance::mark_update(&data));
    assert!(held.1.is_some());
    std::thread::scope(|scope| {
        let backup = scope.spawn(|| code(computer.backup(&computer.path("two.limedb")).0));
        let restore = scope.spawn(|| code(computer.restore(&file).0));
        assert_eq!((backup.join().unwrap(), restore.join().unwrap()), (Code::Updating, Code::Updating));
    });
    assert_eq!(Code::Updating as i32, 21);
    // The update is ready in the additional time.
    std::thread::scope(|scope| {
        let backup = scope.spawn(|| computer.backup(&computer.path("two.limedb")).0);
        std::thread::sleep(LOCK_WAIT + UPDATE_WAIT / 3);
        drop(held);
        backup.join().unwrap().unwrap();
    });
    assert_eq!(computer.state(), state);
    // A mark that stayed after a power failure
    fs::write(data.join("database-update.lock"), b"").unwrap();
    assert!(!updating(&data));
    assert!(!data.join("database-update.lock").exists());
}

/// SQLite copies complete pages, also with the deleted rows.
#[test]
fn a_package_does_not_contain_deleted_rows() {
    let computer = Computer::new(&[("天氣", 3)]);
    let live = computer.path("data/lime.db");
    let find = |data: &[u8]| data.windows(12).filter(|w| w == b"deleted-word").count();
    for sql in [
        c"WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<3000) INSERT INTO ngram SELECT '','deleted-word'||i,-9,0,NULL FROM n",
        c"DELETE FROM ngram WHERE word LIKE 'deleted%'",
    ] {
        open(&live).execute(sql, &[]).unwrap();
    }
    assert!(find(&fs::read(&live).unwrap()) > 2000);
    let file = computer.path("one.limedb");
    computer.backup(&file).0.unwrap();
    let reader = Reader::open(File::open(&file).unwrap()).unwrap();
    let mut data = Vec::new();
    reader.extract(reader.entries.iter().find(|e| e.name == DATABASE).unwrap(), &mut data).unwrap();
    assert_eq!(find(&data), 0);
    computer.restore(&file).0.unwrap();
    assert_eq!(computer.uses("天氣"), 3);
    assert_eq!(find(&fs::read(&live).unwrap()), 0);
}

#[test]
fn a_damaged_live_database_can_be_restored() {
    let computer = Computer::new(&[("天氣", 40)]);
    let file = computer.path("one.limedb");
    computer.backup(&file).0.unwrap();
    let live = computer.path("data/lime.db");
    let mut damaged = OpenOptions::new().read(true).write(true).open(&live).unwrap();
    damaged.seek(SeekFrom::End(-4096)).unwrap();
    damaged.write_all(&[0x5a; 4096]).unwrap();
    drop(damaged);
    assert_eq!(code(computer.backup(&computer.path("two.limedb")).0), Code::LiveDatabase);
    assert!(!computer.path("two.limedb").exists());
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    // The safety backup keeps the damaged data, because no other copy exists.
    assert_eq!(lines[0], "Safety Done safety.limedb damaged");
    assert_eq!(computer.uses("天氣"), 40);
}

/// The parent tests start this test in a separate process.
#[test]
fn child_process() {
    let Ok(file) = std::env::var("LIME_RESTORE_CHILD") else {
        return;
    };
    let root = PathBuf::from(std::env::var("LIME_RESTORE_ROOT").unwrap());
    let computer = std::mem::ManuallyDrop::new(Computer { root: Folder(root) });
    let merge = std::env::var("LIME_MERGE_CHILD").is_ok();
    let result = if merge {
        computer.merge(Path::new(&file)).0
    } else if file == "backup" {
        computer.backup(&computer.path("child.limedb")).0
    } else {
        computer.restore(Path::new(&file)).0
    };
    result.unwrap();
}

fn child(computer: &Computer, action: &str, stop: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "dbserver::tests::child_process"])
        .env("LIME_RESTORE_CHILD", action)
        .env("LIME_RESTORE_ROOT", &computer.root.0)
        .env("LIME_STOP_AT", stop)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn a_stop_at_each_step_leaves_old_or_new_data() {
    let first = Computer::new(&[("天氣", 40)]);
    first.write("Dayi.cin", b"new table");
    first.write("DayiConfig.ini", b"new settings");
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    // The number of parts that already have the new data: database, table, settings.
    for (stop, expected) in [
        ("restore-prepared", 0),
        ("backup-copied", 0),
        ("backup-written", 0),
        ("backup-checked", 0),
        ("safety-written", 0),
        ("generation-staged", 0),
        ("database-written", 0),
        ("database-restored", 1),
        ("file-written", 1),
        ("file-dayi-main", 2),
        ("file-dayi-settings", 3),
    ] {
        let computer = Computer::new(&[("天氣", 2)]);
        computer.write("Dayi.cin", b"old table");
        computer.write("DayiConfig.ini", b"old settings");
        let status = child(&computer, file.to_str().unwrap(), stop).wait().unwrap();
        assert!(!status.success(), "{stop}");
        let database = computer.uses("天氣");
        assert_eq!(database, if expected > 0 { 40 } else { 2 }, "{stop}");
        assert_eq!(computer.generation(), i32::from(expected > 0), "{stop}");
        assert!(intact(&mut open(&computer.path("data/lime.db"))).unwrap(), "{stop}");
        let new = |n| if expected > n { "new" } else { "old" };
        assert_eq!(computer.read("Dayi.cin"), format!("{} table", new(1)).as_bytes(), "{stop}");
        assert_eq!(computer.read("DayiConfig.ini"), format!("{} settings", new(2)).as_bytes(), "{stop}");
        // The next restore works and removes the private data of the stopped one.
        computer.restore(&file).0.unwrap();
        assert_eq!(names(&computer.path("data")), ["Backup", "lime.db"], "{stop}");
        assert_eq!(computer.read("DayiConfig.ini"), b"new settings");
    }
    // The first copy of a new computer is complete or absent.
    let computer = Computer::new(&[]);
    let status = child(&computer, file.to_str().unwrap(), "first-database").wait().unwrap();
    assert!(!status.success() && !computer.path("data/lime.db").exists());
    for stop in ["backup-copied", "backup-written", "backup-checked"] {
        let state = first.state();
        fs::write(first.path("child.limedb"), b"earlier backup").unwrap();
        assert!(!child(&first, "backup", stop).wait().unwrap().success());
        assert_eq!(first.state(), state, "{stop}");
        assert_eq!(fs::read(first.path("child.limedb")).unwrap(), b"earlier backup");
    }
}

#[test]
fn learning_and_reads_follow_a_restore() {
    let computer = Computer::new(&[("天氣", 40)]);
    let file = computer.path("one.limedb");
    computer.backup(&file).0.unwrap();
    let live = computer.path("data/lime.db");
    let live = live.to_str().unwrap();
    let word = wide("天氣");
    let mut model = Model::open(live, "", false, false).unwrap();
    model.learn(&[(&[], &word)], 1, ANY_GENERATION).unwrap();
    model.begin().unwrap();
    assert_eq!(model.lookup(&[], &word).unwrap().uses, 41);
    let seen = model.generation;
    model.end().unwrap();
    computer.restore(&file).0.unwrap();
    let mut job = Model::open(live, "", false, false).unwrap();
    assert_eq!(job.learn(&[(&[], &word)], 1, seen), Err(OUTDATED));
    model.begin().unwrap();
    assert_eq!(model.lookup(&[], &word).unwrap().uses, 40);
    let seen = model.generation;
    model.end().unwrap();
    job.learn(&[(&[], &word)], 1, seen).unwrap();
    assert_eq!(computer.uses("天氣"), 41);
    // An open read blocks the restore. The old data stays and a later restore works.
    model.begin().unwrap();
    let start = Instant::now();
    assert_eq!(code(computer.restore(&file).0), Code::DatabaseBusy);
    assert!(start.elapsed() >= BUSY_WAIT);
    model.end().unwrap();
    assert_eq!(computer.uses("天氣"), 41);
    computer.restore(&file).0.unwrap();
    assert_eq!(computer.uses("天氣"), 40);
}

/// A selection that DIME learns in another application, with an own connection
fn learn(live: &Path, word: &str) {
    let mut model = Model::open(live.to_str().unwrap(), "", false, false).unwrap();
    model.learn(&[(&[], &wide(word))], 1, ANY_GENERATION).unwrap();
}

/// The user sees such a selection as learned. A restore replaces the database, so the safety copy must have the selection.
#[test]
fn the_safety_copy_has_each_selection_before_the_replacement() {
    let first = Computer::new(&[("天氣", 40)]);
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    for (moment, log) in [("backup-copied", false), ("safety-written", false), ("generation-staged", false),
        ("backup-copied", true), ("safety-written", true), ("generation-staged", true)]
    {
        let computer = Computer::new(&[("甲", 1)]);
        let live = computer.path("data/lime.db");
        if log {
            open(&live).query(c"PRAGMA journal_mode=WAL", &[]).unwrap().finish().unwrap();
        }
        let (target, mut done) = (live.clone(), false);
        let other = move |name: &str| {
            if name == moment && !std::mem::replace(&mut done, true) {
                learn(&target, "乙");
            }
        };
        let (result, lines) = with_other(other, || computer.restore(&file));
        result.unwrap();
        assert_eq!((computer.uses("天氣"), computer.uses("乙")), (40, -1), "{moment}");
        assert_eq!(lines[..2], ["Safety Done safety.limedb", "Database Done dime.sqlite"], "{moment}");
        // The restore keeps only the complete safety copy.
        let copies = names(&computer.path("data/Backup"));
        assert_eq!(copies.len(), 1, "{moment}");
        computer.restore(&computer.path("data/Backup").join(&copies[0])).0.unwrap();
        assert_eq!((computer.uses("甲"), computer.uses("乙"), computer.uses("天氣")), (1, 1, -1), "{moment} {log}");
    }
}

/// DIME makes its first database during the restore, and the user selects a word.
#[test]
fn a_new_database_during_the_restore_gets_a_safety_copy() {
    let first = Computer::new(&[("天氣", 40)]);
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    let computer = Computer::new(&[]);
    let (live, seed) = (computer.path("data/lime.db"), computer.path("installed/lime.db"));
    let other = move |name: &str| {
        if name == "first-database" && !live.exists() {
            fs::copy(&seed, &live).unwrap();
            learn(&live, "乙");
        }
    };
    with_other(other, || computer.restore(&file)).0.unwrap();
    assert_eq!((computer.uses("天氣"), computer.uses("乙")), (40, -1));
    let copies = names(&computer.path("data/Backup"));
    assert_eq!(copies.len(), 1);
    computer.restore(&computer.path("data/Backup").join(&copies[0])).0.unwrap();
    assert_eq!((computer.uses("天氣"), computer.uses("乙")), (-1, 1));
}

/// The user selects a word during the restore, and the second safety package fails. The database must stay, because no safety
/// package has this selection.
#[test]
fn a_restore_stops_if_the_newest_state_is_not_safe() {
    let first = Computer::new(&[("天氣", 40)]);
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    let computer = Computer::new(&[("甲", 1)]);
    let (data, held) = (computer.path("data"), Cell::new(None));
    let other = move |name: &str| match name {
        "generation-staged" => learn(&data.join("lime.db"), "乙"),
        // Another program, for example a virus scanner, holds the copy.
        "late-copied" => {
            let copy = fs::read_dir(&data).unwrap().filter_map(|entry| Some(OwnFolder::find(&entry.unwrap().path())?.file(LATE))).find(|path| path.is_file());
            held.set(Some(OpenOptions::new().read(true).share_mode(0).open(copy.unwrap()).unwrap()));
        }
        _ => {}
    };
    let (result, lines) = with_other(other, || computer.restore(&file));
    assert_eq!((computer.uses("甲"), computer.uses("乙"), computer.uses("天氣")), (1, 1, -1), "{result:?} {lines:?}");
    assert!(result.is_err());
    assert_eq!(lines[0], "Safety Done safety.limedb");
    assert!(lines[1].starts_with("Safety Failed Backup"), "{lines:?}");
    // The next restore works.
    computer.restore(&file).0.unwrap();
    assert_eq!((computer.uses("甲"), computer.uses("天氣")), (-1, 40));
}

/// A process can stop directly after the replacement. The package with the newest state is complete before it.
#[test]
fn the_newest_state_is_safe_before_the_replacement() {
    let first = Computer::new(&[("天氣", 40)]);
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    let computer = Computer::new(&[("甲", 1)]);
    let (live, folder) = (computer.path("data/lime.db"), computer.path("data/Backup"));
    let (sender, seen) = std::sync::mpsc::channel();
    let other = move |name: &str| match name {
        "generation-staged" => learn(&live, "乙"),
        "database-written" => sender.send(names(&folder)).unwrap(),
        _ => {}
    };
    // Each package has a copy too, and the replacement is the last one.
    let saved = with_other(other, || computer.restore(&file).0.map(|()| seen.try_iter().last().unwrap())).unwrap();
    assert_eq!(saved.len(), 2, "{saved:?}");
    let newest = names(&computer.path("data/Backup"));
    assert_eq!(newest.len(), 1);
    assert!(saved.contains(&newest[0]));
    computer.restore(&computer.path("data/Backup").join(&newest[0])).0.unwrap();
    assert_eq!((computer.uses("甲"), computer.uses("乙")), (1, 1));
}

/// A name alone does not show that lime-core made a file.
#[test]
fn a_backup_deletes_no_file_of_the_user() {
    let computer = Computer::new(&[("天氣", 40)]);
    let output = computer.path("documents");
    let folder = computer.path("data/staging-1-2");
    for path in [&output, &folder] {
        fs::create_dir(path).unwrap();
    }
    let own = format!("one.limedb.{}.tmp", std::process::id());
    let files = [folder.join("notes.txt"), output.join("old.limedb.2024.tmp"), output.join("one.limedb.2024.tmp"), output.join(own)];
    files.iter().for_each(|path| fs::write(path, b"a text of the user").unwrap());
    computer.backup(&output.join("one.limedb")).0.unwrap();
    let lost: Vec<_> = files.iter().filter(|path| fs::read(path).ok().as_deref() != Some(b"a text of the user")).map(|path| path.file_name().unwrap()).collect();
    assert!(lost.is_empty(), "{lost:?}");
}

/// A stopped task leaves its folder, and the user puts files into it. No name and no place makes such a file private.
#[test]
fn a_file_of_the_user_in_a_private_folder_stays() {
    let user = Computer::new(&[("天氣", 40)]);
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    assert!(!child(&user, package.to_str().unwrap(), "restore-prepared").wait().unwrap().success());
    let data = user.path("data");
    let found = fs::read_dir(&data).unwrap().find_map(|entry| OwnFolder::find(&entry.unwrap().path())).unwrap();
    let private = found.file(PREPARED);
    assert!(private.is_file());
    // The names that earlier versions used for private files, next to the private files and in the folder of the database
    let old = ["prepared.db", "learning.db", "backup.db", "proof.db", "late.db", "journal", "in-use", "file-1", "damaged-0", "pending-1", "aside-1",
        "prepared.db-journal", "prepared.db-wal"];
    let mut files: Vec<_> = old.into_iter().map(|name| found.path().join(name)).collect();
    files.extend(old.into_iter().chain(["notes.txt"]).map(|name| private.with_file_name(name)));
    fs::create_dir(found.path().join("package")).unwrap();
    files.push(found.path().join("package/prepared.db"));
    files.iter().for_each(|path| fs::write(path, b"a text of the user").unwrap());
    let lost = || files.iter().filter(|path| fs::read(path).ok().as_deref() != Some(b"a text of the user")).collect::<Vec<_>>();
    for _ in 0..2 {
        user.backup(&user.path("two.limedb")).0.unwrap();
        user.restore(&package).0.unwrap();
        assert!(lost().is_empty(), "{:?}", lost());
        assert!(!private.exists());
        assert_eq!(names(found.path()).iter().filter(|name| found.name(name).is_some()).count(), 1);
    }
    // Without the files of the user, the folder goes away.
    files.iter().for_each(|path| fs::remove_file(path).unwrap());
    fs::remove_dir(found.path().join("package")).unwrap();
    user.backup(&user.path("two.limedb")).0.unwrap();
    assert_eq!(names(&data), ["Backup", "lime.db"]);
}

/// The trial versions of DIME 2.0 wrote private files without a mark.
#[test]
fn a_folder_of_a_trial_version_goes_away() {
    let user = Computer::new(&[("天氣", 40)]);
    let database = fs::read(user.path("data/lime.db")).unwrap();
    let proof = &b"lime-core made this folder for a backup or a restore, and it deletes the folder after that.\r\n"[..];
    let folder = |number: i32, files: &[(&str, &[u8])]| {
        let path = user.path(&format!("data/staging-77-{number}"));
        for (name, data) in files {
            fs::create_dir_all(path.join(name).parent().unwrap()).unwrap();
            fs::write(path.join(name), data).unwrap();
        }
        path
    };
    let gone = [
        folder(1, &[("in-use", b""), ("backup.db", &database)]),
        folder(2, &[("lime-core.txt", proof), ("package/prepared.db", &database), ("package/prepared.db-journal", b"")]),
    ];
    let stays = [
        folder(3, &[("package/prepared.db", b"a text of the user")]),
        folder(4, &[("package/prepared.db", &database), ("package/notes.txt", b"mine")]),
        folder(5, &[("lime-core.txt", b"mine")]),
        folder(6, &[("in-use", b""), ("backup.db", &database)]),
    ];
    // A task of the trial version is at work.
    let marker = OpenOptions::new().write(true).share_mode(0).open(stays[3].join("in-use")).unwrap();
    user.backup(&user.path("one.limedb")).0.unwrap();
    assert_eq!(gone.each_ref().map(|path| path.exists()), [false; 2]);
    assert_eq!(stays.each_ref().map(|path| fs::read_dir(path).unwrap().count()), [1, 1, 1, 2]);
    assert_eq!(fs::read_dir(stays[1].join("package")).unwrap().count(), 2);
    drop(marker);
    user.backup(&user.path("two.limedb")).0.unwrap();
    assert!(!stays[3].exists());
}

/// Another program writes a file of the user after the safety backup. The restore must not replace this data, because no safety
/// backup has it.
#[test]
fn a_restore_does_not_replace_a_competing_write() {
    let first = Computer::new(&[("天氣", 40)]);
    first.write("Dayi.cin", b"table of the package");
    first.write("DayiConfig.ini", b"settings of the package");
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    // The other program changes the file in place, replaces it, or makes the first one. A read-only file needs the second way to
    // replace a file.
    for (before, atomic, protected) in [(Some("old"), false, false), (Some("old"), true, false), (None, false, false), (Some("old"), true, true)] {
        let user = Computer::new(&[("天氣", 1)]);
        if let Some(text) = before {
            user.write("Dayi.cin", text.as_bytes());
        }
        let (path, new, mut done) = (user.path("user/Dayi.cin"), user.path("new.cin"), false);
        let other = move |name: &str| {
            if name != "database-restored" || std::mem::replace(&mut done, true) {
                return;
            }
            if atomic {
                fs::write(&new, b"the user saved this").unwrap();
                fs::rename(&new, &path).unwrap();
            } else {
                fs::write(&path, b"the user saved this").unwrap();
            }
            regression::read_only(&path, protected);
        };
        let (result, lines) = with_other(other, || user.restore(&package));
        result.unwrap();
        let case = format!("{before:?} {atomic} {protected}: {lines:?}");
        assert_eq!(user.read("Dayi.cin"), b"the user saved this", "{case}");
        assert!(lines.contains(&"Table Failed Dayi.cin changed".to_string()), "{case}");
        // An error in one file does not cancel the others.
        assert_eq!(user.read("DayiConfig.ini"), b"settings of the package", "{case}");
        assert_eq!(names(&user.path("user")), ["Dayi.cin", "DayiConfig.ini"], "{case}");
        // The next restore has a safety backup with the new data.
        user.restore(&package).0.unwrap();
        assert_eq!(user.read("Dayi.cin"), b"table of the package", "{case}");
        let safety = files::safety_backups(&user.path("data/Backup")).pop().unwrap().1;
        user.restore(&safety).0.unwrap();
        assert_eq!(user.read("Dayi.cin"), b"the user saved this", "{case}");
        regression::read_only(&user.path("user/Dayi.cin"), false);
    }
}

/// A program that holds the file for a change can write at each moment.
#[test]
fn a_restore_does_not_replace_a_file_in_use() {
    let first = Computer::new(&[("天氣", 40)]);
    first.write("Dayi.cin", b"table of the package");
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    let user = Computer::new(&[("天氣", 1)]);
    user.write("Dayi.cin", b"old");
    // FILE_SHARE_READ, FILE_SHARE_WRITE and FILE_SHARE_DELETE
    let mut file = OpenOptions::new().write(true).share_mode(7).open(user.path("user/Dayi.cin")).unwrap();
    let (result, lines) = user.restore(&package);
    result.unwrap();
    file.write_all(b"new").unwrap();
    drop(file);
    assert_eq!(user.read("Dayi.cin"), b"new", "{lines:?}");
    assert_eq!(names(&user.path("user")), ["Dayi.cin"]);
}

/// Two programs write the same backup file. The user permitted only the replacement of the file that was there at the start.
#[test]
fn a_backup_does_not_replace_a_competing_file() {
    let user = Computer::new(&[("天氣", 40)]);
    let output = user.path("one.limedb");
    for existing in [false, true] {
        if existing {
            fs::write(&output, b"old backup").unwrap();
        }
        let path = output.clone();
        let other = move |name: &str| {
            if name == "backup-checked" {
                fs::write(&path, b"another program").unwrap();
            }
        };
        assert!(with_other(other, || user.backup(&output)).0.is_err());
        assert_eq!(fs::read(&output).unwrap(), b"another program");
        assert_eq!(names(&user.root.0), ["data", "installed", "one.limedb", "user"]);
        user.backup(&output).0.unwrap();
        assert!(Reader::open(File::open(&output).unwrap()).is_ok());
        fs::remove_file(&output).unwrap();
    }
}

/// A file that Windows does not delete now has words of the user. Its record stays until a later task deletes the file.
#[test]
fn a_deletion_record_stays_as_long_as_its_file() {
    let user = Computer::new(&[("天氣", 40)]);
    let data = user.path("data");
    let left = || names(&user.root.0).into_iter().filter(|name| name.ends_with(".tmp")).collect::<Vec<_>>();
    let folders = || names(&data).into_iter().filter(|name| files::is_staging(name)).count();
    // A stop before the new file, and one directly after it
    for (stop, count) in [("pending-recorded", 0), ("pending-created", 1), ("backup-written", 1)] {
        assert!(!child(&user, "backup", stop).wait().unwrap().success());
        assert_eq!((left().len(), folders()), (count, 1), "{stop}");
        user.backup(&user.path("two.limedb")).0.unwrap();
        assert_eq!((left().len(), folders()), (0, 0), "{stop}");
    }
    // Another program holds the file during the next tasks: without any access for others, and only without a deletion
    for mode in [0, 3] {
        assert!(!child(&user, "backup", "backup-written").wait().unwrap().success());
        let held = OpenOptions::new().read(true).share_mode(mode).open(user.path(&left()[0])).unwrap();
        for _ in 0..2 {
            user.backup(&user.path("two.limedb")).0.unwrap();
            assert_eq!((left().len(), folders()), (1, 1), "{mode}");
        }
        // The other private files do not wait for it.
        let folder = fs::read_dir(&data).unwrap().find_map(|entry| OwnFolder::find(&entry.unwrap().path())).unwrap();
        let rest: Vec<_> = names(folder.path()).iter().filter_map(|name| Some(folder.name(name)?.to_string())).collect();
        assert!(rest.len() == 1 && rest[0].starts_with(PENDING), "{rest:?}");
        // Another program can also hold the record.
        let record = OpenOptions::new().read(true).share_mode(0).open(folder.file(&rest[0])).unwrap();
        drop(held);
        user.backup(&user.path("two.limedb")).0.unwrap();
        assert_eq!((left().len(), folders()), (1, 1), "{mode}");
        drop(record);
        user.backup(&user.path("two.limedb")).0.unwrap();
        assert_eq!((left().len(), folders()), (0, 0), "{mode}");
    }
    // The task that made the file did not stop, but the file was in use at its end.
    let staging = Staging::new(&data).unwrap();
    let (pending, file) = Pending::new(&user.path("three.limedb"), &staging).unwrap();
    drop((pending, staging));
    assert_eq!((left().len(), folders()), (0, 0), "a closed file");
    drop(file);
    let staging = Staging::new(&data).unwrap();
    let (pending, file) = Pending::new(&user.path("three.limedb"), &staging).unwrap();
    let held = OpenOptions::new().read(true).share_mode(3).open(user.path(&left()[0])).unwrap();
    drop((pending, file, staging));
    assert_eq!((left().len(), folders()), (1, 1));
    drop(held);
    user.backup(&user.path("two.limedb")).0.unwrap();
    assert_eq!((left().len(), folders()), (0, 0));
}

/// The user removes a USB disk after a stop. The file on it still has words, so the record stays until the disk is there again.
#[test]
fn a_deletion_record_waits_for_an_absent_disk() {
    let user = Computer::new(&[("天氣", 40)]);
    fs::create_dir(user.path("documents")).unwrap();
    let path = user.path("documents/a.tmp");
    let record = files::record(&[&path]).unwrap();
    // The folder is gone, and its disk is there.
    fs::remove_dir(user.path("documents")).unwrap();
    assert!(files::remove_recorded(&record, None));
    // The same path on another disk, and a drive that is not there
    let mut other = record.clone();
    other[0] ^= 1;
    assert!(!files::remove_recorded(&other, None));
    let free = (b'D'..=b'Z').rev().map(|letter| format!("{}:\\", letter as char)).find(|root| !Path::new(root).exists()).unwrap();
    let absent: Vec<u8> = record[..4].iter().copied().chain(wide(&format!("{free}a.tmp\0")).into_iter().flat_map(u16::to_le_bytes)).chain(*b"END\n").collect();
    assert!(!files::remove_recorded(&absent, None));
    // A part of a record: the task stopped before it made the file.
    assert!(files::remove_recorded(&record[..record.len() - 1], None) && files::remove_recorded(&[], None));
}

/// The table editor of DIME uses this name for the old table while it saves a new one. A backup or a restore must not touch it.
#[test]
fn the_files_of_a_save_in_dime_stay() {
    let user = Computer::new(&[("天氣", 40)]);
    user.write("Dayi.cin", b"table");
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    for (old, table) in [("table", "table"), ("old table", "table"), ("old table", "new table")] {
        user.write("Dayi.cin", table.as_bytes());
        user.write("Dayi.cin.dime-old", old.as_bytes());
        user.write("Dayi.cin.dime-commit", b"record");
        user.backup(&user.path("two.limedb")).0.unwrap();
        user.restore(&package).0.unwrap();
        assert_eq!(names(&user.path("user")), ["Dayi.cin", "Dayi.cin.dime-commit", "Dayi.cin.dime-old"]);
        assert_eq!(user.read("Dayi.cin.dime-old"), old.as_bytes());
    }
}

/// A computer without a database can have own tables and settings. The restore replaces them.
#[test]
fn the_safety_copy_does_not_need_a_database() {
    let first = Computer::new(&[("天氣", 40)]);
    first.write("Dayi.cin", b"new table");
    first.write("DayiConfig.ini", b"new settings");
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    let computer = Computer::new(&[]);
    fs::remove_file(computer.path("installed/lime.db")).unwrap();
    computer.write("Dayi.cin", b"my table");
    computer.write("DayiConfig.ini", b"my settings");
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    assert_eq!(lines[..2], ["Safety Done safety.limedb", "Database Done dime.sqlite"]);
    assert_eq!((computer.read("Dayi.cin"), computer.uses("天氣")), (b"new table".to_vec(), 40));
    // The safety copy brings the files back. It has no database, so the present one stays.
    let copies = names(&computer.path("data/Backup"));
    let safety = computer.path("data/Backup").join(&copies[0]);
    let mut lines = Vec::new();
    Prepared::open(computer.profile(), &safety).unwrap().describe(&mut |p, s, n, d| lines.push(line(p, s, n, d)));
    assert_eq!(lines[1..], ["Database Absent", "Table Done Dayi.cin", "Settings Done DayiConfig.ini"]);
    let (result, lines) = computer.restore(&safety);
    result.unwrap();
    assert_eq!(lines, ["Safety Done safety.limedb", "Database Absent", "Table Done Dayi.cin", "Settings Done DayiConfig.ini"]);
    assert_eq!((computer.read("Dayi.cin"), computer.read("DayiConfig.ini")), (b"my table".to_vec(), b"my settings".to_vec()));
    assert_eq!(computer.uses("天氣"), 40);
}

#[test]
fn the_time_is_in_utc() {
    let text = now();
    assert_eq!(text.len(), 20);
    let shell = Command::new("powershell")
        .args(["-NoProfile", "-Command", "(Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH')"])
        .output()
        .unwrap();
    let hour = String::from_utf8(shell.stdout).unwrap();
    // The hour can change between the two calls.
    assert!(text.starts_with(hour.trim()) || text[14..16] == *"00" || text[14..16] == *"59", "{text} {hour}");
}

/// The learning of the tables of LIME and of a later version
#[test]
fn a_backup_and_a_restore_keep_unknown_prefixes() {
    let (first, second) = (Computer::new(&[("天氣", 4)]), Computer::new(&[]));
    let rows = "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#cj5/a','明',NULL,2,NULL),('@#later9/a #later9/b','明日',NULL,3,-1)";
    crate::common::run(&open(&first.path("data/lime.db")), rows).unwrap();
    let file = first.path("copy.limedb");
    first.backup(&file).0.unwrap();
    second.restore(&file).0.unwrap();
    let query = "SELECT context,word,userscore,customorder FROM ngram WHERE context LIKE '@#%' ORDER BY context";
    let found = crate::fixture::rows(&open(&second.path("data/lime.db")), query);
    assert_eq!(found, ["@#cj5/a|明|2|~", "@#later9/a #later9/b|明日|3|-1"]);
}
