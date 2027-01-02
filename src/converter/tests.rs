use super::*;
use crate::fixture::{open, rows};
use crate::common::{count, run};
use crate::fixture::Fixture;
use std::cell::Cell;

thread_local! {
    static STOP: Cell<bool> = const { Cell::new(false) };
}

/// Stop before the end of the transaction.
pub fn step(_name: &str) {
    if STOP.get() {
        panic!("stop");
    }
}

/// A LIME database with a small model
fn files(folder: &Fixture) -> Connection {
    let path = folder.path("lime.db");
    std::fs::File::create_new(&path).unwrap();
    let db = open(&path);
    common::create_tables(&db).unwrap();
    run(&db, "PRAGMA user_version=105").unwrap();
    common::add_ngram(&db).unwrap();
    run(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天氣',-2.75,0,NULL),('@wu0','天',-1.0,0,NULL),('~天','氣',-4.0,0,NULL)").unwrap();
    db
}

fn add(db: &Connection, table: &str, list: &[(&str, &str, i32)]) {
    for (code, word, score) in list {
        run(db, &format!("INSERT INTO [{table}](code,word,score) VALUES('{code}','{word}',{score})")).unwrap();
    }
}

/// The places in the lists have their own test.
const LEARNED: &str = "SELECT context,word,userscore FROM ngram WHERE userscore>0 AND context NOT LIKE '@#%' ORDER BY context,userscore,word";

#[test]
fn fixed_cases() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    for name in ["cj", "cj4"] {
        run(&lime, &format!("CREATE TABLE {name}_user AS SELECT * FROM cj")).unwrap();
    }
    // LD and QP rows of one phrase, supplied rows, one character, and phrases of up to ten characters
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
        ('說','@',4),('','空',4),('舊',NULL,30),('今天','的天氣很好',2),('3C店','家',4),('買3C','家',5)").unwrap();
    run(&lime, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','你好',-2.5,2,1),('','明天',-3,50,NULL)").unwrap();
    let before = rows(&lime, "cj");

    let (counts, added, changed) = convert(&mut lime).unwrap().unwrap();
    // One row of the model has a larger number already.
    assert_eq!(added as usize + changed as usize, counts.phrases + counts.pairs - 1);
    assert_eq!(counts, Counts { phrases: 12, pairs: 6, characters: 2, long: 2, signs: 1, own: 0, deleted: 0 });
    let wanted = [
        "|一二三四|1", "|一二三四五|1", "|2000|2", "|𠀀𠀁|2", "|無碼|3", "|一二三四五六七八|6", "|後天|6", "|你好|7", "|今天天氣很好|9", "|明天|50", "|快速|500", "|很多|1000000",
        "@>*|號|4", "今天|的天氣很好|2", "你|好|8", "店|家|4", "說|@>@|4", "買3C|家|5",
    ];
    assert_eq!(rows(&lime, LEARNED), wanted);
    let kept = "SELECT basescore,customorder FROM ngram WHERE context='' AND word='你好'";
    assert_eq!(rows(&lime, kept), ["-2.5|1"]);
    assert_eq!(rows(&lime, "cj"), before);

    // The same identity stops a second run, also after a new pick and a deletion.
    run(&lime, "DELETE FROM ngram WHERE word='後天'").unwrap();
    add(&lime, "cj", &[("new", "新的", 4)]);
    assert_eq!(convert(&mut lime), Ok(None));
    assert!(!rows(&lime, LEARNED).contains(&"|後天|6".to_string()));
}

#[test]
fn a_stop_leaves_no_part_of_the_work() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    add(&lime, "cj", &[("abc", "明天", 4)]);
    STOP.set(true);
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| convert(&mut lime)));
    STOP.set(false);
    assert!(stopped.is_err());
    // The process ends, and SQLite rolls back.
    drop(lime);
    let mut lime = open(&folder.path("lime.db"));
    assert_eq!(rows(&lime, LEARNED).len(), 0);
    assert_eq!(converted(&lime), Ok(false));
    assert_eq!(convert(&mut lime).unwrap().unwrap().0.phrases, 1);
    assert_eq!(rows(&lime, LEARNED), ["|明天|4"]);
    assert_eq!(convert(&mut lime), Ok(None));
}

#[test]
fn a_failed_write_leaves_no_rows_and_no_identity() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    add(&lime, "cj", &[("abc", "明天", 4)]);
    run(&lime, "CREATE TRIGGER stop BEFORE INSERT ON metadata BEGIN SELECT raise(ABORT,'x'); END").unwrap();
    assert!(convert(&mut lime).is_err());
    assert_eq!(rows(&lime, LEARNED).len(), 0);
    assert_eq!(converted(&lime), Ok(false));
}

#[test]
fn a_restore_in_released_lime_starts_the_converter_again() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    add(&lime, "cj", &[("abc", "明天", 4)]);
    convert(&mut lime).unwrap().unwrap();
    assert_eq!(lime.number(c"PRAGMA user_version"), Ok(106));
    // Released LIME puts an old file in the place of lime.db. It has no learning.
    let other = Fixture::new();
    let mut old = files(&other);
    add(&old, "cj", &[("abc", "明天", 9), ("abd", "後天", 2)]);
    assert!(convert(&mut old).unwrap().is_some());
    assert_eq!(rows(&old, LEARNED), ["|後天|2", "|明天|9"]);
    assert_eq!(convert(&mut old), Ok(None));
    // A file of 105 without the two values is converted again.
    run(&lime, "PRAGMA user_version=105").unwrap();
    assert!(convert(&mut lime).unwrap().is_some());
    assert_eq!(rows(&lime, LEARNED), ["|明天|4"]);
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
    run(&db, "PRAGMA user_version=105").unwrap();
    assert_eq!(convert(&mut db).unwrap().unwrap().0.phrases, 1);
    assert_eq!(rows(&db, LEARNED), ["|我的詞|3"]);
}

