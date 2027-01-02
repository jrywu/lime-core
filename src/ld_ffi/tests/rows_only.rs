//! `lime_ld_rows_only`: the list has only rows of the table.
use super::table::{SETUP, Setup, add, common_file, open, select};
use super::*;
use crate::ld_ffi::{lime_ld_limit, lime_ld_rows_only};

fn only(ld: Handle, value: i32) -> Handle {
    assert_eq!(unsafe { lime_ld_rows_only(ld.0, value) }, OK);
    ld
}

fn pairs(ld: Handle, keys: &str) -> Vec<(String, i32)> {
    ld.search(keys).unwrap().into_iter().map(|one| (one.text, one.keys)).collect()
}

fn list(rows: &[(&str, i32)]) -> Vec<(String, i32)> {
    rows.iter().map(|&(text, keys)| (text.into(), keys)).collect()
}

const CJ: [(&str, &str); 8] =
    [("amyo", "是"), ("a", "日"), ("a", "曰"), ("am", "旦"), ("o", "人"), ("amyoa", "長"), ("amyob", "更長"), ("b", "月")];

/// A `cj` table, and learned data that would add or move rows: a phrase of the model, a learned phrase, an added one, and a
/// hidden word.
fn cj_file() -> (Fixture, String) {
    let (folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in CJ {
        add(&db, "cj", code, word, 0, 0);
    }
    for (word, base) in [("是", -2.0), ("人", -2.1), ("是人", -2.5), ("日", -3.0), ("月", -3.0)] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('','{word}',{base},0,NULL)")).unwrap();
    }
    sql(&db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('','日月',9,NULL),('是','人',9,NULL),('','是日',0,1)").unwrap();
    sql(&db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('','曰',-1,NULL)").unwrap();
    (folder, database)
}

#[test]
fn the_rows_for_the_first_keys_stay_and_the_other_keys_stay_typed() {
    let (_folder, database) = cj_file();
    let front = list(&[("是", 4), ("旦", 2), ("日", 1), ("曰", 1)]);
    for near in [0, 1] {
        let ld = only(open(&database, "cj", Setup { sort: 0, near, keyboard: 3, ..SETUP }).unwrap(), 1);
        assert_eq!(pairs(ld, "amyoo"), front, "near {near}");
        assert!(ld.search("amyoo").unwrap().iter().all(|one| one.source == crate::ld::TABLE && one.flags == 0));
        let found = ld.search("amyo").unwrap();
        let expected: &[(&str, i32)] = if near == 0 {
            &[("是", 4), ("旦", 2), ("日", 1), ("曰", 1)]
        } else {
            &[("是", 4), ("長", 4), ("更長", 4), ("旦", 2), ("日", 1), ("曰", 1)]
        };
        assert_eq!(found.iter().map(|one| (one.text.clone(), one.keys)).collect::<Vec<_>>(), list(expected));
        assert_eq!(pairs(ld, "zzz"), []);
        assert_eq!(pairs(ld, ""), []);
        ld.close();
    }
}

#[test]
fn the_switch_applies_to_the_next_search_and_0_gives_the_same_list_as_before() {
    let (_folder, database) = cj_file();
    let ld = open(&database, "cj", Setup { keyboard: 3, quick: 1, ..SETUP }).unwrap();
    let inputs = ["a", "am", "amyo", "amyoo", "ab", "amyooam"];
    let before: Vec<_> = inputs.map(|keys| ld.search(keys).unwrap()).into();
    only(ld, 1);
    for keys in inputs {
        assert!(ld.search(keys).unwrap().iter().all(|one| one.source == crate::ld::TABLE), "{keys}");
    }
    only(ld, 0);
    assert_eq!(inputs.map(|keys| ld.search(keys).unwrap()).to_vec(), before);
    assert_ne!(only(ld, 1).search("amyooam").unwrap(), before[5]);
    ld.close();
    assert_ne!(unsafe { lime_ld_rows_only(std::ptr::null(), 1) }, OK);
}

/// The picks that the host saves move a row only with a sorted list.
#[test]
fn a_pick_counts_only_with_a_sorted_list() {
    let (_folder, database) = cj_file();
    select(&open_file(&database), "cj", "a", "曰", 3);
    for (sort, expected) in [(0, ["日", "曰"]), (1, ["曰", "日"])] {
        let ld = only(open(&database, "cj", Setup { sort, near: 0, keyboard: 3, ..SETUP }).unwrap(), 1);
        assert_eq!(ld.texts("a"), expected);
        ld.close();
    }
}

#[test]
fn a_phonetic_row_with_another_tone_is_not_there() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("su3cl3", "擬郝"), ("sucl", "你好")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    let ld = only(open(&database, "phonetic", Setup { sort: 0, near: 0, ..SETUP }).unwrap(), 1);
    assert_eq!(pairs(ld, "su3"), list(&[("你", 3), ("妳", 3)]));
    assert_eq!(pairs(ld, "su"), list(&[("你", 2), ("妳", 2), ("尼", 2)]));
    assert_eq!(pairs(ld, "wu0 "), list(&[("天", 4)]));
    assert_eq!(pairs(ld, "su3c"), list(&[("你", 3), ("妳", 3)]));
    assert_eq!(pairs(ld, "sucl")[..2], list(&[("擬郝", 4), ("你好", 4)]));
    // A phrase with the tones of its code is a row of the typed code.
    assert_eq!(pairs(ld, "su3cl3"), list(&[("擬郝", 6), ("你", 3), ("妳", 3), ("你好", 6)]));
    assert_eq!(pairs(ld, "su3cl4"), list(&[("你", 3), ("妳", 3), ("你好", 6)]));
    ld.close();
    // The same with the keyboard 許氏
    let ld = only(open(&database, "phonetic", Setup { sort: 0, near: 0, keyboard: 4, ..SETUP }).unwrap(), 1);
    assert_eq!(pairs(ld, "nefhwf")[0], ("擬郝".to_string(), 6));
    assert_eq!(pairs(ld, "nehw")[..2], list(&[("擬郝", 4), ("你好", 4)]));
    ld.close();
}

fn hide(database: &str, context: &str, word: &str) {
    sql(&open_file(database), &format!("INSERT INTO ngram(context,word,userscore,customorder) VALUES('{context}','{word}',0,-2)")).unwrap();
}

/// A phrase that the user removed is in no step of the list, and it takes no place of `most`. As in the other modes, a single
/// character stays.
#[test]
fn a_removed_phrase_is_not_there() {
    let (_folder, database) = cj_file();
    let db = open_file(&database);
    for (code, word) in [("amyo", "是的"), ("am", "元旦")] {
        add(&db, "cj", code, word, 0, 0);
    }
    drop(db);
    let open_it = || only(open(&database, "cj", Setup { sort: 0, keyboard: 3, ..SETUP }).unwrap(), 1);
    let ld = open_it();
    assert_eq!(pairs(ld, "amyo"), list(&[("是", 4), ("是的", 4), ("長", 4), ("更長", 4), ("旦", 2), ("元旦", 2), ("日", 1), ("曰", 1)]));
    for word in ["是的", "更長", "元旦", "旦"] {
        hide(&database, &format!("@#cj/{word}"), word);
    }
    // The rows of the typed code, of longer codes, and of shorter codes
    assert_eq!(pairs(ld, "amyo"), list(&[("是", 4), ("長", 4), ("旦", 2), ("日", 1), ("曰", 1)]));
    // The rows for a start of the keys
    assert_eq!(pairs(ld, "amyoo"), list(&[("是", 4), ("旦", 2), ("日", 1), ("曰", 1)]));
    assert_eq!(unsafe { lime_ld_limit(ld.0, 3) }, OK);
    assert_eq!(pairs(ld, "amyo"), list(&[("是", 4), ("長", 4), ("旦", 2)]));
    ld.close();
}

/// With `near_codes`, 注音 has the longer codes after the rows of the typed code.
#[test]
fn phonetic_longer_codes_follow_the_rows_of_the_typed_code() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("su3cl3", "擬郝"), ("sucl", "你好")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    drop(db);
    let ld = only(open(&database, "phonetic", Setup { sort: 0, ..SETUP }).unwrap(), 1);
    // Keys without a tone are compared with `code3r`.
    assert_eq!(pairs(ld, "su"), list(&[("你", 2), ("妳", 2), ("尼", 2), ("擬郝", 2), ("你好", 2)]));
    assert_eq!(pairs(ld, "s"), list(&[("你", 1), ("妳", 1), ("尼", 1), ("擬郝", 1), ("你好", 1)]));
    assert_eq!(ld.search("s").unwrap()[0].flags, crate::ld::UNFINISHED);
    // Keys with a tone are compared with `code`.
    assert_eq!(pairs(ld, "su3"), list(&[("你", 3), ("妳", 3), ("擬郝", 3)]));
    // A tone is in the middle, so the codes that begin with `suc` follow.
    // The phrase with the typed tone is first. 擬 has no reading `su3`.
    assert_eq!(pairs(ld, "su3c"), list(&[("你好", 4), ("你", 3), ("妳", 3), ("擬郝", 4)]));
    hide(&database, "@#phonetic/su3cl3", "擬郝");
    assert_eq!(pairs(ld, "su"), list(&[("你", 2), ("妳", 2), ("尼", 2), ("你好", 2)]));
    ld.close();
    // The keyboard 許氏
    let ld = only(open(&database, "phonetic", Setup { sort: 0, keyboard: 4, ..SETUP }).unwrap(), 1);
    assert!(pairs(ld, "ne").contains(&("你好".to_string(), 2)), "{:?}", pairs(ld, "ne"));
    ld.close();
}

