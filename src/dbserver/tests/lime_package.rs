//! The restore of a LIME package in DIME.
use super::common_database::{new_release, sql, upgraded};
use super::*;
use crate::common::tests::rows;
use crate::lime_package::{INTERRUPTED, LEARNING};

/// A LIME database with learning and its own Dayi table.
pub fn lime(path: &Path) {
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
    let learned = "SELECT context,word,userscore FROM ngram WHERE userscore>0 AND context NOT LIKE '@#%' ORDER BY context,word";
    assert_eq!(rows(&live, learned), ["|你好|5", "|天氣|40", "你|好|6"]);
    // The places in the lists of LIME. One test adds many rows to `ez`.
    let places = "SELECT context,word,userscore FROM ngram WHERE context LIKE '@#%' AND context NOT LIKE '@#ez/%' ORDER BY context,word";
    assert_eq!(rows(&live, places), ["@#cj/a|日|4", "@#cj/xx|日|2", "@#dayi/1f|詩|3", "@#phonetic/su3|你|9", "@#phonetic/su3cl3|你好|5"]);
    assert_eq!(rows(&live, "SELECT code,word,score FROM cj WHERE score>0 ORDER BY _id"), ["a|日|4", "xx|日|2"]);
    assert_eq!(rows(&live, "SELECT word FROM lime_dayi"), ["詩"]);
    assert_eq!(rows(&live, "SELECT code,word,score FROM lime_cj"), ["a|日|4", "xx|日|2"]);
    assert_eq!(rows(&live, "SELECT word FROM dayi ORDER BY _id"), ["日", "月"]);
    assert_eq!(rows(&live, "SELECT code,desc FROM im WHERE code LIKE '%phonetic'"), ["lime_phonetic|p1"]);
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
        sql(&computer.path("data/lime.db"), "UPDATE metadata SET value='5' WHERE key='ngram_data'");
        let (result, lines) = computer.restore(&file);
        result.unwrap();
        check_result(&computer);
        assert_eq!(computer.generation(), generation);
        // The supplied model rows of DIME stay, and also their number.
        assert_eq!(common::ngram_data(&open(&computer.path("data/lime.db"))), Ok(5));
        let wanted = [
            "Safety Done safety.limedb",
            "Rows Done ngram merged phrases=1 pairs=1 characters=4 long=0 signs=0",
            "Rows Done cj merged",
            "Rows Done lime_cj added unused",
            "Rows Done dayi merged only-in-lime-table=1",
            "Rows Done lime_dayi added unused",
            "Rows Done lime_phonetic added unused",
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
        assert!(text.contains("The table dayi of LIME") && text.contains("The table cj of LIME"), "{text}");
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

/// A package of the next LIME release: one database and a manifest. The packages of the test versions have two files.
fn new_package(folder: &Folder, converted: bool, files: usize) -> PathBuf {
    package_with(folder, converted, files, "SELECT 1")
}

/// Move the learning of a LIME database into a second file, as the test versions had it.
fn split(source: &Path, model: &Path) {
    let _ = fs::remove_file(model);
    sql_new(model);
    let db = open(source);
    common::run(&db, &format!("ATTACH DATABASE '{}' AS other", model.to_str().unwrap())).unwrap();
    let mut known = Connection::open(":memory:", false).unwrap();
    known.write(|db| common::create_tables(db)).unwrap();
    let known = rows(&known, "SELECT name FROM sqlite_master");
    // The main file keeps these tables without rows, because each file has the same tables.
    let learning = |name: &str| ["ngram", "phrase_time", "pair_decision"].contains(&name);
    let own = |name: &str| name == "metadata" || learning(name) || !known.iter().any(|one| one == name) && !name.starts_with("sqlite_") && name != "lime_core";
    let tables: Vec<_> = rows(&db, "SELECT name FROM main.sqlite_master WHERE type='table'").into_iter().filter(|name| own(name)).collect();
    for name in tables {
        let text = rows(&db, &format!("SELECT sql FROM main.sqlite_master WHERE name='{name}'")).remove(0);
        common::run(&db, &text.replacen("CREATE TABLE ", "CREATE TABLE other.", 1)).unwrap();
        common::run(&db, &format!("INSERT INTO other.[{name}] SELECT * FROM main.[{name}]")).unwrap();
        let clear = if learning(&name) && name != "ngram" { "DELETE FROM" } else { "DROP TABLE" };
        common::run(&db, &format!("{clear} main.[{name}]")).unwrap();
    }
}

/// An empty learning file
fn sql_new(path: &Path) {
    let db = Connection::create(path.to_str().unwrap()).unwrap();
    common::run(&db, "PRAGMA user_version=3").unwrap();
}

/// As `new_package`, with one more statement for the learning.
fn package_with(folder: &Folder, converted: bool, files: usize, change: &str) -> PathBuf {
    let (source, model) = (folder.join("source.db"), folder.join("model.db"));
    lime(&source);
    common::add_ngram(&open(&source)).unwrap();
    sql(&source, "INSERT INTO ngram(context,word,userscore) VALUES('','手機',8)");
    if converted {
        converter::convert(&mut open(&source)).unwrap().unwrap();
        // LIME deleted this phrase in both places, and then a table got its old row back.
        sql(&source, "DELETE FROM ngram WHERE word='你好'");
    }
    let db = open(&source);
    change.split(';').for_each(|one| common::run(&db, one).unwrap());
    drop(db);
    if files == 2 {
        split(&source, &model);
    }
    let (data, rows) = (fs::read(&source).unwrap(), fs::read(model).unwrap_or_default());
    let second = [("databases/learning.sqlite", package::LEARNING, &rows[..])];
    let mut content = manifest(&data, &second[..files - 1]);
    content.product = package::LIME.into();
    content.schema = SCHEMA.into();
    content.schema_version = common::count(&open(&source), "PRAGMA user_version").unwrap();
    content.model = false;
    content.database = "databases/lime.db".into();
    content.files[0].path = content.database.clone();
    let file = folder.join("new.limedb");
    let text = content.write();
    let all = [("databases/lime.db", &data[..]), (package::MANIFEST, &text), ("databases/learning.sqlite", &rows)];
    build(&file, &all[..files + 1]);
    file
}

#[test]
fn a_backup_of_the_next_lime() {
    for files in [1, 2] {
        let folder = Folder::new();
        let file = new_package(&folder, true, files);
        let computer = upgraded(&[("天氣", 40)]);
        let (result, lines) = computer.restore(&file);
        result.unwrap();
        // The two values of the identity are the same, so the converter does not run.
        assert_eq!((computer.uses("手機"), computer.uses("你好"), computer.uses("天氣")), (8, -1, 40));
        assert!(lines.contains(&"Rows Partial ngram partial only-in-tables=1 phrases=0 pairs=0 characters=0 long=0 signs=0".to_string()), "{lines:?}");
        let folder = Folder::new();
        let computer = upgraded(&[("天氣", 40)]);
        computer.restore(&new_package(&folder, false, files)).0.unwrap();
        assert_eq!((computer.uses("手機"), computer.uses("你好")), (8, 5));
    }
}

/// Where a package of LIME 7 has its learning
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    File,
    Database,
    Both,
}

const NGRAM: &str = "CREATE TABLE ngram(context TEXT NOT NULL,word TEXT NOT NULL,basescore REAL,userscore INTEGER NOT NULL DEFAULT 0,
    customorder INTEGER,PRIMARY KEY(context,word)) WITHOUT ROWID";

