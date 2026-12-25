use super::*;
use crate::fixture::{open, rows};
use crate::common::{count, run};
use crate::fixture::Fixture;
use std::cell::Cell;

thread_local! {
    static STOP: Cell<bool> = const { Cell::new(false) };
}

/// Stop between the two files.
pub fn step(_name: &str) {
    if STOP.get() {
        panic!("stop");
    }
}

/// A LIME database and a learning file.
fn files(folder: &Fixture) -> (Connection, Connection) {
    let path = folder.path("lime.db");
    std::fs::File::create_new(&path).unwrap();
    let db = open(&path);
    common::create_tables(&db).unwrap();
    run(&db, "PRAGMA user_version=105").unwrap();
    let learning = open(&folder.database("learning.db"));
    (db, learning)
}

fn add(db: &Connection, table: &str, list: &[(&str, &str, i32)]) {
    for (code, word, score) in list {
        run(db, &format!("INSERT INTO [{table}](code,word,score) VALUES('{code}','{word}',{score})")).unwrap();
    }
}

const LEARNED: &str = "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY context,userscore,word";

#[test]
fn fixed_cases() {
    let folder = Fixture::new();
    let (mut lime, mut learning) = files(&folder);
    for name in ["cj", "cj4"] {
        run(&lime, &format!("CREATE TABLE {name}_user AS SELECT * FROM cj")).unwrap();
    }
    // LD and QP rows of one phrase, supplied rows, one character, and phrases of up to nine characters
    add(&lime, "phonetic", &[("su3cl3", "你好", 5), ("sc", "你好", 7), ("wj", "台灣", 0), ("su3", "你", 90)]);
    add(&lime, "dayi", &[("abcd", "你好", 3)]);
    add(&lime, "custom", &[("zz", "今天天氣很好", 9)]);
    add(&lime, "cj", &[("abc", "明天", 4), ("qq", "𠀀𠀁", 2), ("q", "𠀀", 2), ("at", "@家", 8), ("big", "很多", 5_000_000)]);
    add(&lime, "cj", &[("neg", "負數", -3), ("four", "一二三四", 1), ("five", "一二三四五", 1), ("", "", 5)]);
    add(&lime, "cj", &[("eight", "一二三四五六七八", 6), ("nine", "一二三四五六七八九", 6), ("ten", "一二三四五六七八九十", 6)]);
    // `cj` has rows, so its old copy does not count. `cj4` is empty.
    add(&lime, "cj_user", &[("abe", "昨天", 6)]);
    add(&lime, "cj4_user", &[("abd", "後天", 6)]);
    // Only these rows of `scj` have a supplied score.
    add(&lime, "scj", &[("zxaa", "2000", 500), ("zxqe", "2000", 502), ("ab", "快速", 500)]);
    run(&lime, "INSERT INTO cj(code,word,score) VALUES('x','文字','many'),('x',NULL,3),(NULL,'無碼',3),('x','a'||char(0)||'b',3)").unwrap();
    run(&lime, "INSERT INTO related(pword,cword,score) VALUES('你','好',3),('你','好',8),('我','們',0),('*','號',4),
        ('說','@',4),('','空',4),('舊',NULL,30),('今天','的天氣很好',2)").unwrap();
    run(&learning, "INSERT INTO ngram VALUES('','你好',-2.5,2,1),('','明天',-3,50,NULL)").unwrap();
    let before = rows(&lime, "cj");

    let (counts, added, changed) = convert(&mut lime, &mut learning).unwrap().unwrap();
    // One row of the model has a larger number already.
    assert_eq!(added as usize + changed as usize, counts.phrases + counts.pairs - 1);
    assert_eq!(counts, Counts { phrases: 12, pairs: 2, characters: 2, long: 2, signs: 3 });
    let wanted = [
        "|一二三四|1", "|一二三四五|1", "|2000|2", "|𠀀𠀁|2", "|無碼|3", "|一二三四五六七八|6", "|後天|6", "|你好|7", "|今天天氣很好|9", "|明天|50", "|快速|500", "|很多|1000000",
        "今天|的天氣很好|2", "你|好|8",
    ];
    assert_eq!(rows(&learning, LEARNED), wanted);
    let kept = "SELECT basescore,customorder FROM ngram WHERE context='' AND word='你好'";
    assert_eq!(rows(&learning, kept), ["-2.5|1"]);
    assert_eq!(rows(&lime, "cj"), before);

    // The same identity stops a second run, also after a new pick and a deletion.
    run(&learning, "DELETE FROM ngram WHERE word='後天'").unwrap();
    add(&lime, "cj", &[("new", "新的", 4)]);
    assert_eq!(convert(&mut lime, &mut learning), Ok(None));
    assert!(!rows(&learning, LEARNED).contains(&"|後天|6".to_string()));
}

#[test]
fn a_stop_between_the_files_repeats_the_work() {
    let folder = Fixture::new();
    let (mut lime, mut learning) = files(&folder);
    add(&lime, "cj", &[("abc", "明天", 4)]);
    STOP.set(true);
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| convert(&mut lime, &mut learning)));
    STOP.set(false);
    assert!(stopped.is_err());
    assert_eq!(rows(&learning, LEARNED), ["|明天|4"]);
    assert!(!common::exists(&lime, "main", LIME_TABLE).unwrap());
    assert_eq!(convert(&mut lime, &mut learning).unwrap().unwrap().0.phrases, 1);
    assert_eq!(rows(&learning, LEARNED), ["|明天|4"]);
    assert_eq!(convert(&mut lime, &mut learning), Ok(None));
}