/// As LIME 6, a tone in the middle of the keys adds the rows of the keys without tones, after all other rows.
#[test]
fn a_tone_in_the_middle_adds_the_rows_without_tones() {
    let (_folder, database) = common_file();
    for (near, added) in [(0, &[("豬", 4), ("植物", 4)][..]), (1, &[("豬", 4), ("植物", 4), ("住", 4)][..])] {
        let ld = only(open(&database, "phonetic", Setup { sort: 0, near, ..SETUP }).unwrap(), 1);
        // With `near_codes`, the phrase with both typed tones is first.
        let mut wanted = list(&[&[("植", 2), ("職", 2)][..], added].concat());
        if near == 1 {
            let phrase = wanted.remove(wanted.iter().position(|one| one.0 == "植物").unwrap());
            wanted.insert(0, phrase);
        }
        assert_eq!(pairs(ld, "56j4"), wanted, "near {near}");
        ld.close();
    }
    let ld = only(open(&database, "phonetic", Setup { sort: 0, ..SETUP }).unwrap(), 1);
    // A last tone with at most four keys is no tone in the middle. It adds only the start before it.
    assert_eq!(pairs(ld, "5j4")[0], ("住".to_string(), 3));
    assert!(pairs(ld, "5j4").contains(&("豬".to_string(), 3)));
    hide(&database, "@#phonetic/5j", "植物");
    assert_eq!(pairs(ld, "56j4"), list(&[("植", 2), ("職", 2), ("豬", 4), ("住", 4)]));
    ld.close();
}

