//! The predictions with an unfinished last code, see docs/DESIGN_LD_UNFINISHED.md: the examples of the design, the picks, the changes of
//! the keys, and the learning that all input methods share.
use super::table::{SETUP, Setup, add, common_file, open};
use super::*;
use crate::ld::{LEARNED, MODEL, UNFINISHED};
use crate::learn_ffi::tests::take;
use crate::sqlite::Connection;

/// The rows of the input methods for the same texts. 哪 has two codes in 大易.
const TABLES: [(&str, i32, &[(&str, &str)]); 5] = [
    ("dayi", 0, &[
        ("f;", "去"), ("obp", "哪"), ("obfp", "哪"), ("kdf", "裡"), ("kdfk", "裡"), ("f", "土"), (";o", "士"), (";", "虫"), ("o", "口"), ("ox", "嗎"),
        ("f;oc", "唟"), ("a", "人"),
    ]),
    ("phonetic", 0, &[("fm4", "去"), ("s83", "哪"), ("s8", "那"), ("xu3", "裡"), ("a87", "嗎"), ("vu0", "先"), ("vu", "西"), ("0", "安"), ("s84", "納")]),
    ("cj", 0, &[("gi", "去"), ("rsql", "哪"), ("lwg", "裡"), ("rsqf", "嗎"), ("r", "口")]),
    ("array", 0, &[("rx", "去"), (";g", "哪"), (";gft", "哪"), ("ykpr", "裡"), (";a", "嗎"), (";", "口")]),
    ("custom", 0, &[("u", "去"), ("na", "哪"), ("li", "裡"), ("no", "嗎")]),
];

/// The keys for 去 and the start of 哪, the next keys for 哪, and the first keys for 裡
const KEYS: [(&str, &str, &str, &str); 5] =
    [("dayi", "f;o", "bp", "k"), ("phonetic", "fm4s", "83", "x"), ("cj", "gir", "sql", "lw"), ("array", "rx;", "g", "yk"), ("custom", "un", "a", "l")];

/// A file with all tables and a model. It knows 去哪 only as a pair, as the real model does.
fn all_tables() -> (Fixture, String, Connection) {
    let (folder, database) = common_file();
    let db = open_file(&database);
    for (table, _, rows) in TABLES {
        for (code, word) in rows {
            add(&db, table, code, word, 0, 0);
        }
    }
    for (context, word, score) in [
        ("", "去", -2.5), ("", "哪", -3.2), ("", "裡", -3.0), ("", "嗎", -2.8), ("", "土", -4.0), ("", "士", -4.1), ("", "口", -3.4), ("", "那", -2.6),
        ("", "西", -3.6), ("", "安", -3.5), ("", "先", -3.1), ("去", "哪", -1.2), ("", "西安", -4.8), ("", "唟", -9.0),
    ] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('{context}','{word}',{score})")).unwrap();
    }
    (folder, database, db)
}

/// A text from parts needs a pair.
fn pairs(db: &Connection, pairs: &[(&str, &str)]) {
    for (word, next) in pairs {
        sql(db, &format!("INSERT INTO ngram(context,word,basescore) VALUES('{word}','{next}',-4)")).unwrap();
    }
}

fn known(db: &Connection, word: &str, score: f64) {
    sql(db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore) VALUES('','{word}',{score})")).unwrap();
}

fn place(list: &[One], text: &str) -> usize {
    list.iter().position(|one| one.text == text).unwrap_or_else(|| panic!("{text} in {list:?}"))
}

fn has(list: &[One], text: &str) -> bool {
    list.iter().any(|one| one.text == text)
}

/// End the input, and write its uses to the file.
fn teach(ld: Handle, database: &str) {
    ld.end();
    take(ld, database);
}

