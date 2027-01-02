//! The order of known phrases, see docs/DESIGN_LD_UNFINISHED.md, section 4, with the inputs of issue 13. The tables have only the rows
//! that these inputs need.
use super::table::{add, common_file};
use super::*;
use crate::sqlite::Connection;

/// The phonetic rows, and `ngram` with the readings `@...` of the model
fn phonetic() -> (Fixture, String, Connection) {
    let (folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [
        ("5", "之"), ("j/", "翁"), ("5j/", "中"), ("5j/", "種"), ("cj8", "華"), ("cj6", "胡"), ("cj6", "和"), ("ck6", "和"), ("jp6", "文"),
        ("5j", "中文"),
    ] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    for (context, word, score) in [
        ("", "之", -2.4), ("", "翁", -4.5), ("", "中", -2.2), ("", "種", -2.9), ("", "華", -3.8), ("", "和", -2.1), ("", "文", -3.3), ("", "胡", -3.9),
        ("", "中華", -4.18), ("", "中和", -5.02), ("", "中文", -4.0), ("@5j/ cj86", "中華", -4.18), ("", "中胡", -7.21), ("@5j/ cj6", "中胡", -7.21), ("@5j/ ck6", "中和", -5.02), ("@5j/ jp6", "中文", -4.0),
    ] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('{context}','{word}',{score})")).unwrap();
    }
    (folder, database, db)
}

fn open(database: &str, table: &str, build: i32) -> Handle {
    let options = TableOptions { database: Utf8::view(database), table: Utf8::view(table), keyboard: 0, build, quick: 0, sort: 1, near: 1 };
    let mut ld = std::ptr::dangling_mut();
    assert_eq!(unsafe { lime_ld_open_table(&options, &mut ld) }, OK);
    Handle(ld)
}

fn place(list: &[One], text: &str) -> usize {
    list.iter().position(|one| one.text == text).unwrap_or_else(|| panic!("{text} in {list:?}"))
}

/// With and without 開啟中文智慧組詞 (`build`): the known phrase for all keys is first.
#[test]
fn a_known_phrase_for_all_keys_is_first() {
    let (_folder, database, db) = phonetic();
    // The rows of 植物鞥: no pair has 物 and 鞥.
    for (code, word) in [("5", "植"), ("j", "物"), ("/", "鞥")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    sql(&db, "INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','植物',-3.8)").unwrap();
    for build in [0, 1] {
        let ld = open(&database, "phonetic", build);
        // 之翁 leaves `c`, and the row 中文 with a shorter code leaves `/c`.
        let list = ld.search("5j/c").unwrap();
        assert_eq!((list[0].text.as_str(), list[0].keys), ("中華", 4), "{build} {list:?}");
        assert!(place(&list, "中文") > 0 && place(&list, "中") > 0);
        // No pair has 之 and 翁, or 物 and 鞥, so these texts are not made.
        assert!(!list.iter().any(|one| one.text == "之翁" || one.text == "植物鞥"), "{build} {list:?}");
        // 中和 fits `cj` only with ㄏㄨㄛˊ, but the model knows it with ㄏㄜˊ. It stays in the list.
        let list = ld.search("5j/cj").unwrap();
        assert_eq!(list[0].text, "中華", "{build} {list:?}");
        assert!(place(&list, "中和") > 0);
        // 中胡 is complete with `cj`, and 中華 is only started. The open syllable can be both, so the score decides.
        assert!(place(&list, "中胡") > 0, "{list:?}");
        // With its own reading, 中和 keeps its place.
        let list = ld.search("5j/ck6").unwrap();
        assert_eq!(list[0].text, "中和", "{build} {list:?}");
        ld.close();
    }
}

/// The model has no readings of single characters. 更 starts 更其 with ㄍㄥˋ, and the typed syllable is another one of 更.
#[test]
fn a_phrase_with_another_reading_of_its_first_character_comes_later() {
    let (_folder, database, db) = phonetic();
    for (code, word) in [("ru/", "經"), ("ru/", "更"), ("e/4", "更"), ("ru4", "濟"), ("fu6", "其"), ("ru4", "其")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    for (context, word, score) in [("", "經濟", -5.0), ("", "更其", -3.0), ("@ru/ ru4", "經濟", -5.0), ("@e/4 fu6", "更其", -3.0)] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('{context}','{word}',{score})")).unwrap();
    }
    let ld = open(&database, "phonetic", 1);
    let list = ld.search("ru/ru").unwrap();
    assert_eq!(list[0].text, "經濟", "{list:?}");
    assert!(place(&list, "更其") > 0);
    ld.close();
}

/// A phrase that the user picked does not get a later place.
#[test]
fn a_picked_phrase_keeps_its_place() {
    let (_folder, database, db) = phonetic();
    sql(&db, "UPDATE ngram SET userscore=3 WHERE context='' AND word='中和'").unwrap();
    let ld = open(&database, "phonetic", 1);
    let list = ld.search("5j/cj").unwrap();
    assert_eq!(list[0].text, "中和", "{list:?}");
    ld.close();
}

/// 大易: all codes of 植物 are complete for `is32b/`. For `is32`, 物 is started. No pair has 植 and 牛, or 桿 and 瞬.
#[test]
fn a_table_without_tones_has_the_known_phrase_before_an_unknown_text() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("i", "木"), ("is", "桿"), ("is3", "植"), ("2", "牛"), ("2", "瞬"), ("2/", "物"), ("2b/", "物")] {
        add(&db, "dayi", code, word, 0, 0);
    }
    for (word, score) in [("木", -3.4), ("植", -4.2), ("牛", -3.6), ("物", -3.0), ("植物", -3.83)] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','{word}',{score})")).unwrap();
    }
    let ld = open(&database, "dayi", 1);
    // `is32/` and `is32b/` have the two codes of 物.
    for keys in ["is32/", "is32b/"] {
        let list = ld.search(keys).unwrap();
        assert_eq!((list[0].text.as_str(), list[0].keys), ("植物", keys.len() as i32), "{list:?}");
    }
    let list = ld.search("is32").unwrap();
    assert_eq!((list[0].text.as_str(), list[0].keys), ("植物", 4), "{list:?}");
    assert!(!list.iter().any(|one| one.text == "植牛" || one.text == "桿瞬"), "{list:?}");
    ld.close();
    // Without 開啟中文智慧組詞, the known phrase is first too.
    let ld = open(&database, "dayi", 0);
    for keys in ["is32", "is32/", "is32b/"] {
        assert_eq!(ld.search(keys).unwrap()[0].text, "植物", "{keys}");
    }
    ld.close();
}