/// As LIME 6, a last tone with at most four keys adds the rows of the start before it, after the longer codes.
#[test]
fn a_last_tone_adds_the_rows_of_the_start_before_it() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("5", "ㄓ"), ("5j4x", "長住"), ("su", "蘇"), ("su3cl", "你郝")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    drop(db);
    for (near, longer) in [(0, false), (1, true)] {
        let ld = only(open(&database, "phonetic", Setup { sort: 0, near, ..SETUP }).unwrap(), 1);
        let texts = |keys: &str| ld.texts(keys);
        let mut wanted = vec!["住"];
        wanted.extend(longer.then_some("長住"));
        // The start `5` has each tone. With `near_codes`, `ㄓ` comes before 植 and 職: LIME 6 has only `ㄓ` of them.
        wanted.extend(["豬", "植物"]);
        wanted.extend(if longer { ["ㄓ", "植", "職"] } else { ["植", "職", "ㄓ"] });
        assert_eq!(texts("5j4"), wanted, "near {near}");
        assert!(ld.search("5j4").unwrap().iter().all(|one| one.keys == 3 || ["植", "職", "ㄓ"].contains(&one.text.as_str())), "{:?}", ld.search("5j4"));
        let mut wanted = vec!["你", "妳"];
        wanted.extend(longer.then_some("你郝"));
        wanted.push("蘇");
        assert_eq!(texts("su3"), wanted, "near {near}");
        ld.close();
    }
}