/// Each input method gives 去哪 when 哪 has only its first key, and a known 去哪裡 before the first key of 裡.
#[test]
fn each_table_predicts_the_next_character_and_the_known_word() {
    let (_folder, database, db) = all_tables();
    known(&db, "去哪裡", -4.5);
    for (table, keys, rest, next) in KEYS {
        let ld = open(&database, table, SETUP).unwrap();
        let all = keys.len() as i32;
        let list = ld.search(keys).unwrap();
        for (text, source) in [("去哪", 8), ("去哪裡", MODEL)] {
            let one = find(&list, text);
            assert_eq!((one.keys, one.cuts.iter().sum::<i32>(), one.cuts.len()), (all, all, 2), "{table} {one:?}");
            assert_eq!((one.source, one.flags & UNFINISHED), (source, UNFINISHED), "{table} {one:?}");
        }
        // A pick of 去 leaves the last key.
        assert_eq!(find(&list, "去").keys, all - 1);
        // The next keys complete 哪. 去哪裡 stays with a rest that is not started and with one that is.
        let keys = format!("{keys}{rest}");
        let list = ld.search(&keys).unwrap();
        assert_eq!((find(&list, "去哪").keys, find(&list, "去哪").flags & UNFINISHED), (keys.len() as i32, 0), "{table}");
        assert_eq!(find(&list, "去哪裡").cuts.len(), 2, "{table}");
        let more = format!("{keys}{next}");
        let list = ld.search(&more).unwrap();
        let one = find(&list, "去哪裡");
        assert_eq!((one.keys, one.cuts.len(), *one.cuts.last().unwrap()), (more.len() as i32, 3, next.len() as i32), "{table}");
        ld.close();
    }
}

/// `keys` counts the typed keys, and `code` has a complete code of the started character after the typed ones.
#[test]
fn the_code_shows_the_keys_that_are_missing() {
    let (_folder, database, db) = all_tables();
    known(&db, "去哪裡", -4.5);
    let cases = [
        ("dayi", "f;o", "去哪", "f;obp"), ("dayi", "f;o", "去哪裡", "f;obp"), ("dayi", "f;ob", "去哪", "f;obp"), ("dayi", "f;obf", "去哪", "f;obfp"),
        ("dayi", "f;obpk", "去哪裡", "f;obpkdf"), ("phonetic", "fm4s", "去哪", "fm4s83"), ("cj", "gir", "去哪", "girsql"), ("array", "rx;", "去哪", "rx;g"),
        // `;g` is a complete code of 哪 too. The list has each text one time, and this result was there before. A pick leaves `f`.
        ("array", "rx;gf", "去哪", "rx;g"),
    ];
    for (table, keys, text, code) in cases {
        let ld = open(&database, table, SETUP).unwrap();
        assert_eq!(ld.code(keys, text), code, "{table} {keys}");
        ld.close();
    }
}

/// All divisions of `f;o` stay, and only codes of the active table fit.
#[test]
fn each_division_stays_and_a_wrong_key_removes_the_prediction() {
    let (_folder, database, db) = all_tables();
    pairs(&db, &[("土", "士"), ("去", "口"), ("去", "嗎"), ("土", "虫"), ("虫", "口"), ("哪", "人")]);
    known(&db, "去哪裡", -4.5);
    let ld = open(&database, "dayi", SETUP).unwrap();
    let list = ld.search("f;o").unwrap();
    for text in ["土士", "去口", "去嗎", "去哪", "土虫口", "唟"] {
        assert!(has(&list, text), "{text}");
    }
    let list = ld.search("f;obf").unwrap();
    assert!(has(&list, "去哪") && !has(&list, "去嗎"));
    // 裡 starts with k, so another key ends the prediction. The other results stay.
    let list = ld.search("f;obpa").unwrap();
    assert!(!has(&list, "去哪裡") && has(&list, "去哪人"));
    ld.close();
    let ld = open(&database, "phonetic", SETUP).unwrap();
    // The wrong tone, the correct one, no tone at all, and the two readings of the same keys
    assert!(!has(&ld.search("fm4s84").unwrap(), "去哪"));
    for keys in ["fm4s8", "fm4s83", "fms8", "fms", "fms83"] {
        assert!(has(&ld.search(keys).unwrap(), "去哪"), "{keys}");
    }
    let list = ld.search("vu0").unwrap();
    assert!(has(&list, "先") && has(&list, "西安"));
    // A consonant is no syllable, so nothing is complete.
    assert!(ld.search("s").unwrap().iter().all(|one| one.text.chars().count() == 1), "s");
    ld.close();
}