/// Generated learning in several tables. The expected value is the largest score.
#[test]
fn generated_learning() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    let word = "SELECT char(20000+n%5000)||char(21000+n%977)||char(22000+n)";
    let numbers = "WITH RECURSIVE c(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM c WHERE n<5999)";
    for (table, score) in [("phonetic", "1+n%500"), ("cj", "1+(n*7)%300"), ("dayi", "n%2")] {
        run(&lime, &format!("INSERT INTO {table}(code,word,score) {numbers} SELECT 'c'||n,({word}),{score} FROM c")).unwrap();
    }
    run(&lime, &format!("INSERT INTO related(pword,cword,score) {numbers} SELECT char(20000+n),char(26000+n),n%40 FROM c")).unwrap();
    let start = std::time::Instant::now();
    let (counts, added, changed) = convert(&mut lime).unwrap().unwrap();
    assert_eq!(added as usize + changed as usize, counts.phrases + counts.pairs);
    let time = start.elapsed();
    assert_eq!((counts.phrases, counts.pairs), (6000, 5850));
    let wrong = format!("{numbers} SELECT count(*) FROM c LEFT JOIN ngram ON context='' AND word=({word})
        WHERE userscore IS NOT max(1+n%500,1+(n*7)%300)");
    assert_eq!(count(&lime, &wrong), Ok(0));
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
    let mut lime = files(&folder);
    for table in TABLES {
        add(&lime, table, &[("ab", "明", 3), ("abc", "明日", 4), ("abd", &format!("明{}日", table.len()), 5)]);
    }
    run(&lime, "INSERT INTO related(pword,cword,score) VALUES('明','日',3)").unwrap();
    let keys = "SELECT count(*) FROM ngram WHERE context LIKE '@%' OR context LIKE '%#%' OR context LIKE '%/%'";
    let before = count(&lime, keys);
    let (counts, ..) = convert(&mut lime).unwrap().unwrap();
    assert!(counts.phrases > 1 && counts.pairs == 1 && counts.characters == TABLES.len());
    // Only the places in the lists have a table and a code.
    assert_eq!(count(&lime, keys).unwrap(), before.unwrap() + 3 * TABLES.len() as i32);
    assert_eq!(rows(&lime, "SELECT DISTINCT context FROM ngram WHERE userscore>0 AND context NOT LIKE '@#%' ORDER BY 1"), ["", "明"]);
}

#[test]
fn the_state_has_the_same_content_after_a_write_and_a_read() {
    let mut rows = Learning::default();
    for n in 0..3000 {
        rows.raise(&[], &format!("詞{n}").encode_utf16().collect::<Vec<_>>(), n * n % LIMIT + 1);
    }
    let mut state = State::default();
    state.raise(&rows);
    let text = state.text();
    assert_eq!(state.0.len(), 3000);
    assert!(State::parse(&text).unwrap() == state);
    assert!(State::parse(STATE).unwrap() == State::default());
    // Damaged data gives no state, so no missing word comes back.
    for wrong in ["", "2:", "1:0", "1:80", "1:05", "1:0x01", "1:字", "1:ffffffffffffffffffff01"] {
        assert!(State::parse(wrong).is_none(), "{wrong}");
    }
    assert!(State::parse(&text[..text.len() - 1]).is_none());
}

#[test]
fn words_that_come_into_the_tables_later() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    let list = [("a", "同樣", 4), ("b", "增加", 4), ("c", "刪除", 4), ("d", "刪除又用", 4), ("e", "新引擎", 4), ("f", "歸零", 4)];
    add(&lime, "cj", &list);
    run(&lime, "INSERT INTO related(pword,cword,score) VALUES('你','好',3),('我','們',3)").unwrap();
    convert(&mut lime).unwrap().unwrap();
    let text = "SELECT value FROM lime_core WHERE key='lime_scores'";
    let first = rows(&lime, text);
    let call = |lime: &mut Connection| {
        let found = update(lime).unwrap();
        (found.added, found.changed, found.left)
    };
    assert_eq!(call(&mut lime), (0, 0, 0));
    assert_eq!(rows(&lime, text), first);

    for sql in [
        // The user removed two words and a pair. The new search counted its own uses.
        "DELETE FROM ngram WHERE word IN ('刪除','刪除又用') OR context='我'",
        "UPDATE ngram SET userscore=9 WHERE word='新引擎'",
        "UPDATE ngram SET userscore=0 WHERE word='歸零'",
        // Blocked, replaced, and added phrases, with and without a use
        "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@a b','封鎖',NULL,0,-2),('@a b','取代',NULL,0,-3),('@a b','自加',NULL,0,-1),('','封鎖',NULL,2,NULL)",
        // The order of an imported phrase, and a word without a use
        "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','匯入',NULL,0,7),('','無用',NULL,0,NULL)",
    ] {
        run(&lime, sql).unwrap();
    }
    for sql in [
        "UPDATE cj SET score=6 WHERE word IN ('增加','刪除又用','新引擎','歸零')",
        "UPDATE related SET score=8",
        "INSERT INTO related(pword,cword,score) VALUES('他','們',2)",
    ] {
        run(&lime, sql).unwrap();
    }
    // An imported table
    add(&lime, "dayi", &[("1", "新詞", 5), ("2", "封鎖", 5), ("3", "取代", 5), ("4", "自加", 5), ("5", "匯入", 5), ("6", "無用", 5), ("7", "字", 5)]);
    let before = rows(&lime, "dayi");
    // 新詞, 自加, and 他們 are new. 增加, 你好, and 匯入 change.
    let left = 7; // 刪除, 刪除又用, 我們, 歸零, 封鎖, 取代, 無用
    assert_eq!(call(&mut lime), (3, 3, left));
    let wanted = ["|封鎖|2", "|同樣|4", "|匯入|5", "|新詞|5", "|自加|5", "|增加|6", "|新引擎|9", "他|們|2", "你|好|8"];
    assert_eq!(rows(&lime, LEARNED), wanted);
    let marks = "SELECT context,word,userscore,customorder FROM ngram WHERE customorder IS NOT NULL ORDER BY word";
    assert_eq!(rows(&lime, marks).len(), 4);
    assert_eq!(rows(&lime, "dayi"), before);

    // Again, and after a new removal
    assert_eq!(call(&mut lime), (0, 0, left));
    assert_eq!(rows(&lime, LEARNED), wanted);
    run(&lime, "DELETE FROM ngram WHERE word='新詞'").unwrap();
    assert_eq!(call(&mut lime), (0, 0, left + 1));
    // The import of a table with lower scores, and then uses below the largest score that was known
    run(&lime, "UPDATE dayi SET score=1").unwrap();
    assert_eq!(call(&mut lime).0, 0);
    run(&lime, "UPDATE dayi SET score=4").unwrap();
    assert_eq!((call(&mut lime).0, rows(&lime, LEARNED).contains(&"|自加|5".to_string())), (0, true));
}