/// 許氏 and 倚天26 have the rule for a tone in the middle too. `jdxj` is `56j4`.
#[test]
fn a_tone_in_the_middle_with_two_meanings() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("5j", "諸"), ("5j", "珠")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    drop(db);
    for near in [0, 1] {
        let ld = only(open(&database, "phonetic", Setup { sort: 0, near, keyboard: 4, ..SETUP }).unwrap(), 1);
        let found = ld.texts("jdxj");
        // The rows of `5j`, and with `near_codes` also longer codes.
        for word in ["豬", "植物", "諸", "珠"] {
            assert!(found.iter().any(|one| one == word), "near {near}: {word} {found:?}");
        }
        assert_eq!(found.iter().any(|one| one == "住"), near == 1, "{found:?}");
        ld.close();
    }
}

/// As LIME 6, with 許氏 the starts of a code without tones count, also if the table has no code for all of it. `nefhn` is
/// `su3c` and one more key. The code `suc` is only in the middle-tone step. LIME 6 does not have 你 there, so it is last.
#[test]
fn the_starts_of_a_code_that_the_table_does_not_have_are_there() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [("su3", "你"), ("suc", "速")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    drop(db);
    for near in [0, 1] {
        let ld = only(open(&database, "phonetic", Setup { sort: 0, near, keyboard: 4, ..SETUP }).unwrap(), 1);
        let found = pairs(ld, "nefhn");
        let last = if near == 0 { found.last() } else { found.first() };
        assert_eq!(last, Some(&("速".to_string(), 5)), "near {near}: {found:?}");
        ld.close();
    }
}