#[test]
fn a_failed_write_leaves_no_rows_and_no_identity() {
    let folder = Fixture::new();
    let (mut lime, mut learning) = files(&folder);
    add(&lime, "cj", &[("abc", "明天", 4)]);
    run(&learning, "CREATE TRIGGER stop BEFORE INSERT ON metadata BEGIN SELECT raise(ABORT,'x'); END").unwrap();
    assert!(convert(&mut lime, &mut learning).is_err());
    assert_eq!(rows(&learning, LEARNED).len(), 0);
    assert!(!common::exists(&lime, "main", LIME_TABLE).unwrap());
}

#[test]
fn a_restore_in_released_lime_starts_the_converter_again() {
    let folder = Fixture::new();
    let (mut lime, mut learning) = files(&folder);
    add(&lime, "cj", &[("abc", "明天", 4)]);
    convert(&mut lime, &mut learning).unwrap().unwrap();
    let first = identity(&learning).unwrap();
    assert!(first.starts_with("2-") && first.len() == 34, "{first}");
    // Released LIME replaces lime.db and does not know learning.db.
    let other = Fixture::new();
    let (mut old, _) = files(&other);
    add(&old, "cj", &[("abc", "明天", 9), ("abd", "後天", 2)]);
    assert!(convert(&mut old, &mut learning).unwrap().is_some());
    assert_eq!(rows(&learning, LEARNED), ["|後天|2", "|明天|9"]);
    assert_ne!(identity(&learning).unwrap(), first);
    // The same files again, and then the first file, which has a different identity
    assert_eq!(convert(&mut old, &mut learning), Ok(None));
    assert!(convert(&mut lime, &mut learning).unwrap().is_some());
    assert_eq!(rows(&learning, LEARNED), ["|後天|2", "|明天|9"]);
}