/// A package of LIME 7. `changes` go into each database with learning. The tables have the identity of the conversion.
pub fn lime_seven(folder: &Folder, place: Place, changes: &[&str]) -> PathBuf {
    lime_seven_with(folder, place, changes, &[])
}

/// The same. `other` goes only into the learning file.
fn lime_seven_with(folder: &Folder, place: Place, changes: &[&str], other: &[&str]) -> PathBuf {
    let (source, model) = (folder.join("source.db"), folder.join("model.db"));
    lime(&source);
    converter::convert(&mut open(&source)).unwrap().unwrap();
    // LIME deleted this phrase in its model, and the table still has the old score.
    sql(&source, "DELETE FROM ngram WHERE word='你好'");
    changes.iter().for_each(|text| sql(&source, text));
    match place {
        Place::File => split(&source, &model),
        Place::Database => (),
        Place::Both => {
            let copy = folder.join("copy.db");
            fs::copy(&source, &copy).unwrap();
            split(&copy, &model);
        }
    }
    other.iter().for_each(|text| sql(&model, text));
    let (data, learned) = (fs::read(&source).unwrap(), fs::read(&model).unwrap_or_default());
    let extra: &[(&str, &str, &[u8])] = &[("databases/learning.sqlite", package::LEARNING, &learned)];
    let extra = if place == Place::Database { &[] } else { extra };
    let mut content = manifest(&data, extra);
    content.product = package::LIME.into();
    content.schema = SCHEMA.into();
    content.schema_version = common::VERSION;
    content.model = false;
    content.database = "databases/lime.db".into();
    content.files[0].path = content.database.clone();
    let text = content.write();
    let mut parts: Vec<(&str, &[u8])> = vec![("databases/lime.db", &data)];
    parts.extend(extra.iter().map(|(name, _, data)| (*name, *data)));
    parts.push((package::MANIFEST, &text));
    let file = folder.join("seven.limedb");
    build(&file, &parts);
    file
}

/// The learning of the user in LIME 7: uses, a pair, an added phrase, and a removed phrase. The database can have the supplied
/// rows of another model.
pub const LEARNING_ROWS: [&str; 3] = [
    "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','新詞',NULL,7,NULL),('你','們',NULL,6,NULL),('@su3 cl3','自造',NULL,0,-1),('@a b','刪除',NULL,0,-2),
        ('','天氣',-9,41,NULL),('','別的模型',-3,0,NULL),('~天','氣',-8,0,NULL)",
    "CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)",
    "INSERT INTO phrase_time VALUES('自造',5),('刪除',6)",
];

#[test]
fn the_learning_of_lime_can_be_in_one_database() {
    let supplied = "SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL ORDER BY context,word";
    let user = "SELECT context,word,userscore,customorder FROM ngram WHERE userscore>0 OR customorder IS NOT NULL ORDER BY context,word";
    for place in [Place::File, Place::Database, Place::Both] {
        let folder = Folder::new();
        let file = lime_seven(&folder, place, &LEARNING_ROWS);
        let computer = upgraded(&[("天氣", 40)]);
        let live = computer.path("data/lime.db");
        let before = (rows(&open(&live), supplied), common::ngram_data(&open(&live)), computer.generation());
        let mut first = None;
        for _ in 0..2 {
            let (result, lines) = computer.restore(&file);
            result.unwrap();
            // 你好 is only in the tables, because the user deleted it. The tables were converted before.
            let line = "Rows Partial ngram partial only-in-tables=1 phrases=0 pairs=0 characters=0 long=0 signs=0";
            assert_eq!(lines.iter().filter(|l| l.contains("ngram") || l.contains("phrase_time")).collect::<Vec<_>>(), [line], "{place:?}");
            let db = open(&live);
            assert_eq!(rows(&db, user), ["|天氣|41|~", "|新詞|7|~", "@#cj/a|日|4|~", "@#cj/xx|日|2|~", "@#dayi/1f|詩|3|~", "@#phonetic/su3|你|9|~", "@a b|刪除|0|-2", "@su3 cl3|自造|0|-1", "你|們|6|~", "你|好|6|~"], "{place:?}");
            assert_eq!(rows(&db, "SELECT word,time FROM phrase_time ORDER BY time"), ["自造|5", "刪除|6"]);
            assert_eq!((rows(&db, supplied), common::ngram_data(&db), computer.generation()), before, "{place:?}");
            let after = (rows(&db, "ngram"), rows(&db, "related"), rows(&db, "lime_phonetic"), rows(&db, "lime_cj"));
            assert_eq!(*first.get_or_insert_with(|| after.clone()), after);
        }
        // A computer without a personal database starts from the supplied one.
        let empty = new_release(&[]);
        empty.restore(&file).0.unwrap();
        assert_eq!((empty.uses("新詞"), empty.uses("你好")), (7, -1));
        assert_eq!(rows(&open(&empty.path("data/lime.db")), supplied), rows(&open(&empty.path("installed/lime.db")), supplied));
    }
}