/// As LIME 6 (`likelyFirst`), also without sort: the characters that start the first phrases are first among the characters of
/// the first syllable.
#[test]
fn a_sorted_list_has_the_starts_of_the_first_phrases_first() {
    let (_folder, database) = phrase_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic WHERE word='職務'").unwrap();
    drop(db);
    for (sort, wanted) in [(0, ["植物", "植", "諸", "職"]), (1, ["植物", "植", "諸", "職"])] {
        let ld = only(open(&database, "phonetic", Setup { sort, ..SETUP }).unwrap(), 1);
        assert_eq!(ld.texts("56j4")[..4], wanted.map(String::from), "sort {sort}");
        ld.close();
    }
    // Without a tone, the phrases among the first three rows count.
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [("ru4", "記"), ("ru3", "幾"), ("rujo", "幾一"), ("rujo", "二二"), ("rujo", "三三")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    drop(db);
    for (sort, wanted) in [(0, ["幾", "記"]), (1, ["幾", "記"])] {
        let ld = only(open(&database, "phonetic", Setup { sort, ..SETUP }).unwrap(), 1);
        let found = ld.texts("rujo");
        let characters: Vec<&String> = found.iter().filter(|one| one.chars().count() == 1).collect();
        assert_eq!(characters, wanted, "sort {sort}: {found:?}");
        ld.close();
    }
}

/// A phrase table of 注音, whose phrases have codes without tones
fn phrase_file() -> (Fixture, String) {
    let (folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [
        ("56", "諸"), ("56", "植"), ("56", "職"), ("j4", "物"), ("j4", "務"), ("j6", "無"), ("j6", "霧"), ("5j4", "住"), ("5j", "豬"),
        ("5j", "主物"), ("5j", "植物"), ("5j", "職務"), ("5j", "直屋"), ("5j", "植霧"), ("5ju", "植物一"), ("5jp", "豬印"),
        ("ru", "機"), ("jo", "圍"), ("ruj", "極惡"),
    ] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    drop(db);
    (folder, database)
}

/// As LIME 6 (`tonedPhrases`), the phrases that match each typed tone are near the top. The characters that start the first phrases
/// are first among the characters.
#[test]
fn the_phrases_with_the_typed_tones_are_first() {
    let (_folder, database) = phrase_file();
    let open_it = |sort, near| only(open(&database, "phonetic", Setup { sort, near, ..SETUP }).unwrap(), 1);
    let ld = open_it(0, 1);
    // Up to three phrases, the characters of the first syllable, and the other phrases. 直屋 and 植霧 have no reading `j4`.
    let found = ld.texts("56j4");
    assert_eq!(found[..6], ["植物", "職務", "植", "職", "諸", "植物一"].map(String::from), "{found:?}");
    for word in ["直屋", "植霧", "主物"] {
        assert!(found.iter().position(|one| one == word).is_none_or(|place| place > 3), "{word} {found:?}");
    }
    // A neutral tone after the first syllable fits each tone.
    assert_eq!(ld.texts("56j7")[..3], ["植物", "職務", "植霧"].map(String::from));
    hide(&database, "@#phonetic/5j", "植物");
    assert_eq!(ld.texts("56j4")[0], "職務");
    ld.close();
    // Without `near_codes`, the order does not change.
    let ld = open_it(0, 0);
    assert_eq!(ld.texts("56j4")[..3], ["諸", "植", "職"].map(String::from));
    ld.close();
}

/// With sort, the characters that the user uses come first among the rows of the typed code, also without a tone.
#[test]
fn a_sorted_list_has_the_characters_first_without_a_tone() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    add(&db, "phonetic", "wu0", "他們", 5, 0);
    add(&db, "phonetic", "wu0", "他", 3, 0);
    drop(db);
    for (sort, wanted) in [(0, ["天", "他們", "他"]), (1, ["他", "他們", "天"])] {
        let ld = only(open(&database, "phonetic", Setup { sort, near: 0, ..SETUP }).unwrap(), 1);
        assert_eq!(ld.texts("wu0"), wanted, "sort {sort}");
        ld.close();
    }
}

/// Without a tone, the characters of the first syllable stay near the top.
#[test]
fn the_first_syllable_stays_near_the_top_without_a_tone() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [("ru4", "記"), ("ru3", "幾")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    for word in ["一一", "二二", "三三", "四四", "五五"] {
        add(&db, "phonetic", "rujo", word, 0, 0);
    }
    drop(db);
    let ld = only(open(&database, "phonetic", Setup { sort: 0, ..SETUP }).unwrap(), 1);
    assert_eq!(ld.texts("rujo"), ["一一", "二二", "三三", "記", "幾", "四四", "五五"]);
    ld.close();
}

/// As LIME 6 with sort, the shorter codes come in the order of `basescore`, also without sort. The rows of one code keep
/// their order. So the app writes `12345` as typed, and 乙 for `2026`.
#[test]
fn the_shorter_codes_of_a_table_without_tones_come_as_in_lime_6() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word, base) in [("1", "一", 120245), ("12", "兀", 22), ("12", "七", 2921), ("123", "㔿", 0), ("2", "乙", 531), ("2", "几", 121), ("20", "㕣", 0)] {
        add(&db, "array10", code, word, 0, base);
    }
    // A pick counts only with sort.
    select(&db, "array10", "20", "㕣", 3);
    drop(db);
    for near in [0, 1] {
        let ld = only(open(&database, "array10", Setup { sort: 0, near, keyboard: 3, ..SETUP }).unwrap(), 1);
        assert_eq!(pairs(ld, "12345"), list(&[("一", 1), ("兀", 2), ("七", 2), ("㔿", 3)]), "near {near}");
        assert_eq!(pairs(ld, "2026"), list(&[("乙", 1), ("几", 1), ("㕣", 2)]), "near {near}");
        // The rows of all keys stay first.
        assert_eq!(pairs(ld, "123")[..2], list(&[("㔿", 3), ("一", 1)]), "near {near}");
        ld.close();
    }
    let ld = only(open(&database, "array10", Setup { sort: 1, near: 1, keyboard: 3, ..SETUP }).unwrap(), 1);
    assert_eq!(pairs(ld, "2026")[0], ("㕣".to_string(), 2));
    ld.close();
}

/// A session of `lime_ld_open` works too.
#[test]
fn a_session_with_the_rows_of_the_host_has_the_same_switch() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = only(desk.open(&database, true), 1);
    assert_eq!(pairs(ld, "su3cl3"), list(&[("你", 3), ("妳", 3)]));
    // A tone is in the middle, so the rows of `5j` follow.
    assert_eq!(pairs(ld, "56j4"), list(&[("植", 2), ("職", 2), ("豬", 4), ("植物", 4)]));
    ld.close();
}

