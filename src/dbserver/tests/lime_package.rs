//! The restore of a LIME package in DIME.
use super::common_database::{new_release, sql, upgraded};
use super::*;
use crate::common::tests::rows;

/// A LIME database with learning and its own Dayi table.
fn lime(path: &Path) {
    let db = Connection::create(path.to_str().unwrap()).unwrap();
    common::create_tables(&db).unwrap();
    for text in [
        "PRAGMA user_version=105",
        "INSERT INTO phonetic(code,word,score) VALUES('su3cl3','你好',5),('su3','你',9)",
        "INSERT INTO im(code,title,desc) VALUES('phonetic','version','p1')",
        "INSERT INTO cj(code,word,score) VALUES('a','日',4),('xx','日',2)",
        "INSERT INTO dayi(code,word,score) VALUES('1f','詩',3)",
        "INSERT INTO related(pword,cword,score) VALUES('你','好',6)",
    ] {
        common::run(&db, text).unwrap();
    }
}

fn check_result(computer: &Computer) {
    let live = open(&computer.path("data/lime.db"));
    assert!(common::is_common(&live).unwrap());
    let learned = "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY context,word";
    assert_eq!(rows(&live, learned), ["|你好|5", "|天氣|40", "你|好|6"]);
    assert_eq!(rows(&live, "SELECT code,word,score FROM cj WHERE score>0 ORDER BY _id"), ["a|日|4", "xx|日|2"]);
    assert_eq!(rows(&live, "SELECT word FROM lime_dayi"), ["詩"]);
    assert_eq!(rows(&live, "SELECT word FROM dayi ORDER BY _id"), ["日", "月"]);
    assert_eq!(rows(&live, "SELECT desc FROM im WHERE code='phonetic'"), ["p1"]);
}

fn package(folder: &Folder, names: [&str; 3]) -> PathBuf {
    let source = folder.join("source.db");
    lime(&source);
    let file = folder.join("backup.zip");
    let data = fs::read(source).unwrap();
    build(&file, &[(names[0], &data), (names[1], b"old settings"), (names[2], b"{}")]);
    file
}

#[test]
fn a_backup_of_released_lime() {
    // Android, old Android, and iOS
    for names in [
        ["databases/lime.db", "shared_prefs.bak", "preferences/lime_prefs.json"],
        ["/databases/lime.db", "/shared_prefs.bak", "preferences/lime_prefs.json"],
        ["lime.db", "shared_prefs.bak", "preferences/lime_prefs.json"],
    ] {
        let folder = Folder::new();
        let file = package(&folder, names);
        let computer = upgraded(&[("天氣", 40)]);
        let generation = computer.generation();
        let (result, lines) = computer.restore(&file);
        result.unwrap();
        check_result(&computer);
        assert_eq!(computer.generation(), generation);
        let wanted = [
            "Safety Done safety.limedb",
            "Rows Done ngram phrases=1 pairs=1 characters=4 long=0 signs=0",
            "Rows Done cj merged",
            "Rows Done lime_dayi added unused",
            "Rows Done phonetic added unused",
            "Rows Done related merged",
            "Database Done lime.db",
            "Package Ignored shared_prefs.bak",
            "Package Ignored lime_prefs.json",
        ];
        assert_eq!(lines, wanted);
        // A second restore changes no row. A DIME backup keeps the LIME tables.
        computer.restore(&file).0.unwrap();
        check_result(&computer);
        let copy = folder.join("dime.limedb");
        computer.backup(&copy).0.unwrap();
        let other = upgraded(&[("別的", 1)]);
        other.restore(&copy).0.unwrap();
        check_result(&other);
        let manifest = Manifest::read(&Reader::open(File::open(&copy).unwrap()).unwrap()).unwrap();
        let text = String::from_utf8(manifest.write()).unwrap();
        assert!(text.contains("Dayi table of LIME"), "{text}");
    }
}

#[test]
fn the_merge_upgrades_or_creates_the_live_database_first() {
    let folder = Folder::new();
    let file = package(&folder, ["databases/lime.db", "shared_prefs.bak", "preferences/lime_prefs.json"]);
    let old = new_release(&[("天氣", 40)]);
    old.restore(&file).0.unwrap();
    check_result(&old);
    let empty = new_release(&[]);
    empty.restore(&file).0.unwrap();
    assert_eq!(empty.uses("你好"), 5);
    // The supplied database has no LIME tables.
    let earlier = Computer::new(&[("天氣", 40)]);
    let before = earlier.state();
    assert_eq!(code(earlier.restore(&file).0), Code::Upgrade);
    assert_eq!(earlier.state(), before);
}