/// The decisions of the user and their times in the personal database
const DECISIONS: &str = "SELECT context,word,customorder,time FROM ngram JOIN phrase_time USING(word) WHERE customorder<0 ORDER BY context";

/// `txt/lime7_package.limedb` is from the C functions of the branch jrywu/one-database (b9e34b9), with generated data only.
/// The functions converted the tables, learned phrases, added and removed phrases in the app and in the keyboard, sent the
/// changes of the keyboard to the app, and wrote the package.
#[test]
fn a_package_from_the_writer_of_lime_seven() {
    let folder = Folder::new();
    let file = folder.join("seven.limedb");
    fs::write(&file, include_bytes!("../../../txt/lime7_package.limedb")).unwrap();
    let computer = upgraded(&[("天氣", 40), ("植物", 4)]);
    let live = computer.path("data/lime.db");
    let supplied = "SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL ORDER BY context,word";
    let before = (rows(&open(&live), supplied), common::ngram_data(&open(&live)));
    let mut first = None;
    for _ in 0..2 {
        let (result, lines) = computer.restore(&file);
        result.unwrap();
        // The tables learn_taken, learn_changed, and learn_files have rows, and nothing of the learning stayed out.
        let wanted = [
            "Safety Done safety.limedb",
            "Rows Done ngram merged phrases=0 pairs=0 characters=0 long=0 signs=0",
            "Rows Kept cj not-in-package",
            "Rows Kept dayi not-in-package",
            "Rows Done lime_phonetic added unused",
            "Rows Done related merged",
            "Database Done lime.db",
            "Package Ignored lime_prefs.json",
        ];
        let lines: Vec<_> = lines.iter().map(|line| line.replace("phonetic merged", "phonetic added")).collect();
        assert_eq!(lines, wanted);
        let db = open(&live);
        let uses = "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY context,word";
        assert_eq!(rows(&db, uses), ["|你好|5", "|刪除|5", "|天氣|40", "|手機|3", "|新詞|2", "|植物|4", "你|好|5"]);
        let time = 220_299_027;
        let marks = [("@5j/ q06", "鍵盤", -1), ("@g4 tj06", "刪除", -2), ("@w96 fu4", "天氣", -2), ("@y4 yl4", "自造", -1)];
        assert_eq!(rows(&db, DECISIONS), marks.map(|(keys, word, mark)| format!("{keys}|{word}|{mark}|{time}")));
        assert_eq!((rows(&db, supplied), common::ngram_data(&db)), before);
        let after = (rows(&db, "ngram"), rows(&db, "related"), rows(&db, "lime_phonetic"));
        assert_eq!(*first.get_or_insert_with(|| after.clone()), after);
    }
    // The search does not offer a removed phrase, also if it has uses.
    let mut model = Model::open(live.to_str().unwrap(), "", true, false).unwrap();
    model.lookup(&[], &wide("你好")).unwrap();
    assert_eq!(["刪除", "天氣", "你好", "自造"].map(|word| model.blocked(&wide(word))), [true, true, false, false]);
}

/// A stop of LIME or an older learning file can leave two different places. The larger number and the newer decision count.
#[test]
fn different_learning_in_two_places() {
    let database = [
        "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','新詞',NULL,7,NULL),('','庫中',NULL,2,NULL),('你','們',NULL,1,NULL),
            ('@a b','先加',NULL,0,-1),('@a c','先刪',NULL,0,-2)",
        "CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)",
        "INSERT INTO phrase_time VALUES('先加',5),('先刪',6)",
    ];
    let file = [
        "UPDATE ngram SET userscore=9 WHERE word='新詞'", "DELETE FROM ngram WHERE word='庫中'",
        "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','檔中',NULL,3,NULL)", "UPDATE ngram SET userscore=4 WHERE word='們'",
        "UPDATE ngram SET customorder=-2 WHERE word='先加'", "UPDATE ngram SET customorder=-1 WHERE word='先刪'",
        "UPDATE phrase_time SET time=8",
    ];
    // The times of the file are newer, and then older.
    let cases = [("", ["@a b|先加|-2|8", "@a c|先刪|-1|8"]), ("UPDATE phrase_time SET time=2", ["@a b|先加|-1|5", "@a c|先刪|-2|6"])];
    for (change, wanted) in cases {
        let folder = Folder::new();
        let mut other = file.to_vec();
        other.extend((!change.is_empty()).then_some(change));
        let package = lime_seven_with(&folder, Place::Both, &database, &other);
        let computer = upgraded(&[("天氣", 40)]);
        for _ in 0..2 {
            computer.restore(&package).0.unwrap();
            let db = open(&computer.path("data/lime.db"));
            let uses = "SELECT word,userscore FROM ngram WHERE word IN ('新詞','庫中','檔中','們') ORDER BY userscore";
            assert_eq!(rows(&db, uses), ["庫中|2", "檔中|3", "們|4", "新詞|9"]);
            assert_eq!(rows(&db, DECISIONS), wanted, "{change}");
        }
    }
}