/// Each code of the supplied tables, with older learned data. LIME_ROWS_ONLY_TABLES has `file|table|name` entries with `;`.
#[test]
#[ignore = "needs LIME_ROWS_ONLY_TABLES"]
fn the_supplied_tables_give_their_rows_in_their_order() {
    let tables = std::env::var("LIME_ROWS_ONLY_TABLES").unwrap();
    assert!(!tables.is_empty(), "no table");
    for entry in tables.split(';').filter(|one| !one.is_empty()) {
        let [file, source, name] = entry.split('|').collect::<Vec<_>>()[..] else { panic!("{entry}") };
        let started = std::time::Instant::now();
        let (_folder, database) = common_file();
        let db = open_file(&database);
        sql(&db, "DELETE FROM phonetic").unwrap();
        sql(&db, &format!("ATTACH '{file}' AS supplied")).unwrap();
        sql(&db, &format!("INSERT INTO main.[{name}](_id,code,code3r,word,score,basescore) SELECT _id,code,code3r,word,0,basescore FROM supplied.[{source}]")).unwrap();
        sql(&db, &format!("CREATE INDEX IF NOT EXISTS rows_code ON [{name}](code)")).unwrap();
        sql(&db, &format!("CREATE INDEX IF NOT EXISTS rows_code3r ON [{name}](code3r)")).unwrap();
        // Older learned data: uses of texts, and uses of rows
        sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,userscore) SELECT '',word,5 FROM supplied.[{source}] WHERE _id%37=0 AND word IS NOT NULL")).unwrap();
        sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,userscore) SELECT '@#{name}/'||code,word,7 FROM supplied.[{source}] WHERE _id%11=0 AND code IS NOT NULL AND word IS NOT NULL")).unwrap();
        let mut rows = Vec::new();
        let mut db = db;
        let statement = std::ffi::CString::new(format!("SELECT coalesce(code,''),coalesce(code3r,''),coalesce(word,'') FROM main.[{name}] ORDER BY _id")).unwrap();
        let mut stmt = db.query(&statement, &[]).unwrap();
        while stmt.next().unwrap() {
            let [code, bare, word] = [0, 1, 2].map(|column| String::from_utf16_lossy(&stmt.text(column).unwrap()));
            if !word.trim_matches(' ').is_empty() {
                rows.push((code, bare, word));
            }
        }
        drop(stmt);
        drop(db);

        let phonetic = name == "phonetic";
        let mut by_code: std::collections::HashMap<&str, Vec<&str>> = Default::default();
        for (code, bare, word) in &rows {
            let key = if phonetic { bare } else { code };
            by_code.entry(key).or_default().push(word);
        }
        // Keys that a keyboard passes on without a change
        let typable = |code: &&str| !code.is_empty() && code.len() <= 20 && code.bytes().all(|key| key.is_ascii_graphic() && !key.is_ascii_uppercase());
        let mut codes: Vec<&str> = by_code.keys().copied().filter(typable).collect();
        // A `code3r` with a tone digit also gets the rows without tones, so it is not here.
        if phonetic {
            codes.retain(|code| !code.contains(['3', '4', '6', '7']));
        }
        codes.sort_unstable();
        assert!(!codes.is_empty(), "{name}");
        // The best `basescore` of each code. In a table without tones, it orders the shorter codes.
        let mut best: std::collections::HashMap<String, i32> = Default::default();
        let mut db = open_file(&database);
        let statement = std::ffi::CString::new(format!("SELECT code,max(coalesce(basescore,0)) FROM main.[{name}] WHERE code IS NOT NULL AND trim(word)<>'' GROUP BY code")).unwrap();
        let mut stmt = db.query(&statement, &[]).unwrap();
        while stmt.next().unwrap() {
            best.insert(String::from_utf16_lossy(&stmt.text(0).unwrap()), stmt.int(1));
        }
        drop(stmt);
        drop(db);
        let expected = |keys: &str| {
            let mut seen = std::collections::HashSet::new();
            let mut list = Vec::new();
            let mut ends: Vec<usize> = (1..=keys.len()).rev().collect();
            if !phonetic {
                ends[1..].sort_by_key(|&end| std::cmp::Reverse((best.get(&keys[..end]).copied().unwrap_or(0).max(0), if end <= 5 { end } else { 0 })));
            }
            for end in ends {
                for word in by_code.get(&keys[..end]).into_iter().flatten() {
                    if seen.insert(*word) {
                        list.push((word.to_string(), end as i32));
                    }
                }
            }
            list
        };

        let before = std::fs::read(&database).unwrap();
        let setup = || Setup { sort: 0, near: 0, keyboard: if phonetic { 0 } else { 3 }, ..SETUP };
        let mut ld = only(open(&database, name, setup()).unwrap(), 1);
        for &keys in &codes {
            let mut found = pairs(ld, keys);
            let mut wanted = expected(keys);
            // A start of phonetic keys has its own rules for tones, so only the rows of all keys count here.
            if phonetic {
                found.retain(|one| one.1 as usize == keys.len());
                wanted.retain(|one| one.1 as usize == keys.len());
            }
            assert_eq!(found, wanted, "{name} {keys}");
        }
        let mut toned = 0;
        if phonetic {
            let mut own: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
            for (code, _, word) in &rows {
                if code.contains(['3', '4', '6']) && typable(&code.as_str()) {
                    let list = own.entry(code).or_default();
                    if !list.contains(&word.as_str()) {
                        list.push(word);
                    }
                }
            }
            for (code, words) in &own {
                // The neutral tone has its own rules. Two tones after each other replace one another.
                if code.contains('7') || code.as_bytes().windows(2).any(|two| two.iter().all(|key| b"346".contains(key))) {
                    continue;
                }
                let found: Vec<String> = pairs(ld, code).into_iter().filter(|one| one.1 as usize == code.len()).map(|one| one.0).collect();
                // With a tone in the middle, the rows without tones follow.
                assert_eq!(found[..words.len().min(found.len())], words[..], "{name} {code}");
                toned += 1;
            }
        }
        // 注音 with `near_codes`: the longer codes follow the rows of all keys.
        if phonetic {
            let ld = only(open(&database, name, Setup { near: 1, ..setup() }).unwrap(), 1);
            let toneless = codes.iter().map(|&code| (code, false));
            let toned = rows.iter().map(|(code, ..)| code.as_str()).filter(|code| code.len() > 1 && code.ends_with(['3', '4', '6']) && typable(code));
            let toned: std::collections::BTreeSet<&str> = toned.collect();
            let mut checked = 0;
            for (keys, tone) in toneless.filter(|one| !one.0.contains(['3', '4', '6', '7'])).chain(toned.iter().map(|&code| (code, true))) {
                let found = ld.search(keys).unwrap();
                let longer: Vec<&str> = found.iter().filter(|one| one.flags & crate::ld::UNFINISHED != 0).map(|one| one.text.as_str()).collect();
                let exact: std::collections::HashSet<&str> = found.iter().take_while(|one| one.flags & crate::ld::UNFINISHED == 0).map(|one| one.text.as_str()).collect();
                let mut seen = exact.clone();
                let column = |row: &(String, String, String)| if tone { row.0.clone() } else { row.1.clone() };
                let wanted: Vec<&str> = rows.iter().filter(|row| column(row).len() > keys.len() && column(row).starts_with(keys)).map(|row| row.2.as_str()).filter(|word| seen.insert(word)).collect();
                // The list has the first 210 here, and the others at its end.
                let first = wanted.len().min(210);
                assert!(longer.len() >= first && longer[..first] == wanted[..first], "{name} near {keys}");
                checked += 1;
            }
            println!("{name}: {checked} codes with longer codes");
            let found = pairs(ld, "56j4");
            for word in ["諸", "珠", "朱", "住"] {
                assert!(found.contains(&(word.to_string(), 4)), "{name} 56j4 {word}");
            }
            ld.close();
        }
        // Many picks, and a new session
        let mut picked = 0;
        for &keys in codes.iter().step_by(codes.len() / 200 + 1) {
            let (mut revision, mut edit) = (0, Edit::default());
            assert_eq!(unsafe { lime_ld_key(ld.0, Utf8::view(keys), &mut revision) }, OK);
            let mut found: Option<Vec<One>> = None;
            assert_eq!(unsafe { lime_ld_results(ld.0, Some(visit), (&raw mut found).cast(), &mut revision) }, OK);
            let last = found.unwrap().len();
            if last > 0 {
                assert_eq!(unsafe { lime_ld_pick(ld.0, revision, last - 1, &mut edit) }, OK);
                assert_eq!(unsafe { lime_ld_confirm(ld.0, edit.action, 1, &mut revision) }, OK);
                picked += 1;
            }
            assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
        }
        ld.close();
        ld = only(open(&database, name, setup()).unwrap(), 1);
        for &keys in codes.iter().step_by(codes.len() / 500 + 1) {
            let mut found = pairs(ld, keys);
            found.retain(|one| one.1 as usize == keys.len());
            let mut wanted = expected(keys);
            wanted.retain(|one| one.1 as usize == keys.len());
            assert_eq!(found, wanted, "{name} {keys} again");
        }
        ld.close();
        assert!(before == std::fs::read(&database).unwrap(), "{name}: the database file changed");
        println!("{name} ({file}): {} rows, {} codes, {toned} toned codes, {picked} picks, {:?}", rows.len(), codes.len(), started.elapsed());
    }
}