/// A database that lime-core 0.2.0 converted has no scores.
#[test]
fn without_a_state_no_missing_word_comes_back() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    add(&lime, "cj", &[("a", "留下", 4), ("b", "刪除", 4)]);
    convert(&mut lime).unwrap().unwrap();
    run(&lime, "DELETE FROM lime_core WHERE key='lime_scores'").unwrap();
    run(&lime, "DELETE FROM ngram WHERE word='刪除'").unwrap();
    run(&lime, "UPDATE cj SET score=5").unwrap();
    add(&lime, "cj", &[("c", "不明", 4)]);
    let found = update(&mut lime).unwrap();
    assert_eq!((found.added, found.changed, found.left), (0, 1, 2));
    assert_eq!(rows(&lime, LEARNED), ["|留下|5"]);
    // From now on, the state is complete.
    add(&lime, "cj", &[("d", "後來", 3)]);
    let found = update(&mut lime).unwrap();
    assert_eq!((found.added, found.changed, found.left), (1, 0, 2));
}

/// Random learning, removals, and calls. The model has one score for each word and each side.
#[test]
fn random_updates_keep_the_rules() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    let words: Vec<_> = (0..40).map(|n| format!("詞{n}")).collect();
    let values: Vec<_> = words.iter().map(|word| format!("('x','{word}',0)")).collect();
    run(&lime, &format!("INSERT INTO cj(code,word,score) VALUES {}", values.join(","))).unwrap();
    convert(&mut lime).unwrap().unwrap();
    // The table, the state, and `ngram`. `None` is a word without a row.
    let mut wanted = vec![(0, 0, None::<i32>); words.len()];
    let mut seed = 7_u64;
    let mut random = |limit: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % limit
    };
    for _ in 0..1500 {
        let n = random(words.len() as u64) as usize;
        let (word, row) = (&words[n], &mut wanted[n]);
        match random(8) {
            0..3 => {
                row.0 += 1;
                run(&lime, &format!("UPDATE cj SET score=score+1 WHERE word='{word}'")).unwrap();
            }
            3..5 => {
                row.2 = Some(row.2.unwrap_or(0) + 1);
                run(&lime, &format!("INSERT INTO ngram(context,word,userscore) VALUES('','{word}',1)
                    ON CONFLICT(context,word) DO UPDATE SET userscore=userscore+1")).unwrap();
            }
            5 => {
                row.2 = None;
                run(&lime, &format!("DELETE FROM ngram WHERE context='' AND word='{word}'")).unwrap();
            }
            _ => {
                update(&mut lime).unwrap();
                for row in &mut wanted {
                    if row.0 > row.1 && (row.2.is_some() || row.1 == 0) {
                        row.2 = row.2.max(Some(row.0));
                    }
                    row.1 = row.1.max(row.0);
                }
            }
        }
        let now: HashMap<_, _> = rows(&lime, "SELECT word,userscore FROM ngram WHERE context='' AND word LIKE '詞%'").into_iter()
            .map(|text| text.split_once('|').map(|(word, uses)| (word.to_string(), uses.parse::<i32>().unwrap())).unwrap()).collect();
        assert!(words.iter().zip(&wanted).all(|(word, row)| now.get(word).copied() == row.2));
    }
}

/// The lists of a LIME user stay in the same order after the conversion, also with very large scores.
#[test]
fn the_order_of_each_list_stays() {
    let folder = Fixture::new();
    let mut lime = files(&folder);
    let mut seed = 11u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) % n
    };
    let tables = ["phonetic", "cj", "array", "dayi", "custom"];
    for table in tables {
        let mut values = Vec::new();
        for code in ["a", "ab", "b'", "/x", "z,;"] {
            for i in 0..40 {
                let word = char::from_u32(0x4e00 + i * 7 + next(7)).unwrap();
                let score = [0, 1, 1 + next(5), 1 + next(400), 900_000 + next(90_000)][next(5) as usize];
                values.push(format!("('{}','{word}',{score},{})", code.replace('\'', "\'\'"), next(3) * 100));
            }
            // Each table has the same phrases with other scores, also 0. So the largest score of a phrase does not give its place.
            for i in 0..30 {
                let word: String = [0x5000 + i, 0x6000 + i, 0x7000 + i].into_iter().take(2 + i as usize % 2).map(|c| char::from_u32(c).unwrap()).collect();
                let score = [0, 0, 1 + next(5), next(300), 900_000 + next(90_000)][next(5) as usize];
                values.push(format!("('{}','{word}',{score},{})", code.replace('\'', "\'\'"), next(3) * 100));
            }
        }
        run(&lime, &format!("INSERT INTO [{table}](code,word,score,basescore) VALUES{}", values.join(","))).unwrap();
    }
    let list = |db: &Connection, table: &str, score: &str| {
        rows(db, &format!("SELECT code,word FROM [{table}] AS t WHERE code<>'' ORDER BY code,length(word)=1 AND ({score}>0 OR basescore>0) DESC,{score} DESC,basescore DESC,_id"))
    };
    let before = tables.map(|table| list(&lime, table, "coalesce(score,0)"));
    convert(&mut lime).unwrap().unwrap();
    for (table, before) in tables.iter().zip(before) {
        let count = format!("coalesce((SELECT userscore FROM ngram WHERE context='@#{table}/'||t.code AND word=t.word),0)");
        assert!(before.len() > 200);
        assert_eq!(list(&lime, table, &count), before, "{table}");
    }
    // A second run finds nothing new.
    let before = rows(&lime, "ngram");
    let update = update(&mut lime).unwrap();
    assert_eq!((update.added, update.changed, rows(&lime, "ngram")), (0, 0, before));
}