#[test]
fn tables_of_ios_and_old_versions() {
    let folder = Fixture::new();
    let path = folder.path("ios.db");
    std::fs::File::create_new(&path).unwrap();
    let mut db = open(&path);
    // No column `related` or `code3r`, a different order, and missing tables
    run(&db, "CREATE TABLE custom(_id INTEGER PRIMARY KEY, word TEXT, score 'type integer', code TEXT)").unwrap();
    run(&db, "CREATE TABLE phonetic(_id INTEGER PRIMARY KEY, word TEXT)").unwrap();
    run(&db, "INSERT INTO custom(code,word,score) VALUES('a','我的詞',3)").unwrap();
    let mut learning = open(&folder.database("learning.db"));
    assert_eq!(convert(&mut db, &mut learning).unwrap().unwrap().0.phrases, 1);
    assert_eq!(rows(&learning, LEARNED), ["|我的詞|3"]);
}

/// Generated learning in several tables. The expected value is the largest score.
#[test]
fn generated_learning() {
    let folder = Fixture::new();
    let (mut lime, mut learning) = files(&folder);
    let word = "SELECT char(20000+n%5000)||char(21000+n%977)||char(22000+n)";
    let numbers = "WITH RECURSIVE c(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM c WHERE n<5999)";
    for (table, score) in [("phonetic", "1+n%500"), ("cj", "1+(n*7)%300"), ("dayi", "n%2")] {
        run(&lime, &format!("INSERT INTO {table}(code,word,score) {numbers} SELECT 'c'||n,({word}),{score} FROM c")).unwrap();
    }
    run(&lime, &format!("INSERT INTO related(pword,cword,score) {numbers} SELECT char(20000+n),char(26000+n),n%40 FROM c")).unwrap();
    let start = std::time::Instant::now();
    let (counts, added, changed) = convert(&mut lime, &mut learning).unwrap().unwrap();
    assert_eq!(added as usize + changed as usize, counts.phrases + counts.pairs);
    let time = start.elapsed();
    assert_eq!((counts.phrases, counts.pairs), (6000, 5850));
    let wrong = format!("{numbers} SELECT count(*) FROM c LEFT JOIN ngram ON context='' AND word=({word})
        WHERE userscore IS NOT max(1+n%500,1+(n*7)%300)");
    assert_eq!(count(&learning, &wrong), Ok(0));
    assert!(time.as_secs() < 5, "{time:?}");
}

/// Set LIME_TEST_PACKAGES to a folder with unpacked table files of LIME. They have no learning.
#[test]
#[ignore = "needs the table files of LIME"]
fn supplied_packages_have_no_learning() {
    let folder = std::env::var("LIME_TEST_PACKAGES").expect("LIME_TEST_PACKAGES");
    let mut files = 0;
    for file in std::fs::read_dir(folder).unwrap() {
        let db = Connection::open(file.unwrap().path().to_str().unwrap(), true).unwrap();
        // A table file can have the name `custom` for each input method.
        let rows = Learning::read(&db).unwrap();
        println!("{:?}", rows.counts());
        files += 1;
        assert_eq!((rows.counts().phrases, rows.counts().pairs), (0, 0));
    }
    assert!(files > 0);
}

/// A row of a LIME table has no keys for each character, so the converter writes no keys and no prefix.
#[test]
fn converted_rows_have_no_keys() {
    let folder = Fixture::new();
    let (mut lime, mut learning) = files(&folder);
    for table in TABLES {
        add(&lime, table, &[("ab", "明", 3), ("abc", "明日", 4), ("abd", &format!("明{}日", table.len()), 5)]);
    }
    run(&lime, "INSERT INTO related(pword,cword,score) VALUES('明','日',3)").unwrap();
    let keys = "SELECT count(*) FROM ngram WHERE context LIKE '@%' OR context LIKE '%#%' OR context LIKE '%/%'";
    let before = count(&learning, keys);
    let (counts, ..) = convert(&mut lime, &mut learning).unwrap().unwrap();
    assert!(counts.phrases > 1 && counts.pairs == 1 && counts.characters == TABLES.len());
    assert_eq!(count(&learning, keys), before);
    assert_eq!(rows(&learning, "SELECT DISTINCT context FROM ngram WHERE userscore>0 ORDER BY 1"), ["", "明"]);
}