/// A text from parts needs a pair. A pair that the user learned is sufficient.
#[test]
fn a_learned_pair_backs_a_text() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("is3", "植"), ("2", "牛")] {
        add(&db, "dayi", code, word, 0, 0);
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','{word}',-4.0)")).unwrap();
    }
    let ld = open(&database, "dayi", 1);
    assert!(!ld.texts("is32").contains(&"植牛".to_string()));
    // The user still picks part by part: 植 takes its keys, and the other key stays.
    ld.key("is32").unwrap();
    ld.choose("植");
    let (rest, _) = ld.results().unwrap();
    assert!(rest.iter().any(|one| one.text == "牛" && one.keys == 1), "{rest:?}");
    ld.close();
    sql(&db, "INSERT OR REPLACE INTO ngram(context,word,userscore) VALUES('植','牛',1)").unwrap();
    let ld = open(&database, "dayi", 1);
    assert!(ld.texts("is32").contains(&"植牛".to_string()));
    ld.close();
}

/// No result takes all keys, so the one that takes more keys is first.
#[test]
fn without_a_result_for_all_keys_more_keys_are_first() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("i", "木"), ("is", "桿"), ("is3", "植"), ("2", "牛")] {
        add(&db, "dayi", code, word, 0, 0);
    }
    for (word, score) in [("木", -3.4), ("桿", -4.0), ("植", -4.2), ("牛", -3.6)] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','{word}',{score})")).unwrap();
    }
    let ld = open(&database, "dayi", 0);
    assert_eq!(ld.texts("is32"), ["植", "桿", "木"]);
    // The keys are one code: the order of the table and of the list stays.
    assert_eq!(ld.texts("is3")[0], "植");
    ld.close();
}

/// No result takes all keys. A phone keeps the order of LIME 6 in a table other than 大易, and a desktop puts more keys first.
#[test]
fn only_dayi_has_more_keys_first_on_a_phone() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word, base) in [("b", "日", 9), ("bb", "木", 1)] {
        add(&db, "cj", code, word, 0, base);
    }
    for (sort, expected) in [(1, ["日", "木"]), (0, ["木", "日"])] {
        let options = TableOptions { database: Utf8::view(&database), table: Utf8::view("cj"), keyboard: 0, build: 0, quick: 0, sort, near: 1 };
        let mut ld = std::ptr::dangling_mut();
        assert_eq!(unsafe { lime_ld_open_table(&options, &mut ld) }, OK);
        let ld = Handle(ld);
        assert_eq!(ld.texts("bbz"), expected, "{sort}");
        ld.close();
    }
}

/// The table has `b` as a code of 入, so `vu0b` has complete codes of 陷入. The model knows 入 as ㄖㄨˋ, so this is a started last
/// syllable of its own reading. The score decides between it and a phrase with complete codes.
#[test]
fn the_score_decides_between_a_started_and_a_complete_last_syllable() {
    for (started, complete, expected) in [(-4.0, -7.0, "陷入"), (-7.0, -4.0, "現日")] {
        let (_folder, database) = common_file();
        let db = open_file(&database);
        sql(&db, "DELETE FROM phonetic").unwrap();
        for (code, word) in [("vu04", "陷"), ("vu04", "現"), ("b4", "入"), ("bj4", "入"), ("b4", "日")] {
            add(&db, "phonetic", code, word, 0, 0);
        }
        for (context, word, score) in [("", "陷入", started), ("", "現日", complete), ("@vu04 bj4", "陷入", started), ("@vu04 b4", "現日", complete)] {
            sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('{context}','{word}',{score})")).unwrap();
        }
        let ld = open(&database, "phonetic", 1);
        let list = ld.search("vu0b").unwrap();
        assert_eq!(list[0].text, expected, "{list:?}");
        assert!(place(&list, "陷入") < 2 && place(&list, "現日") < 2, "{list:?}");
        // With a typed tone, the syllable is closed: only 現日 fits with its own reading.
        assert_eq!(ld.search("vu0b4").unwrap()[0].text, "現日", "{started}");
        ld.close();
    }
}

