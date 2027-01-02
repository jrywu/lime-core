//! These tests use only the C functions and generated data, so they run on each system.
use super::*;
use crate::common::{count, create_tables, run as sql_run};
use std::collections::HashMap;

mod known_tables;
mod upgrade_106;

struct Fixture {
    folder: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// The callbacks write here.
#[derive(Default)]
struct Seen {
    lines: Vec<String>,
    progress: Vec<(i32, u64, u64)>,
    stop_after: Option<usize>,
}

unsafe extern "C" fn on_progress(context: *mut c_void, phase: i32, done: u64, total: u64) -> i32 {
    let seen = unsafe { &mut *context.cast::<Seen>() };
    seen.progress.push((phase, done, total));
    i32::from(seen.stop_after.is_some_and(|n| seen.progress.len() > n))
}

unsafe extern "C" fn on_report(
    context: *mut c_void, part: i32, status: i32, name: Utf8, added: u64, changed: u64, skipped: u64, detail: Utf8,
) {
    let text = |t: &Utf8| String::from_utf8(unsafe { std::slice::from_raw_parts(t.data, t.size) }.to_vec()).unwrap();
    let seen = unsafe { &mut *context.cast::<Seen>() };
    seen.lines.push(format!("{part} {status} {} {added}/{changed}/{skipped} {}", text(&name), text(&detail)).trim_end().to_string());
}

const OK: FileResult = FileResult { code: 0, sqlite: 0 };

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!("lime-檔案-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        fs::create_dir(folder.join("temp")).unwrap();
        let result = Self { folder };
        let db = Connection::create(&result.path("lime.db")).unwrap();
        create_tables(&db).unwrap();
        for text in [
            "PRAGMA user_version=105",
            "INSERT INTO ez(code,word,score) VALUES('a','字',5),('ab','詞語',3)",
            "INSERT INTO related(pword,cword,score) VALUES('學','習',2)",
        ] {
            sql_run(&db, text).unwrap();
        }
        result
    }

    fn path(&self, name: &str) -> String {
        self.folder.join(name).to_str().unwrap().to_string()
    }

    fn open(&self, name: &str) -> Connection {
        Connection::open(&self.path(name), false).unwrap()
    }

    fn count(&self, name: &str, sql: &str) -> i32 {
        count(&self.open(name), sql).unwrap()
    }