/// The two keyboards whose keys have two meanings: `f` is ㄈ or a tone in 許氏, and the last key can start a syllable with each meaning.
#[test]
fn a_keyboard_with_two_meanings_predicts_too() {
    let (_folder, database, db) = all_tables();
    known(&db, "你好嗎", -4.5);
    // 你好 and the start of ㄇㄚ˙
    for (keyboard, keys) in [(4, "nefhwfm"), (5, "nejhzjm")] {
        let ld = open(&database, "phonetic", Setup { keyboard, ..SETUP }).unwrap();
        let list = ld.search(keys).unwrap();
        let one = find(&list, "你好嗎");
        assert_eq!((one.keys, &one.cuts[..], one.flags & UNFINISHED), (7, &[3, 3, 1][..], UNFINISHED), "{keyboard}");
        assert_eq!(ld.code(keys, "你好嗎"), "su3cl3a87", "{keyboard}");
        // The word is there before the first key of its last character.
        let list = ld.search(&keys[..6]).unwrap();
        assert_eq!(find(&list, "你好嗎").cuts, [3, 3], "{keyboard}");
        ld.close();
    }
}

/// A pick takes exactly the keys of its text, for each of the three results of `f;o`.
#[test]
fn a_pick_takes_only_the_typed_keys_of_the_text() {
    let (_folder, database, db) = all_tables();
    known(&db, "去哪裡", -4.5);
    let ld = open(&database, "dayi", SETUP).unwrap();
    for (text, keys, rest) in [("去", 2, 1), ("去哪", 3, 0), ("去哪裡", 3, 0)] {
        ld.key("f;o").unwrap();
        let edit = ld.choose(text);
        assert_eq!((edit.keys, edit.rest), (keys, rest), "{text}");
        ld.end();
    }
    ld.close();
}

/// Backspace and other keys give the same list as a new session.
#[test]
fn the_list_does_not_depend_on_the_way_to_the_keys() {
    let (_folder, database, db) = all_tables();
    known(&db, "去哪裡", -4.5);
    known(&db, "去嗎", -4.0);
    let ways: [(&str, &[&str]); 5] = [
        ("dayi", &["f", "f;", "f;o", "f;ob", "f;obp", "f;ob", "f;o", "f;", "f;o", "f;ox", "f;o", "f;obf", "f;obfp", "f;obfpk", "f;obp", "f;obpk"]),
        ("phonetic", &["fm", "fm4", "fm4s", "fm4s8", "fm4s83", "fm4s8", "fm4s", "fm4", "fms", "fms8", "vu", "vu0", "vu", "fm4s", "fm4s83x"]),
        ("cj", &["g", "gi", "gir", "girs", "gir", "girsql", "girsqf", "girsqll", "girsq"]),
        ("array", &["r", "rx", "rx;", "rx;g", "rx;gf", "rx;g", "rx;", "rx;gft", "rx;gy"]),
        ("custom", &["u", "un", "una", "un", "uno", "un", "unal", "una"]),
    ];
    for (table, inputs) in ways {
        let ld = open(&database, table, SETUP).unwrap();
        for keys in inputs {
            let new = open(&database, table, SETUP).unwrap();
            assert_eq!(ld.search(keys), new.search(keys), "{table} {keys}");
            new.close();
        }
        ld.close();
    }
}