/// The tables have a score for a phrase that the user removed, and no conversion ran. The use comes, and the phrase stays away.
#[test]
fn a_score_in_a_table_does_not_bring_a_removed_phrase_back() {
    let changes = [
        "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@su3 cl3','你好',NULL,0,-2)",
        "CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)", "INSERT INTO phrase_time VALUES('你好',6)",
    ];
    for missing in ["metadata", "lime_core"] {
        let folder = Folder::new();
        lime_seven(&folder, Place::Database, &changes);
        let source = folder.join("source.db");
        // A file of a test version without the two equal values: no conversion ran.
        sql(&source, "PRAGMA user_version=105");
        sql(&source, &format!("DELETE FROM {missing} WHERE key='lime_learning'"));
        let file = folder.join("backup.zip");
        build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
        let computer = upgraded(&[("天氣", 40)]);
        let live = computer.path("data/lime.db");
        for _ in 0..2 {
            computer.restore(&file).0.unwrap();
            assert_eq!((computer.uses("你好"), rows(&open(&live), DECISIONS)), (5, vec!["@su3 cl3|你好|-2|6".to_string()]), "{missing}");
            let mut model = Model::open(live.to_str().unwrap(), "", true, false).unwrap();
            model.lookup(&[], &wide("你好")).unwrap();
            assert!(model.blocked(&wide("你好")));
        }
    }
}

/// Without the identity, no conversion ran. A use can then be in the tables and in the model, and it counts one time.
#[test]
fn a_use_in_two_places_counts_one_time() {
    for (removed, wanted) in [("metadata", 5), ("lime_core", 5)] {
        let folder = Folder::new();
        let changes = ["INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','你好',NULL,3,NULL)"];
        lime_seven(&folder, Place::Database, &changes);
        let source = folder.join("source.db");
        // A file of a test version without the two equal values: no conversion ran.
        sql(&source, "PRAGMA user_version=105");
        sql(&source, &format!("DELETE FROM {removed} WHERE key='lime_learning'"));
        let file = folder.join("backup.zip");
        build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
        let computer = upgraded(&[("天氣", 40)]);
        for _ in 0..2 {
            let (result, lines) = computer.restore(&file);
            result.unwrap();
            assert!(lines.contains(&"Rows Done ngram merged phrases=1 pairs=1 characters=4 long=0 signs=0".to_string()), "{lines:?}");
            assert_eq!(computer.uses("你好"), wanted, "{removed}");
        }
    }
}

/// The merge takes what it knows and says what it left out.
#[test]
fn unknown_data_of_a_later_lime_is_in_the_report() {
    let changes = [
        &LEARNING_ROWS[..],
        &[
            "CREATE TABLE later_pairs(pword TEXT, cword TEXT, time INTEGER)",
            "INSERT INTO later_pairs VALUES('你','們',5)",
            "CREATE TABLE later_empty(x)",
            // The exchange between the app and the keyboard of iOS. Its uses are in ngram too.
            "CREATE TABLE learn_waiting(x)", "INSERT INTO learn_waiting VALUES(1)",
            "CREATE TABLE learn_decided(x)", "INSERT INTO learn_decided VALUES(1)",
            "ALTER TABLE ngram ADD COLUMN \"place \"\" 1\" INTEGER NOT NULL DEFAULT 0",
            "UPDATE ngram SET \"place \"\" 1\"=3 WHERE word IN ('新詞','們')",
            "ALTER TABLE ngram ADD COLUMN unused TEXT DEFAULT ''",
            "INSERT INTO ngram(context,word,customorder) VALUES('@z','以後',-9)",
        ],
    ]
    .concat();
    for place in [Place::File, Place::Database, Place::Both] {
        let folder = Folder::new();
        let file = lime_seven(&folder, place, &changes);
        let computer = upgraded(&[("天氣", 40)]);
        let (result, lines) = computer.restore(&file);
        result.unwrap();
        assert_eq!((computer.uses("新詞"), computer.uses("天氣")), (7, 41));
        let found: Vec<_> = lines.iter().filter(|l| l.contains("Ignored") || l.contains("ngram")).collect();
        let number = if place == Place::Both { 2 } else { 1 };
        let ngram = format!(
            "Rows Partial ngram partial unknown-mark={number} unknown-column={} only-in-tables=1 phrases=0 pairs=0 characters=0 long=0 signs=0",
            number * 2
        );
        assert_eq!(found, [ngram.as_str(), "Rows Ignored other-tables unknown-table tables=1"], "{place:?}");
    }
    // A column in a table of LIME
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    for text in [
        "ALTER TABLE phonetic ADD COLUMN note TEXT", "UPDATE phonetic SET note='x' WHERE word='你'",
        "ALTER TABLE cj ADD COLUMN note TEXT", "UPDATE cj SET note='x'",
        "ALTER TABLE related ADD COLUMN note TEXT",
    ] {
        sql(&source, text);
    }
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
    let computer = upgraded(&[("天氣", 40)]);
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    check_result(&computer);
    let found: Vec<_> = lines.iter().filter(|l| l.contains("Partial")).collect();
    assert_eq!(found, ["Rows Partial lime_cj partial unused unknown-column=2", "Rows Partial lime_phonetic partial unused unknown-column=1"]);
}

/// The table `ngram` of a package can have another form.
#[test]
fn an_unusual_model_in_the_database_of_lime() {
    let folder = Folder::new();
    let file = lime_seven(&folder, Place::Database, &["UPDATE metadata SET value='4' WHERE key='ngram_schema'",
        "INSERT OR REPLACE INTO metadata VALUES('ngram_schema','4')"]);
    let computer = upgraded(&[("天氣", 40)]);
    let before = computer.state();
    assert_eq!(code(computer.restore(&file).0), Code::Newer);
    assert_eq!(computer.state(), before);

    let source = folder.join("other.db");
    lime(&source);
    sql(&source, "CREATE TABLE ngram(context TEXT, word TEXT, uses INTEGER)");
    sql(&source, "INSERT INTO ngram VALUES('','新詞',7)");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    check_result(&computer);
    assert!(lines.contains(&"Rows Partial ngram partial not-usable=1 phrases=1 pairs=1 characters=4 long=0 signs=0".to_string()), "{lines:?}");
    // An empty table is no reason for a warning.
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    sql(&source, NGRAM);
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
    let lines = computer.restore(&file).1;
    assert!(lines.contains(&"Rows Done ngram merged phrases=1 pairs=1 characters=4 long=0 signs=0".to_string()), "{lines:?}");
}