/// A reset keeps the places, as it keeps the scores of the tables.
#[test]
fn a_reset_removes_the_places() {
    let folder = Fixture::new();
    let mut db = files(&folder);
    add(&db, "cj", &[("a", "日", 3), ("a", "曰", 9), ("ab", "明", 0), ("abc", "明日", 2)]);
    convert(&mut db).unwrap().unwrap();
    drop(db);
    let places = |db: &Connection| rows(db, "SELECT context,word,userscore FROM ngram WHERE context LIKE '@#cj/%' ORDER BY context,word");
    let path = folder.path("lime.db");
    assert_eq!(places(&open(&path)), ["@#cj/a|日|3", "@#cj/a|曰|9", "@#cj/abc|明日|2"]);
    crate::learn::reset(&path).unwrap();
    // The scores in the input table stay, but they do not count again. Only the uses after them are new.
    let mut db = open(&path);
    for _ in 0..2 {
        update(&mut db).unwrap();
        assert_eq!(places(&db), [""; 0]);
        assert_eq!(rows(&db, "SELECT code,word,score FROM cj ORDER BY rowid"), ["a|日|3", "a|曰|9", "ab|明|0", "abc|明日|2"]);
    }
    run(&db, "UPDATE cj SET score=11 WHERE word='曰'").unwrap();
    update(&mut db).unwrap();
    assert_eq!(places(&db), ["@#cj/a|曰|2"]);
}

/// The user deleted the learned places of one table. Its old scores do not bring them back.
#[test]
fn the_places_of_one_table_stay_away() {
    let folder = Fixture::new();
    let mut db = files(&folder);
    for table in ["array", "array10"] {
        add(&db, table, &[("a", "日", 3), ("ab", "明日", 5)]);
    }
    run(&db, "CREATE TABLE array_user AS SELECT * FROM array").unwrap();
    convert(&mut db).unwrap().unwrap();
    let path = folder.path("lime.db");
    drop(db);
    crate::learn::forget_table(&path, "array").unwrap();
    let mut db = open(&path);
    let places = "SELECT context,word,userscore FROM ngram WHERE context GLOB '@#array*' ORDER BY context,word";
    let other = ["@#array10/a|日|3", "@#array10/ab|明日|5"];
    update(&mut db).unwrap();
    assert_eq!(rows(&db, places), other);
    // The common count of the phrase stays.
    assert_eq!(rows(&db, "SELECT userscore FROM ngram WHERE context='' AND word='明日'"), ["5"]);
    // The table is away. Its old copy does not count either.
    run(&db, "DELETE FROM array").unwrap();
    update(&mut db).unwrap();
    assert_eq!(rows(&db, places), other);
    // Only a larger score is new.
    add(&db, "array", &[("a", "日", 4), ("a", "月", 2)]);
    update(&mut db).unwrap();
    assert_eq!(rows(&db, places), ["@#array/a|日|1", "@#array/a|月|2", other[0], other[1]]);
    // A deletion with empty tables keeps no old score, so an import with scores counts completely.
    run(&db, "DELETE FROM array").unwrap();
    run(&db, "DELETE FROM array_user").unwrap();
    drop(db);
    crate::learn::forget_table(&path, "array").unwrap();
    let mut db = open(&path);
    add(&db, "array", &[("a", "日", 2)]);
    update(&mut db).unwrap();
    assert_eq!(rows(&db, places), ["@#array/a|日|2", other[0], other[1]]);
}

/// The table of LIME has supplied pairs, pairs of the user without a use, and pairs with a use.
#[test]
fn a_pair_that_the_user_made_without_a_use_is_not_lost() {
    const PAIRS: &str = "SELECT first,second,removed,time FROM pair_decision ORDER BY first,second";
    let folder = Fixture::new();
    let mut lime = files(&folder);
    let supplied: Vec<_> = (0..2000).map(|i| format!("('前','{}',{},0)", char::from_u32(0x4e00 + i).unwrap(), 5000 - i)).collect();
    run(&lime, &format!("INSERT INTO related(pword,cword,basescore,score) VALUES{}", supplied.join(","))).unwrap();
    drop(lime);
    merge::pairs::publish(&folder.path("lime.db"));
    lime = open(&folder.path("lime.db"));
    for sql in [
        "INSERT INTO related(pword,cword,score) VALUES('自','訂',0),('自','OK',0),('用','過',3),('@','x',0),('用','@家',0),('','空',0),('自',NULL,0)",
        // The user moved the first pair up, and the second one down.
        "UPDATE related SET basescore=9999 WHERE _id=1000",
        "UPDATE related SET basescore=1 WHERE _id=1001",
        "UPDATE related SET score=4 WHERE _id=5",
    ] {
        run(&lime, sql).unwrap();
    }
    let raised = char::from_u32(0x4e00 + 999).unwrap();
    let (counts, ..) = convert(&mut lime).unwrap().unwrap();
    assert_eq!((counts.pairs, counts.own), (2, 5));
    assert!(counts.words().ends_with(" own-pairs=5"));
    let wanted = ["@|x|0|0".into(), format!("前|{raised}|0|0"), "用|@家|0|0".into(), "自|OK|0|0".into(), "自|訂|0|0".into()];
    assert_eq!(rows(&lime, PAIRS), wanted);
    // Nothing is new. A deleted pair does not come back, also if the table still has it.
    run(&lime, "UPDATE pair_decision SET removed=1,time=5 WHERE second='訂'").unwrap();
    run(&lime, "DELETE FROM pair_decision WHERE second='OK'").unwrap();
    let left = update(&mut lime).unwrap();
    assert_eq!((left.added, left.changed, left.left), (0, 0, 0));
    let kept = [&wanted[..3], &["自|訂|1|5".into()]].concat();
    assert_eq!(rows(&lime, PAIRS), kept);
    // A later pair without a use, and the first use of an earlier one
    run(&lime, "INSERT INTO related(pword,cword,score) VALUES('後','來',0)").unwrap();
    run(&lime, "UPDATE related SET score=2 WHERE cword='OK'").unwrap();
    assert_eq!(update(&mut lime).unwrap().added, 1);
    let mut all = [&kept[..], &["後|來|0|0".into()]].concat();
    all.sort();
    assert_eq!(rows(&lime, PAIRS), all);
    assert_eq!(rows(&lime, "SELECT userscore FROM ngram WHERE context='自' AND word='OK'"), ["2"]);
}