/// A package of the next LIME release: two files and a manifest.
fn new_package(folder: &Folder, converted: bool) -> PathBuf {
    let (source, model) = (folder.join("source.db"), folder.join("model.db"));
    lime(&source);
    database(&model, 3, &[("手機", 8)]);
    if converted {
        converter::convert(&mut open(&source), &mut open(&model)).unwrap().unwrap();
        // LIME deleted this phrase in both places, and then a table got its old row back.
        sql(&model, "DELETE FROM ngram WHERE word='你好'");
    }
    let (data, rows) = (fs::read(source).unwrap(), fs::read(model).unwrap());
    let mut content = manifest(&data, &[("databases/learning.sqlite", package::LEARNING, &rows)]);
    content.product = package::LIME.into();
    content.schema = SCHEMA.into();
    content.schema_version = common::VERSION;
    content.model = false;
    content.database = "databases/lime.db".into();
    content.files[0].path = content.database.clone();
    let file = folder.join("new.limedb");
    build(&file, &[("databases/lime.db", &data), ("databases/learning.sqlite", &rows), (package::MANIFEST, &content.write())]);
    file
}

#[test]
fn a_backup_of_the_next_lime() {
    let folder = Folder::new();
    let file = new_package(&folder, true);
    let computer = upgraded(&[("天氣", 40)]);
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    // The identity is the same in both files, so the converter does not run.
    assert_eq!((computer.uses("手機"), computer.uses("你好"), computer.uses("天氣")), (8, -1, 40));
    assert!(lines.contains(&"Rows Done ngram phrases=0 pairs=0 characters=0 long=0 signs=0".to_string()), "{lines:?}");
    let folder = Folder::new();
    let computer = upgraded(&[("天氣", 40)]);
    computer.restore(&new_package(&folder, false)).0.unwrap();
    assert_eq!((computer.uses("手機"), computer.uses("你好")), (8, 5));
}

#[test]
fn refused_lime_packages_change_nothing() {
    let computer = upgraded(&[("天氣", 40)]);
    let before = computer.state();
    let file = computer.path("bad.zip");
    for (change, wanted) in [
        ("PRAGMA user_version=106", Code::Newer),
        ("CREATE VIEW v AS SELECT 1", Code::OtherSchema),
        ("CREATE TRIGGER t AFTER INSERT ON cj BEGIN DELETE FROM cj; END", Code::OtherSchema),
        ("CREATE VIRTUAL TABLE other USING fts4(a)", Code::OtherSchema),
    ] {
        let folder = Folder::new();
        let source = folder.join("source.db");
        lime(&source);
        sql(&source, change);
        build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
        assert_eq!(code(computer.restore(&file).0), wanted, "{change}");
        assert_eq!(computer.state(), before);
    }
    let folder = Folder::new();
    let source = folder.join("source.db");
    Connection::create(source.to_str().unwrap()).unwrap().execute(c"CREATE TABLE x(y)", &[]).unwrap();
    let mut data = fs::read(&source).unwrap();
    build(&file, &[("lime.db", &data)]);
    assert_eq!(code(computer.restore(&file).0), Code::OtherSchema);
    data.truncate(300);
    build(&file, &[("lime.db", &data)]);
    assert_eq!(code(computer.restore(&file).0), Code::Damaged);
    build(&file, &[("/databases/other.db", &data), ("lime.db", &data)]);
    assert_eq!(code(computer.restore(&file).0), Code::Unsafe);
    assert_eq!(computer.state(), before);
}

#[test]
fn an_interrupted_write_of_android_is_undone() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    // A journal without a header has no effect.
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap()), ("databases/lime.db-journal", &[0; 512])]);
    let computer = upgraded(&[("天氣", 40)]);
    computer.restore(&file).0.unwrap();
    check_result(&computer);
}

#[test]
fn a_full_disk_and_a_damaged_live_database_stop_the_merge() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    common::run(&open(&source), "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<9000)
        INSERT INTO hs(code,word,score) SELECT 'c'||n,'字',0 FROM c").unwrap();
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
    let computer = upgraded(&[("天氣", 40)]);
    let before = computer.state();
    let pages = open(&computer.path("data/lime.db")).number(c"PRAGMA page_count").unwrap();
    PAGES.set(pages + 4);
    let result = computer.restore(&file).0;
    PAGES.set(0);
    assert_eq!(code(result), Code::DiskFull);
    assert_eq!(computer.state(), before);
    fs::write(computer.path("data/lime.db"), b"damaged").unwrap();
    assert_eq!(code(computer.restore(&file).0), Code::LiveDatabase);
    assert_eq!(fs::read(computer.path("data/lime.db")).unwrap(), b"damaged");
}