/// A phrase that the user removed in LIME goes to DIME, into a backup of DIME, to a second computer, and back to a phone.
#[test]
fn a_removed_phrase_stays_removed_in_each_backup() {
    for place in [Place::File, Place::Database, Place::Both] {
        let folder = Folder::new();
        let file = lime_seven(&folder, place, &[
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@wu0 fu4','天氣',NULL,0,-2),('@a b','明日',NULL,0,-2)",
            "CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)", "INSERT INTO phrase_time VALUES('天氣',50),('明日',50)",
        ]);
        let computer = upgraded(&[("天氣", 40)]);
        let live = computer.path("data/lime.db");
        // The user added both phrases in DIME: one before the removal in LIME, and one after it.
        for text in [
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#d/a #d/b','天氣',NULL,0,-1),('@#d/a #d/c','明日',NULL,0,-1)",
            "CREATE TABLE IF NOT EXISTS phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)", "INSERT INTO phrase_time VALUES('天氣',49),('明日',51)",
        ] {
            sql(&live, text);
        }
        let marks = "SELECT context,word,customorder,time FROM ngram JOIN phrase_time USING(word) WHERE customorder<0 ORDER BY word";
        let wanted = ["@wu0 fu4|天氣|-2|50", "@#d/a #d/c|明日|-1|51"];
        for _ in 0..2 {
            let (result, lines) = computer.restore(&file);
            result.unwrap();
            assert!(!lines.iter().any(|line| line.contains("phrase_time") || line.contains("unknown-mark")), "{lines:?}");
            assert_eq!(rows(&open(&live), marks), wanted, "{place:?}");
        }
        let copy = folder.join("dime.limedb");
        computer.backup(&copy).0.unwrap();
        let second = upgraded(&[("別的", 1)]);
        second.restore(&copy).0.unwrap();
        assert_eq!(rows(&open(&second.path("data/lime.db")), marks), wanted);
        // An add in DIME takes the removal back, and the same package does not remove the phrase again.
        let text = |text: &str| wide(text);
        let mut model = Model::open(live.to_str().unwrap(), "", false, false).unwrap();
        model.add(&text("@#d/a #d/b"), &text("天氣"), ANY_GENERATION).unwrap();
        drop(model);
        computer.restore(&file).0.unwrap();
        assert_eq!(rows(&open(&live), "SELECT context,customorder FROM ngram WHERE word='天氣' AND customorder IS NOT NULL"), ["@#d/a #d/b|-1"]);
    }
    let folder = Folder::new();
    let phone = folder.join("phone.db");
    lime(&phone);
    common::add_ngram(&open(&phone)).unwrap();
    let computer = upgraded(&[("天氣", 40)]);
    let live = computer.path("data/lime.db");
    sql(&live, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@wu0 fu4','天氣',NULL,0,-2)");
    crate::merge::merge_into_lime(&mut open(&phone), live.to_str().unwrap()).unwrap();
    assert_eq!(rows(&open(&phone), "SELECT word FROM ngram WHERE customorder=-2"), ["天氣"]);
}

/// The deleted pairs of LIME and the typed pairs of DIME go through a backup of the other program and come back.
#[test]
fn pairs_go_from_lime_to_dime_and_back() {
    let folder = Folder::new();
    let decisions = [
        "CREATE TABLE IF NOT EXISTS pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL, PRIMARY KEY(first,second)) WITHOUT ROWID",
        "INSERT INTO pair_decision VALUES('台','獨',1,50),('台','積電',0,60)",
        "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('台','灣',NULL,4,NULL),('@>台','灣',NULL,3,NULL)",
    ];
    let file = lime_seven(&folder, Place::Database, &decisions);
    let computer = upgraded(&[("天氣", 40)]);
    let live = computer.path("data/lime.db");
    sql(&live, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@>台','灣',NULL,2,NULL),('@>台','北',NULL,9,NULL)");
    let pairs = "SELECT context,word,userscore FROM ngram WHERE context IN ('台','@>台') AND userscore>0 ORDER BY context,word";
    let decided = "SELECT first,second,removed,time FROM pair_decision ORDER BY second";
    // The larger count stays, and a second restore changes nothing.
    let wanted = ["@>台|北|9", "@>台|灣|3", "台|灣|4"];
    for _ in 0..2 {
        let (result, lines) = computer.restore(&file);
        result.unwrap();
        assert!(lines.iter().any(|line| line.starts_with("Rows Done pair_decision")), "{lines:?}");
        assert_eq!(rows(&open(&live), pairs), wanted);
        assert_eq!(rows(&open(&live), decided), ["台|獨|1|50", "台|積電|0|60"]);
    }
    // DIME counts more uses. A new DIME takes the backup.
    let mut model = Model::open(live.to_str().unwrap(), "", false, false).unwrap();
    assert_eq!(model.typed_next(&wide("台"), &wide("灣"), ANY_GENERATION), Ok(true));
    assert_eq!(model.typed_next(&wide("台"), &wide("獨"), ANY_GENERATION), Ok(false));
    drop(model);
    let wanted = ["@>台|北|9", "@>台|灣|4", "台|灣|4"];
    let copy = folder.join("dime.limedb");
    computer.backup(&copy).0.unwrap();
    let second = upgraded(&[("別的", 1)]);
    second.restore(&copy).0.unwrap();
    assert_eq!(rows(&open(&second.path("data/lime.db")), pairs), wanted);
    assert_eq!(rows(&open(&second.path("data/lime.db")), decided), ["台|獨|1|50", "台|積電|0|60"]);
    // LIME takes the database of DIME. Its pair 台獨 in `related` is not there, and the deletion stays.
    let phone = folder.join("phone.db");
    lime(&phone);
    common::add_ngram(&open(&phone)).unwrap();
    sql(&live, "INSERT INTO related(pword,cword,score,basescore) VALUES('台','獨',7,0),('台','語',7,0)");
    crate::merge::merge_into_lime(&mut open(&phone), live.to_str().unwrap()).unwrap();
    assert_eq!(rows(&open(&phone), pairs), wanted);
    assert_eq!(rows(&open(&phone), decided), ["台|獨|1|50", "台|積電|0|60"]);
    assert_eq!(rows(&open(&phone), "SELECT cword FROM related WHERE pword='台' AND cword IN ('獨','語')"), ["語"]);
}

#[test]
fn a_stop_in_the_merge_of_one_database() {
    let folder = Folder::new();
    let file = lime_seven(&folder, Place::Both, &LEARNING_ROWS);
    std::thread::scope(|scope| {
        for (name, changed) in [("restore-prepared", false), ("learning-merged", false), ("tables-merged", false), ("database-restored", true)] {
            let file = &file;
            scope.spawn(move || {
                let computer = upgraded(&[("天氣", 40)]);
                let content = || rows(&open(&computer.path("data/lime.db")), "ngram");
                let before = content();
                assert!(!child(&computer, file.to_str().unwrap(), name).wait().unwrap().success(), "{name}");
                assert_eq!(content() != before, changed, "{name}");
                computer.restore(file).0.unwrap();
                assert_eq!((computer.uses("新詞"), computer.uses("天氣")), (7, 41));
            });
        }
    });
}

#[test]
fn refused_lime_packages_change_nothing() {
    let computer = upgraded(&[("天氣", 40)]);
    let before = computer.state();
    let file = computer.path("bad.zip");
    for (change, wanted) in [
        ("PRAGMA user_version=107", Code::Newer),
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
fn sqlite_never_sees_a_journal_from_a_package() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    // A journal without content belongs to a complete database.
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

/// LIME copied its files during a change. The journal repairs the copy.
#[test]
fn a_backup_from_an_interrupted_change_is_repaired() {
    for change in [
        "UPDATE ez SET score=77",
        "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<3000) INSERT INTO hs(code,word,score) SELECT 'c'||n,'字',0 FROM c",
    ] {
        let folder = Folder::new();
        let source = folder.join("source.db");
        lime(&source);
        let db = open(&source);
        for text in [
            "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<5000) INSERT INTO ez(code,word,score) SELECT 'c'||n,'字',1 FROM c",
            "PRAGMA cache_size=1", "BEGIN IMMEDIATE", change,
        ] {
            common::run(&db, text).unwrap();
        }
        let mut data = fs::read(&source).unwrap();
        let journal = fs::read(files::append(&source, "-journal")).unwrap();
        drop(db);
        let file = folder.join("backup.zip");
        build(&file, &[("databases/lime.db", &data), ("databases/lime.db-journal", &journal)]);
        let computer = upgraded(&[("天氣", 40)]);
        let (result, lines) = computer.restore(&file);
        result.unwrap();
        check_result(&computer);
        let live = open(&computer.path("data/lime.db"));
        assert_eq!(rows(&live, "SELECT score,count(*) FROM ez GROUP BY 1"), ["1|5000"]);
        assert_eq!(common::count(&live, "SELECT count(*) FROM hs"), Ok(0));
        drop(live);
        assert!(lines.contains(&"Package Done lime.db-journal repaired".to_string()), "{lines:?}");

        // The error names the journal, also if SQLite got it.
        let end = data.len() - 4096;
        data[4096..end].fill(0x55);
        let before = computer.state();
        for (journal, detail) in [(&journal[..], "repaired"), (&journal[..600], "repaired"), (&JOURNAL_START[..], "interrupted-change")] {
            build(&file, &[("databases/lime.db", &data), ("databases/lime.db-journal", journal)]);
            let Err(error) = Prepared::open(computer.profile(), &file) else { panic!("{detail}") };
            assert!(error.detail.ends_with(&format!(" databases/lime.db-journal {detail}")), "{}", error.detail);
            assert_eq!(computer.state(), before);
        }
    }
}

/// The header of a journal has the size of the repaired database. SQLite makes the file as large as this number.
#[test]
fn a_journal_cannot_make_a_large_file() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    let mut journal = vec![0; 1024];
    journal[..8].copy_from_slice(&JOURNAL_START);
    for (at, value) in [(16, 500_000u32), (20, 512), (24, 4096)] {
        journal[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap()), ("databases/lime.db-journal", &journal)]);
    let computer = upgraded(&[("天氣", 40)]);
    let prepared = Prepared::open(computer.profile(), &file).unwrap();
    assert!(fs::metadata(prepared.staging.file(PREPARED)).unwrap().len() < 10 << 20);
    assert_eq!(prepared.ignored, [("databases/lime.db-journal".to_string(), INTERRUPTED)]);
}

/// The journal of a real interrupted change. Its end has the name of a file that SQLite deletes after the
/// rollback in some versions.
#[test]
fn a_journal_with_content_has_no_effect() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    let victim = folder.join("victim.txt");
    fs::write(&victim, b"text of the user").unwrap();
    let db = open(&source);
    common::run(&db, "PRAGMA cache_size=1").unwrap();
    common::run(&db, "BEGIN IMMEDIATE").unwrap();
    // A large change makes SQLite write the journal and a part of the pages.
    common::run(&db, "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<20000)
        INSERT INTO hs(code,word,score) SELECT 'c'||n,'字',0 FROM c").unwrap();
    let side = files::append(&source, "-journal");
    let mut journal = fs::read(&side).unwrap();
    // The database has the new rows. A rollback with this journal would delete them.
    db.execute(c"COMMIT", &[]).unwrap();
    drop(db);
    assert_eq!(journal[..8], JOURNAL_START);
    let name = victim.to_str().unwrap().as_bytes().to_vec();
    journal.resize(journal.len().next_multiple_of(512), 0);
    journal.extend((0x4000_0000u32 / 4096 + 1).to_be_bytes());
    journal.extend(&name);
    journal.extend((name.len() as u32).to_be_bytes());
    journal.extend(name.iter().fold(0u32, |sum, b| sum.wrapping_add(*b as i8 as u32)).to_be_bytes());
    journal.extend(JOURNAL_START);
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap()), ("databases/lime.db-journal", &journal)]);
    let computer = upgraded(&[("天氣", 40)]);
    {
        let prepared = Prepared::open(computer.profile(), &file).unwrap();
        for name in [PREPARED, LEARNING] {
            let path = prepared.staging.file(name);
            let count = fs::read_dir(path.parent().unwrap()).map_or(0, |d| d.count());
            assert_eq!(count, usize::from(name == PREPARED));
        }
        assert!(!prepared.staging.file("journal").exists());
    }
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    check_result(&computer);
    assert_eq!(common::count(&open(&computer.path("data/lime.db")), "SELECT count(*) FROM hs"), Ok(20_000));
    assert!(lines.contains(&"Package Ignored lime.db-journal interrupted-change".to_string()), "{lines:?}");
    assert_eq!(fs::read(&victim).unwrap(), b"text of the user");
}