/// The scores of the tables stay after a reset, but only the uses after it count.
#[test]
fn a_reset_stays_with_each_later_function() {
    for converted_before in [true, false] {
        let folder = Fixture::new();
        let mut lime = files(&folder);
        let path = folder.path("lime.db");
        add(&lime, "cj", &[("a", "舊詞", 900), ("b", "別的", 5)]);
        run(&lime, "INSERT INTO related(pword,cword,score) VALUES('你','好',70),('自','訂',0)").unwrap();
        if converted_before {
            convert(&mut lime).unwrap().unwrap();
            // A use before the reset that no update saw
            run(&lime, "UPDATE cj SET score=901 WHERE word='舊詞'").unwrap();
        }
        drop(lime);
        for _ in 0..2 {
            crate::learn::reset(&path).unwrap();
            lime = open(&path);
            // A reset of a file of 105 leaves the two equal values. The upgrade then takes only larger scores.
            if let Some((_, added, changed)) = convert(&mut lime).unwrap() {
                assert_eq!((added, changed), (0, 0), "{converted_before}");
            }
            let found = update(&mut lime).unwrap();
            assert_eq!((found.added, found.changed, found.left), (0, 0, 0), "{converted_before}");
            assert_eq!(rows(&lime, LEARNED), Vec::<String>::new());
            assert_eq!(rows(&lime, "SELECT count(*) FROM sqlite_schema WHERE name='pair_decision'").len(), 1);
            if common::exists(&lime, "main", pairs::TABLE).unwrap() {
                assert_eq!(count(&lime, "SELECT count(*) FROM pair_decision").unwrap(), 0);
            }
            drop(lime);
        }
        lime = open(&path);
        // One use in both places, one only in the table, and one of a pair
        run(&lime, "INSERT INTO ngram(context,word,userscore) VALUES('','舊詞',1)").unwrap();
        run(&lime, "UPDATE cj SET score=score+1").unwrap();
        run(&lime, "UPDATE related SET score=score+2").unwrap();
        let found = update(&mut lime).unwrap();
        assert_eq!((found.added, found.changed, found.left), (3, 0, 0), "{converted_before}");
        assert_eq!(rows(&lime, LEARNED), ["|別的|1", "|舊詞|1", "你|好|2", "自|訂|2"]);
        assert_eq!(update(&mut lime).unwrap().added, 0);
        // The package of this file has no old learning.
        let learned = merge::Learned::read(&mut lime, None).unwrap();
        assert!(learned.rows.is_none() && learned.behind == 0);
        // A second reset takes the present scores as the new base.
        drop(lime);
        crate::learn::reset(&path).unwrap();
        lime = open(&path);
        run(&lime, "UPDATE cj SET score=score+1 WHERE word='別的'").unwrap();
        update(&mut lime).unwrap();
        assert_eq!(rows(&lime, LEARNED), ["|別的|1"]);
    }
}

/// The user emptied the list of the pairs, or set the count of a place. The old scores of LIME 6 do not undo it, before the
/// conversion and after it.
#[test]
fn an_empty_list_and_a_count_stay_with_each_later_function() {
    const PLACE: &str = "SELECT userscore FROM ngram WHERE context='@#cj/a'";
    for converted_before in [true, false] {
        let folder = Fixture::new();
        let mut lime = files(&folder);
        let path = folder.path("lime.db");
        add(&lime, "cj", &[("a", "舊詞", 9)]);
        run(&lime, "INSERT INTO related(pword,cword,score) VALUES('你','好',50),('自','訂',0)").unwrap();
        if converted_before {
            convert(&mut lime).unwrap().unwrap();
        }
        drop(lime);
        crate::learn::clear_pairs(&path, crate::learn::Side::One, -1).unwrap();
        crate::learn::change_count(&path, "cj", &['a' as u16], &"舊詞".encode_utf16().collect::<Vec<_>>(), 2, -1).unwrap();
        lime = open(&path);
        assert_eq!(convert(&mut lime).unwrap().is_none(), converted_before);
        let check = |lime: &mut Connection, wanted: &[&str]| {
            update(lime).unwrap();
            assert_eq!((rows(lime, LEARNED), rows(lime, PLACE)), (wanted.iter().map(|text| text.to_string()).collect(), vec!["2".to_string()]), "{converted_before}");
            let added = if common::exists(lime, "main", pairs::TABLE).unwrap() { count(lime, "SELECT count(*) FROM pair_decision").unwrap() } else { 0 };
            assert_eq!(added, 0, "{converted_before}");
        };
        check(&mut lime, &["|舊詞|9"]);
        // One use in both places, and two uses only in the table
        run(&lime, "INSERT INTO ngram(context,word,userscore) VALUES('你','好',1)").unwrap();
        run(&lime, "UPDATE related SET score=CASE cword WHEN '好' THEN 51 ELSE 2 END").unwrap();
        check(&mut lime, &["|舊詞|9", "你|好|1", "自|訂|2"]);
    }
}