#[test]
fn a_stop_at_each_step_of_the_merge() {
    let folder = Folder::new();
    let file = package(&folder, ["databases/lime.db", "shared_prefs.bak", "preferences/lime_prefs.json"]);
    std::thread::scope(|scope| {
        for (name, changed) in [
            ("restore-prepared", false), ("safety-written", false), ("learning-merged", false), ("tables-merged", false),
            ("database-restored", true),
        ] {
            let file = &file;
            scope.spawn(move || {
                let computer = upgraded(&[("天氣", 40)]);
                let content = || rows(&open(&computer.path("data/lime.db")), "ngram");
                let before = content();
                assert!(!child(&computer, file.to_str().unwrap(), name).wait().unwrap().success(), "{name}");
                assert_eq!(content() != before, changed, "{name}");
                computer.restore(file).0.unwrap();
                check_result(&computer);
            });
        }
    });
}

/// Set LIME_TEST_SEED to a common database, and LIME_TEST_BACKUP to a backup file of LIME with learning.
#[test]
#[ignore = "needs a supplied database and a backup of LIME"]
fn a_large_backup() {
    let [seed, file] = ["LIME_TEST_SEED", "LIME_TEST_BACKUP"].map(|n| PathBuf::from(std::env::var(n).expect(n)));
    let computer = new_release(&[]);
    let live = computer.path("data/lime.db");
    fs::copy(&seed, computer.path("installed/lime.db")).unwrap();
    fs::copy(&seed, &live).unwrap();
    sql(&live, "INSERT INTO ngram(context,word,userscore) VALUES('','天氣預報員',40)");
    let supplied = "SELECT count(basescore),total(basescore) FROM ngram";
    let before = rows(&open(&live), supplied);
    let mut prepared = Prepared::open(computer.profile(), &file).unwrap();
    let source = computer.path("copy.db");
    fs::copy(prepared.staging.file(PREPARED), &source).unwrap();
    // A model reads during the merge, as an application does.
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut lines = Vec::new();
    std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let mut model = Model::open(live.to_str().unwrap(), "", false, false).unwrap();
            let (mut longest, mut failed) = (Duration::ZERO, 0);
            while !stop.load(Ordering::Relaxed) {
                let start = Instant::now();
                failed += i32::from(model.begin().and_then(|_| model.lookup(&[], &wide("天氣"))).is_err());
                let _ = model.end();
                longest = longest.max(start.elapsed());
            }
            println!("longest read {} ms, failed reads {failed}", longest.as_millis());
        });
        let start = Instant::now();
        let result = prepared.apply(&mut |p, s, n, d| lines.push(line(p, s, n, d)));
        println!("restore {} ms with the safety backup", start.elapsed().as_millis());
        stop.store(true, Ordering::Relaxed);
        reader.join().unwrap();
        result.unwrap();
    });
    println!("{}\n{} bytes", lines.join("\n"), fs::metadata(&live).unwrap().len());
    let db = open(&live);
    assert_eq!(rows(&db, supplied), before);
    assert_eq!(computer.uses("天氣預報員"), 40);
    merge::attach(&db, "pack", source.to_str().unwrap()).unwrap();
    let mut tables = 0;
    for name in common::TABLES {
        let target = if name == "dayi" { common::LIME_DAYI } else { name };
        if !common::filled(&db, "pack", name).unwrap() {
            continue;
        }
        tables += 1;
        let missing = format!("SELECT count(*) FROM pack.[{name}] AS p WHERE score>0 AND code IS NOT NULL AND word<>'' AND NOT EXISTS(
            SELECT 1 FROM main.[{target}] AS t WHERE t.code=p.code AND t.word=p.word AND t.score>=p.score)");
        assert_eq!(common::count(&db, &missing), Ok(0), "{name}");
        if name != "cj" {
            let rows = |schema: &str, table: &str| common::count(&db, &format!("SELECT count(*) FROM {schema}.[{table}]"));
            assert_eq!(rows("main", target), rows("pack", name), "{name}");
        }
    }
    assert!(tables > 1);
    let state = || ["ngram", "cj", "lime_dayi", "related", "im"].map(|t| rows(&open(&live), &format!("SELECT count(*),total(length({})) FROM {t}",
        if t == "ngram" { "userscore||word" } else if t == "related" { "score||cword" } else { "code" })));
    let first = state();
    computer.restore(&file).0.unwrap();
    assert_eq!(state(), first);
}