#[test]
fn a_backup_of_lime_up_to_6_1_15() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    for text in [
        "DROP TABLE dictionary", "DROP TABLE emoji_user", "DROP TABLE emoji_data", "DROP TABLE emoji_fts",
        "CREATE VIRTUAL TABLE dictionary USING fts3(word)", "INSERT INTO dictionary VALUES('hello')",
        "PRAGMA user_version=104",
    ] {
        sql(&source, text);
    }
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
    let computer = upgraded(&[("天氣", 40)]);
    let (result, lines) = computer.restore(&file);
    result.unwrap();
    check_result(&computer);
    assert!(!lines.iter().any(|l| l.contains("dictionary")), "{lines:?}");
}

#[test]
fn a_damaged_search_index_does_not_stop_the_merge() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    // LIME did not fill the index.
    sql(&source, "INSERT INTO emoji_data(value,cp,group_name,subgroup,sort_order,name_en,version) VALUES('😀','1','g','s',1,'grin',1)");
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &fs::read(&source).unwrap())]);
    let computer = upgraded(&[("天氣", 40)]);
    computer.restore(&file).0.unwrap();
    check_result(&computer);
}

/// The use of emoji goes from LIME 6 to DIME 2.0, then to LIME 7, and back to another DIME, each time with a real package.
#[test]
fn the_use_of_emoji_in_each_backup() {
    use crate::lime_files::{Utf8, lime_merge_files, lime_package_write};
    let folder = Folder::new();
    let [six, seven, zip, dime, package, temp] =
        ["six.db", "seven.db", "six.zip", "dime.limedb", "seven.limedb", "temp"].map(|name| folder.join(name));
    let used = |path: &Path| rows(&open(path), "SELECT value,last_used,use_count FROM emoji_user ORDER BY value");
    fs::create_dir(&temp).unwrap();
    lime(&six);
    sql(&six, "INSERT INTO emoji_data(value,cp,group_name,subgroup,sort_order,version) VALUES('😀','1','g','s',1,1)");
    sql(&six, "INSERT INTO emoji_user VALUES('😀',90,4),('❤️',50,1)");
    build(&zip, &[("databases/lime.db", &fs::read(&six).unwrap())]);
    let computer = upgraded(&[("天氣", 40)]);
    computer.restore(&zip).0.unwrap();
    let live = computer.path("data/lime.db");
    assert_eq!(used(&live), ["❤️|50|1", "😀|90|4"]);
    computer.backup(&dime).0.unwrap();

    lime(&seven);
    for text in ["DROP TABLE emoji_fts", "DROP TABLE emoji_data", "INSERT INTO emoji_user VALUES('😀',99,3),('✈️',60,8)"] {
        sql(&seven, text);
    }
    let texts = [&seven, &dime, &temp, &package].map(|path| path.to_str().unwrap().to_string());
    let [seven_text, dime_text, temp_text, package_text] = [0, 1, 2, 3].map(|n| Utf8::view(&texts[n]));
    let everything = ["✈️|60|8", "❤️|50|1", "😀|99|4"];
    for _ in 0..2 {
        let result = unsafe { lime_merge_files(seven_text, dime_text, temp_text, None, None, std::ptr::null_mut()) };
        assert_eq!((result.code, used(&seven)), (0, everything.map(String::from).to_vec()));
    }
    let none = Utf8::view("");
    let result = unsafe { lime_package_write(seven_text, none, package_text, None, None, std::ptr::null_mut()) };
    assert_eq!(result.code, 0);
    let other = upgraded(&[("天氣", 40)]);
    for computer in [&other, &other, &computer] {
        computer.restore(&package).0.unwrap();
        assert_eq!(used(&computer.path("data/lime.db")), everything);
    }
}