/// `lime_learn.h` promises the error 1 of SQLite for a file of LIME 6 without `ngram`.
#[test]
fn a_file_without_the_learning_table_refuses_each_change() {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    std::fs::File::create_new(&path).unwrap();
    let lime = open(&path);
    common::create_tables(&lime).unwrap();
    run(&lime, "INSERT INTO related(pword,cword,score) VALUES('你','好',50)").unwrap();
    drop(lime);
    let word: Vec<u16> = "日".encode_utf16().collect();
    assert_eq!(crate::learn::clear_pairs(&path, crate::learn::Side::App, -1), Err(1));
    assert_eq!(crate::learn::change_count(&path, "cj", &['a' as u16], &word, 1, -1), Err(1));
    assert_eq!(crate::learn::forget_table(&path, "cj"), Err(1));
    let lime = open(&path);
    assert_eq!(common::count(&lime, "SELECT count(*) FROM lime_core"), Ok(0));
}

type Rows = Vec<(String, String, i64)>;

/// Two generated lists. The rows 1000 to 1999 are in both lists, with other numbers. The first list has one pair two times.
fn supplied(list: usize) -> Rows {
    let text = |start: u32, i: usize| char::from_u32(start + i as u32).unwrap().to_string();
    let row = |i: usize| (text(0x4e00, i / 40), text(0x6000, i % 40), if list == 0 { 1 + (i % 700) as i64 } else { 100_000 + 7 * i as i64 });
    let mut rows: Rows = if list == 0 { (0..2000).map(row).collect() } else { (1000..4000).map(row).collect() };
    if list == 0 {
        rows.push((rows[50].0.clone(), rows[50].1.clone(), 900));
    }
    rows
}

/// A file of LIME 6 with these supplied rows, and a model that has all pairs
fn file_of_lime_6(folder: &Fixture, rows: &[(String, String, i64)], start: usize) -> Connection {
    merge::pairs::know(&[&supplied(0), &supplied(1)]);
    let db = files(folder);
    run(&db, "BEGIN").unwrap();
    insert(&db, rows, start);
    for (i, (first, second, _)) in supplied(0).iter().chain(&supplied(1)).enumerate() {
        // A pair of the model, or a word that contains it
        let (context, word) = if i % 2 == 0 { (first.clone(), second.clone()) } else { (String::new(), format!("{first}{second}")) };
        run(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',-3,0,NULL)")).unwrap();
    }
    run(&db, "COMMIT").unwrap();
    db
}

fn insert(db: &Connection, rows: &[(String, String, i64)], start: usize) {
    for (id, (first, second, base)) in (start..).zip(rows) {
        run(db, &format!("INSERT INTO related(_id,pword,cword,score,basescore) VALUES({id},'{first}','{second}',0,{base})")).unwrap();
    }
}

const REMOVED: &str = "SELECT first||second FROM pair_decision WHERE removed=1 AND time=0 ORDER BY 1";

fn removed_pairs(db: &Connection) -> Vec<String> {
    if common::exists(db, "main", pairs::TABLE).unwrap() { rows(db, REMOVED) } else { Vec::new() }
}

/// A pair that the user deleted in LIME 6 stays away, but only if the list of the file is certain.
#[test]
fn a_pair_that_the_user_deleted_in_lime_6_stays_away() {
    let starts = [1, 64_327];
    let ids = |list: usize| [0, 7, 1200, 1201, 1999].map(|i| starts[list] + i);
    let delete = |db: &Connection, list: usize| ids(list).iter().for_each(|id| run(db, &format!("DELETE FROM related WHERE _id={id}")).unwrap());
    let wanted = |list: usize| {
        let mut found = ids(list).map(|id| supplied(list)[id - starts[list]].clone()).map(|row| row.0 + &row.1).to_vec();
        found.sort();
        found
    };
    for list in [0, 1] {
        let other = supplied(1 - list);
        // The original file
        let folder = Fixture::new();
        let mut db = file_of_lime_6(&folder, &supplied(list), starts[list]);
        assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 0);
        assert_eq!(removed_pairs(&db), Vec::<String>::new());
        // Five deleted pairs. The second time, the user also used, edited, and added some pairs.
        for busy in [false, true] {
            let folder = Fixture::new();
            let mut db = file_of_lime_6(&folder, &supplied(list), starts[list]);
            delete(&db, list);
            if busy {
                for sql in ["UPDATE related SET score=9 WHERE _id%50=3", "UPDATE related SET basescore=9999 WHERE _id%500=4",
                    "INSERT INTO related(pword,cword,score) VALUES('自','訂',0),('用','過',3)"] {
                    run(&db, sql).unwrap();
                }
                // The user learned some pairs that the other list has.
                for (first, second, _) in other.iter().rev().filter(|row| !supplied(list).iter().any(|own| (&own.0, &own.1) == (&row.0, &row.1))).take(300) {
                    run(&db, &format!("INSERT INTO related(pword,cword,score) VALUES('{first}','{second}',1)")).unwrap();
                }
            }
            let counts = convert(&mut db).unwrap().unwrap().0;
            assert_eq!(counts.deleted, 5, "{list} {busy}");
            assert!(counts.words().ends_with(" deleted-pairs=5"));
            assert_eq!(removed_pairs(&db), wanted(list), "{list} {busy}");
            // A later decision of the user stays, also with a new model. The places have no text.
            run(&db, "UPDATE pair_decision SET removed=0,time=9 WHERE second=(SELECT max(second) FROM pair_decision WHERE removed=1)").unwrap();
            let after = removed_pairs(&db);
            assert!(after.len() < 5);
            Deleted::hide(&mut db).unwrap();
            assert_eq!(removed_pairs(&db), after);
            // A reset ends all decisions.
            drop(db);
            crate::learn::reset(&folder.path("lime.db")).unwrap();
            db = open(&folder.path("lime.db"));
            Deleted::keep(&mut db).unwrap();
            Deleted::hide(&mut db).unwrap();
            assert_eq!(removed_pairs(&db), Vec::<String>::new());
        }
        // The user added a deleted pair again, so four stay away.
        let folder = Fixture::new();
        let mut db = file_of_lime_6(&folder, &supplied(list), starts[list]);
        delete(&db, list);
        let (first, second, _) = &supplied(list)[7];
        run(&db, &format!("INSERT INTO related(pword,cword,score) VALUES('{first}','{second}',0)")).unwrap();
        assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 4);
        assert_eq!(removed_pairs(&db).len(), 4);
        // One of two equal rows is gone, so the pair is still there. The original file also has a row without a second word.
        if list == 0 {
            let folder = Fixture::new();
            let mut db = file_of_lime_6(&folder, &supplied(0)[..900], 1);
            run(&db, "INSERT INTO related(pword,score,basescore) VALUES('空',0,7)").unwrap();
            insert(&db, &supplied(0)[900..], 902);
            run(&db, "DELETE FROM related WHERE _id IN (3,1000,2002)").unwrap();
            assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 2);
            let mut wanted = [2, 998].map(|i| supplied(0)[i].clone()).map(|row| row.0 + &row.1).to_vec();
            wanted.sort();
            assert_eq!(removed_pairs(&db), wanted);
            let folder = Fixture::new();
            let mut db = file_of_lime_6(&folder, &supplied(0), 1);
            run(&db, "DELETE FROM related WHERE _id=51").unwrap();
            assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 0);
        }
    }
}