/// No prediction brings a removed phrase back, and the text stays away from all input methods.
#[test]
fn a_removed_word_is_no_prediction() {
    let (_folder, database, db) = all_tables();
    pairs(&db, &[("去", "嗎"), ("去", "納")]);
    known(&db, "去哪裡", -4.5);
    known(&db, "去哪", -4.0);
    sql(&db, "INSERT INTO ngram(context,word,customorder) VALUES('@table','去哪裡',-2)").unwrap();
    for (table, keys, ..) in KEYS {
        let ld = open(&database, table, SETUP).unwrap();
        let list = ld.search(keys).unwrap();
        assert!(has(&list, "去哪") && !has(&list, "去哪裡"), "{table}");
        let other = if table == "phonetic" { "去納" } else { "去嗎" };
        sql(&db, "INSERT INTO ngram(context,word,customorder) VALUES('@table','去哪',-2)").unwrap();
        let list = ld.search(keys).unwrap();
        assert!(!has(&list, "去哪") && !has(&list, "去哪裡") && has(&list, other), "{table}");
        sql(&db, "DELETE FROM ngram WHERE context='@table' AND word='去哪'").unwrap();
        ld.close();
    }
}

/// The user picks 去哪 in one input method. After a restart, each other one has it as a learned phrase in an earlier place. The file has the
/// text and no keys.
#[test]
fn each_table_learns_for_all_others() {
    for (teacher, keys, ..) in KEYS {
        let (_folder, database, db) = all_tables();
        let before: Vec<_> = KEYS.iter().map(|(table, keys, ..)| {
            let ld = open(&database, table, SETUP).unwrap();
            let list = ld.search(keys).unwrap();
            ld.close();
            place(&list, "去哪")
        }).collect();
        let ld = open(&database, teacher, SETUP).unwrap();
        ld.key(keys).unwrap();
        ld.choose("去哪");
        teach(ld, &database);
        ld.close();
        let row = |sql: &str| common_count(&db, sql);
        assert_eq!(row("SELECT count(*) FROM ngram WHERE context='' AND word='去哪' AND userscore=1"), 1, "{teacher}");
        assert_eq!(row(&format!("SELECT count(*) FROM ngram WHERE instr(context,'{keys}') OR instr(word,'{keys}')")), 0, "{teacher}");
        // Only the texts and the places of the table are new. No context has the codes of two characters.
        assert_eq!(row("SELECT count(*) FROM ngram WHERE context LIKE '@#% #%' AND userscore>0"), 0, "{teacher}");
        for ((table, keys, ..), before) in KEYS.into_iter().zip(before) {
            let ld = open(&database, table, SETUP).unwrap();
            let list = ld.search(keys).unwrap();
            let one = find(&list, "去哪");
            assert_eq!((one.source & LEARNED, one.flags & 1), (LEARNED, 1), "{teacher} {table}");
            assert!(place(&list, "去哪") <= before, "{teacher} {table}");
            ld.close();
        }
    }
}

fn common_count(db: &Connection, text: &str) -> i64 {
    crate::common::count(db, text).unwrap().into()
}

/// The user learns 去嗎 again and again, and it passes 去哪. One pick of a complete result takes nothing from an unfinished one.
#[test]
fn the_uses_decide_between_predictions() {
    let (_folder, database, db) = all_tables();
    pairs(&db, &[("土", "士")]);
    known(&db, "去嗎", -5.0);
    let ld = open(&database, "dayi", SETUP).unwrap();
    let list = ld.search("f;o").unwrap();
    assert!(place(&list, "去嗎") > place(&list, "去哪"));
    for _ in 0..3 {
        ld.key("f;o").unwrap();
        ld.choose("去嗎");
        teach(ld, &database);
    }
    ld.close();
    let ld = open(&database, "dayi", SETUP).unwrap();
    let list = ld.search("f;o").unwrap();
    assert!(place(&list, "去嗎") < place(&list, "去哪"));
    // A pick of 土士 for the same keys leaves the uses of 去嗎.
    ld.key("f;o").unwrap();
    ld.choose("土士");
    teach(ld, &database);
    assert_eq!(common_count(&db, "SELECT userscore FROM ngram WHERE context='' AND word='去嗎'"), 3);
    ld.close();
}