    /// A DIME package with the learning of `lime_ez` and a kept `cj` table.
    fn package(&self) {
        let db = Connection::create(&self.path("dime.db")).unwrap();
        create_tables(&db).unwrap();
        for text in [
            "CREATE TABLE ngram(context TEXT NOT NULL, word TEXT NOT NULL, basescore REAL, userscore INTEGER NOT NULL DEFAULT 0,
            customorder INTEGER, PRIMARY KEY(context,word)) WITHOUT ROWID",
            "INSERT INTO metadata VALUES('ngram_schema','3')",
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','供應',-1,0,NULL),('','天氣',-2,7,NULL)",
            "INSERT INTO ez(code,word,score) VALUES('a','字',9),('z','別',0)",
            "CREATE TABLE lime_cj AS SELECT * FROM cj",
            "INSERT INTO lime_cj(_id,code,word,score) VALUES(1,'a','日',4),(2,'b','月',0)",
            "PRAGMA user_version=105",
        ] {
            sql_run(&db, text).unwrap();
        }
        drop(db);
        self.write_package("dime.db", "DIME");
    }

    fn write_package(&self, database: &str, product: &str) {
        let output = self.path("backup.limedb");
        let _ = fs::remove_file(&output);
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(output).unwrap();
        let mut writer = Writer::new(file);
        let mut files = Vec::new();
        for (path, role, data) in [
            ("databases/dime.sqlite", "database", fs::read(self.path(database)).unwrap_or_default()),
            ("preferences/windows/DayiConfig.ini", "dayi-settings", b"A = 1".to_vec()),
        ] {
            if role == "database" && database.is_empty() {
                continue;
            }
            let (size, sha256) = writer.add(path, &mut &data[..], true).unwrap();
            files.push(package::Item { path: path.into(), role: role.into(), size, sha256 });
        }
        let manifest = Manifest {
            product: product.into(), platform: "windows".into(), version: "2".into(), created: check::now(),
            database: if database.is_empty() { "" } else { "databases/dime.sqlite" }.into(), schema: SCHEMA.into(), schema_version: 105, ngram_schema: 3,
            ngram_data: 1, model: true, converter: String::new(), tables: Vec::new(), files,
        };
        writer.add(package::MANIFEST, &mut &manifest.write()[..], true).unwrap();
        writer.finish().unwrap();
    }

    fn call(&self, seen: &mut Seen, work: impl FnOnce(&dyn Fn(&'static str) -> Utf8, *mut c_void) -> FileResult) -> FileResult {
        let texts = ["lime.db", "backup.limedb", "temp", "prefs.json", "out.limedb"].map(|n| (n, self.path(n)));
        let find = |name: &str| Utf8::view(&texts.iter().find(|t| t.0 == name).unwrap().1);
        let result = work(&find, (seen as *mut Seen).cast());
        // SQLite left no file, and the temporary folder is empty. The SQLite of Apple keeps the log of the live file.
        // `kept.txt` shows that a test made such files.
        let kept = cfg!(target_vendor = "apple") || Path::new(&self.path("kept.txt")).exists();
        for side in ["-wal", "-shm"] {
            assert!(kept || !Path::new(&self.path(&format!("lime.db{side}"))).exists());
        }
        // An old journal without pages can stay after a call that writes nothing.
        let journal = self.path("lime.db-journal");
        assert!(!Path::new(&journal).exists() || !old_is_hot(&journal));
        assert_eq!(fs::read_dir(self.path("temp")).unwrap().count(), 0);
        result
    }

    /// Put a journal next to the file, as a stopped process does. Return the bytes of the file before the write.
    /// `hot`: SQLite must roll back the pages of the write. `half`: a stop during this rollback.
    fn leave_journal(&self, name: &str, kind: &str) -> Vec<u8> {
        let (file, journal) = (self.path(name), self.path(&format!("{name}-journal")));
        let clean = fs::read(&file).unwrap();
        // The write is complete in a copy, and the test makes its journal. SQLite does not write the journal of an open
        // transaction at the same time on each system.
        let copy = self.path("written.db");
        fs::copy(&file, &copy).unwrap();
        let db = self.open("written.db");
        db.once(c"PRAGMA journal_mode=DELETE").unwrap().finish().unwrap();
        sql_run(&db, &format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<900)
            INSERT INTO ez(code,word,score) SELECT 'zz','未完'||i,7 FROM n")).unwrap();
        drop(db);
        let mut pages = fs::read(&copy).unwrap();
        fs::remove_file(&copy).unwrap();
        let mut old = rollback_journal(&clean);
        assert!(pages != clean);
        match kind {
            "none" => return clean,
            "empty" => old.clear(),
            "zeros" => old[..512].fill(0),
            _ => {
                if kind == "half" {
                    let half = clean.len() / 8192 * 4096;
                    pages[..half].copy_from_slice(&clean[..half]);
                }
                fs::write(&file, pages).unwrap();
            }
        }
        fs::write(&journal, old).unwrap();
        clean
    }

    fn convert(&self, seen: &mut Seen) -> FileResult {
        self.call(seen, |p, c| unsafe { lime_convert_files(p("lime.db"), Some(on_progress), Some(on_report), c) })
    }

    fn update(&self, seen: &mut Seen, supplied: &str) -> FileResult {
        let supplied = self.path(supplied);
        self.call(seen, |p, c| unsafe { lime_related_update(p("lime.db"), Utf8::view(&supplied), Some(on_progress), Some(on_report), c) })
    }

    /// A download file with supplied rows. The words are 前 and the text.
    fn supplied(&self, name: &str, rows: &[(&str, i32)]) {
        let db = Connection::create(&self.path(name)).unwrap();
        sql_run(&db, "CREATE TABLE related(_id INTEGER PRIMARY KEY AUTOINCREMENT, pword, cword, score integer default 0 not null, basescore integer default 0)").unwrap();
        for (word, base) in rows {
            sql_run(&db, &format!("INSERT INTO related(pword,cword,basescore) VALUES('前','{word}',{base})")).unwrap();
        }
        drop(db);
        self.publish(name);
    }

    /// Give a file the list of its rows, as we do for each table that we publish.
    fn publish(&self, name: &str) {
        merge::pairs::publish(&self.path(name));
    }

    fn merge(&self, seen: &mut Seen) -> FileResult {
        self.call(seen, |p, c| unsafe {
            lime_merge_files(p("lime.db"), p("backup.limedb"), p("temp"), Some(on_progress), Some(on_report), c)
        })
    }
}

/// A complete journal with all old pages, in the format of https://www.sqlite.org/fileformat.html#the_rollback_journal
fn rollback_journal(clean: &[u8]) -> Vec<u8> {
    const NONCE: u32 = 7;
    let size = usize::from(u16::from_be_bytes([clean[16], clean[17]]));
    assert!(size >= 512 && clean.len() % size == 0);
    let count = (clean.len() / size) as u32;
    let mut result = vec![0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
    for number in [count, NONCE, count, 512, size as u32] {
        result.extend(number.to_be_bytes());
    }
    result.resize(512, 0);
    for (number, page) in (1u32..).zip(clean.chunks(size)) {
        let bytes = (1..).map_while(|i| (size.checked_sub(200 * i)).filter(|&place| place > 0));
        let sum = bytes.fold(NONCE, |sum, place| sum.wrapping_add(page[place].into()));
        result.extend(number.to_be_bytes());
        result.extend(page);
        result.extend(sum.to_be_bytes());
    }
    result
}

/// The safety copy of a computer without a database has the settings and no database. There is nothing to merge.
#[test]
fn a_package_without_a_database() {
    let f = Fixture::new();
    let before = fs::read(f.path("lime.db")).unwrap();
    for (product, code) in [("DIME", 2), ("LIME", 6)] {
        f.write_package("", product);
        assert_eq!(f.merge(&mut Seen::default()), FileResult { code, sqlite: 0 }, "{product}");
        assert!(fs::read(f.path("lime.db")).unwrap() == before);
    }
}

/// SQLite leaves a journal that is not hot next to the file, for example from the mode TRUNCATE or from a restore of LIME for
/// Android. Such a file must not look like another user of the database. A hot journal has the old pages of a stopped write.
#[test]
fn a_leftover_journal_stops_no_function() {
    let check = |function: &str| {
        let name = "lime.db";
        for kind in ["empty", "zeros", "hot", "log"] {
            let f = Fixture::new();
            assert_eq!(f.convert(&mut Seen::default()), OK);
            f.package();
            f.supplied("new.db", &[("新", 9)]);
            if kind == "log" {
                // Apple systems leave these files after a change from WAL to DELETE.
                fs::write(f.path("kept.txt"), b"").unwrap();
                fs::write(f.path("lime.db-wal"), b"").unwrap();
                fs::write(f.path("lime.db-shm"), vec![0; 32768]).unwrap();
                assert_eq!(unsafe { lime_learning_settle(Utf8::view(&f.path(name))) }, OK);
            } else {
                f.leave_journal(name, kind);
            }
            let mut seen = Seen::default();
            let result = match function {
                "convert" => f.convert(&mut seen),
                "learning" => f.call(&mut seen, |p, c| unsafe {
                    lime_learning_update(p("lime.db"), Some(on_progress), Some(on_report), c)
                }),
                "merge" => f.merge(&mut seen),
                "related" => f.update(&mut seen, "new.db"),
                _ => f.call(&mut seen, |p, c| unsafe {
                    let none = Utf8 { data: std::ptr::null(), size: 0 };
                    lime_package_write(p("lime.db"), none, p("out.limedb"), Some(on_progress), Some(on_report), c)
                }),
            };
            assert_eq!(result, OK, "{function} {name} {kind}");
            assert_eq!(f.count("lime.db", "SELECT count(*) FROM ez WHERE word LIKE '未完%'"), 0, "{function} {name} {kind}");
            assert_eq!(f.count("lime.db", "SELECT count(*) FROM pragma_integrity_check WHERE integrity_check<>'ok'"), 0);
            assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE context NOT LIKE '@#%' AND word IN('詞語','習')"), 2);
        }
    };
    std::thread::scope(|scope| {
        for function in ["convert", "learning", "merge", "related", "package"] {
            scope.spawn(move || check(function));
        }
    });
}

fn old_is_hot(journal: &str) -> bool {
    fs::read(journal).unwrap().first().is_some_and(|&byte| byte != 0)
}

/// The live file is complete after the call, with the same bytes as before the stopped write.
#[test]
fn settle_the_live_database() {
    let settle = |f: &Fixture| unsafe { lime_learning_settle(Utf8::view(&f.path("lime.db"))) };
    let f = Fixture::new();
    // A missing file
    assert_eq!(unsafe { lime_learning_settle(Utf8::view(&f.path("missing.db"))) }, FileResult { code: 2, sqlite: 0 });
    assert_eq!(fs::read_dir(&f.folder).unwrap().count(), 2);
    assert_eq!(unsafe { lime_learning_settle(Utf8 { data: std::ptr::null(), size: 0 }) }.code, 18);
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let (file, journal) = (f.path("lime.db"), f.path("lime.db-journal"));
    let clean = fs::read(&file).unwrap();
    let time = || fs::metadata(&file).unwrap().modified().unwrap();
    let before = time();
    assert_eq!(settle(&f), OK);
    assert!(before == time(), "a call without a journal writes nothing");
    for kind in ["empty", "zeros", "hot", "half"] {
        assert!(f.leave_journal("lime.db", kind) == clean);
        // A session only reads, so SQLite cannot repair the file for it. This is LIME_READ_ONLY. On other systems than
        // Windows, the reader opens the file also for writing (sqlite.rs), so SQLite repairs it.
        let refused = cfg!(windows) && old_is_hot(&journal);
        let read = Connection::open(&file, true).unwrap().number(c"SELECT count(*) FROM ngram");
        assert_eq!(read.map(|_| ()).map_err(|error| error & 255), if refused { Err(8) } else { Ok(()) });
        // The repair takes back only the write that did not end. All complete writes stay.
        assert!(refused || fs::read(&file).unwrap() == clean, "{kind}");
        for _ in 0..2 {
            assert_eq!(settle(&f), OK, "{kind}");
            assert!(!Path::new(&journal).exists(), "{kind}");
            assert!(fs::read(&file).unwrap() == clean, "{kind}");
        }
    }
    // Another connection uses the file: a read with an old journal, and a write with its own journal.
    for write in [false, true] {
        f.leave_journal("lime.db", if write { "none" } else { "empty" });
        let mut db = f.open("lime.db");
        let start = if write { c"BEGIN IMMEDIATE" } else { c"BEGIN" };
        db.query(start, &[]).unwrap().finish().unwrap();
        let work = if write { "UPDATE ngram SET userscore=9" } else { "CREATE TEMP TABLE x AS SELECT * FROM main.ngram" };
        sql_run(&db, work).unwrap();
        let old = (fs::read(&file).unwrap(), fs::metadata(&journal).map(|file| file.len()).ok());
        assert!(old.1.is_some());
        let start = std::time::Instant::now();
        assert_eq!(settle(&f).code, 11, "{write}");
        assert!(start.elapsed().as_secs_f64() < 2.0);
        assert!(old == (fs::read(&file).unwrap(), fs::metadata(&journal).map(|file| file.len()).ok()));
        sql_run(&db, "ROLLBACK").unwrap();
        drop(db);
        assert_eq!(settle(&f), OK);
        assert!(!Path::new(&journal).exists() && fs::read(&file).unwrap() == clean);
    }
    // An old empty journal next to a file in the mode WAL
    f.open("lime.db").query(c"PRAGMA journal_mode=WAL", &[]).unwrap().finish().unwrap();
    fs::write(&journal, b"").unwrap();
    for _ in 0..2 {
        assert_eq!(settle(&f), OK);
        assert!(!Path::new(&journal).exists());
        assert_eq!(fs::read(&file).unwrap()[18..20], [2, 2]);
    }
    // The mode WAL stays, and the committed rows of the log come into the file.
    let mut db = f.open("lime.db");
    for sql in [c"PRAGMA journal_mode=WAL", c"PRAGMA wal_autocheckpoint=0", c"UPDATE ngram SET userscore=77"] {
        db.query(sql, &[]).unwrap().finish().unwrap();
    }
    let log = f.path("lime.db-wal");
    let copy = (fs::read(&file).unwrap(), fs::read(&log).unwrap());
    drop(db);
    fs::write(&file, copy.0).unwrap();
    fs::write(&log, copy.1).unwrap();
    assert_eq!(settle(&f), OK);
    assert!(!Path::new(&log).exists());
    assert_eq!(fs::read(&file).unwrap()[18..20], [2, 2]);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE userscore<>77"), 0);
}

/// A database of the user can have each content. A view or a trigger in it must not call a function with an effect, and a
/// row can be without its parent.
#[test]
fn a_database_of_the_user_opens_with_the_safe_settings() {
    let f = Fixture::new();
    let db = open(Path::new(&f.path("lime.db"))).unwrap();
    assert_eq!(count(&db, "SELECT trusted_schema FROM pragma_trusted_schema").unwrap(), 0);
    // SQLite of Windows and of Apple has this setting without the line in sqlite.rs.
    assert_eq!(count(&db, "SELECT foreign_keys FROM pragma_foreign_keys").unwrap(), 0);
}

#[test]
fn convert_works_one_time() {
    let f = Fixture::new();
    sql_run(&f.open("lime.db"), "PRAGMA journal_mode=WAL").ok();
    let mut seen = Seen::default();
    assert_eq!(f.convert(&mut seen), OK);
    assert_eq!(seen.lines, ["5 0 ngram 2/0/0 merged phrases=1 pairs=1 characters=1 long=0 signs=0"]);
    assert_eq!(f.count("lime.db", "SELECT total(userscore) FROM ngram WHERE context NOT LIKE '@#%'"), 5);
    assert_eq!(f.count("lime.db", "SELECT total(userscore) FROM ngram WHERE context LIKE '@#ez/%'"), 8);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram INDEXED BY imported WHERE customorder<0"), 0);
    assert_eq!(fs::read(f.path("lime.db")).unwrap()[18..20], [2, 2], "the mode of LIME stays");
    // Learning that is only in the tables stays there, and the report has the number.
    sql_run(&f.open("lime.db"), "UPDATE ez SET score=8 WHERE code='ab'").unwrap();
    let mut seen = Seen::default();
    assert_eq!(f.convert(&mut seen), OK);
    assert_eq!(seen.lines, ["5 2 ngram 0/0/1 converted-before only-in-tables=1"]);
    // The callbacks are not necessary.
    let result = f.call(&mut seen, |p, _| unsafe { lime_convert_files(p("lime.db"), None, None, std::ptr::null_mut()) });
    assert_eq!(result, OK);
}

#[test]
fn merge_a_backup_of_dime() {
    let f = Fixture::new();
    f.package();
    let mut seen = Seen::default();
    assert_eq!(f.merge(&mut seen), OK);
    let wanted = [
        "5 0 ngram 3/0/0 merged phrases=1 pairs=1 characters=1 long=0 signs=0",
        "5 0 cj 2/0/0 added",
        "5 6 ez 0/1/1 partial other-table=1",
        "5 0 related 0/0/0 merged",
        "4 3 preferences/windows/DayiConfig.ini 0/0/0",
    ];
    assert_eq!(seen.lines, wanted);
    assert_eq!(f.count("lime.db", "SELECT score FROM ez WHERE code='a'"), 9);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE context NOT LIKE '@#%'"), 3);
    for phase in 0..3 {
        let last = seen.progress.iter().rev().find(|p| p.0 == phase).unwrap();
        assert!(phase == 1 || last.1 == last.2 && last.1 != 0, "{phase} {last:?}");
    }
    assert!(seen.progress.windows(2).all(|p| p[0].0 != p[1].0 || p[0].1 <= p[1].1));
    // A second merge changes no row.
    let before = fs::read(f.path("lime.db")).unwrap().len();
    let mut seen = Seen::default();
    assert_eq!(f.merge(&mut seen), OK);
    assert!(seen.lines.iter().all(|l| !l.starts_with("5 ") || l.contains(" 0/0/")), "{:?}", seen.lines);
    assert_eq!(fs::read(f.path("lime.db")).unwrap().len(), before);
}

/// A session of the 連打 search has the database open. After its close, the functions can use the file.
#[cfg(feature = "continuous")]
#[test]
fn a_closed_search_gives_the_database_back() {
    use crate::ld_ffi::tests::Desk;
    let f = Fixture::new();
    f.package();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let database = f.path("lime.db");
    sql_run(&f.open("lime.db"), "INSERT INTO ngram(context,word,basescore) VALUES('','天氣',-2.75),('@wu0','天',-1.0),('~天','氣',-4.0)").unwrap();
    // The session shows the rows of a model only if the model is complete.
    sql_run(&f.open("lime.db"), "INSERT OR REPLACE INTO metadata(key,value) VALUES('ngram_data','1')").unwrap();
    let mut desk = Desk::new(&[("wu0", "天"), ("fu4", "器"), ("fu4", "氣")]);
    let mut before = 0;
    for round in 0..3 {
        let ld = desk.open(&database, true);
        let found = ld.search("wu0fu4").unwrap();
        assert_eq!((found[0].text.as_str(), found[0].flags), ("天氣", u32::from(round > 0)));
        ld.close();
        // Windows refuses this change while the file is open.
        fs::rename(&database, f.path("other.db")).unwrap();
        fs::rename(f.path("other.db"), &database).unwrap();
        assert_eq!(f.merge(&mut Seen::default()), OK);
        f.supplied(&format!("new{round}.db"), &[("天", 5)]);
        assert_eq!(f.update(&mut Seen::default(), &format!("new{round}.db")), OK);
        let rows = f.count("lime.db", "SELECT count(*) FROM ngram");
        assert!(rows >= before && rows > 0);
        before = rows;
    }
}

/// The user of another phone deleted a phrase after its conversion. DIME has the row of the table with its score.
#[test]
fn a_merge_and_a_conversion_give_the_same_result_in_each_order() {
    let mut results = Vec::new();
    for calls in [["convert", "merge"], ["merge", "convert"]] {
        let f = Fixture::new();
        f.package();
        let db = f.open("dime.db");
        // DIME keeps the table of a LIME user under this name.
        sql_run(&db, "CREATE TABLE lime_phonetic AS SELECT * FROM phonetic").unwrap();
        sql_run(&db, "INSERT INTO lime_phonetic(_id,code,word,score) VALUES(1,'x','刪掉',5)").unwrap();
        drop(db);
        f.write_package("dime.db", "DIME");
        for call in calls {
            let mut seen = Seen::default();
            assert_eq!(if call == "merge" { f.merge(&mut seen) } else { f.convert(&mut seen) }, OK);
        }
        assert_eq!(f.count("lime.db", "SELECT score FROM phonetic WHERE word='刪掉'"), 5);
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE context='' AND word='刪掉'"), 0, "{calls:?}");
        // The list of the table keeps its order.
        assert_eq!(f.count("lime.db", "SELECT userscore FROM ngram WHERE context='@#phonetic/x' AND word='刪掉'"), 5, "{calls:?}");
        // The learning of this phone is in the file in both orders.
        results.push(crate::fixture::rows(&f.open("lime.db"), "ngram"));
    }
    assert_eq!(results[0], results[1]);
    // The learned phrase and pair of this phone, and 天氣 of the package. Then the places of 字, 詞語, 刪掉, and 日 of `lime_cj`.
    assert_eq!(results[0].len(), 7, "{:?}", results[0]);
}

/// The user merges a package after the deletion of the learned places. The package can bring them back.
#[test]
fn a_package_brings_deleted_places_back() {
    let f = Fixture::new();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let places = "SELECT count(*) FROM ngram WHERE context LIKE '@#ez/%' AND userscore>0";
    assert_eq!(f.count("lime.db", places), 2);
    crate::learn::forget_table(&f.path("lime.db"), "ez").unwrap();
    assert_eq!(f.count("lime.db", places), 0);
    f.package();
    sql_run(&f.open("dime.db"), "INSERT INTO ngram(context,word,userscore) VALUES('@#ez/zz','回來',6)").unwrap();
    f.write_package("dime.db", "DIME");
    assert_eq!(f.merge(&mut Seen::default()), OK);
    assert_eq!(f.count("lime.db", "SELECT userscore FROM ngram WHERE context='@#ez/zz' AND word='回來'"), 6);
    // The package also has scores in the table.
    assert_eq!(f.count("lime.db", "SELECT userscore FROM ngram WHERE context='@#ez/a'"), 9);
}

/// The user set the count of a place. The old score in the own table does not bring the larger count back, also not in a merge of a
/// package that has other scores in this table. A package that has this place can bring its count.
#[test]
fn only_the_score_of_a_package_brings_an_old_count_back() {
    let f = Fixture::new();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let set = |code: &str, word: &str, count| {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        crate::learn::change_count(&f.path("lime.db"), "ez", &wide(code), &wide(word), count, -1).unwrap()
    };
    let of = |code: &str| f.count("lime.db", &format!("SELECT total(userscore) FROM ngram WHERE context='@#ez/{code}'"));
    assert_eq!((of("a"), of("ab")), (5, 3));
    assert_eq!((set("a", "字", 1), set("ab", "詞語", 0)), (5, 3));
    crate::converter::update(&mut f.open("lime.db")).unwrap();
    assert_eq!((of("a"), of("ab")), (1, 0));
    // The common count of the phrase and the row of the table stay.
    assert_eq!(f.count("lime.db", "SELECT userscore FROM ngram WHERE context='' AND word='詞語'"), 3);
    assert_eq!(f.count("lime.db", "SELECT score FROM ez WHERE word='詞語'"), 3);
    // The package has the score 9 for `a` and nothing for `ab`.
    f.package();
    assert_eq!(f.merge(&mut Seen::default()), OK);
    assert_eq!((of("a"), of("ab")), (9, 0));
    crate::converter::update(&mut f.open("lime.db")).unwrap();
    assert_eq!((of("a"), of("ab")), (9, 0));
}

/// A package from after the change. The other LIME does not get the old score, and DIME 2.0 reads the new number in the table.
#[test]
fn a_package_from_after_the_change_has_the_new_count() {
    let f = Fixture::new();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    for (code, word, count) in [("a", "字", 2), ("ab", "詞語", 0)] {
        crate::learn::change_count(&f.path("lime.db"), "ez", &wide(code), &wide(word), count, -1).unwrap();
    }
    let none = Utf8 { data: std::ptr::null(), size: 0 };
    let result = f.call(&mut Seen::default(), |p, c| unsafe { lime_package_write(p("lime.db"), none, p("out.limedb"), None, None, c) });
    assert_eq!(result, OK);
    // The live file keeps its scores.
    assert_eq!(f.count("lime.db", "SELECT sum(score) FROM ez"), 8);
    let other = Fixture::new();
    sql_run(&other.open("lime.db"), "DELETE FROM ez").unwrap();
    sql_run(&other.open("lime.db"), "INSERT INTO ez(code,word,score) VALUES('a','字',0),('b','別',7)").unwrap();
    assert_eq!(other.convert(&mut Seen::default()), OK);
    fs::copy(f.path("out.limedb"), other.path("backup.limedb")).unwrap();
    assert_eq!(other.merge(&mut Seen::default()), OK);
    crate::converter::update(&mut other.open("lime.db")).unwrap();
    let of = |code: &str| other.count("lime.db", &format!("SELECT total(userscore) FROM ngram WHERE context='@#ez/{code}'"));
    assert_eq!((of("a"), of("ab"), of("b")), (2, 0, 7));
    // The word is there, with the smallest score.
    assert_eq!(other.count("lime.db", "SELECT score FROM ez WHERE code='a'"), 2);
    assert_eq!(other.count("lime.db", "SELECT score FROM ez WHERE code='ab' AND word='詞語'"), 1);
    assert_eq!(other.count("lime.db", "SELECT userscore FROM ngram WHERE context='' AND word='詞語'"), 3);
}

/// DIME 2.0 orders a list by the score in the table. The package has the numbers of the user there, also the larger ones, and the
/// other rows of the same code keep their place.
#[test]
fn a_package_has_the_order_of_the_places() {
    let f = Fixture::new();
    sql_run(&f.open("lime.db"), "INSERT INTO ez(code,word,score) VALUES('a','零',0),('a','別',4),('a','多',8),('a','無',0),('b','遠',6)").unwrap();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let set = |code: &str, word: &str, count| crate::learn::change_count(&f.path("lime.db"), "ez", &wide(code), &wide(word), count, -1).unwrap();
    // The user selected 別 five times and 遠 one time. The table does not know it.
    sql_run(&f.open("lime.db"), "UPDATE ngram SET userscore=userscore+CASE word WHEN '別' THEN 5 ELSE 1 END WHERE context GLOB '@#ez/*' AND word IN ('別','遠')").unwrap();
    assert_eq!([set("a", "字", 12), set("a", "零", 5), set("ab", "詞語", 40)], [5, 0, 3]);
    let rows = |name: &str, sql: &str| crate::fixture::rows(&f.open(name), sql);
    let copy = |name: &str| super::copy_of_user(Path::new(&f.path("lime.db")), Path::new(&f.path(name))).unwrap();
    copy("copy.db");
    let list = "SELECT word FROM ez AS t WHERE code='a' ORDER BY";
    let place = "coalesce((SELECT userscore FROM ngram WHERE context='@#ez/'||t.code AND word=t.word),0)";
    let wanted = ["字", "別", "多", "零", "無"];
    assert_eq!(rows("lime.db", &format!("{list} {place} DESC,_id")), wanted);
    assert_eq!(rows("copy.db", &format!("{list} {place} DESC,_id")), wanted);
    assert_eq!(rows("copy.db", &format!("{list} score DESC,_id")), wanted);
    let scores = "SELECT word,score FROM ez ORDER BY _id";
    assert_eq!(rows("copy.db", scores), ["字|12", "詞語|40", "零|5", "別|9", "多|8", "無|0", "遠|6"]);
    // The live file keeps its scores.
    assert_eq!(rows("lime.db", scores), ["字|5", "詞語|3", "零|0", "別|4", "多|8", "無|0", "遠|6"]);
    // A restore of the copy changes no count. The number is only for the place, so the common count of the phrase stays.
    let learned = "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY context,word";
    let before = rows("copy.db", learned);
    assert!(before.contains(&"|詞語|3".to_string()) && before.contains(&"@#ez/ab|詞語|40".to_string()), "{before:?}");
    crate::converter::update(&mut f.open("copy.db")).unwrap();
    assert_eq!(rows("copy.db", learned), before);
    // After a deletion, the old scores do not count. A word of the user needs a score, so the smallest one is 1.
    crate::learn::forget_table(&f.path("lime.db"), "ez").unwrap();
    set("a", "多", 3);
    copy("second.db");
    assert_eq!(rows("second.db", scores), ["字|1", "詞語|3", "零|0", "別|1", "多|3", "無|0", "遠|6"]);
}

/// The user corrects a phrase, and the complete database comes back from a package. The number of the place in the package is no use of
/// the phrase, for each length that the converter takes.
#[test]
fn a_restored_package_keeps_the_count_of_a_corrected_phrase() {
    let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    for (wrong, right) in [("甲乙", "甲丙"), ("甲乙丙戊", "甲乙丙丁"), ("甲乙丙丁戌", "甲乙丙丁戊"), ("一二三四五六七入", "一二三四五六七八")] {
        for score in [0, 3] {
            let f = Fixture::new();
            sql_run(&f.open("lime.db"), &format!("INSERT INTO ez(code,word,score) VALUES('abc','{wrong}',{score})")).unwrap();
            assert_eq!(f.convert(&mut Seen::default()), OK);
            for (context, uses) in [("@#ez/abc", 9), ("", 2 + score)] {
                sql_run(&f.open("lime.db"), &format!("INSERT OR REPLACE INTO ngram(context,word,userscore) VALUES('{context}','{wrong}',{uses})")).unwrap();
            }
            sql_run(&f.open("lime.db"), &format!("UPDATE ez SET word='{right}' WHERE word='{wrong}'")).unwrap();
            let (code, old, new) = (wide("abc"), wide(wrong), wide(right));
            let correction = crate::learn::Correction { table: Some("ez"), old: [&code, &old], new: [&code, &new], generation: -1 };
            correction.write(&f.path("lime.db")).unwrap();
            super::copy_of_user(Path::new(&f.path("lime.db")), Path::new(&f.path("copy.db"))).unwrap();
            fs::rename(f.path("copy.db"), f.path("lime.db")).unwrap();
            for _ in 0..2 {
                assert_eq!(f.convert(&mut Seen::default()), OK);
                crate::converter::update(&mut f.open("lime.db")).unwrap();
                let rows = crate::fixture::rows(&f.open("lime.db"), &format!("SELECT context,userscore FROM ngram WHERE word='{right}' ORDER BY context"));
                assert_eq!(rows, [format!("|{}", 2 + score), "@#ez/abc|9".into()], "{right} {score}");
            }
        }
    }
}

/// The user empties the list of the pairs. The next package has no pair, also none that DIME counted for typed text.
#[test]
fn a_package_after_an_empty_list_has_no_pair() {
    let f = Fixture::new();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    sql_run(&f.open("lime.db"), "INSERT INTO ngram(context,word,userscore) VALUES('@>我','家',3),('@>回我','家',3),('我','家',2),('~我','家',4)").unwrap();
    let copy = |name: &str| {
        super::copy_of_user(Path::new(&f.path("lime.db")), Path::new(&f.path(name))).unwrap();
        f.count(name, "SELECT count(*) FROM ngram WHERE word='家'")
    };
    assert_eq!(copy("before.db"), 4);
    crate::learn::clear_pairs(&f.path("lime.db"), crate::learn::Side::One, -1).unwrap();
    assert_eq!(copy("after.db"), 1);
}

/// The words of a DIME backup are in the tables and in `ngram`, so they are not new later.
#[test]
fn learned_words_of_the_tables_after_the_conversion() {
    let update = |f: &Fixture, seen: &mut Seen| f.call(seen, |p, c| unsafe {
        lime_learning_update(p("lime.db"), Some(on_progress), Some(on_report), c)
    });
    let f = Fixture::new();
    // The first call converts.
    let mut seen = Seen::default();
    assert_eq!(update(&f, &mut seen), OK);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE context NOT LIKE '@#%'"), 2);
    let copy = |name: &str| fs::read(f.path(name)).unwrap();
    let file = copy("lime.db");
    let mut seen = Seen::default();
    assert_eq!(update(&f, &mut seen), OK);
    assert_eq!(seen.lines, ["5 0 ngram 0/0/0 merged"]);
    assert!(copy("lime.db") == file);

    // A word of the old search before the merge, and the words of the package
    sql_run(&f.open("lime.db"), "INSERT INTO ez(code,word,score) VALUES('q','等待',2)").unwrap();
    f.package();
    let db = f.open("dime.db");
    sql_run(&db, "INSERT INTO ez(code,word,score) VALUES('r','來自備份',9)").unwrap();
    sql_run(&db, "INSERT INTO ngram(context,word,userscore) VALUES('','來自備份',9)").unwrap();
    drop(db);
    f.write_package("dime.db", "DIME");
    assert_eq!(f.merge(&mut Seen::default()), OK);
    assert_eq!(f.count("lime.db", "SELECT max(score) FROM ez WHERE word='來自備份'"), 9);
    sql_run(&f.open("lime.db"), "DELETE FROM ngram WHERE word='來自備份'").unwrap();
    for (added, status) in [(1, 6), (0, 6)] {
        let mut seen = Seen::default();
        assert_eq!(update(&f, &mut seen), OK);
        assert_eq!(seen.lines, [format!("5 {status} ngram {added}/0/1 partial only-in-tables=1")]);
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE context='' AND word='來自備份'"), 0);
        assert_eq!(f.count("lime.db", "SELECT userscore FROM ngram WHERE context='' AND word='等待'"), 2);
    }
    let mut seen = Seen { stop_after: Some(0), ..Default::default() };
    assert_eq!(update(&f, &mut seen).code, Code::Cancelled as i32);
}

/// The functions for the files keep the generation, the waiting entries, the name, and the counter of the learning.
#[test]
fn the_file_functions_keep_the_state_of_the_learning() {
    use crate::learn::{self, Use};
    let f = Fixture::new();
    f.package();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let app = crate::fixture::Fixture::new();
    let copy = app.path("app.db");
    fs::copy(f.path("lime.db"), &copy).unwrap();
    let path = f.path("lime.db");
    let use_one = || Use { word: "天氣".encode_utf16().collect(), generation: 0, known: true, ..Default::default() };
    learn::transfer(&path, &copy).unwrap();
    learn::apply(&path, &[use_one(), use_one()], true, crate::uses::Switches::ON).unwrap();
    // Each change of the learning gives the file a new random state.
    let state = || ["SELECT * FROM lime_core WHERE key NOT IN ('learning_state','sync_state') ORDER BY key", "SELECT number,run,word,uses FROM learn_waiting", "SELECT * FROM metadata ORDER BY key"]
        .map(|sql| crate::fixture::rows(&f.open("lime.db"), sql));
    let before = state();
    assert_eq!((before[0].len(), before[1].len()), (7, 2));
    let calls: [&dyn Fn() -> FileResult; 4] = [
        &|| f.convert(&mut Seen::default()),
        &|| f.merge(&mut Seen::default()),
        &|| f.call(&mut Seen::default(), |p, c| unsafe { lime_learning_update(p("lime.db"), Some(on_progress), Some(on_report), c) }),
        &|| unsafe { lime_learning_settle(Utf8::view(&path)) },
    ];
    for (i, call) in calls.into_iter().enumerate() {
        assert_eq!(call(), OK, "{i}");
        let after = state();
        assert_eq!((&after[0], &after[1]), (&before[0], &before[1]), "{i}");
        assert!(before[2].iter().all(|row| after[2].contains(row)), "{i}: {before:?} {after:?}");
    }
    learn::transfer(&path, &copy).unwrap();
    assert_eq!(crate::fixture::rows(&crate::fixture::open(&copy), "SELECT userscore FROM ngram WHERE word='天氣'"), ["2"]);
}

/// The callback of the first call starts a second call with other files.
#[test]
fn a_nested_call_keeps_the_callback_of_the_first_call() {
    struct Outer(Fixture, usize);
    unsafe extern "C" fn nested(context: *mut c_void, _: i32, _: u64, _: u64) -> i32 {
        let outer = unsafe { &mut *context.cast::<Outer>() };
        outer.1 += 1;
        if outer.1 == 1 {
            let lime = outer.0.path("lime.db");
            let mut stopped = Seen { stop_after: Some(0), ..Default::default() };
            for (callback, code) in [(None, 0), (Some(on_progress as Callback), 17)] {
                let context = (&mut stopped as *mut Seen).cast();
                let result = unsafe { lime_convert_files(Utf8::view(&lime), callback, None, context) };
                assert_eq!(result.code, code);
            }
        }
        0
    }
    let f = Fixture::new();
    let mut outer = Outer(Fixture::new(), 0);
    let lime = f.path("lime.db");
    let context = (&mut outer as *mut Outer).cast();
    let result = unsafe { lime_convert_files(Utf8::view(&lime), Some(nested), None, context) };
    assert_eq!(result, OK);
    assert!(outer.1 >= 2, "{}", outer.1);
}

#[test]
fn the_host_can_stop_the_work_at_each_place() {
    let f = Fixture::new();
    f.package();
    let mut all = Seen::default();
    let copy = |from: &str, to: &str| fs::copy(f.path(from), f.path(to)).unwrap();
    copy("lime.db", "first.db");
    assert_eq!(f.merge(&mut all), OK);
    for n in 0..all.progress.len() - 1 {
        copy("first.db", "lime.db");
        let mut seen = Seen { stop_after: Some(n), ..Default::default() };
        let result = f.merge(&mut seen);
        assert_eq!(result.code, Code::Cancelled as i32, "{n}");
        assert_eq!(seen.progress.len(), n + 1);
        assert_eq!(seen.lines.len(), 1);
    }
    copy("first.db", "lime.db");
    assert_eq!(f.merge(&mut Seen::default()), OK);
}

#[test]
fn a_long_statement_can_stop() {
    let f = Fixture::new();
    let db = f.open("lime.db");
    db.watch();
    let mut seen = Seen { stop_after: Some(1), ..Default::default() };
    let _active = Active::new(Some(on_progress), (&mut seen as *mut Seen).cast());
    let long = "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<100000000) SELECT count(*) FROM c";
    assert_eq!(count(&db, long).map_err(|e| e & 255), Err(9));
}

#[test]
fn new_supplied_pairs_replace_the_old_ones_and_keep_the_data_of_the_user() {
    use crate::fixture::rows;
    let f = Fixture::new();
    let old = [("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)];
    f.supplied("new.db", &[("丙", 9000), ("己", 8000), ("乙", 7000), ("庚", 6000), ("癸", 5000)]);
    f.supplied("next.db", &[("庚", 600), ("乙", 700), ("子", 100)]);
    f.supplied("empty.db", &[]);
    sql_run(&f.open("lime.db"), "DELETE FROM related").unwrap();
    for (word, base) in old {
        sql_run(&f.open("lime.db"), &format!("INSERT INTO related(pword,cword,basescore) VALUES('前','{word}',{base})")).unwrap();
    }
    merge::pairs::carry(&f.path("lime.db"), &old.map(|(word, base)| ("前", word, base.into())));
    for text in [
        // Learned: in both tables, and only in the old one. Edited: only in the old one. Added by LIME: in the new
        // one, and in no table. Added by the user on the page of Android.
        "UPDATE related SET score=3 WHERE cword IN ('乙','丁')",
        "UPDATE related SET basescore=77 WHERE cword='戊'",
        "INSERT INTO related(pword,cword,score) VALUES('前','己',4),('前','新',2)",
        "INSERT INTO related(pword,cword,score,basescore) VALUES('前','手',0,12)",
        "CREATE TABLE IF NOT EXISTS lime_core(key TEXT PRIMARY KEY, value TEXT)",
        "INSERT INTO lime_core VALUES('lime_learning','id')",
    ] {
        sql_run(&f.open("lime.db"), text).unwrap();
    }
    let others = || {
        let db = f.open("lime.db");
        let names = rows(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT IN ('related','lime_related_base','sqlite_sequence') AND name NOT LIKE 'emoji_fts%' ORDER BY 1");
        let schema = rows(&db, "SELECT sql FROM sqlite_master WHERE name LIKE 'related%' ORDER BY name");
        (names.iter().map(|name| rows(&db, name)).collect::<Vec<_>>(), schema)
    };
    let pairs = || rows(&f.open("lime.db"), "SELECT _id,cword,score,basescore FROM related ORDER BY _id");
    let (other, before) = (others(), pairs());
    let original = fs::read(f.path("lime.db")).unwrap();

    // A file without rows, a wrong file, and a stop change nothing.
    assert_eq!(f.update(&mut Seen::default(), "empty.db").code, 10);
    assert_eq!(f.update(&mut Seen::default(), "missing.db").code, 12);
    assert_eq!(f.update(&mut Seen::default(), "lime.db").code, 18);
    for n in 0..2 {
        let mut seen = Seen { stop_after: Some(n), ..Default::default() };
        let result = f.update(&mut seen, "new.db");
        assert!(result.code == 17 && pairs() == before || n == 1, "{n} {result:?}");
        fs::write(f.path("lime.db"), &original).unwrap();
    }

    let mut seen = Seen::default();
    assert_eq!(f.update(&mut seen, "new.db"), OK);
    let wanted = ["1|丙|0|9000", "2|己|4|8000", "3|乙|3|7000", "4|庚|0|6000", "5|癸|0|5000", "6|丁|3|6001", "7|戊|0|9003", "8|新|2|0", "9|手|0|6002"];
    assert_eq!(pairs(), wanted);
    // Only 甲 stayed out: 丙 is in both files.
    assert_eq!(seen.lines, ["5 0 related 2/6/0 replaced supplied-pairs=1 placed-pairs=3"]);
    assert_eq!(others(), other);

    // A second call does not write.
    let file = fs::read(f.path("lime.db")).unwrap();
    let mut seen = Seen::default();
    assert_eq!(f.update(&mut seen, "new.db"), OK);
    assert_eq!(seen.lines, ["5 0 related 0/0/0 merged"]);
    assert!(fs::read(f.path("lime.db")).unwrap() == file);

    // The user edits a new supplied pair. A later file has a different number of rows and lower values.
    sql_run(&f.open("lime.db"), "UPDATE related SET basescore=1 WHERE cword='癸'").unwrap();
    // A pair without a score and without a value stays too. The database has a list, so the row number is not important.
    sql_run(&f.open("lime.db"), "INSERT INTO related(pword,cword) VALUES('前','空')").unwrap();
    assert_eq!(f.update(&mut Seen::default(), "next.db"), OK);
    let wanted = ["1|庚|0|600", "2|乙|3|700", "3|子|0|100", "4|己|4|604", "5|癸|0|99", "6|丁|3|102", "7|戊|0|705", "8|新|2|0", "9|手|0|103", "10|空|0|0"];
    assert_eq!(pairs(), wanted);

    // An old backup comes back, and LIME calls the function again.
    fs::write(f.path("lime.db"), &original).unwrap();
    assert_eq!(f.update(&mut Seen::default(), "new.db"), OK);
    assert!(fs::read(f.path("lime.db")).unwrap() == file);
}

/// The two released tables in each order, with changes of a user. The variables are the same as above.
#[test]
#[ignore = "needs LIME_TEST_LIME and LIME_TEST_RELATED"]
fn the_real_tables_in_each_order() {
    use crate::merge::pairs::stored_number;
    let f = Fixture::new();
    let copy = |name: &str, to: &str| fs::copy(std::env::var(name).expect(name), f.path(to)).unwrap();
    let user = |name: &str| crate::fixture::rows(&f.open(name), "SELECT pword||cword||score FROM related WHERE score>0 ORDER BY 1");
    for (start, supplied, code, number) in [
        ("LIME_TEST_LIME", "LIME_TEST_LIME", 0, 1), ("LIME_TEST_LIME", "LIME_TEST_RELATED", 0, 2),
        ("LIME_TEST_RELATED", "LIME_TEST_RELATED", 0, 2), ("LIME_TEST_RELATED", "LIME_TEST_LIME", 7, -1),
    ] {
        copy(start, "lime.db");
        copy(supplied, "supplied.db");
        for text in [
            "UPDATE related SET score=_id WHERE _id%1000=7 AND cword<>''",
            "UPDATE related SET basescore=5000 WHERE _id%1000=8 AND cword<>''",
            "DELETE FROM related WHERE _id%1000=9",
        ] {
            sql_run(&f.open("lime.db"), text).unwrap();
        }
        let scores = user("lime.db");
        let count = || f.count("lime.db", "SELECT count(*) FROM related");
        for call in 0..2 {
            let (file, before, time) = (fs::read(f.path("lime.db")).unwrap(), count(), std::time::Instant::now());
            let mut seen = Seen::default();
            assert_eq!(f.update(&mut seen, "supplied.db").code, code);
            let equal = fs::read(f.path("lime.db")).unwrap() == file;
            println!("{start} <- {supplied}, call {call}: {:?}, {before} to {} rows, equal file {equal}, {} ms", seen.lines, count(), time.elapsed().as_millis());
            assert!(equal || call == 0 && code == 0);
            assert_eq!((stored_number(&f.path("lime.db")), user("lime.db") == scores), (number, true));
        }
        // The database has its list now, or it never had one.
        if number == 2 {
            copy("LIME_TEST_LIME", "supplied.db");
            let file = fs::read(f.path("lime.db")).unwrap();
            assert_eq!(f.update(&mut Seen::default(), "supplied.db").code, 7);
            assert!(fs::read(f.path("lime.db")).unwrap() == file);
        }
    }
}

/// Tables without a number have no order. The rows of the user stay in both directions.
#[test]
fn an_older_supplied_table_without_a_number_replaces_a_newer_one() {
    let f = Fixture::new();
    f.supplied("old.db", &[("甲", 500), ("乙", 400), ("丙", 300), ("丁", 200)]);
    f.supplied("new.db", &[("乙", 9000), ("甲", 8000), ("丙", 7000), ("戊", 6000), ("己", 5000)]);
    sql_run(&f.open("lime.db"), "DELETE FROM related").unwrap();
    let pairs = || crate::fixture::rows(&f.open("lime.db"), "SELECT cword||' '||score||' '||basescore FROM related ORDER BY basescore DESC,cword");
    let update = |name: &str| {
        let mut seen = Seen::default();
        assert_eq!(f.update(&mut seen, name), OK);
        seen.lines.join("; ")
    };
    update("new.db");
    for text in [
        "UPDATE related SET score=3 WHERE cword IN ('丙','己')",
        "UPDATE related SET basescore=9999 WHERE cword='丙'",
        "DELETE FROM related WHERE cword='甲'",
        "INSERT INTO related(pword,cword,score) VALUES('前','新',2)",
    ] {
        sql_run(&f.open("lime.db"), text).unwrap();
    }
    let newest = ["丙 3 9999", "乙 0 9000", "戊 0 6000", "己 3 5000", "新 2 0"];
    assert_eq!(pairs(), newest);
    // The same table changes no pair. The first of these calls writes the mark of the deletion.
    assert_eq!(update("new.db"), "5 0 related 0/0/0 merged deleted-pairs=1");
    assert_eq!(pairs(), newest);
    let file = fs::read(f.path("lime.db")).unwrap();
    assert_eq!(update("new.db"), "5 0 related 0/0/0 merged deleted-pairs=1");
    assert!(fs::read(f.path("lime.db")).unwrap() == file);
    assert_eq!(update("old.db"), "5 0 related 1/3/0 replaced supplied-pairs=1 deleted-pairs=1 placed-pairs=2");
    assert_eq!(pairs(), ["丙 3 402", "乙 0 400", "丁 0 200", "己 3 199", "新 2 0"]);
    update("new.db");
    assert_eq!(pairs(), ["丙 3 9001", "乙 0 9000", "戊 0 6000", "己 3 5000", "新 2 0"]);
}

/// The number of the supplied table stays with its rows, and an older table changes nothing.
#[test]
fn an_older_supplied_table_with_a_number_changes_nothing() {
    use crate::merge::pairs::{publish_number, stored_number};
    let f = Fixture::new();
    let tables = [("t3.db", 3, 100), ("t4.db", 4, 9000), ("t5.db", 5, 40), ("none.db", 0, 700)];
    for (name, number, base) in tables {
        f.supplied(name, &[("甲", base + 3), ("乙", base + 2), (name, base + 1)]);
        publish_number(&f.path(name), number);
    }
    let stored = || stored_number(&f.path("lime.db"));
    let update = |name: &str| f.update(&mut Seen::default(), name);
    let newer = FileResult { code: Code::Newer as i32, sqlite: 0 };
    let refuse = |name: &str| {
        let file = fs::read(f.path("lime.db")).unwrap();
        let mut seen = Seen::default();
        assert_eq!(f.update(&mut seen, name), newer);
        assert_eq!(seen.lines, ["4 1  0/0/0 related"]);
        assert!(fs::read(f.path("lime.db")).unwrap() == file);
    };
    sql_run(&f.open("lime.db"), "DELETE FROM related").unwrap();
    assert_eq!((stored(), update("t4.db"), stored()), (-1, OK, 4));
    refuse("t3.db");
    // The same table. Then its list without the number, which an earlier version writes.
    assert_eq!((update("t4.db"), stored()), (OK, 4));
    merge::pairs::carry(&f.path("lime.db"), &[("前", "甲", 9003), ("前", "乙", 9002), ("前", "t4.db", 9001)]);
    assert_eq!((stored(), update("t4.db"), stored()), (0, OK, 4));

    // A backup of DIME with another table. The rows of the own table stay, so its number stays too.
    sql_run(&f.open("lime.db"), "UPDATE related SET score=2 WHERE cword='乙'").unwrap();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    for (name, number, _) in tables {
        let _ = fs::remove_file(f.path("dime.db"));
        f.package();
        let db = f.open("dime.db");
        sql_run(&db, "DELETE FROM related").unwrap();
        sql_run(&db, &format!("ATTACH DATABASE '{}' AS new", f.path(name).replace('\'', "''"))).unwrap();
        sql_run(&db, "INSERT INTO related(pword,cword,score,basescore) SELECT pword,cword,score,basescore FROM new.related").unwrap();
        drop(db);
        publish_number(&f.path("dime.db"), number);
        sql_run(&f.open("dime.db"), &format!("INSERT INTO related(pword,cword,score) VALUES('學','{name}',3)")).unwrap();
        f.write_package("dime.db", "DIME");
        assert_eq!((f.merge(&mut Seen::default()), stored()), (OK, 4), "{name}");
        let new = format!("SELECT count(*) FROM related WHERE pword='學' AND cword='{name}' AND score=3");
        assert_eq!(f.count("lime.db", &new), 1);
        assert_eq!(f.count("lime.db", "SELECT basescore FROM related WHERE cword='甲'"), 9003);
        refuse("t3.db");
    }

    // The package of LIME has the number.
    let none = || Utf8 { data: std::ptr::null(), size: 0 };
    let write = |p: &dyn Fn(&'static str) -> Utf8, c| unsafe { lime_package_write(p("lime.db"), none(), p("out.limedb"), None, None, c) };
    assert_eq!(f.call(&mut Seen::default(), write), OK);
    let reader = Reader::open(File::open(f.path("out.limedb")).unwrap()).unwrap();
    let copy = f.path("copy.db");
    let entry = reader.entries.iter().find(|entry| entry.name == "databases/lime.db").unwrap();
    reader.extract(entry, &mut File::create(&copy).unwrap()).unwrap();
    assert_eq!(stored_number(&copy), 4);

    // Without a number, the table works as before. It has no age, so each table can follow it.
    assert_eq!((update("none.db"), stored(), update("t3.db"), stored()), (OK, 0, OK, 3));
    assert_eq!((update("t5.db"), stored()), (OK, 5));
    refuse("t4.db");
    assert_eq!(f.count("lime.db", "SELECT score FROM related WHERE cword='乙'"), 2);
}

/// The model is newer than the one of the database, but the pairs are not.
#[test]
fn a_new_model_with_older_pairs_leaves_the_pairs() {
    use crate::merge::pairs::{publish_number, stored_number};
    let f = Fixture::new();
    f.package();
    sql_run(&f.open("dime.db"), "INSERT INTO metadata VALUES('ngram_data','2')").unwrap();
    fs::copy(f.path("dime.db"), f.path("lime.db")).unwrap();
    let fill = |name: &str, base: i32, number: u64| {
        sql_run(&f.open(name), "DELETE FROM related").unwrap();
        sql_run(&f.open(name), &format!("INSERT INTO related(pword,cword,score,basescore) VALUES('前','甲',0,{base})")).unwrap();
        publish_number(&f.path(name), number);
    };
    fill("lime.db", 500, 4);
    fill("dime.db", 20, 3);
    for sql in ["UPDATE ngram SET userscore=0,basescore=-3 WHERE word='天氣'", "UPDATE metadata SET value='3' WHERE key='ngram_data'"] {
        sql_run(&f.open("dime.db"), sql).unwrap();
    }
    let supplied = f.path("dime.db");
    let renew = |seen: &mut Seen| f.call(seen, |p, c| unsafe { lime_model_renew(p("lime.db"), Utf8::view(&supplied), Some(on_progress), Some(on_report), c) });
    let mut seen = Seen::default();
    assert_eq!(renew(&mut seen), OK);
    assert_eq!(seen.lines, ["5 0 ngram 0/1/0 replaced", "5 2 related 0/0/0 newer-table"]);
    assert_eq!((f.count("lime.db", "SELECT basescore FROM related WHERE cword='甲'"), stored_number(&f.path("lime.db"))), (500, 4));
    let mut seen = Seen::default();
    assert_eq!((renew(&mut seen), seen.lines.len()), (OK, 0));
}

/// Each function with a file gives LIME_OLD_SQLITE before its first change.
#[cfg(feature = "continuous")]
#[test]
fn an_old_sqlite_stops_each_function() {
    use crate::ld_ffi::{lime_sqlite_version, tests::{Desk, open_session}};
    use crate::phrases_ffi::*;
    let f = Fixture::new();
    f.package();
    f.supplied("new.db", &[("甲", 1)]);
    let supplied = crate::fixture::Fixture::new();
    let model = supplied.database("model.db");
    fs::copy(&model, f.path("phrases.db")).unwrap();
    let phrases = f.path("phrases.db");
    let names = ["lime.db", "new.db", "phrases.db", "backup.limedb"];
    let before = names.map(|name| fs::read(f.path(name)).unwrap());
    let old = FileResult { code: 23, sqlite: 0 };
    let units = [Unit { key: Utf8::view("a"), character: Utf8::view("天") }, Unit { key: Utf8::view("b"), character: Utf8::view("氣") }];
    let (file, table) = (Utf8::view(&phrases), Utf8::view("dayi"));
    unsafe extern "C" fn on_phrase(_: *mut c_void, _: Utf8, _: i32, _: *const Unit, _: usize) {}

    crate::sqlite::PRETENDED.set(Some(3_033_000));
    let seen = &mut Seen::default();
    assert_eq!(f.convert(seen), old);
    assert_eq!(f.merge(seen), old);
    assert_eq!(f.update(seen, "new.db"), old);
    assert_eq!(f.call(seen, |p, c| unsafe { lime_learning_update(p("lime.db"), None, None, c) }), old);
    let none = || Utf8 { data: std::ptr::null(), size: 0 };
    unsafe {
        assert_eq!(f.call(seen, |p, c| lime_model_renew(p("lime.db"), Utf8::view(&model), Some(on_progress), Some(on_report), c)), old);
        assert_eq!(f.call(seen, |p, c| lime_package_write(p("lime.db"), none(), p("out.limedb"), Some(on_progress), Some(on_report), c)), old);
        assert_eq!(lime_phrase_add(file, table, units.as_ptr(), 2, 0, -1, std::ptr::null_mut()), old);
        assert_eq!(lime_phrase_remove(file, table, units.as_ptr(), 2, 0, -1, std::ptr::null_mut()), old);
        assert_eq!(lime_phrase_state(file, table, units.as_ptr(), 2, std::ptr::null_mut()), old);
        assert_eq!(lime_phrase_list(file, Some(on_phrase), std::ptr::null_mut()), old);
        assert_eq!(lime_phrase_generation(file, std::ptr::null_mut()), old);
        assert_eq!(lime_sqlite_version(std::ptr::null_mut()), old);
    }
    let mut desk = Desk::new(&[]);
    let error = open_session(&desk.options(&model, true)).err().unwrap();
    assert_eq!((error.code as i32, error.sqlite), (23, 0));
    crate::sqlite::PRETENDED.set(None);

    for (name, before) in names.iter().zip(before) {
        assert!(fs::read(f.path(name)).unwrap() == before, "{name}");
    }
    assert!(!Path::new(&f.path("out.limedb")).exists());
}

/// $env:LIME_TEST_LIME = '<lime.db of released LIME>'; $env:LIME_TEST_RELATED = '<database of related.limedb>'
#[test]
#[ignore = "needs LIME_TEST_LIME and LIME_TEST_RELATED"]
fn the_real_supplied_pairs() {
    let f = Fixture::new();
    let copy = |name: &str, to: &str| fs::copy(std::env::var(name).expect(name), f.path(to)).unwrap();
    copy("LIME_TEST_LIME", "lime.db");
    copy("LIME_TEST_RELATED", "new.db");
    let db = f.open("lime.db");
    sql_run(&db, "UPDATE related SET score=_id WHERE _id%1000=7 AND cword<>''").unwrap();
    sql_run(&db, "UPDATE related SET basescore=5000 WHERE _id%1000=8 AND cword<>''").unwrap();
    sql_run(&db, "INSERT INTO related(pword,cword,score) VALUES('甲乙丙','丁戊己',5)").unwrap();
    let names = |filter: &str| crate::fixture::rows(&db, &format!("SELECT pword||' '||cword FROM related WHERE {filter} AND cword<>''"));
    let (edited, deleted) = (names("_id%1000=8"), names("_id%1000=9"));
    sql_run(&db, "DELETE FROM related WHERE _id%1000=9").unwrap();
    drop(db);
    for _ in 0..2 {
        let start = std::time::Instant::now();
        let mut seen = Seen::default();
        assert_eq!(f.update(&mut seen, "new.db"), OK);
        println!("{:?} in {} ms", seen.lines, start.elapsed().as_millis());
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM related WHERE score>0"), 66);
        // The value 5000 was above all old values.
        let first: std::collections::HashSet<_> = crate::fixture::rows(
            &f.open("lime.db"),
            "SELECT pword||' '||cword FROM (SELECT pword,cword,rank() OVER (PARTITION BY pword ORDER BY basescore DESC) AS place FROM related) WHERE place=1",
        )
        .into_iter()
        .collect();
        assert_eq!(edited.iter().filter(|name| first.contains(*name)).count(), 65);
        let all: std::collections::HashSet<_> = crate::fixture::rows(&f.open("lime.db"), "SELECT pword||' '||cword FROM related").into_iter().collect();
        assert_eq!(deleted.iter().filter(|name| all.contains(*name)).count(), 0);
    }
    let size = f.count("lime.db", "SELECT total(length(data)) FROM lime_related_base");
    println!("{} rows, list {size} bytes", f.count("lime.db", "SELECT count(*) FROM related"));
}

/// A LIME database with the supplied pairs of `rows`, and the result of an update as one text
struct Pairs(Fixture);

impl Pairs {
    fn new(rows: &[(&str, i32)]) -> Self {
        let f = Fixture::new();
        sql_run(&f.open("lime.db"), "DELETE FROM related").unwrap();
        for (word, base) in rows {
            sql_run(&f.open("lime.db"), &format!("INSERT INTO related(pword,cword,basescore) VALUES('前','{word}',{base})")).unwrap();
        }
        merge::pairs::carry(&f.path("lime.db"), &rows.iter().map(|(word, base)| ("前", *word, i64::from(*base))).collect::<Vec<_>>());
        Self(f)
    }

    fn sql(&self, sql: &str) {
        sql_run(&self.0.open("lime.db"), sql).unwrap();
    }

    /// Two calls. The second one must not change the file. The result is in the order of LIME.
    fn update(&self, rows: &[(&str, i32)]) -> String {
        let name = format!("new-{}.db", fs::read_dir(self.0.path("")).unwrap().count());
        self.0.supplied(&name, rows);
        assert_eq!(self.0.update(&mut Seen::default(), &name), OK);
        let file = fs::read(self.0.path("lime.db")).unwrap();
        assert_eq!(self.0.update(&mut Seen::default(), &name), OK);
        assert!(fs::read(self.0.path("lime.db")).unwrap() == file);
        crate::fixture::rows(&self.0.open("lime.db"), "SELECT cword||basescore FROM related ORDER BY basescore DESC,_id").join(" ")
    }
}

const FIVE: [(&str, i32); 5] = [("甲", 50), ("乙", 40), ("丙", 30), ("丁", 20), ("戊", 10)];
const NEW: [(&str, i32); 6] = [("甲", 5000), ("己", 4500), ("乙", 4000), ("丙", 3000), ("丁", 2000), ("戊", 1000)];

#[test]
fn an_edited_pair_keeps_its_place_in_the_new_table() {
    // Raised to the first place, and to the second place
    for (value, wanted) in [(9999, "戊5001 甲5000 己4500 乙4000 丙3000 丁2000"), (45, "甲5000 戊4501 己4500 乙4000 丙3000 丁2000")] {
        let p = Pairs::new(&FIVE);
        p.sql(&format!("UPDATE related SET basescore={value} WHERE cword='戊'"));
        assert_eq!(p.update(&NEW), wanted);
    }
    // Lowered: two pairs stay behind, no pair stays behind, and the number is not above the new supplied number.
    for (value, wanted) in [
        (25, "己4500 乙4000 丙3000 甲2001 丁2000 戊1000"),
        (5, "己4500 乙4000 丙3000 丁2000 戊1000 甲999"),
    ] {
        let p = Pairs::new(&FIVE);
        p.sql(&format!("UPDATE related SET basescore={value} WHERE cword='甲'"));
        assert_eq!(p.update(&NEW), wanted);
    }
    let p = Pairs::new(&FIVE);
    p.sql("UPDATE related SET basescore=25 WHERE cword='甲'");
    assert_eq!(p.update(&[("己", 900), ("乙", 800), ("丙", 700), ("甲", 60), ("丁", 50), ("戊", 40)]), "己900 乙800 丙700 甲51 丁50 戊40");
    let p = Pairs::new(&FIVE);
    p.sql("UPDATE related SET basescore=25 WHERE cword='甲'");
    assert_eq!(p.update(&[("己", 900), ("乙", 800), ("甲", 30), ("丁", 700), ("戊", 600)]), "己900 乙800 丁700 戊600 甲30");
    // Several edits, a learned pair that is not in the new file, and a row with other words
    let p = Pairs::new(&FIVE);
    for sql in ["UPDATE related SET basescore=70 WHERE cword='丁'", "UPDATE related SET basescore=60 WHERE cword='戊'",
        "UPDATE related SET score=3 WHERE cword='乙'", "UPDATE related SET cword='庚' WHERE cword='丙'"] {
        p.sql(sql);
    }
    // 丙 stays out, because the user gave its row other words.
    assert_eq!(p.update(&[("甲", 5000), ("己", 4500), ("丙", 3000), ("丁", 2000), ("戊", 1000)]), "丁5004 戊5003 甲5000 乙4502 庚4501 己4500");
}

#[test]
fn an_edited_pair_without_new_pairs_keeps_its_number() {
    let p = Pairs::new(&FIVE);
    p.sql("UPDATE related SET basescore=77 WHERE cword='丁'");
    p.0.supplied("other.db", &[("字", 9)]);
    sql_run(&p.0.open("other.db"), "UPDATE related SET pword='別'").unwrap();
    p.0.publish("other.db");
    assert_eq!(p.0.update(&mut Seen::default(), "other.db"), OK);
    assert_eq!(crate::fixture::rows(&p.0.open("lime.db"), "SELECT pword,cword,score,basescore FROM related"), ["別|字|0|9", "前|丁|0|77"]);
}

#[test]
fn an_edit_after_the_update_gets_a_place_in_the_next_table() {
    let p = Pairs::new(&FIVE);
    p.update(&NEW);
    p.sql("UPDATE related SET basescore=4200 WHERE cword='戊'");
    assert_eq!(p.update(&NEW), "甲5000 己4500 戊4200 乙4000 丙3000 丁2000");
    assert_eq!(p.update(&[("甲", 80), ("己", 70), ("乙", 60), ("丙", 50), ("戊", 40)]), "甲80 己70 戊61 乙60 丙50");
}

#[test]
fn a_deleted_pair_stays_out() {
    let p = Pairs::new(&FIVE);
    p.sql("DELETE FROM related WHERE cword IN ('乙','戊')");
    let mut seen = Seen::default();
    p.0.supplied("new.db", &NEW);
    assert_eq!(p.0.update(&mut seen, "new.db"), OK);
    assert!(seen.lines[0].contains("deleted-pairs=2"), "{:?}", seen.lines);
    assert_eq!(p.update(&NEW), "甲5000 己4500 丙3000 丁2000");
    // The list of the update has both pairs, so they stay out again. 己 goes away after the update.
    p.sql("DELETE FROM related WHERE cword='己'");
    assert_eq!(p.update(&NEW), "甲5000 丙3000 丁2000");
    assert_eq!(p.update(&[("甲", 6), ("乙", 5), ("己", 4), ("辛", 3), ("戊", 2)]), "甲6 辛3");
    // A deleted pair has no effect on the place of an edit.
    let q = Pairs::new(&FIVE);
    q.sql("DELETE FROM related WHERE cword='甲'");
    q.sql("UPDATE related SET basescore=45 WHERE cword='戊'");
    assert_eq!(q.update(&NEW), "戊4501 己4500 乙4000 丙3000 丁2000");
    // The user adds the pair again.
    p.sql("INSERT INTO related(pword,cword,score) VALUES('前','乙',1)");
    assert_eq!(p.update(&NEW), "甲5000 乙4000 丙3000 丁2000");
}

/// The first update gives the pair a number on the other side of its supplied number. So only the mark shows the
/// direction of the edit in the next updates.
#[test]
fn later_updates_keep_the_direction_of_an_edit() {
    let start = [("的", 70), ("們", 60), ("好", 50)];
    let raised = |value: i32| {
        let p = Pairs::new(&start);
        p.sql(&format!("UPDATE related SET basescore={value} WHERE cword='好'"));
        assert_eq!(p.update(&[("好", 90000), ("的", 70000), ("們", 60000)]), "好70001 的70000 們60000");
        p
    };
    let p = raised(9999);
    assert_eq!(p.update(&[("是", 80000), ("的", 70000), ("們", 60000), ("好", 50000)]), "好80001 是80000 的70000 們60000");
    // The table does not have the pair, and then it has it again.
    assert_eq!(p.update(&[("是", 80), ("的", 70)]), "好81 是80 的70");
    assert_eq!(p.update(&[("好", 900), ("是", 80), ("的", 70)]), "好81 是80 的70");
    // The user moves the pair again, and it stays above its supplied number or below it.
    for (value, wanted) in [(80000, "好81 的80 們70"), (65000, "的80 好71 們70")] {
        let p = raised(9999);
        p.sql(&format!("UPDATE related SET basescore={value} WHERE cword='好'"));
        assert_eq!(p.update(&[("的", 80), ("們", 70)]), wanted, "{value}");
    }

    // Lowered to the end. The new supplied number is lower than the calculated place.
    let p = Pairs::new(&start);
    p.sql("UPDATE related SET basescore=1 WHERE cword='的'");
    assert_eq!(p.update(&[("們", 600), ("好", 500), ("的", 100)]), "們600 好500 的100");
    assert_eq!(p.update(&[("的", 900), ("們", 600), ("好", 500)]), "們600 好500 的499");
    assert_eq!(p.update(&[("們", 600), ("好", 500)]), "們600 好500 的499");
    assert_eq!(p.update(&[("的", 9), ("們", 6), ("好", 5)]), "們6 好5 的4");
    // The user moves it up, but not to its supplied number. So one pair stays behind it.
    let q = Pairs::new(&start);
    q.sql("UPDATE related SET basescore=1 WHERE cword='的'");
    assert_eq!(q.update(&[("的", 900), ("們", 600), ("好", 500)]), "們600 好500 的499");
    q.sql("UPDATE related SET basescore=550 WHERE cword='的'");
    assert_eq!(q.update(&[("的", 99), ("是", 90), ("們", 60), ("好", 50)]), "是90 們60 的51 好50");
    // The user moves it to the first place.
    p.sql("UPDATE related SET basescore=77 WHERE cword='的'");
    assert_eq!(p.update(&[("們", 600), ("的", 550), ("好", 500)]), "的601 們600 好500");
}

/// An edited pair without a use can get the number of the new supplied row.
#[test]
fn an_edit_with_the_supplied_number_stays_an_edit() {
    let p = Pairs::new(&[("的", 70), ("們", 60), ("好", 50)]);
    p.sql("UPDATE related SET basescore=9999 WHERE cword='好'");
    assert_eq!(p.update(&[("好", 71), ("的", 70), ("們", 60)]), "好71 的70 們60");
    assert_eq!(p.update(&[("的", 700), ("好", 650), ("們", 600)]), "好701 的700 們600");
    assert_eq!(p.update(&[("好", 71), ("的", 70), ("們", 60)]), "好71 的70 們60");
    assert_eq!(p.update(&[("的", 7), ("們", 6)]), "好8 的7 們6");
    // A number that the new table has by chance
    let p = Pairs::new(&[("的", 70), ("們", 60), ("好", 50)]);
    p.sql("UPDATE related SET basescore=99 WHERE cword='好'");
    assert_eq!(p.update(&[("是", 500), ("的", 400), ("好", 99)]), "好501 是500 的400");
    // The value 0 of the user stays, also after a use.
    let p = Pairs::new(&[("的", 70), ("們", 60), ("好", 50)]);
    p.sql("UPDATE related SET basescore=0 WHERE cword='的'");
    assert_eq!(p.update(&[("的", 9), ("們", 6)]), "們6 的0");
    p.sql("UPDATE related SET score=3 WHERE cword='的'");
    assert_eq!(p.update(&[("的", 90), ("們", 60)]), "們60 的0");
}

#[test]
fn a_pair_can_be_absent_from_one_table() {
    // Deleted: the last two tables have it again.
    let p = Pairs::new(&FIVE);
    p.sql("DELETE FROM related WHERE cword='乙'");
    assert_eq!(p.update(&[("甲", 500), ("丙", 300)]), "甲500 丙300");
    assert_eq!(p.update(&[("甲", 50), ("丙", 30), ("己", 20)]), "甲50 丙30 己20");
    assert_eq!(p.update(&NEW), "甲5000 己4500 丙3000 丁2000 戊1000");
    assert_eq!(p.update(&FIVE), "甲50 丙30 丁20 戊10");
    // Each table has the same number of rows.
    let p = Pairs::new(&FIVE);
    p.sql("DELETE FROM related WHERE cword='乙'");
    let other = [("甲", 50), ("丙", 30), ("丁", 20), ("戊", 10), ("己", 5)];
    for _ in 0..2 {
        assert_eq!(p.update(&other), "甲50 丙30 丁20 戊10 己5");
        assert_eq!(p.update(&[("乙", 90), ("丙", 30), ("丁", 20), ("戊", 10), ("己", 5)]), "丙30 丁20 戊10 己5");
    }
    // The user adds it again while the table does not have it.
    let p = Pairs::new(&FIVE);
    p.sql("DELETE FROM related WHERE cword='乙'");
    p.update(&[("甲", 500), ("丙", 300)]);
    p.sql("INSERT INTO related(pword,cword,score) VALUES('前','乙',1)");
    assert_eq!(p.update(&[("甲", 50), ("丙", 30)]), "甲50 丙30 乙0");
    assert_eq!(p.update(&NEW), "甲5000 己4500 乙4000 丙3000 丁2000 戊1000");
    // Without a use, it goes away with the table. The old deletion must not keep it out later.
    p.sql("UPDATE related SET score=0");
    assert_eq!(p.update(&[("甲", 50), ("丙", 30)]), "甲50 丙30");
    assert_eq!(p.update(&[("甲", 50), ("乙", 40), ("丙", 30)]), "甲50 乙40 丙30");
    // Learned: it keeps its place without the table, and then it gets the supplied number.
    let p = Pairs::new(&FIVE);
    p.sql("UPDATE related SET score=2 WHERE cword='乙'");
    assert_eq!(p.update(&[("甲", 500), ("丙", 300)]), "甲500 乙301 丙300");
    assert_eq!(p.update(&[("甲", 50), ("丙", 30)]), "甲50 乙31 丙30");
    assert_eq!(p.update(&[("甲", 50), ("丙", 30), ("乙", 5)]), "甲50 丙30 乙5");
}

/// LIME imports a table that a user exported. The pairs of the user are only safe if LIME puts the rows into `related` and
/// then calls the function with the table from us.
#[test]
fn an_exported_table_is_not_a_supplied_table() {
    let next = [("甲", 500), ("乙", 400), ("丙", 300)];
    let export = |p: &Pairs| {
        // Added, renamed, and moved. No pair has a score.
        p.sql("INSERT INTO related(pword,cword,score,basescore) VALUES('前','新',0,25)");
        p.sql("UPDATE related SET cword='改' WHERE cword='丁'");
        p.sql("UPDATE related SET basescore=60 WHERE cword='戊'");
    };
    let source = Pairs::new(&FIVE);
    export(&source);
    let call = |f: &Fixture, supplied: &str| {
        let mut seen = Seen::default();
        (f.update(&mut seen, supplied), seen.lines)
    };
    let refused = || (FileResult { code: 18, sqlite: 0 }, vec!["4 1  0/0/0 no-list".to_string()]);

    // The export has a list, and the list does not have its rows.
    let user = Pairs::new(&FIVE);
    fs::copy(source.0.path("lime.db"), user.0.path("export.db")).unwrap();
    let before = fs::read(user.0.path("lime.db")).unwrap();
    assert_eq!(call(&user.0, "export.db"), refused());
    // LIME 6 exports no list.
    sql_run(&user.0.open("export.db"), "DROP TABLE lime_related_base").unwrap();
    assert_eq!(call(&user.0, "export.db"), refused());
    assert!(fs::read(user.0.path("lime.db")).unwrap() == before);
    // The reason: with a list, the three pairs would count as supplied and go away with the next table.
    user.0.publish("export.db");
    assert_eq!(call(&user.0, "export.db").0, OK);
    assert_eq!(user.update(&next), "甲500 乙400 丙300");

    // The correct way: LIME copies the rows and the list of the export, and the supplied file is from us.
    let user = Pairs::new(&FIVE);
    fs::copy(source.0.path("lime.db"), user.0.path("export.db")).unwrap();
    let db = user.0.open("lime.db");
    sql_run(&db, &format!("ATTACH DATABASE '{}' AS e", user.0.path("export.db"))).unwrap();
    for table in ["related", "lime_related_base"] {
        sql_run(&db, &format!("DELETE FROM main.{table}")).unwrap();
        sql_run(&db, &format!("INSERT INTO main.{table} SELECT * FROM e.{table}")).unwrap();
    }
    drop(db);
    assert_eq!(user.update(&next), "戊503 甲500 乙400 丙300 新299 改298");

    // One other number, one more pair, or one missing pair
    for sql in ["UPDATE related SET basescore=401 WHERE cword='乙'", "INSERT INTO related(pword,cword) VALUES('前','新')", "DELETE FROM related WHERE cword='乙'"] {
        user.0.supplied("ours.db", &next);
        assert_eq!(call(&user.0, "ours.db").0, OK);
        sql_run(&user.0.open("ours.db"), sql).unwrap();
        assert_eq!(call(&user.0, "ours.db"), refused(), "{sql}");
        fs::remove_file(user.0.path("ours.db")).unwrap();
    }
}

/// A known table needs no list. Released LIME has it without one.
#[test]
fn a_known_table_is_a_supplied_table() {
    let f = Fixture::new();
    let rows: Vec<_> = (0..1200).map(|n| ("前".to_string(), format!("後{n}"), 5000 - n)).collect();
    merge::pairs::know(&[&rows]);
    f.supplied("known.db", &rows.iter().map(|row| (row.1.as_str(), row.2 as i32)).collect::<Vec<_>>());
    sql_run(&f.open("known.db"), "DROP TABLE lime_related_base").unwrap();
    assert_eq!(f.update(&mut Seen::default(), "known.db"), OK);
    sql_run(&f.open("known.db"), "UPDATE related SET basescore=9999 WHERE cword='後7'").unwrap();
    assert_eq!(f.update(&mut Seen::default(), "known.db").code, 18);
}

/// Many deletions over several updates are not an import. The second call of `update` does not count them again.
#[test]
fn known_deletions_do_not_look_like_an_import() {
    let words: Vec<_> = (0..100).map(|n| format!("字{n}")).collect();
    let rows = |range: std::ops::Range<usize>, scale: i32| range.map(|n| (words[n].as_str(), (n as i32 + 1) * scale)).collect::<Vec<_>>();
    let p = Pairs::new(&rows(0..100, 1));
    let count = |text: String| text.split(' ').count();
    for (step, left) in [(0, 85), (1, 70), (2, 55)] {
        p.sql(&format!("DELETE FROM related WHERE basescore BETWEEN {} AND {}", 1 + step * 15, 15 + step * 15));
        // The same scale, so the numbers above stay correct.
        assert_eq!(count(p.update(&rows(0..100, 1))), left);
    }
    // A table without the first ten pairs, and then the complete table
    assert_eq!(count(p.update(&rows(10..100, 2))), 55);
    assert_eq!(count(p.update(&rows(0..100, 3))), 55);
}

/// The database started from the supplied file. It has the number of its supplied rows, but no list.
#[test]
fn the_first_call_writes_the_list() {
    for model in [false, true] {
        let f = Fixture::new();
        f.package();
        let make = |name: &str, number: i32, rows: &[(&str, i32)]| {
            fs::copy(f.path("dime.db"), f.path(name)).unwrap();
            let db = f.open(name);
            sql_run(&db, "DELETE FROM related").unwrap();
            sql_run(&db, "BEGIN").unwrap();
            for (id, (word, base)) in (1..).zip(rows) {
                sql_run(&db, &format!("INSERT INTO related(_id,pword,cword,score,basescore) VALUES({id},'前','{word}',0,{base})")).unwrap();
            }
            sql_run(&db, &format!("INSERT OR REPLACE INTO metadata VALUES('ngram_data','{number}'),('related_rows','{}')", rows.len())).unwrap();
            sql_run(&db, "COMMIT").unwrap();
            drop(db);
            // The copy starts without a list.
            fs::copy(f.path(name), f.path(&format!("start-{name}"))).unwrap();
            f.publish(name);
        };
        let words: Vec<_> = (0..40).map(|n| format!("字{n}")).collect();
        let rows = |scale: i32| words.iter().zip(1..).map(|(word, n)| (word.as_str(), n * scale)).collect::<Vec<_>>();
        make("seed1.db", 1, &rows(1));
        make("seed2.db", 2, &rows(100));
        fs::remove_file(f.path("lime.db")).unwrap();
        fs::copy(f.path("start-seed1.db"), f.path("lime.db")).unwrap();
        let call = |supplied: &str| {
            let (supplied, mut seen) = (f.path(supplied), Seen::default());
            let result = f.call(&mut seen, |p, c| unsafe {
                let work = if model { lime_model_renew } else { lime_related_update };
                work(p("lime.db"), Utf8::view(&supplied), Some(on_progress), Some(on_report), c)
            });
            assert_eq!(result, OK);
            if model && supplied.ends_with("seed1.db") {
                assert!(seen.lines.is_empty(), "{:?}", seen.lines);
            }
        };
        let pairs = || crate::fixture::rows(&f.open("lime.db"), "SELECT cword||basescore FROM related ORDER BY basescore DESC").join(" ");
        // An edit and a deletion before the first call
        sql_run(&f.open("lime.db"), "UPDATE related SET basescore=9999 WHERE cword='字7'").unwrap();
        sql_run(&f.open("lime.db"), "DELETE FROM related WHERE cword='字8'").unwrap();
        let before = pairs();
        call("seed1.db");
        assert_eq!(pairs(), before);
        // The list, and the mark of the deletion
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM lime_related_base"), 2);
        let file = fs::read(f.path("lime.db")).unwrap();
        call("seed1.db");
        assert!(fs::read(f.path("lime.db")).unwrap() == file);
        // An edit and a deletion after it
        sql_run(&f.open("lime.db"), "UPDATE related SET basescore=8888 WHERE cword='字3'").unwrap();
        sql_run(&f.open("lime.db"), "DELETE FROM related WHERE cword='字4'").unwrap();
        call("seed2.db");
        let after = pairs();
        assert!(after.starts_with("字74002 字34001 字394000 字383900 "), "{after}");
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM related WHERE cword IN ('字4','字8')"), 0);
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM related"), 38);
        // The first call has another table with the same number of rows. All old rows count as unchanged, and the call
        // writes the list.
        fs::copy(f.path("start-seed1.db"), f.path("lime.db")).unwrap();
        call("seed2.db");
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM related WHERE basescore=100*_id"), 40);
        assert_eq!(f.count("lime.db", "SELECT count(*) FROM lime_related_base"), 1);
    }
}

/// A text file has 5,000 pairs of the user without a number. The host empties the list after the import, as the header
/// says. The first supplied file has the same number as the model of the database, and the second one is newer.
#[test]
fn imported_pairs_of_the_user_stay() {
    for model in [false, true] {
        for list in ["DELETE FROM lime_related_base", "DROP TABLE lime_related_base"] {
            let f = Fixture::new();
            f.package();
            let table = |name: &str, number: i32, words: &[&str]| {
                fs::copy(f.path("dime.db"), f.path(name)).unwrap();
                let db = f.open(name);
                sql_run(&db, "DELETE FROM related").unwrap();
                for (word, base) in words.iter().zip([500, 400, 300]) {
                    sql_run(&db, &format!("WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM n WHERE i<1999)
                        INSERT INTO related(pword,cword,score,basescore) SELECT '前'||i,'{word}',0,{base}+i FROM n")).unwrap();
                }
                sql_run(&db, &format!("INSERT OR REPLACE INTO metadata VALUES('ngram_data','{number}'),('related_rows','6000')")).unwrap();
                drop(db);
                f.publish(name);
            };
            table("seed1.db", 1, &["甲", "乙", "丙"]);
            table("seed2.db", 2, &["乙", "丁", "戊"]);
            table("seed3.db", 3, &["己", "庚", "辛"]);
            fs::copy(f.path("seed1.db"), f.path("lime.db")).unwrap();
            let db = f.open("lime.db");
            sql_run(&db, "DELETE FROM related").unwrap();
            // 1,500 of these pairs are also in the first table.
            sql_run(&db, "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000)
                INSERT INTO related(_id,pword,cword,score,basescore) SELECT i,CASE WHEN i<=1500 THEN '前' ELSE '自' END||i,'甲',0,0 FROM n").unwrap();
            sql_run(&db, list).unwrap();
            drop(db);
            for supplied in ["seed1.db", "seed2.db", "seed3.db"] {
                let (path, mut seen) = (f.path(supplied), Seen::default());
                let result = f.call(&mut seen, |p, c| unsafe {
                    let work = if model { lime_model_renew } else { lime_related_update };
                    work(p("lime.db"), Utf8::view(&path), Some(on_progress), Some(on_report), c)
                });
                assert_eq!(result, OK);
                let own = "SELECT count(*) FROM related WHERE cword='甲' AND (pword LIKE '自%' OR CAST(substr(pword,2) AS INTEGER) BETWEEN 1 AND 1500)";
                assert_eq!(f.count("lime.db", own), 5000, "{model} {list} {supplied}");
                let new = "SELECT count(*) FROM related WHERE cword IN ('乙','丙','丁','戊','己','庚','辛')";
                assert_eq!(f.count("lime.db", new), if supplied == "seed3.db" { 6000 } else if supplied == "seed1.db" { 4000 } else { 6000 });
            }
        }
    }
}

/// Random tables with random changes of the user, over several updates
#[test]
fn edits_and_deletions_stay_over_many_random_updates() {
    let mut seed = 11u64;
    let mut next = |limit: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % limit
    };
    const FIRST: usize = 12;
    for _ in 0..6 {
        let f = Fixture::new();
        let mut table: Vec<(usize, usize, usize)> = Vec::new();
        // The new number of the user for a pair: 1 is the first place, and -1 is the last one.
        let mut edited: HashMap<(usize, usize), i32> = HashMap::new();
        let mut deleted: Vec<(usize, usize)> = Vec::new();
        let mut used: Vec<(usize, usize)> = Vec::new();
        for round in 0..5 {
            let range = [725, 625_000][next(2)];
            table = (0..FIRST * 14)
                .map(|n| (n / 14, n % 14))
                .filter(|pair| next(100) < if round == 0 || table.iter().any(|row| (row.0, row.1) == *pair) { 90 } else { 30 })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|(first, second)| (first, second, 5 + next(range)))
                .collect();
            let name = format!("new-{round}.db");
            f.supplied(&name, &[]);
            let db = f.open(&name);
            sql_run(&db, "BEGIN").unwrap();
            for (first, second, base) in &table {
                sql_run(&db, &format!("INSERT INTO related(pword,cword,score,basescore) VALUES('前{first}','後{second}',0,{base})")).unwrap();
            }
            sql_run(&db, "COMMIT").unwrap();
            drop(db);
            f.publish(&name);
            if round == 0 {
                sql_run(&f.open("lime.db"), "DELETE FROM related").unwrap();
            }
            assert_eq!(f.update(&mut Seen::default(), &name), OK);
            let state = fs::read(f.path("lime.db")).unwrap();
            assert_eq!(f.update(&mut Seen::default(), &name), OK);
            assert!(fs::read(f.path("lime.db")).unwrap() == state);

            let db = f.open("lime.db");
            let number = |pair: &(usize, usize)| count(&db, &format!("SELECT basescore FROM related WHERE pword='前{}' AND cword='後{}'", pair.0, pair.1)).ok();
            for (pair, side) in &edited {
                let others = |what: &str| count(&db, &format!("SELECT {what}(basescore) FROM related WHERE pword='前{}' AND cword<>'後{}'", pair.0, pair.1)).unwrap();
                let value = number(pair).unwrap_or_else(|| panic!("the edited pair {pair:?} is gone"));
                assert!(if *side > 0 { value >= others("max") } else { value <= others("min") }, "round {round}: {pair:?} {side} {value}");
            }
            assert!(deleted.iter().all(|pair| number(pair).is_none()), "round {round}: a deleted pair is here again");
            for (first, second, base) in &table {
                let pair = (*first, *second);
                if !edited.contains_key(&pair) && !deleted.contains(&pair) {
                    assert_eq!(number(&pair), Some(*base as i32), "round {round}: {pair:?} {}", used.contains(&pair));
                }
            }
            sql_run(&db, "BEGIN").unwrap();
            for first in 0..FIRST {
                let rows: Vec<_> = table.iter().filter(|row| row.0 == first).map(|row| (row.0, row.1))
                    .filter(|pair| !edited.contains_key(pair) && !deleted.contains(pair)).collect();
                if rows.len() < 5 {
                    continue;
                }
                let filter = |pair: &(usize, usize)| format!("WHERE pword='前{}' AND cword='後{}'", pair.0, pair.1);
                for (side, what) in [(1, "max(basescore)+5"), (-1, "max(min(basescore)-1,1)")] {
                    if next(3) == 0 && !edited.iter().any(|(pair, other)| pair.0 == first && *other == side) {
                        let pair = rows[if side > 0 { 0 } else { 1 }];
                        let sql = format!("UPDATE related SET basescore=(SELECT {what} FROM related WHERE pword='前{first}') {}", filter(&pair));
                        sql_run(&db, &sql).unwrap();
                        edited.insert(pair, side);
                    }
                }
                if next(3) == 0 {
                    sql_run(&db, &format!("DELETE FROM related {}", filter(&rows[2]))).unwrap();
                    deleted.push(rows[2]);
                }
                sql_run(&db, &format!("UPDATE related SET score=coalesce(score,0)+1 {}", filter(&rows[3]))).unwrap();
                used.push(rows[3]);
            }
            sql_run(&db, "COMMIT").unwrap();
        }
        assert!(edited.len() > 8 && deleted.len() > 3);
    }
}

#[test]
fn all_new_pairs_come_if_the_old_table_is_empty_or_replaced() {
    let p = Pairs::new(&FIVE);
    p.sql("DELETE FROM related");
    assert_eq!(p.update(&NEW), "甲5000 己4500 乙4000 丙3000 丁2000 戊1000");
    // An import replaced 21 of 100 supplied pairs.
    for (gone, wanted) in [(20, 80), (21, 100)] {
        let words: Vec<_> = (0..100).map(|n| format!("字{n}")).collect();
        let rows: Vec<_> = words.iter().zip(1..).map(|(word, base)| (word.as_str(), base)).collect();
        let p = Pairs::new(&rows);
        p.sql(&format!("DELETE FROM related WHERE basescore<={gone}"));
        assert_eq!(p.update(&rows.iter().map(|(word, base)| (*word, base * 9)).collect::<Vec<_>>()).split(' ').count(), wanted);
    }
}

#[test]
fn a_new_model_for_a_database_with_the_model() {
    let f = Fixture::new();
    let renew = |seen: &mut Seen, supplied: &str| {
        let supplied = f.path(supplied);
        f.call(seen, |p, c| unsafe { lime_model_renew(p("lime.db"), Utf8::view(&supplied), Some(on_progress), Some(on_report), c) })
    };
    f.package();
    // The model of a supplied file always has a number.
    assert_eq!(renew(&mut Seen::default(), "dime.db").code, Code::OtherSchema as i32);
    sql_run(&f.open("dime.db"), "INSERT INTO metadata VALUES('ngram_data','2')").unwrap();
    assert_eq!(renew(&mut Seen::default(), "dime.db"), OK);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE basescore IS NOT NULL AND userscore=0"), 2);
    assert_eq!(f.count("lime.db", "SELECT score FROM ez WHERE code='a'"), 5);
    fs::copy(f.path("dime.db"), f.path("lime.db")).unwrap();
    for sql in ["UPDATE ngram SET userscore=0,basescore=-3 WHERE word='天氣'", "DELETE FROM ngram WHERE word='供應'",
        "UPDATE metadata SET value='3' WHERE key='ngram_data'"] {
        sql_run(&f.open("dime.db"), sql).unwrap();
    }
    assert_eq!(renew(&mut Seen { stop_after: Some(0), ..Default::default() }, "dime.db").code, Code::Cancelled as i32);
    let mut seen = Seen::default();
    assert_eq!(renew(&mut seen, "dime.db"), OK);
    assert_eq!(seen.lines, ["5 0 ngram 0/1/0 replaced removed=1"]);
    let db = f.open("lime.db");
    assert_eq!(crate::fixture::rows(&db, "SELECT word,basescore,userscore FROM ngram"), ["天氣|-3.0|7"]);
    drop(db);
    let mut seen = Seen::default();
    assert_eq!(renew(&mut seen, "dime.db"), OK);
    assert!(seen.lines.is_empty());
    assert_eq!(renew(&mut seen, "lime.db").code, Code::Argument as i32);
}

/// LIME 7 takes the next words from `ngram`. The table `related` then stays as it is.
#[test]
fn a_new_model_without_the_supplied_pairs() {
    let f = Fixture::new();
    f.package();
    sql_run(&f.open("dime.db"), "INSERT INTO metadata VALUES('ngram_data','2')").unwrap();
    sql_run(&f.open("dime.db"), "INSERT INTO related(pword,cword,basescore) VALUES('你','好',90),('我','們',80)").unwrap();
    let renew = |options: u32| {
        let (mut seen, supplied) = (Seen::default(), f.path("dime.db"));
        let result = f.call(&mut seen, |p, c| unsafe {
            lime_model_renew_with(p("lime.db"), Utf8::view(&supplied), options, Some(on_progress), Some(on_report), c)
        });
        (result, seen.lines)
    };
    let pairs = || crate::fixture::rows(&f.open("lime.db"), "SELECT * FROM related ORDER BY _id");
    let before = pairs();
    assert_eq!(renew(2).0.code, Code::Argument as i32);
    assert_eq!(renew(1), (OK, vec!["5 0 ngram 0/2/0 replaced".to_string()]));
    assert_eq!(pairs(), before);
    let file = fs::read(f.path("lime.db")).unwrap();
    assert_eq!(renew(1), (OK, vec![]));
    assert!(fs::read(f.path("lime.db")).unwrap() == file);
    // A call without the option still brings the pairs. The pair of the user stays.
    let (result, lines) = renew(0);
    assert_eq!(result, OK);
    assert!(lines.iter().any(|line| line.contains(" related 2/")), "{lines:?}");
    assert_eq!((pairs().len(), f.count("lime.db", "SELECT score FROM related WHERE cword='習'")), (3, 2));
}

/// A later version wrote the list of the supplied pairs. Only a call that changes `related` needs this list.
#[test]
fn a_new_model_comes_also_with_a_newer_list_of_pairs() {
    let f = Fixture::new();
    f.package();
    sql_run(&f.open("dime.db"), "INSERT INTO metadata VALUES('ngram_data','2')").unwrap();
    let list: String = crate::merge::pairs::seal(2, b"The content is not known.").iter().map(|byte| format!("{byte:02x}")).collect();
    sql_run(&f.open("lime.db"), "CREATE TABLE lime_related_base(part INTEGER PRIMARY KEY, data BLOB NOT NULL)").unwrap();
    sql_run(&f.open("lime.db"), &format!("INSERT INTO lime_related_base VALUES(0,x'{list}')")).unwrap();
    let renew = |options: u32| {
        let supplied = f.path("dime.db");
        f.call(&mut Seen::default(), |p, c| unsafe {
            lime_model_renew_with(p("lime.db"), Utf8::view(&supplied), options, Some(on_progress), Some(on_report), c)
        })
    };
    let model = || f.count("lime.db", "SELECT count(*) FROM metadata WHERE key='ngram_data' AND value='2'");
    assert_eq!((renew(0).code, model()), (Code::Newer as i32, 0));
    assert_eq!((renew(1), model()), (OK, 1));
}

/// Both sides have decisions about pairs.
#[test]
fn a_merge_and_a_package_keep_the_decisions_about_pairs() {
    let f = Fixture::new();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    f.package();
    const TABLE: &str = "CREATE TABLE IF NOT EXISTS pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL,
        PRIMARY KEY(first, second)) WITHOUT ROWID";
    for (name, rows) in [
        ("lime.db", "('你','好',0,9),('你','舊',0,3)"),
        ("dime.db", "('你','好',1,5),('你','舊',1,4),('你','新',1,4),('他','們',1,4)"),
    ] {
        sql_run(&f.open(name), TABLE).unwrap();
        sql_run(&f.open(name), &format!("INSERT INTO pair_decision VALUES{rows}")).unwrap();
    }
    // The package also has a pair that it deleted.
    sql_run(&f.open("dime.db"), "INSERT INTO related(pword,cword,score) VALUES('他','們',7),('留','下',7)").unwrap();
    f.write_package("dime.db", "DIME");
    let mut seen = Seen::default();
    assert_eq!(f.merge(&mut seen), OK);
    assert!(seen.lines.contains(&"5 0 pair_decision 2/1/0 merged".to_string()), "{:?}", seen.lines);
    let own = |name: &str| crate::fixture::rows(&f.open(name), "SELECT first,second,removed,time FROM pair_decision ORDER BY first,second");
    let wanted = ["他|們|1|4", "你|好|0|9", "你|新|1|4", "你|舊|1|4"];
    assert_eq!(own("lime.db"), wanted);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM related WHERE cword='們'"), 0);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM related WHERE cword='下'"), 1);
    let none = || Utf8 { data: std::ptr::null(), size: 0 };
    let result = f.call(&mut Seen::default(), |p, c| unsafe { lime_package_write(p("lime.db"), none(), p("out.limedb"), None, None, c) });
    assert_eq!(result, OK);
    let reader = Reader::open(File::open(f.path("out.limedb")).unwrap()).unwrap();
    let entry = reader.entries.iter().find(|entry| entry.name == "databases/lime.db").unwrap();
    reader.extract(entry, &mut File::create(f.path("package.db")).unwrap()).unwrap();
    assert_eq!(own("package.db"), wanted);
}

/// A stopped process leaves no file with the name of a backup. Its folder has the words of the user, and the next call deletes it.
#[test]
fn a_package_gets_its_name_when_it_is_complete() {
    struct Outer(Fixture, usize);
    unsafe extern "C" fn no_file_yet(context: *mut c_void, _: i32, _: u64, _: u64) -> i32 {
        let outer = unsafe { &mut *context.cast::<Outer>() };
        assert!(!Path::new(&outer.0.path("out.limedb")).exists());
        outer.1 += 1;
        0
    }
    let mut outer = Outer(Fixture::new(), 0);
    let f = &outer.0;
    assert_eq!(f.convert(&mut Seen::default()), OK);
    fs::create_dir(f.path("backups")).unwrap();
    let folder = |name: &str| {
        let path = PathBuf::from(f.path("backups")).join(name);
        fs::create_dir(&path).unwrap();
        let own = OwnFolder::new(&path).unwrap();
        fs::write(own.file(PACKAGE), b"half").unwrap();
        own
    };
    // A folder of a stopped process, one of another process at work, one without a lock, and two with other names
    let (stopped, busy, old) = (folder("lime-core-1-0"), folder("lime-core-1-1"), folder("lime-core-1-2"));
    let others = [folder("lime-core-notes"), folder("lime-core-1-2-3")];
    File::create(stopped.file(IN_USE)).unwrap();
    let lock = File::create(busy.file(IN_USE)).unwrap();
    lock.try_lock().unwrap();
    let output = f.path("backups/one.limedb");
    let (lime, target, first) = (f.path("lime.db"), f.path("out.limedb"), Utf8::view(&output));
    let none = || Utf8 { data: std::ptr::null(), size: 0 };
    assert_eq!(unsafe { lime_package_write(Utf8::view(&lime), none(), first, None, None, std::ptr::null_mut()) }, OK);
    assert_eq!([&stopped, &busy, &old].map(|folder| folder.path().exists()), [false, true, true]);
    // The age decides about a folder without a lock.
    let parent = PathBuf::from(f.path("backups"));
    sweep(&parent, SystemTime::now() + 2 * LONGEST_WORK);
    drop(lock);
    assert_eq!([&busy, &old].map(|folder| folder.path().exists()), [true, false]);
    sweep(&parent, SystemTime::now());
    assert!(!busy.path().exists() && others.iter().all(|folder| folder.file(PACKAGE).exists()));
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 3);

    let context = (&raw mut outer).cast();
    assert_eq!(unsafe { lime_package_write(Utf8::view(&lime), none(), Utf8::view(&target), Some(no_file_yet), None, context) }, OK);
    assert!(outer.1 > 3 && Path::new(&target).exists());
    // Another program made a file with this name during the work.
    let (from, to) = (outer.0.path("from.txt"), outer.0.path("to.txt"));
    fs::write(&from, b"new").unwrap();
    fs::write(&to, b"old").unwrap();
    assert!(publish(Path::new(&from), Path::new(&to)).is_err());
    assert_eq!((fs::read(&from).unwrap(), fs::read(&to).unwrap()), (b"new".to_vec(), b"old".to_vec()));
}

/// The name and the age of a folder do not show that lime-core made it. A user must never lose a file.
#[test]
fn a_backup_of_lime_deletes_no_file_of_the_user() {
    let f = Fixture::new();
    let parent = PathBuf::from(f.path("temp"));
    let folder = |name: &str, files: &[&str]| {
        let path = parent.join(name);
        fs::create_dir(&path).unwrap();
        files.iter().for_each(|file| fs::write(path.join(file), b"mine").unwrap());
        path
    };
    let user = [folder("lime-core-123-4", &["lime.db", "photo.jpg"]), folder("lime-core-123-5", &["package.limedb", IN_USE])];
    let later = SystemTime::now() + 2 * LONGEST_WORK;
    sweep(&parent, later);
    assert_eq!(user.each_ref().map(|path| fs::read_dir(path).map_or(0, |files| files.count())), [2, 2]);
    // A folder of lime-core with a file and a folder of the user in it
    // The user also has files with the plain names, and a file in the private folder.
    let ours = folder("lime-core-123-6", &["lime.db", "lime.db-journal", "package.limedb", "photo.jpg"]);
    let own = OwnFolder::new(&ours).unwrap();
    fs::create_dir(own.file("package")).unwrap();
    for name in [LIME, "lime.db-journal", PACKAGE, PREPARED] {
        fs::write(own.file(name), b"text").unwrap();
    }
    for name in ["package", "mine"] {
        fs::create_dir(ours.join(name)).unwrap();
        fs::write(ours.join(name).join("package.db"), b"text").unwrap();
    }
    let inside = own.file(PREPARED).with_file_name("package.db");
    fs::write(&inside, b"text").unwrap();
    sweep(&parent, later);
    let private = own.file("package").file_name().unwrap().to_str().unwrap().to_string();
    let mut left: Vec<_> = fs::read_dir(&ours).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).filter(|name| *name != private).collect();
    left.sort();
    assert_eq!(left, ["lime-core.txt", "lime.db", "lime.db-journal", "mine", "package", "package.limedb", "photo.jpg"]);
    assert!(["mine", "package"].iter().all(|name| ours.join(name).join("package.db").exists()));
    assert_eq!(fs::read_dir(own.file("package")).unwrap().map(|entry| entry.unwrap().path()).collect::<Vec<_>>(), [inside]);
    // Folders of the versions without a mark: a merge, a merge and a backup of version 0.8, and a stop at the start
    let data = |name: &str| if name.ends_with(".db") { &b"SQLite format 3\0 and more"[..] } else if name.ends_with(".limedb") { &b"PK\x03\x04 and more"[..] } else { b"" };
    let old = |number: i32, files: &[(&str, &[u8])]| {
        let path = parent.join(format!("lime-core-77-{number}"));
        fs::create_dir(&path).unwrap();
        for (name, data) in files {
            fs::create_dir_all(path.join(name).parent().unwrap()).unwrap();
            fs::write(path.join(name), data).unwrap();
        }
        path
    };
    let lists: [&[&str]; 4] = [&["package/package.db"], &[IN_USE, "package/package.db", "package/package.db-journal"], &[IN_USE, "lime.db", "package.limedb"], &[]];
    let gone: Vec<_> = (0..).zip(lists).map(|(number, names)| old(number, &names.iter().map(|name| (*name, data(name))).collect::<Vec<_>>())).collect();
    // One other file, another content, or no file `in-use`: everything stays, because a user can have made the folder.
    let stays: [&[(&str, &[u8])]; 6] = [
        &[("package/package.db", data(".db")), ("package/notes.txt", b"mine")],
        &[(IN_USE, b""), ("lime.db", data(".db")), ("photo.jpg", b"mine")],
        &[("package/package.db", b"mine")],
        &[(IN_USE, b"mine"), ("lime.db", data(".db"))],
        &[("lime.db", data(".db"))],
        &[(IN_USE, b""), ("lime.db", data(".db")), ("other/lime.db", data(".db"))],
    ];
    let stays: Vec<_> = (10..).zip(stays).map(|(number, files)| (old(number, files), files)).collect();
    sweep(&parent, SystemTime::now());
    // Without a lock, the age decides. The file `in-use` without a lock shows a stopped process.
    assert_eq!(gone.iter().map(|path| path.exists()).collect::<Vec<_>>(), [true, false, false, true]);
    sweep(&parent, later);
    assert!(!gone.iter().any(|path| path.exists()));
    for (path, files) in &stays {
        assert!(files.iter().all(|(name, data)| fs::read(path.join(name)).unwrap() == *data), "{path:?}");
    }
    // The file of a user with the name of the proof is no proof.
    let user = folder("lime-core-123-7", &["lime.db", "lime-core.txt"]);
    sweep(&parent, later);
    assert_eq!(fs::read_dir(&user).unwrap().count(), 2);
}

/// Some volumes have no second name for a file. Two programs can also want the same name at the same time there.
#[test]
fn a_volume_without_a_second_name_loses_no_file() {
    let f = Fixture::new();
    for round in 0..300 {
        let (to, start) = (f.path(&format!("to-{round}")), std::sync::Barrier::new(2));
        let from = [0, 1].map(|i| f.path(&format!("from-{round}-{i}")));
        from.iter().for_each(|path| fs::write(path, path).unwrap());
        let results = std::thread::scope(|scope| {
            from.each_ref().map(|from| scope.spawn(|| { start.wait(); take_name(Path::new(from), Path::new(&to)).is_ok() })).map(|thread| thread.join().unwrap())
        });
        assert_eq!(results.iter().filter(|good| **good).count(), 1, "{round}: {results:?}");
        let (first, second) = if results[0] { (0, 1) } else { (1, 0) };
        assert_eq!((fs::read_to_string(&to).unwrap(), fs::read_to_string(&from[second]).unwrap()), (from[first].clone(), from[second].clone()));
        assert!(!Path::new(&from[first]).exists());
    }
}

#[test]
fn write_a_package_that_dime_can_read() {
    let f = Fixture::new();
    fs::write(f.path("prefs.json"), b"{}").unwrap();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let one = crate::learn::Use { word: "天氣".encode_utf16().collect(), generation: 0, known: true, ..Default::default() };
    crate::learn::apply(&f.path("lime.db"), &[one], true, crate::uses::Switches::ON).unwrap();
    let write = |seen: &mut Seen, settings: bool| f.call(seen, |p, c| unsafe {
        let settings = if settings { p("prefs.json") } else { Utf8 { data: std::ptr::null(), size: 0 } };
        lime_package_write(p("lime.db"), settings, p("out.limedb"), Some(on_progress), Some(on_report), c)
    });
    let mut seen = Seen::default();
    assert_eq!(write(&mut seen, true), OK);
    assert_eq!(seen.lines.len(), 2);
    let reader = Reader::open(File::open(f.path("out.limedb")).unwrap()).unwrap();
    let manifest = Manifest::read(&reader).unwrap();
    assert_eq!((manifest.product.as_str(), manifest.schema_version, manifest.model), ("LIME", 106, false));
    assert_eq!(manifest.converter, "");
    assert_eq!(manifest.tables.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["ez", "related"]);
    let roles: Vec<_> = manifest.files.iter().map(|x| x.role.as_str()).collect();
    assert_eq!(roles, ["database", "settings"]);
    let copy = f.path("package.db");
    let entry = reader.entries.iter().find(|entry| entry.name == "databases/lime.db").unwrap();
    reader.extract(entry, &mut File::create(&copy).unwrap()).unwrap();
    assert_eq!(f.count("package.db", "SELECT count(*) FROM sqlite_master WHERE name GLOB 'learn_*'"), 0);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM learn_waiting"), 1);
    // An existing file stays.
    let before = fs::read(f.path("out.limedb")).unwrap();
    assert_eq!(write(&mut Seen::default(), false).code, Code::Io as i32);
    assert_eq!(fs::read(f.path("out.limedb")).unwrap(), before);
    // After a stop, no file stays.
    fs::remove_file(f.path("out.limedb")).unwrap();
    let mut seen = Seen { stop_after: Some(3), ..Default::default() };
    assert_eq!(write(&mut seen, false).code, Code::Cancelled as i32);
    assert!(!Path::new(&f.path("out.limedb")).exists());
    // The own package brings nothing new.
    assert_eq!(write(&mut Seen::default(), false), OK);
    fs::rename(f.path("out.limedb"), f.path("backup.limedb")).unwrap();
    let state = || crate::fixture::rows(&f.open("lime.db"), "SELECT * FROM ngram ORDER BY context,word");
    let before = state();
    assert_eq!(f.merge(&mut Seen::default()), OK);
    assert_eq!(state(), before);
}

/// On iOS, the keyboard sees by the state in the file that a copy is new. The report has no number for the count of one character.
#[test]
fn the_count_of_one_character_reaches_the_keyboard() {
    let f = Fixture::new();
    sql_run(&f.open("lime.db"), "INSERT INTO cj(code,word,score) VALUES('a','日',2)").unwrap();
    let update = || assert_eq!(f.call(&mut Seen::default(), |p, c| unsafe { lime_learning_update(p("lime.db"), None, None, c) }), OK);
    update();
    fs::copy(f.path("lime.db"), f.path("keyboard.db")).unwrap();
    crate::learn::adopt(&f.path("keyboard.db")).unwrap();
    let time = SystemTime::now();
    // Each copy has the same size and the same time.
    let take = || {
        fs::copy(f.path("lime.db"), f.path("copy.db")).unwrap();
        OpenOptions::new().write(true).open(f.path("copy.db")).unwrap().set_modified(time).unwrap();
        while crate::learn::take(&f.path("copy.db"), &f.path("keyboard.db")).unwrap() {}
        f.count("keyboard.db", "SELECT userscore FROM ngram WHERE context='@#cj/a' AND word='日'")
    };
    assert_eq!(take(), 2);
    let size = fs::metadata(f.path("copy.db")).unwrap().len();
    sql_run(&f.open("lime.db"), "UPDATE cj SET score=3 WHERE code='a' AND word='日'").unwrap();
    update();
    assert_eq!((take(), fs::metadata(f.path("copy.db")).unwrap().len()), (3, size));
    // Without a change, the state stays.
    let state = || crate::fixture::rows(&f.open("lime.db"), "SELECT value FROM lime_core WHERE key='learning_state'");
    let before = state();
    update();
    assert_eq!((state(), before.len()), (before, 1));
}

/// Two devices of LIME write a package each, and each device merges the other one. Both then have the same data of the user.
#[test]
fn two_devices_of_lime_join_their_learning() {
    // The second device has learned after the conversion, or it never ran the conversion.
    for converted in [true, false] {
        let (a, b) = (Fixture::new(), Fixture::new());
        let update = |f: &Fixture| f.call(&mut Seen::default(), |p, c| unsafe { lime_learning_update(p("lime.db"), None, None, c) });
        let own = [
            (&a, "INSERT INTO ez(code,word,score) VALUES('b','甲乙',4);INSERT INTO related(pword,cword,score) VALUES('他','們',7);
                CREATE TABLE cj_user AS SELECT * FROM cj;INSERT INTO phonetic(code,word,score) VALUES('ru8','注音',2);INSERT INTO cj(code,word,score) VALUES('a','日',6)"),
            (&b, "UPDATE ez SET score=9 WHERE word='詞語';INSERT INTO related(pword,cword,score) VALUES('大','家',4);INSERT INTO array(code,word,score) VALUES('q','行列',3)"),
        ];
        for (f, text) in own {
            text.split(';').for_each(|one| sql_run(&f.open("lime.db"), one).unwrap());
        }
        assert_eq!(update(&a), OK);
        if converted {
            assert_eq!(update(&b), OK);
        }
        let mut learned = vec![
            (&a, "INSERT INTO ngram(context,word,userscore) VALUES('','天氣',7),('','你好',2),('今天','天氣',3)"),
            (&a, "INSERT INTO ngram(context,word,customorder) VALUES('@a b','移除',-2),('@a c','加入',-1)"),
            (&a, "CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)"),
            (&a, "INSERT INTO phrase_time VALUES('移除',50),('加入',10)"),
        ];
        if converted {
            learned.extend([
                (&b, "INSERT INTO ngram(context,word,userscore) VALUES('','天氣',5),('','只有',1),('','移除',8)"),
                (&b, "INSERT INTO ngram(context,word,customorder) VALUES('@a b','移除',-1),('@a c','加入',-2)"),
                (&b, "CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)"),
                (&b, "INSERT INTO phrase_time VALUES('移除',40),('加入',20)"),
                (&b, "CREATE TABLE IF NOT EXISTS pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL,
                    PRIMARY KEY(first, second)) WITHOUT ROWID"),
                (&b, "INSERT INTO pair_decision VALUES('今天','天氣',1,30)"),
            ]);
        }
        learned.iter().for_each(|(f, text)| sql_run(&f.open("lime.db"), text).unwrap());
        // A phone can have the mode WAL. A package never has it.
        a.open("lime.db").query(c"PRAGMA journal_mode=WAL", &[]).unwrap().finish().unwrap();
        let none = || Utf8 { data: std::ptr::null(), size: 0 };
        for (from, to) in [(&a, &b), (&b, &a)] {
            let package = to.path("backup.limedb");
            assert_eq!(unsafe { lime_package_write(Utf8::view(&from.path("lime.db")), none(), Utf8::view(&package), None, None, std::ptr::null_mut()) }, OK);
            let reader = Reader::open(File::open(&package).unwrap()).unwrap();
            let entry = reader.entries.iter().find(|entry| entry.name == "databases/lime.db").unwrap();
            let mut data = Vec::new();
            reader.extract(entry, &mut data).unwrap();
            assert_eq!(data[18..20], [1, 1], "The package has the mode WAL.");
        }
        a.open("lime.db").query(c"PRAGMA journal_mode=DELETE", &[]).unwrap().finish().unwrap();
        let state = |f: &Fixture| {
            let db = f.open("lime.db");
            let mut found = Vec::new();
            for sql in [
                "SELECT context,word,userscore,customorder FROM ngram ORDER BY 1,2", "SELECT * FROM phrase_time ORDER BY 1",
                "SELECT pword,cword,score FROM related ORDER BY 1,2", "SELECT code,word,score FROM ez ORDER BY 1,2",
                "SELECT code,word,score FROM cj ORDER BY 1,2", "SELECT code,word,score FROM phonetic ORDER BY 1,2",
                "SELECT code,word,score FROM array ORDER BY 1,2",
            ] {
                found.push(crate::fixture::rows(&db, sql));
            }
            found.push(if common::exists(&db, "main", "pair_decision").unwrap() { crate::fixture::rows(&db, "SELECT * FROM pair_decision") } else { vec![] });
            found
        };
        for f in [&a, &b] {
            let mut seen = Seen::default();
            assert_eq!(f.merge(&mut seen), OK, "{:?}", seen.lines);
        }
        let joined = state(&a);
        assert_eq!(joined, state(&b), "{converted}");
        let words = &joined[0];
        for one in ["|天氣|7|~", "|你好|2|~", "今天|天氣|3|~", "@a b|移除|0|-2", "|詞語|9|~", "學|習|2|~", "大|家|4|~"] {
            assert!(words.contains(&one.to_string()), "{converted} {one}: {words:?}");
        }
        assert_eq!(words.contains(&"@a c|加入|0|-2".to_string()), converted, "{words:?}");
        assert_eq!(joined[4..7], [vec!["a|日|6".to_string()], vec!["ru8|注音|2".into()], vec!["q|行列|3".into()]]);
        assert_eq!(joined[7], if converted { vec!["今天|天氣|1|30".to_string()] } else { vec![] });
        // The second merge changes nothing, and the tables have no new learning.
        for f in [&a, &b] {
            assert_eq!(f.merge(&mut Seen::default()), OK);
            assert_eq!((update(f), state(f)), (OK, joined.clone()), "{converted}");
        }
    }
}

/// The way back: LIME 6.1.38 restores the package, the user types there, and LIME 7 gets the file again. The restore of LIME 6 on
/// Android and iOS takes each entry with the last name `lime.db`. It opens the file with `user_version` 105 without an upgrade. iOS
/// refuses an entry that is more than 100 times larger than its packed data.
#[test]
fn lime_6_can_restore_a_package_and_come_back() {
    let f = Fixture::new();
    for text in ["INSERT INTO related(pword,cword,score,basescore) VALUES('他','們',7,3)", "INSERT INTO cj(code,word,score,basescore) VALUES('a','日',6,2)"] {
        sql_run(&f.open("lime.db"), text).unwrap();
    }
    let tables = || common::TABLES.into_iter().chain(["related", "im", "keyboard"]);
    let state = |name: &str| {
        let db = f.open(name);
        let form = "SELECT cid||name||type FROM pragma_table_info('";
        let there = tables().filter(|table| common::exists(&db, "main", table).unwrap());
        there.map(|table| (table, crate::fixture::rows(&db, &format!("{form}{table}')")), crate::fixture::rows(&db, table))).collect::<Vec<_>>()
    };
    let before = state("lime.db");
    assert!(before.len() > 5);
    assert_eq!(f.convert(&mut Seen::default()), OK);
    for sql in ["INSERT INTO ngram(context,word,userscore) VALUES('','只有七',4)", "INSERT INTO ngram(context,word,basescore) VALUES('','模型',-3)"] {
        sql_run(&f.open("lime.db"), sql).unwrap();
    }
    fs::write(f.path("prefs.json"), "{}").unwrap();
    let write = |f: &Fixture| f.call(&mut Seen::default(), |p, c| unsafe { lime_package_write(p("lime.db"), p("prefs.json"), p("out.limedb"), None, None, c) });
    assert_eq!(write(&f), OK);
    let reader = Reader::open(File::open(f.path("out.limedb")).unwrap()).unwrap();
    let last = |name: &str| name.rsplit(['/', '\\']).next().unwrap().to_string();
    let found: Vec<_> = reader.entries.iter().filter(|entry| last(&entry.name) == "lime.db").collect();
    assert_eq!(found.len(), 1);
    assert!(!reader.entries.iter().any(|entry| ["lime.db-journal", "shared_prefs.bak"].contains(&&*last(&entry.name))));
    assert!(reader.entries.iter().all(|entry| entry.size <= entry.packed * 100));
    reader.extract(found[0], &mut File::create(f.path("six.db")).unwrap()).unwrap();
    // LIME 6 finds its version, its tables with the same columns, and all rows.
    assert_eq!(f.count("six.db", "PRAGMA user_version"), 106);
    assert_eq!(f.count("six.db", "SELECT count(*) FROM sqlite_schema WHERE type IN ('view','trigger')"), 0);
    assert_eq!(state("six.db"), before);
    // The user types in LIME 6, which changes only its own tables. Then LIME 7 is there again.
    for sql in ["UPDATE related SET score=9 WHERE cword='們'", "INSERT INTO related(pword,cword,score) VALUES('新','對',2)", "UPDATE ez SET score=score+5 WHERE word='詞語'"] {
        sql_run(&f.open("six.db"), sql).unwrap();
    }
    fs::copy(f.path("six.db"), f.path("lime.db")).unwrap();
    let old = f.count("lime.db", "SELECT userscore FROM ngram WHERE word='詞語'");
    let update = || f.call(&mut Seen::default(), |p, c| unsafe { lime_learning_update(p("lime.db"), None, None, c) });
    for _ in 0..2 {
        assert_eq!(update(), OK);
        for (context, word, uses) in [("", "只有七", 4), ("他", "們", 9), ("新", "對", 2), ("", "詞語", old + 5)] {
            assert_eq!(f.count("lime.db", &format!("SELECT userscore FROM ngram WHERE context='{context}' AND word='{word}'")), uses, "{context} {word}");
        }
    }
}

/// Each function that LIME calls for its live file gives this file the one form, also if the file was converted before. The way back
/// from LIME 6 can bring an index of its own again.
#[test]
fn each_call_gives_a_file_of_lime_the_one_form() {
    use crate::common::tests::form;
    let new = {
        let f = Fixture::new();
        fs::remove_file(f.path("lime.db")).unwrap();
        form::make(&f.path("lime.db"), "new");
        assert_eq!(f.convert(&mut Seen::default()), OK);
        form::schema(&f.path("lime.db"))
    };
    for name in ["updated", "updated_later"] {
        for call in ["convert", "update", "merge"] {
            let f = Fixture::new();
            fs::remove_file(f.path("lime.db")).unwrap();
            form::make(&f.path("lime.db"), name);
            f.package();
            let work = || match call {
                "convert" => f.convert(&mut Seen::default()),
                "update" => f.call(&mut Seen::default(), |p, c| unsafe { lime_learning_update(p("lime.db"), None, None, c) }),
                _ => f.merge(&mut Seen::default()),
            };
            let schema = || form::schema(&f.path("lime.db")).into_iter().filter(|row| new.contains(row) || !row.contains("lime_")).collect::<Vec<_>>();
            assert_eq!(f.convert(&mut Seen::default()), OK);
            assert_eq!(schema(), new, "{name}");
            for old in [
                // As 0.8.5 left it
                "DROP TABLE pair_decision; UPDATE metadata SET value='1' WHERE key='common_schema'; CREATE INDEX related_idx_cword_2 ON related(cword); DROP INDEX related_idx_cword; ANALYZE",
                // As LIME 6 gives it back
                "CREATE INDEX idx_related_cword on related (cword)",
            ] {
                old.split("; ").for_each(|sql| sql_run(&f.open("lime.db"), sql).unwrap());
                assert_ne!(schema(), new);
                let before = form::content(&f.path("lime.db"));
                assert_eq!(work(), OK, "{name} {call}");
                assert_eq!(schema(), new, "{name} {call}");
                let after = form::content(&f.path("lime.db"));
                assert!(call == "merge" || before == after, "{name} {call}");
            }
        }
    }
}

#[test]
fn errors_have_stable_codes() {
    let f = Fixture::new();
    f.package();
    let bad = [Utf8 { data: b"\xff".as_ptr(), size: 1 }, Utf8 { data: std::ptr::null(), size: 0 }, Utf8::view("a\0b")];
    for path in bad {
        let result = f.call(&mut Seen::default(), |_, c| unsafe { lime_convert_files(path, None, Some(on_report), c) });
        assert_eq!(result.code, 18);
    }
    let package = fs::read(f.path("backup.limedb")).unwrap();
    fs::write(f.path("backup.limedb"), b"no package, but some text").unwrap();
    assert_eq!(f.merge(&mut Seen::default()).code, 5);
    fs::write(f.path("backup.limedb"), &package[..package.len() - 40]).unwrap();
    assert_eq!(f.merge(&mut Seen::default()).code, 6);
    for (change, code) in [
        ("CREATE VIEW v AS SELECT 1", 10),
        ("CREATE TRIGGER t AFTER INSERT ON ez BEGIN DELETE FROM ez; END", 10),
        ("PRAGMA user_version=107", 7),
    ] {
        let _ = fs::copy(f.path("dime.db"), f.path("bad.db"));
        sql_run(&f.open("bad.db"), change).unwrap();
        f.write_package("bad.db", "DIME");
        let mut seen = Seen::default();
        assert_eq!(f.merge(&mut seen).code, code, "{change}");
        assert!(seen.lines[0].starts_with("4 1 "), "{:?}", seen.lines);
    }
    sql_run(&f.open("lime.db"), "PRAGMA user_version=107").unwrap();
    assert_eq!(f.convert(&mut Seen::default()).code, 7);
    fs::write(f.path("lime.db"), vec![7; 5000]).unwrap();
    assert_eq!(f.convert(&mut Seen::default()), FileResult { code: 6, sqlite: 26 });
}

/// The package of LIME has the learning of all tables, also of a table that this version does not know.
#[test]
fn a_backup_keeps_unknown_prefixes() {
    let f = Fixture::new();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    let rows = "INSERT INTO ngram(context,word,userscore,customorder) VALUES('@#cj5/a','明',2,NULL),('@#later9/a #later9/b','明日',3,-1)";
    sql_run(&f.open("lime.db"), rows).unwrap();
    let none = Utf8 { data: std::ptr::null(), size: 0 };
    let result = f.call(&mut Seen::default(), |p, c| unsafe {
        lime_package_write(p("lime.db"), none, p("out.limedb"), Some(on_progress), Some(on_report), c)
    });
    assert_eq!(result, OK);
    let reader = Reader::open(File::open(f.path("out.limedb")).unwrap()).unwrap();
    let path = Manifest::read(&reader).unwrap().database;
    let entry = reader.entries.iter().find(|e| e.name == path).unwrap();
    reader.extract(entry, &mut File::create(f.path("copy.db")).unwrap()).unwrap();
    let query = "SELECT context,word,userscore,customorder FROM ngram WHERE context LIKE '@#%' ORDER BY context";
    let found = crate::fixture::rows(&f.open("copy.db"), query);
    assert_eq!(found, ["@#cj5/a|明|2|~", "@#ez/a|字|5|~", "@#ez/ab|詞語|3|~", "@#later9/a #later9/b|明日|3|-1"]);
}

/// The artificial model works as the supplied file of a LIME database with a model.
#[test]
fn the_artificial_model_is_a_supplied_model() {
    let f = Fixture::new();
    fs::write(f.path("supplied.db"), include_bytes!("../../txt/artificial_model.sqlite")).unwrap();
    let supplied = f.path("supplied.db");
    f.package();
    fs::copy(f.path("dime.db"), f.path("lime.db")).unwrap();
    let mut seen = Seen::default();
    let result = f.call(&mut seen, |p, c| unsafe {
        lime_model_renew(p("lime.db"), Utf8::view(&supplied), Some(on_progress), Some(on_report), c)
    });
    assert_eq!(result, OK, "{:?}", seen.lines);
    let supplied = f.count("supplied.db", "SELECT count(*) FROM ngram");
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE basescore IS NOT NULL"), supplied);
    assert_eq!(f.count("lime.db", "SELECT userscore FROM ngram WHERE context='' AND word='天氣'"), 7);
}

/// The order rows of LIME went into DIME 2.0 and come back in its package. ORDER_ROWS_PACKAGE is the path of the package. The test
/// the_order_rows_of_lime_survive_a_backup of lime-core ddc733a makes it.
#[test]
#[ignore = "needs a package of DIME 2.0"]
fn the_order_rows_come_back_from_dime() {
    let f = Fixture::new();
    assert_eq!(f.convert(&mut Seen::default()), OK);
    fs::copy(std::env::var("ORDER_ROWS_PACKAGE").unwrap(), f.path("backup.limedb")).unwrap();
    for _ in 0..2 {
        assert_eq!(f.merge(&mut Seen::default()), OK);
        let mut wanted: Vec<_> = crate::common::TABLES
            .iter()
            .flat_map(|t| [format!("@#{t}/a|月|~|1000000|~"), format!("@#{t}/ab|日|~|2|~"), format!("@#{t}/ab|明|~|300|~")])
            .chain(["@#ez/a|字|~|5|~", "@#ez/ab|詞語|~|3|~"].map(String::from)) // The learning of this phone
            // The scores in the tables of the package
            .chain(["@#cj/a|日|~|4|~", "@#cj/xx|日|~|2|~", "@#dayi/1f|詩|~|3|~"].map(String::from))
            .chain(["@#phonetic/su3|你|~|9|~", "@#phonetic/su3cl3|你好|~|5|~"].map(String::from))
            .collect();
        wanted.sort();
        let mut found = crate::fixture::rows(&f.open("lime.db"), "SELECT context,word,basescore,userscore,customorder FROM ngram WHERE context LIKE '@#%'");
        found.sort();
        assert_eq!(found, wanted);
    }
}