/// A merge of a backup of LIME 6 hides its deleted pairs too. A pair that the user of this device uses or added stays, and a decision of LIME 7 is
/// the later one.
#[test]
fn a_merge_hides_the_pairs_that_the_user_of_lime_6_deleted() {
    use crate::lime_files::{Utf8, lime_merge_files};
    let (six, seven) = (Fixture::new(), Fixture::new());
    let db = file_of_lime_6(&six, &supplied(0), 1);
    for id in [1, 8, 21, 1201, 1202, 2000] {
        run(&db, &format!("DELETE FROM related WHERE _id={id}")).unwrap();
    }
    run(&db, "DROP TABLE ngram").unwrap();
    drop(db);
    let package = seven.path("backup.zip");
    let mut writer = crate::package::Writer::new(std::fs::File::options().read(true).write(true).create_new(true).open(&package).unwrap());
    writer.add("databases/lime.db", &mut &std::fs::read(six.path("lime.db")).unwrap()[..], true).unwrap();
    writer.finish().unwrap();
    let mut db = file_of_lime_6(&seven, &supplied(0), 1);
    convert(&mut db).unwrap().unwrap();
    let pair = |i: usize| (supplied(0)[i].0.clone(), supplied(0)[i].1.clone());
    let ((a, b), (c, d), (e, f), (g, h)) = (pair(0), pair(7), pair(20), pair(1200));
    for sql in [
        format!("INSERT INTO ngram(context,word,userscore) VALUES('{a}','{b}',2) ON CONFLICT DO UPDATE SET userscore=2"),
        format!("INSERT INTO ngram(context,word,userscore) VALUES('@>{c}','{d}',1)"),
        format!("INSERT INTO ngram(context,word,customorder) VALUES('@k','{e}{f}',-1)"),
        format!("INSERT INTO pair_decision VALUES('{g}','{h}',0,9)"),
    ] {
        run(&db, &sql).unwrap();
    }
    drop(db);
    let text = [seven.path("lime.db"), package, seven.0.to_str().unwrap().to_string()];
    let [database, package, temp] = text.each_ref().map(|text| Utf8::view(text));
    let mut wanted = [1201, 1999].map(|i| pair(i).0 + &pair(i).1).to_vec();
    wanted.sort();
    for _ in 0..2 {
        let result = unsafe { lime_merge_files(database, package, temp, None, None, std::ptr::null_mut()) };
        assert_eq!(result.code, 0);
        assert_eq!(removed_pairs(&open(&text[0])), wanted);
    }
}

/// The first call of LIME 7 can be the renewal of the model. It replaces the list, and the model comes only then.
#[test]
fn a_new_model_hides_the_pairs_that_the_user_deleted_before() {
    let folder = Fixture::new();
    let mut db = file_of_lime_6(&folder, &supplied(0), 1);
    run(&db, "CREATE TEMP TABLE model AS SELECT * FROM ngram").unwrap();
    run(&db, "DELETE FROM ngram").unwrap();
    run(&db, "DELETE FROM related WHERE _id IN (3,1500)").unwrap();
    Deleted::keep(&mut db).unwrap();
    run(&db, "DELETE FROM related").unwrap();
    insert(&db, &supplied(1), 64_327);
    Deleted::keep(&mut db).unwrap();
    assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 2);
    assert_eq!(removed_pairs(&db), Vec::<String>::new());
    run(&db, "INSERT INTO ngram SELECT * FROM temp.model").unwrap();
    for _ in 0..2 {
        Deleted::hide(&mut db).unwrap();
        let mut wanted = [2, 1499].map(|i| supplied(0)[i].clone()).map(|row| row.0 + &row.1).to_vec();
        wanted.sort();
        assert_eq!(removed_pairs(&db), wanted);
    }
}