/// Keys, the rows of `phonetic` as code, word and basescore, and the list as word and number of keys
type Case<'a> = (&'a str, &'a [(&'a str, &'a str, i32)], &'a [(&'a str, i32)]);

/// The rows of `phonetic` for the next test. The lists are those of LIME 6.1.39 with sort for the same rows.
#[test]
fn the_shorter_codes_of_a_sorted_phonetic_list_are_one_list() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    let cases: [Case; 3] = [
        ("suclw", &[("sucl", "你好", 0), ("su3", "你", 900), ("su6", "呢", 500), ("s", "ㄋ", 0)], &[("你", 2), ("呢", 2), ("你好", 4), ("ㄋ", 1)]),
        (
            "sm3c96",
            &[("sm3", "女", 900), ("s", "ㄋ", 0), ("smc", "能說", 0), ("smc9", "钕", 0), ("smc9y", "女孩子", 0), ("s", "能", 100)],
            &[("女", 3), ("钕", 6), ("女孩子", 6), ("能", 1), ("能說", 6), ("ㄋ", 1)],
        ),
        // 至 has another tone. LIME 6 does not have it, so it stays after the rows that LIME 6 has.
        (
            "5j4",
            &[("5j", "列", 200), ("5", "之", 900), ("5j4", "住", 300), ("54", "至", 800), ("5j4u", "住一", 0)],
            &[("住", 3), ("住一", 3), ("之", 1), ("列", 3), ("至", 1)],
        ),
    ];
    for (keys, rows, expected) in cases {
        sql(&db, "DELETE FROM phonetic").unwrap();
        for &(code, word, base) in rows {
            add(&db, "phonetic", code, word, 0, base);
        }
        let ld = only(open(&database, "phonetic", SETUP).unwrap(), 1);
        assert_eq!(pairs(ld, keys), list(expected), "{keys}");
        ld.close();
    }
}

/// Without sort, a shorter code of the standard keys comes by its length, as in LIME 6, and not before the longer ones.
#[test]
fn the_shorter_codes_without_sort_are_the_longest_first() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [("s", "ㄋ"), ("sm3", "女"), ("smc", "能說"), ("smc9", "钕"), ("smc9y", "女孩子")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    let ld = only(open(&database, "phonetic", Setup { sort: 0, ..SETUP }).unwrap(), 1);
    assert_eq!(pairs(ld, "sm3c96"), list(&[("女", 3), ("钕", 6), ("女孩子", 6), ("能說", 6), ("ㄋ", 1)]));
    ld.close();
}

/// 許氏 and 倚天26 give the list of LIME 6: a toned input has the phrases of the codes without tones first. A second meaning
/// counts also if its only exact row has no word, and a key that is the second meaning of one pair can have its own.
#[test]
fn the_keys_with_two_meanings_give_the_list_of_lime_6() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, word) in [("su3", "你"), ("su6", "呢"), ("sucl", "你好"), ("s", "ㄋ")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    for (keyboard, keys) in [(4, "nefhwf"), (5, "nejhzj")] {
        for sort in [0, 1] {
            let ld = only(open(&database, "phonetic", Setup { sort, keyboard, ..SETUP }).unwrap(), 1);
            assert_eq!(pairs(ld, keys)[0], ("你好".to_string(), 6), "{keyboard} sort {sort}");
            ld.close();
        }
    }
    // 許氏 `kgd` is `de6`, and also `dk2` and `dk6`.
    sql(&db, "DELETE FROM phonetic").unwrap();
    add(&db, "phonetic", "dk3", "可", 0, 0);
    add(&db, "phonetic", "de6", "殼", 0, 0);
    sql(&db, "INSERT INTO phonetic(code,code3r,word,score,basescore) VALUES('dk2','dk2',NULL,0,0)").unwrap();
    let ld = only(open(&database, "phonetic", Setup { keyboard: 4, ..SETUP }).unwrap(), 1);
    assert_eq!(ld.texts("kgd")[..2], ["殼", "可"].map(String::from));
    ld.close();
}