#[test]
fn a_read_only_database_has_its_own_code() {
    let folder = Folder::new();
    let file = package(&folder, ["databases/lime.db", "a", "b"]);
    for computer in [upgraded(&[("天氣", 40)]), new_release(&[("天氣", 40)])] {
        let live = computer.path("data/lime.db");
        let before = fs::read(&live).unwrap();
        let set = |value| {
            let mut access = fs::metadata(&live).unwrap().permissions();
            access.set_readonly(value);
            fs::set_permissions(&live, access).unwrap();
        };
        set(true);
        let result = computer.restore(&file).0;
        set(false);
        assert_eq!(code(result), Code::ReadOnly);
        assert_eq!(fs::read(&live).unwrap(), before);
    }
}

#[test]
fn a_safety_backup_of_the_trial_version_from_a_common_database() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    database(&source, 3, &[("天氣", 40)]);
    crate::common::tests::make_common(source.to_str().unwrap());
    let file = folder.join("safety.limedb");
    let data = fs::read(&source).unwrap();
    let mut content = manifest(&data, &[]);
    content.schema_version = common::TABLES_VERSION;
    let mut value: serde_json::Value = serde_json::from_slice(&content.write()).unwrap();
    value["format"] = 1.into();
    value["database"].as_object_mut().unwrap().remove("ngram_schema");
    build(&file, &[(DATABASE, &data), (package::MANIFEST, value.to_string().as_bytes())]);
    let computer = upgraded(&[("別的", 1)]);
    computer.restore(&file).0.unwrap();
    assert_eq!((computer.uses("天氣"), computer.uses("別的")), (40, -1));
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
        let target = common::KEPT.iter().find(|k| k.0 == name).map_or(name, |k| k.1);
        if !common::filled(&db, "pack", name).unwrap() {
            continue;
        }
        tables += 1;
        let missing = format!("SELECT count(*) FROM pack.[{name}] AS p WHERE score>0 AND code IS NOT NULL AND word<>'' AND NOT EXISTS(
            SELECT 1 FROM main.[{target}] AS t WHERE t.code=p.code AND t.word=p.word AND t.score>=p.score)");
        assert_eq!(common::count(&db, &missing), Ok(0), "{name}");
        {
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

/// The merge first completes the tables of an upgrade that stopped.
#[test]
fn a_merge_after_a_stop_in_a_table() {
    let computer = new_release(&[("天氣", 40)]);
    let [live, seed] = ["data/lime.db", "installed/lime.db"].map(|p| computer.path(p).to_str().unwrap().to_string());
    common::tests::parts::stop_in_a_table(&live, &seed);
    let folder = Folder::new();
    let file = package(&folder, ["databases/lime.db", "shared_prefs.bak", "preferences/lime_prefs.json"]);
    computer.restore(&file).0.unwrap();
    let whole = new_release(&[("天氣", 40)]);
    whole.restore(&file).0.unwrap();
    let content = |computer: &Computer| rows(&open(&computer.path("data/lime.db")), "SELECT _id,code,word,score,basescore FROM cj ORDER BY _id");
    assert_eq!(content(&computer), content(&whole));
    let live = open(&computer.path("data/lime.db"));
    assert!(common::is_common(&live).unwrap());
    assert_eq!(rows(&live, "SELECT word FROM cj WHERE code='ab' ORDER BY _id"), ["明", "冐"]);
}

/// The number of the supplied pairs stays with the table that the result has: the own table after a merge, and the table
/// of the package after a restore.
#[test]
fn the_number_of_the_pairs_follows_the_table() {
    use crate::merge::pairs::{publish_number, stored_number};
    let fill = |path: &Path, base: i32, number: u64| {
        sql(path, "DELETE FROM related");
        sql(path, &format!("INSERT INTO related(pword,cword,score,basescore) VALUES('前','甲',0,{base}),('前','乙',0,7)"));
        publish_number(path.to_str().unwrap(), number);
    };
    let live = |computer: &Computer| computer.path("data/lime.db");
    let stored = |computer: &Computer| stored_number(live(computer).to_str().unwrap());
    let supplied = |computer: &Computer| rows(&open(&live(computer)), "SELECT basescore FROM related WHERE cword='甲'");
    for (own, other) in [(3, 5), (5, 3), (3, 0), (0, 3)] {
        let folder = Folder::new();
        let source = folder.join("source.db");
        lime(&source);
        fill(&source, 900, other);
        sql(&source, "UPDATE related SET score=6 WHERE cword='乙'");
        let file = folder.join("backup.zip");
        let data = fs::read(&source).unwrap();
        build(&file, &[("databases/lime.db", &data), ("shared_prefs.bak", b"old settings"), ("preferences/lime_prefs.json", b"{}")]);
        let computer = upgraded(&[("天氣", 40)]);
        fill(&live(&computer), 50, own);
        computer.restore(&file).0.unwrap();
        assert_eq!((stored(&computer), supplied(&computer)), (own as i64, vec!["50".to_string()]));

        let package = folder.join("dime.limedb");
        computer.backup(&package).0.unwrap();
        let second = upgraded(&[("天氣", 40)]);
        fill(&live(&second), 70, other);
        second.restore(&package).0.unwrap();
        assert_eq!((stored(&second), supplied(&second)), (own as i64, vec!["50".to_string()]));
    }
}

/// A corrected character teaches the phrases with its neighbors. These are the rows that DIME 2.0 and LIME know.
#[test]
fn the_corrections_survive_a_backup_in_both_directions() {
    let change = "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','林育',NULL,1,NULL),('@xup6 m4','林育',NULL,1,NULL),('林','@m4:育',NULL,2,NULL)";
    let query = "SELECT context,word,userscore FROM ngram WHERE word IN('林育','@m4:育') ORDER BY context,word";
    let wanted = ["|林育|1", "@xup6 m4|林育|1", "林|@m4:育|2"];
    let folder = Folder::new();
    let file = package_with(&folder, true, 1, change);
    let computer = upgraded(&[("天氣", 40)]);
    computer.restore(&file).0.unwrap();
    assert_eq!(rows(&open(&computer.path("data/lime.db")), query), wanted);
    let copy = folder.join("dime.limedb");
    computer.backup(&copy).0.unwrap();
    let other = upgraded(&[("別的", 1)]);
    other.restore(&copy).0.unwrap();
    assert_eq!(rows(&open(&other.path("data/lime.db")), query), wanted);
}