/// A typed Space is the first tone, so the syllable is closed too. 入 and 日 have the code `b` with a Space, and the model knows 入
/// only as ㄖㄨˋ.
#[test]
fn a_space_closes_the_last_syllable() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [("vu04", "陷"), ("vu04", "現"), ("b ", "入"), ("bj4", "入"), ("b ", "日")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    for (context, word, score) in [("", "陷入", -4.0), ("", "現日", -7.0), ("@vu04 bj4", "陷入", -4.0), ("@vu04 b", "現日", -7.0)] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('{context}','{word}',{score})")).unwrap();
    }
    let ld = open(&database, "phonetic", 1);
    let list = ld.search("vu0b ").unwrap();
    assert_eq!(list[0].text, "現日", "{list:?}");
    assert!(place(&list, "陷入") > 0);
    ld.close();
}

/// The order by score also counts the text before the input: after 公, the pair puts 中胡 before 中華.
#[test]
fn the_text_before_the_input_counts_in_the_order_by_score() {
    let (_folder, database, db) = phonetic();
    sql(&db, "INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','公',-3.4),('公','中胡',-0.2)").unwrap();
    let ld = open(&database, "phonetic", 1);
    assert_eq!(ld.search("5j/cj").unwrap()[0].text, "中華");
    ld.before("公").unwrap();
    let list = ld.search("5j/cj").unwrap();
    assert_eq!(list[0].text, "中胡", "{list:?}");
    ld.close();
}

/// Issue 19: a phrase of 快拼 for the keys does not turn the order of the known phrases off.
#[test]
fn the_known_phrase_stays_first_if_quick_has_a_phrase_for_the_keys() {
    let (_folder, database, db) = phonetic();
    for step in [
        "CREATE TABLE quick(code TEXT PRIMARY KEY, words TEXT NOT NULL) WITHOUT ROWID",
        "CREATE TABLE quick_keys(word TEXT PRIMARY KEY, keys TEXT NOT NULL) WITHOUT ROWID",
        "INSERT OR REPLACE INTO metadata(key,value) VALUES('quick','1')",
        "INSERT INTO quick VALUES('5j/c','之翁文胡')",
    ] {
        sql(&db, step).unwrap();
    }
    let options = TableOptions { database: Utf8::view(&database), table: Utf8::view("phonetic"), keyboard: 0, build: 1, quick: 1, sort: 1, near: 1 };
    let mut ld = std::ptr::dangling_mut();
    assert_eq!(unsafe { lime_ld_open_table(&options, &mut ld) }, OK);
    let ld = Handle(ld);
    let list = ld.search("5j/c").unwrap();
    assert_eq!((list[0].text.as_str(), list[0].keys), ("中華", 4), "{list:?}");
    assert!(place(&list, "之翁文胡") > 0);
    ld.close();
}

/// Issue 34: each known phrase with a started last syllable comes before the characters of the first syllable, and their number
/// has no limit. The characters still start at place 21 at the latest, in the order of the table, and no phrase is lost.
#[test]
fn many_started_phrases_do_not_push_the_characters_of_the_first_syllable_away() {
    let word = |number: u32| char::from_u32(0x7532 + number).unwrap().to_string();
    for (phrases, first) in [(10, 10), (40, 20)] {
        let (_folder, database, db) = phonetic();
        sql(&db, "DELETE FROM phonetic").unwrap();
        let characters: Vec<String> = (0..18).map(word).collect();
        for one in &characters {
            add(&db, "phonetic", "5", one, 0, 0);
            sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','{one}',-3.0)")).unwrap();
        }
        let known: Vec<String> = (0..phrases).map(|number| format!("{}{}", characters[0], word(100 + number))).collect();
        for (number, one) in (0..).zip(&known) {
            add(&db, "phonetic", "cj8", &word(100 + number), 0, 0);
            sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','{one}',-4.0)")).unwrap();
        }
        for build in [0, 1] {
            let ld = open(&database, "phonetic", build);
            let list = ld.search("5c").unwrap();
            let at = place(&list, &characters[0]);
            assert_eq!(at, first, "{build} {list:?}");
            let front: Vec<&str> = list[at..at + 15].iter().map(|one| one.text.as_str()).collect();
            assert_eq!(front, characters[..15], "{build} {list:?}");
            for one in &known {
                assert!(place(&list, one) < list.len());
            }
            ld.close();
        }
    }
}