/// 60 characters start with the same key, and the correct one is the last one of the table without a value in the model. A limit before
/// the filter would lose it.
#[test]
fn the_table_filters_before_the_limit() {
    let (_folder, database, db) = all_tables();
    let more: Vec<String> = (0..600).map(|i| char::from_u32(0x5100 + i).unwrap().to_string()).collect();
    for (i, word) in more.iter().enumerate() {
        add(&db, "dayi", &format!("p{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char), word, 0, 0);
        known(&db, word, -2.0 - i as f64 / 1000.0);
        pairs(&db, &[("去", word)]);
    }
    add(&db, "dayi", "pzz", "𠮷", 0, 0);
    pairs(&db, &[("去", "𠮷")]);
    let ld = open(&database, "dayi", SETUP).unwrap();
    let list = ld.search("f;p").unwrap();
    for word in more.iter().map(|word| &word[..]).chain(["𠮷"]) {
        assert!(has(&list, &format!("去{word}")), "{word}");
    }
    // Each limit gives the start of the same list.
    for most in [1, 5, 10, 50, 210] {
        assert_eq!(unsafe { lime_ld_limit(ld.0, most) }, OK);
        assert_eq!(ld.search("f;p").unwrap(), list[..most as usize]);
    }
    ld.close();
}

/// More than 210 longer codes: the first 210 keep their places before the results of 連打, and the others follow at the end.
#[test]
fn many_longer_codes_do_not_hide_the_predictions() {
    let (_folder, database, db) = all_tables();
    let more: Vec<String> = (0..300).map(|i| char::from_u32(0x5100 + i).unwrap().to_string()).collect();
    for (i, word) in more.iter().enumerate() {
        add(&db, "dayi", &format!("f;o{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char), word, 0, 0);
    }
    let ld = open(&database, "dayi", SETUP).unwrap();
    let list = ld.search("f;o").unwrap();
    let places: Vec<_> = more.iter().map(|word| place(&list, word)).collect();
    let found = place(&list, "去哪");
    assert_eq!(places.iter().filter(|&&place| place < found).count(), 209, "唟 has a longer code too");
    assert!(places.is_sorted());
    ld.close();
    // The session reads the longer codes only as far as the list needs them. That changes no list, also if the user removed many of them.
    for removed in [0, 40] {
        for (i, word) in more[..removed].iter().enumerate() {
            known(&db, &format!("{word}{word}"), -5.0);
            add(&db, "dayi", &format!("f;o{}", 10 + i), &format!("{word}{word}"), 0, 0);
            sql(&db, &format!("INSERT INTO ngram(context,word,customorder) VALUES('@table','{word}{word}',-2)")).unwrap();
        }
        let ld = open(&database, "dayi", SETUP).unwrap();
        let all = ld.search("f;o").unwrap();
        ld.close();
        for most in [1, 50, 205, 210, 215, 230, 260, 310, 330, 400] {
            let ld = open(&database, "dayi", SETUP).unwrap();
            assert_eq!(unsafe { lime_ld_limit(ld.0, most) }, OK);
            assert_eq!(ld.search("f;o").unwrap(), all[..all.len().min(most as usize)], "{removed} {most}");
            ld.close();
        }
    }
}

/// Many characters are for `ru,6`, and 及𡅅 is only one more way to read the keys. It stays behind them, also with the next key.
#[test]
fn a_weak_text_from_parts_does_not_come_before_the_characters() {
    let (_folder, database, db) = all_tables();
    pairs(&db, &[("及", "𡅅")]);
    for i in 0..40 {
        let word = char::from_u32(0x5100 + i).unwrap().to_string();
        add(&db, "phonetic", "ru,6", &word, 0, 0);
        known(&db, &word, -3.0 - f64::from(i) / 10.0);
    }
    for (code, word) in [("ru6", "及"), ("ru", "及"), (",6", "𡅅"), (",6", "𡅆")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    known(&db, "及", -3.3);
    let ld = open(&database, "phonetic", SETUP).unwrap();
    for keys in ["ru,6", "ru,6a"] {
        let list = ld.search(keys).unwrap();
        assert_eq!(list[0].text, "\u{5100}", "{keys}");
        assert!(place(&list, "及𡅅") > place(&list, "\u{5127}"), "{keys}");
    }
    ld.close();
}