/// While the first model comes in, a session shows the supplied model. A pair that the user deleted in LIME 6 is not there, and a package
/// of this time has the deletion.
#[cfg(feature = "continuous")]
#[test]
fn a_deleted_pair_does_not_come_back_during_the_first_model() {
    use crate::ffi::{FileResult, Utf8};
    use crate::next_ffi::tests::next_words;
    let folder = Fixture::new();
    let mut db = file_of_lime_6(&folder, &supplied(0), 1);
    let (live, model) = (folder.path("lime.db"), folder.path("supplied.db"));
    run(&db, "INSERT INTO metadata(key,value) VALUES('ngram_data','1')").unwrap();
    std::fs::copy(&live, &model).unwrap();
    for sql in ["DROP TABLE ngram", "DELETE FROM metadata", "DELETE FROM related WHERE _id IN (3,46)"] {
        run(&db, sql).unwrap();
    }
    assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 2);
    drop(db);
    let deleted: Vec<_> = [2, 45].map(|i| supplied(0)[i].clone()).into();
    let shown = move |path: &str| deleted.iter().filter(|(first, second, _)| next_words(path, first).contains(second)).count();
    assert_eq!(shown(&model), 2);
    let (file, copy) = (live.clone(), folder.path("package.db"));
    let seen = std::rc::Rc::new(Cell::new(0));
    let count = seen.clone();
    let result = crate::renew::tests::with_hook(
        move |_| {
            assert!(!next_words(&file, &supplied(0)[2].0).is_empty());
            assert_eq!(shown(&file), 0);
            let _ = std::fs::remove_file(&copy);
            crate::lime_files::copy_of_user(std::path::Path::new(&file), std::path::Path::new(&copy)).unwrap();
            assert_eq!(removed_pairs(&open(&copy)).len(), 2);
            count.set(count.get() + 1);
        },
        || unsafe { crate::lime_files::lime_model_renew_with(Utf8::view(&live), Utf8::view(&model), 1, None, None, std::ptr::null_mut()) },
    );
    assert_eq!(result, FileResult { code: 0, sqlite: 0 });
    assert!(seen.get() > 2);
    let mut wanted: Vec<_> = [2, 45].map(|i| supplied(0)[i].clone()).map(|row| row.0 + &row.1).into();
    wanted.sort();
    assert_eq!(removed_pairs(&open(&live)), wanted);
}

/// If the list is not certain, no pair counts as deleted.
#[test]
fn an_uncertain_list_gives_no_deletion() {
    let (old, new) = (supplied(0), supplied(1));
    let differs = |row: &&(String, String, i64), list: &Rows| !list.iter().any(|own| (&own.0, &own.1) == (&row.0, &row.1));
    let only_new: Rows = new.iter().filter(|row| differs(row, &old)).cloned().collect();
    // LIME 6 updated the file: it added the missing pairs, and it can change the numbers of the others.
    let none = "SELECT 1";
    let numbers: String = new.iter().map(|(first, second, base)| format!("UPDATE related SET basescore={base} WHERE pword='{first}' AND cword='{second}';")).collect();
    let mixes: [(&str, Rows, usize, &str); 7] = [
        ("both lists", [&old[..], &only_new].concat(), 1, none),
        ("both lists, with a deletion", [&old[..], &only_new].concat(), 1, "DELETE FROM related WHERE _id IN (8,9,1500,2500)"),
        ("new numbers", [&old[..], &only_new].concat(), 1, &numbers),
        ("a part of the new list", [&old[..], &only_new[..300]].concat(), 1, "DELETE FROM related WHERE _id IN (8,9)"),
        // Another version had fewer pairs, or one other pair.
        ("a shorter list", old[..old.len() - 5].to_vec(), 1, none),
        ("a list without some pairs", [&old[..100], &old[105..]].concat(), 1, none),
        ("another pair", old.clone(), 1, "UPDATE related SET cword='換' WHERE _id=9"),
    ];
    for (name, rows, start, change) in mixes {
        let folder = Fixture::new();
        let mut db = file_of_lime_6(&folder, &rows, start);
        run(&db, "BEGIN").unwrap();
        change.split(';').filter(|sql| !sql.is_empty()).for_each(|sql| run(&db, sql).unwrap());
        run(&db, "COMMIT").unwrap();
        assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 0, "{name}");
        assert_eq!(removed_pairs(&db), Vec::<String>::new(), "{name}");
    }
    // An unknown list
    let folder = Fixture::new();
    let other: Rows = old.iter().map(|row| (row.1.clone(), row.0.clone(), row.2)).collect();
    let mut db = file_of_lime_6(&folder, &other, 1);
    run(&db, "DELETE FROM related WHERE _id<9").unwrap();
    assert_eq!(convert(&mut db).unwrap().unwrap().0.deleted, 0);
}

/// The original files of LIME, with the model of LIME 7: LIME_6_FILES has paths of files, separated by `;`, and LIME_7_MODEL is a
/// database with the model. The files stay private.
#[test]
#[ignore = "needs private files"]
fn the_original_files_of_lime() {
    let (Ok(list), Ok(model)) = (std::env::var("LIME_6_FILES"), std::env::var("LIME_7_MODEL")) else { return };
    for path in list.split(';') {
        for deleted in [0, 5] {
            let folder = Fixture::new();
            let copy = folder.path("lime.db");
            std::fs::copy(path, &copy).unwrap();
            let mut db = open(&copy);
            common::add_ngram(&db).unwrap();
            common::attach(&db, "m", &model).unwrap();
            run(&db, "INSERT OR IGNORE INTO main.ngram SELECT context,word,basescore,0,NULL FROM m.ngram WHERE basescore IS NOT NULL").unwrap();
            let sql = format!("DELETE FROM main.related WHERE _id IN (SELECT r._id FROM main.related AS r JOIN main.ngram AS n
                ON n.context=r.pword AND n.word=r.cword GROUP BY r.pword,r.cword HAVING count(*)=1 ORDER BY r._id*7919%10007 LIMIT {deleted})");
            run(&db, &sql).unwrap();
            let start = std::time::Instant::now();
            let found = convert(&mut db).unwrap().unwrap().0;
            println!("{} {deleted}: {} {:?}", path.len(), found.words(), start.elapsed());
            assert_eq!((found.deleted, removed_pairs(&db).len()), (deleted, deleted));
        }
    }
}
