//! These tests use only the C functions, as LIME does, so they run on each system.
use crate::common::run as sql;
use crate::fixture::{Fixture, open};
use crate::ld_ffi::tests::{Desk, Handle, One, files, open_session};
use crate::ld_ffi::{lime_ld_limit, lime_ld_quick, lime_ld_table_changed};
use crate::lime_files::FileResult;
use super::{BEFORE_FIRST_KEY, OPENING};

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
const TABLE: u32 = 1;
const MODEL: u32 = 2;
const LEARNED: u32 = 4;
const USED: u32 = 1;
const QUICK: u32 = 8;

/// The first keys of the characters
const KEYS: &[(&str, &str)] = &[
    ("女", "bs"), ("難", "s"), ("內", "s"), ("你", "s"), ("男", "s"), ("王", "j"), ("忘", "j"), ("外", "j"), ("我", "j"), ("屋", "j"),
    ("物", "j"), ("天", "w"), ("氣", "f"), ("提", "w"), ("前", "f"), ("好", "c"), ("很", "c"), ("嗎", "a"),
];

/// Add an index to a model.
fn index(model: &str, codes: &[(&str, &str)]) {
    let db = open(model);
    for text in [
        "CREATE TABLE IF NOT EXISTS metadata(key TEXT PRIMARY KEY, value TEXT)", "INSERT OR REPLACE INTO metadata VALUES('quick','1')",
        "CREATE TABLE quick(code TEXT PRIMARY KEY, words TEXT NOT NULL) WITHOUT ROWID",
        "CREATE TABLE quick_keys(word TEXT PRIMARY KEY, keys TEXT NOT NULL) WITHOUT ROWID",
    ] {
        sql(&db, text).unwrap();
    }
    for (code, words) in codes {
        sql(&db, &format!("INSERT INTO quick VALUES('{code}','{words}')")).unwrap();
        for word in words.split(' ') {
            sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,basescore) VALUES('','{word}',-5)")).unwrap();
        }
    }
    for (word, keys) in KEYS {
        sql(&db, &format!("INSERT INTO quick_keys VALUES('{word}','{keys}')")).unwrap();
    }
}

fn learn(learning: &str, word: &str, uses: i32) {
    sql(&open(learning), &format!("INSERT INTO ngram(context,word,userscore) VALUES('','{word}',{uses})
        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore")).unwrap();
}

/// A text from parts needs a pair.
fn pair(model: &str, word: &str, next: &str) {
    sql(&open(model), &format!("INSERT INTO ngram(context,word,basescore) VALUES('{word}','{next}',-5)")).unwrap();
}

fn mark(learning: &str, word: &str, order: i32) {
    sql(&open(learning), &format!("INSERT INTO ngram(context,word,customorder) VALUES('@table','{word}',{order})")).unwrap();
}

fn start(desk: &mut Desk, database: &str) -> Handle {
    let mut options = desk.options(database, true);
    options.set_quick();
    open_session(&options).unwrap()
}

fn state(ld: Handle) -> i32 {
    let mut state = -1;
    assert_eq!(unsafe { lime_ld_quick(ld.0, &mut state) }, OK);
    state
}

fn one(text: &str, keys: i32, cuts: &[i32], source: u32, flags: u32) -> One {
    One { text: text.into(), keys, cuts: cuts.into(), source, flags }
}

/// The keys are the code of a character and a short code.
#[test]
fn the_order_of_the_sources() {
    let (_folder, database) = files();
    index(&database, &[("sj", "難王 女王 難忘 內外 你我 男王 你王")]);
    let mut desk = Desk::new(&[("sj3", "努"), ("sj4", "怒"), ("sj", "內物"), ("sj", "你王"), ("sj", "難王"), ("sj", "難忘")]);
    desk.rows[5].3 = 4; // The user selected 難忘 in LIME.
    for (word, uses) in [("女王", 5), ("男王", 2), ("內外", 3)] {
        learn(&database, word, uses);
    }
    mark(&database, "女屋", -1);
    mark(&database, "難王", -2);
    let ld = start(&mut desk, &database);
    assert_eq!(state(ld), 1);
    let phrase = |text, source, flags| one(text, 2, &[1, 1], source, QUICK | flags);
    let expected = [
        one("努", 2, &[2], TABLE, 0),
        // An added phrase has at least the score of a phrase with about 100 uses that the model does not know.
        phrase("女屋", LEARNED, 0),
        phrase("女王", MODEL | LEARNED, USED),
        phrase("內外", MODEL | LEARNED, USED),
        one("怒", 2, &[2], TABLE, 0),
        phrase("男王", MODEL | LEARNED, USED),
        phrase("難忘", TABLE | MODEL, USED),
        phrase("你我", MODEL, 0),
        phrase("你王", TABLE | MODEL, 0),
        phrase("內物", TABLE, 0),
    ];
    assert_eq!(ld.search("sj").unwrap(), expected);
    // 女 has two first keys.
    assert_eq!(ld.search("bj").unwrap(), [phrase("女屋", LEARNED, 0), phrase("女王", LEARNED, USED)]);
    // A change of the learning file has an effect at once.
    sql(&open(&database), "UPDATE ngram SET userscore=20 WHERE word='男王'").unwrap();
    mark(&database, "內外", -2);
    assert_eq!(ld.texts("sj"), ["努", "男王", "女屋", "女王", "怒", "難忘", "你我", "你王", "內物"]);
    ld.close();
    // Without the learning
    crate::learn::reset(&database).unwrap();
    let ld = start(&mut desk, &database);
    assert_eq!(ld.texts("sj"), ["努", "難忘", "怒", "難王", "女王", "內外", "你我", "男王", "你王", "內物"]);
    ld.close();
}

/// A later version can write other negative marks. A phrase with such a mark is no phrase of the user.
#[test]
fn a_mark_of_a_later_version_is_no_learned_phrase() {
    let (_folder, database) = files();
    index(&database, &[("sj", "難王")]);
    let db = open(&database);
    sql(&db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('','難王',3,-9),('','內外',3,-9),('@table','女屋',0,-9)
        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore,customorder=excluded.customorder").unwrap();
    drop(db);
    let mut desk = Desk::new(&[("sj3", "努")]);
    let ld = start(&mut desk, &database);
    assert_eq!(ld.search("sj").unwrap(), [one("努", 2, &[2], TABLE, 0), one("難王", 2, &[1, 1], MODEL, QUICK)]);
    ld.close();
}

/// The host cannot use 快拼 with this file, and 連打 works as without 快拼.
#[test]
fn a_model_without_the_index_still_works() {
    let (_folder, database) = files();
    let rows = [("wu0", "天"), ("fu4", "氣"), ("sj3", "努"), ("wf", "天氣"), ("wf", "提前"), ("sj", "你我")];
    learn(&database, "你王", 3);
    sql(&open(&database), "INSERT INTO ngram(context,word,basescore) VALUES('','提前',-5)").unwrap();
    let mut desk = Desk::new(&rows);
    let ld = desk.open(&database, true);
    assert_eq!(state(ld), 0);
    let lists = |ld: Handle| ["wf", "sj", "wu0fu", "wu0f", "wu0fu4", "wf "].map(|keys| ld.search(keys).unwrap());
    let before = lists(ld);
    ld.close();
    let ld = start(&mut desk, &database);
    assert_eq!((state(ld), lists(ld)), (2, before.clone()));
    ld.close();
    index(&database, &[("wf", "提前 天氣")]);
    // The host does not want 快拼.
    let ld = desk.open(&database, true);
    assert_eq!((state(ld), lists(ld)), (0, before.clone()));
    ld.close();
    // The table is not the phonetic table.
    let mut options = desk.options(&database, false);
    options.set_quick();
    let ld = open_session(&options).unwrap();
    assert_eq!(state(ld), 0);
    ld.close();
    let ld = start(&mut desk, &database);
    assert_eq!((state(ld), ld.texts("wf")), (1, vec!["提前".into(), "天氣".into()]));
    // The other lists of 連打 stay the same.
    assert_eq!(lists(ld)[2..5], before[2..5]);
    ld.close();
    // A later form of the index
    sql(&open(&database), "UPDATE metadata SET value='2' WHERE key='quick'").unwrap();
    let ld = start(&mut desk, &database);
    assert_eq!((state(ld), lists(ld)), (2, before));
    assert_eq!(unsafe { lime_ld_quick(ld.0, std::ptr::null_mut()) }.code, crate::failure::Code::Argument as i32);
    ld.close();
}

/// A missing or damaged table of the index is as no index.
#[test]
fn a_damaged_index_does_not_stop_ld() {
    let (_folder, database) = files();
    index(&database, &[("wf", "天氣 提前")]);
    learn(&database, "天氣", 1);
    let mut desk = Desk::new(&[("wu0", "天"), ("fu4", "氣"), ("wf", "提前"), ("sj", "你我")]);
    let ld = desk.open(&database, true);
    let lists = |ld: Handle| ["wf", "sj", "wu0f"].map(|keys| ld.search(keys).unwrap());
    let before = lists(ld);
    ld.close();
    let good = std::fs::read(&database).unwrap();
    for sql_text in ["DROP TABLE quick", "DROP TABLE quick_keys", "ALTER TABLE quick RENAME COLUMN words TO other"] {
        std::fs::write(&database, &good).unwrap();
        sql(&open(&database), sql_text).unwrap();
        let ld = start(&mut desk, &database);
        assert_eq!((state(ld), lists(ld)), (2, before.clone()), "{sql_text}");
        ld.close();
    }
    for table in ["quick", "quick_keys"] {
        std::fs::write(&database, &good).unwrap();
        let page = crate::common::count(&open(&database), &format!("SELECT rootpage FROM sqlite_master WHERE name='{table}'")).unwrap() as usize;
        let mut bytes = good.clone();
        bytes[(page - 1) * 4096..page * 4096].fill(0xff);
        std::fs::write(&database, bytes).unwrap();
        let ld = start(&mut desk, &database);
        assert_eq!((state(ld), lists(ld)), (2, before.clone()), "{table}");
        ld.close();
    }
}

/// A later search finds a damaged page. The other codes keep their phrases, and this code has none.
#[test]
fn a_damaged_page_has_no_phrases() {
    let (_folder, database) = files();
    index(&database, &[("wf", "天氣 提前")]);
    learn(&database, "你好", 1);
    let db = open(&database);
    for i in 0..300 {
        let text = char::from_u32(0x5000 + i).unwrap().to_string().repeat(20);
        sql(&db, &format!("INSERT INTO quick VALUES('A{i:03}','{text}')")).unwrap();
        sql(&db, &format!("INSERT INTO quick_keys VALUES('{}','{}')", char::from_u32(0x4000 + i).unwrap(), "a".repeat(40))).unwrap();
    }
    // Each text is then in the file one time.
    sql(&db, "VACUUM").unwrap();
    drop(db);
    let mut desk = Desk::new(&[("wu0", "天"), ("fu4", "氣"), ("sj", "你我")]);
    let ld = desk.open(&database, true);
    let lists = |ld: Handle| ["wf", "sc", "sj"].map(|keys| ld.texts(keys));
    let without = lists(ld);
    ld.close();
    let ld = start(&mut desk, &database);
    let good = lists(ld);
    ld.close();
    assert_eq!((&good[0][..2], &good[1][..1]), (&["天氣".to_string(), "提前".into()][..], &["你好".to_string()][..]));
    let bytes = std::fs::read(&database).unwrap();
    // The last page of each table has these texts.
    for (row, damaged) in [("wf天氣 提前", 0), ("你s", 1)] {
        let mut bytes = bytes.clone();
        let place = bytes.windows(row.len()).position(|part| part == row.as_bytes()).unwrap() / 4096 * 4096;
        bytes[place..place + 4096].fill(0xff);
        std::fs::write(&database, bytes).unwrap();
        let ld = start(&mut desk, &database);
        assert_eq!(state(ld), 1);
        let expected: [_; 3] = std::array::from_fn(|i| if i == damaged { without[i].clone() } else { good[i].clone() });
        assert_eq!(lists(ld), expected, "{row}");
        ld.close();
    }
}

/// The first syllable has one key, and the last one is not complete. 時間表 takes all keys, so it is before 時間.
#[test]
fn an_unfinished_phrase_is_not_before_the_typed_one() {
    let (_folder, database) = files();
    index(&database, &[("wf", "天氣")]);
    for (word, score) in [("時間", -3), ("時間表", -5)] {
        sql(&open(&database), &format!("INSERT INTO ngram(context,word,basescore) VALUES('','{word}',{score})")).unwrap();
    }
    let mut desk = Desk::new(&[("g6", "時"), ("ru0", "間"), ("1ul3", "表")]);
    let ld = desk.open(&database, true);
    let before = ld.search("gru01").unwrap();
    assert_eq!(before.iter().map(|one| &one.text[..]).collect::<Vec<_>>(), ["時間表", "時間", "時"]);
    ld.close();
    let ld = start(&mut desk, &database);
    assert_eq!(ld.search("gru01").unwrap(), before);
    ld.close();
}

/// The host takes the first part of the list and asks for more with the same keys.
#[test]
fn the_list_has_all_phrases_of_the_model() {
    let (_folder, database) = files();
    let words: Vec<String> = (0..900).map(|i| format!("天{}", char::from_u32(0x5000 + i).unwrap())).collect();
    index(&database, &[("wf", &words.join(" "))]);
    // The table has two phrases of the model and an unknown phrase.
    let mut desk = Desk::new(&[("wf", "提前"), ("wf", &words[840]), ("wf", &words[7])]);
    mark(&database, &words[3], -2);
    let ld = start(&mut desk, &database);
    // A removed phrase is not in the list.
    let mut expected: Vec<String> = words.iter().filter(|word| **word != words[3]).cloned().collect();
    expected.push("提前".into());
    assert_eq!((expected.len(), ld.texts("wf")), (900, expected.clone()));
    for most in [50, 100, 500, 900, 5000, 0] {
        assert_eq!(unsafe { lime_ld_limit(ld.0, most) }, OK);
        let size = if most == 0 { expected.len() } else { expected.len().min(most as usize) };
        assert_eq!(ld.texts("wf"), expected[..size], "{most}");
    }
    ld.close();
}

#[test]
fn a_phrase_has_two_to_eight_characters() {
    let (_folder, database) = files();
    index(&database, &[("wfc", "天氣好"), ("wfcwfcwf", "天氣好天氣很天氣"), ("wf", "提前"), ("sj", "你我")]);
    let mut desk = Desk::new(&[("wu0", "天"), ("sj3", "努")]);
    for word in ["天氣很好嗎", "天氣很天氣很天氣", "天氣很天氣很天氣很", "天"] {
        learn(&database, word, 1);
    }
    let ld = start(&mut desk, &database);
    assert_eq!(ld.search("wfc").unwrap(), [one("天氣好", 3, &[1, 1, 1], MODEL, QUICK)]);
    assert_eq!(ld.texts("wfcca"), ["天氣很好嗎"]);
    assert_eq!(ld.texts("wfcwfcwf"), ["天氣很天氣很天氣", "天氣好天氣很天氣"]);
    assert_eq!(ld.texts("sj"), ["努", "你我"]);
    // A tone that no character has is without an effect. It belongs to the character before it.
    assert_eq!(ld.search("wf4").unwrap(), [one("提前", 3, &[1, 2], MODEL, QUICK)]);
    assert_eq!(ld.search("w4f").unwrap()[0], one("提前", 3, &[2, 1], MODEL, QUICK));
    // One key, nine keys, a tone that a character has, and a tone or a Space at the start give no short code.
    for keys in ["w", "wfcwfcwfc", "sj3", " wf", "4f"] {
        assert!(ld.search(keys).unwrap().iter().all(|one| one.flags & QUICK == 0), "{keys}");
    }
    ld.close();
}

/// A Space can be the first tone, or it has no effect.
/// The last of several tones counts, so the keys are 連打 and no short code.
#[test]
fn several_tones_are_no_short_code() {
    let (_folder, database) = files();
    index(&database, &[("sc", "你好"), ("cs", "好你")]);
    let mut desk = Desk::new(crate::ld_ffi::tests::ROWS);
    let ld = start(&mut desk, &database);
    for (typed, one) in [("su63", "su3"), ("su63cl", "su3cl"), ("su43cl6 3", "su3cl3"), ("su 3c", "su3c"), ("su63c", "su3c")] {
        assert_eq!(ld.texts(typed), ld.texts(one), "{typed}");
    }
    assert!(ld.texts("sc").contains(&"你好".to_string()));
    ld.close();
}

#[test]
fn a_space_after_the_short_code() {
    let (_folder, database) = files();
    index(&database, &[("wf", "天氣 提前"), ("sj", "你我")]);
    let mut desk = Desk::new(&[("wu0", "天"), ("fu4", "氣"), ("sj3", "努"), ("sj", "屋")]);
    let ld = start(&mut desk, &database);
    assert_eq!(ld.search("wf ").unwrap(), [one("天氣", 3, &[1, 2], MODEL, QUICK), one("提前", 3, &[1, 2], MODEL, QUICK)]);
    assert_eq!(ld.search("w  f").unwrap()[0], one("天氣", 4, &[3, 1], MODEL, QUICK));
    assert_eq!(ld.texts("sj"), ["努", "屋", "你我"]);
    assert_eq!(ld.texts("sj "), ["屋", "努"]);
    ld.key("wf ").unwrap();
    let edit = ld.choose("提前");
    assert_eq!((edit.keys, edit.rest), (3, 0));
    ld.close();
}

/// The table of DIME has 17 rare characters for a consonant alone. Some of them are in the private area of Unicode.
/// Only the list of this one key has them. They are no part of a longer input, so they do not come before the phrases.
#[test]
fn a_consonant_alone_is_no_syllable() {
    let rare = [
        ("1", "㧍"), ("1", "\u{fb878}"), ("a", "\u{fbe4d}"), ("d", "\u{fd4ed}"), ("f", "𦚒"), ("f7", "啐"), ("f7", "𠵒"), ("q", "𤧲"),
        ("r", "\u{fd808}"), ("r", "\u{fd7ff}"), ("s6", "𥎁"), ("v", "\u{fd311}"), ("v", "\u{fb7ca}"), ("w", "𧧫"), ("x", "\u{fc42e}"),
        ("x", "\u{fbe37}"), ("z", "\u{fcbbe}"),
    ];
    let usual = [("1j4", "不"), ("g4", "是"), ("g4", "事"), ("g", "詩"), ("fu/6", "情"), ("1u3", "比")];
    let (_folder, database) = files();
    index(&database, &[("1g", "不是 表示"), ("gf", "事情 社區")]);
    let mut desk = Desk::new(&usual);
    let ld = start(&mut desk, &database);
    let typed = ["1g", "gf", "1g4", "1 g4", "f7g4", "g4f7", "g41", "g4f ", "1j4g41", "f7g4f7", "11", "g4s6g4", "zg4z"];
    let expected: Vec<Vec<String>> = typed.iter().map(|keys| ld.texts(keys)).collect();
    ld.close();
    assert_eq!((&expected[0][..2], &expected[1][..2]), (&["不是", "表示"].map(String::from)[..], &["事情", "社區"].map(String::from)[..]));

    let mut desk = Desk::new(&[&rare[..], &usual[..]].concat());
    let ld = start(&mut desk, &database);
    for (keys, expected) in typed.iter().zip(&expected) {
        assert_eq!(ld.texts(keys), *expected, "{keys}");
    }
    let mut found = 0;
    for key in ["1", "a", "d", "f", "q", "r", "s", "v", "w", "x", "z"] {
        let words: Vec<&str> = rare.iter().filter(|(code, _)| code.starts_with(key)).map(|(_, word)| *word).collect();
        assert_eq!(ld.texts(key), words, "{key}");
        found += words.len();
    }
    assert_eq!(found, 17);
    assert_eq!((&ld.texts("f7")[..2], &ld.texts("s6")[..]), (&["啐", "𠵒"].map(String::from)[..], &["𥎁"].map(String::from)[..]));
    // The user removes the second key again.
    ld.texts("1g");
    assert_eq!(ld.texts("1"), ["㧍", "\u{fb878}"]);
    ld.close();
}

/// The first results of 連打 keep their places if the user can be in the middle of 連打.
#[test]
fn the_first_results_of_ld_stay() {
    let (_folder, database) = files();
    let words: Vec<String> = (0..20).map(|i| format!("你女{}", char::from_u32(0x5000 + i).unwrap())).collect();
    index(&database, &[("suc", &words.join(" ")), ("uwu", &words[..3].join(" ")), ("wfc", "天氣好")]);
    let table: Vec<String> = (0..14).map(|i| char::from_u32(0x6000 + i).unwrap().into()).collect();
    let mut rows: Vec<(&str, &str)> = table.iter().map(|word| ("su3", &word[..])).collect();
    rows.extend([("su", "農業"), ("u", "一"), ("wu0", "天"), ("wu", "梯"), ("wf", "天氣"), ("wf", "提前")]);
    for (word, next) in [("一", "天"), ("一", "梯"), ("天", "一"), ("梯", "一")] {
        pair(&database, word, next);
    }
    let mut desk = Desk::new(&rows);
    let ld = desk.open(&database, true);
    let before = ["suc", "uwu"].map(|keys| ld.finished(keys));
    ld.close();
    let ld = start(&mut desk, &database);
    let list = ld.texts("suc");
    assert_eq!((&list[..10], &list[10..30]), (&table[..10], &words[..]));
    // The other results keep their order. 農業 is a short code of the first two keys.
    assert_eq!((&list[30], &list[31..]), (&"農業".to_string(), &table[10..]));
    assert!(before[0].contains(&"農業".into()));
    // 一 takes one key, but all keys are complete codes.
    let list = ld.finished("uwu");
    assert_eq!((&list[..before[1].len()], &list[before[1].len()..]), (&before[1][..], &words[..3]));
    // Only the short codes of the table have fewer keys here.
    assert_eq!(ld.finished("wfc"), ["天氣好", "天氣", "提前"]);
    // A learned phrase comes directly after the first result for all keys.
    learn(&database, "你女天", 1);
    sql(&open(&database), "INSERT INTO quick_keys VALUES('一','u'),('梯','w')").unwrap();
    ld.close();
    learn(&database, "一天一", 1);
    let ld = start(&mut desk, &database);
    assert_eq!(ld.texts("uwu")[..2], [before[1][0].clone(), "一天一".into()]);
    ld.close();
}

/// The two conditions of the exception, and the case without them
#[test]
fn the_condition_for_the_first_places() {
    let (_folder, database) = files();
    let words: Vec<String> = (0..12).map(|i| format!("你{}", char::from_u32(0x5000 + i).unwrap())).collect();
    index(&database, &["suc", "uj", "uw"].map(|code| (code, words.join(" "))).each_ref().map(|(code, words)| (*code, &words[..])));
    let table: Vec<String> = (0..14).map(|i| char::from_u32(0x6000 + i).unwrap().into()).collect();
    let mut rows: Vec<(&str, &str)> = table.iter().flat_map(|word| [("su3", &word[..]), ("u", &word[..])]).collect();
    rows.push(("j3", "五"));
    for word in &table {
        pair(&database, word, "五");
    }
    let mut desk = Desk::new(&rows);
    let ld = desk.open(&database, true);
    let before = ["suc", "uj", "uw"].map(|keys| ld.finished(keys));
    ld.close();
    let ld = start(&mut desk, &database);
    // `suc`: the first syllable has two keys, and `c` is no code. `uj`: it has one key, and all keys are complete codes.
    for (keys, before) in ["suc", "uj"].into_iter().zip(&before) {
        assert_eq!(ld.texts(keys)[..OPENING], before[..OPENING], "{keys}");
        // After these places, the other results for all keys come first, and then the phrases. The results with fewer keys follow.
        // The other texts from parts are at the end.
        let list = ld.search(keys).unwrap();
        let all = keys.len() as i32;
        let groups = list[OPENING..].chunk_by(|a, b| (a.flags & QUICK, a.keys) == (b.flags & QUICK, b.keys));
        let groups: Vec<_> = groups.map(|group| (group[0].flags & QUICK != 0, group[0].keys == all, group.len())).collect();
        let expected: &[_] = if keys == "uj" { &[(false, true, 5), (true, true, 12), (false, false, 9), (false, true, 4)] } else { &[(true, true, 12), (false, false, 4)] };
        assert_eq!(groups, expected, "{keys}");
    }
    // `uw`: the first syllable has one key, and `w` is no code.
    let list = ld.texts("uw");
    assert_eq!((&list[..BEFORE_FIRST_KEY], &list[BEFORE_FIRST_KEY]), (&words[..BEFORE_FIRST_KEY], &table[0]));
    assert_eq!((&list[BEFORE_FIRST_KEY + 1..=words.len()], &list[words.len() + 1..]), (&words[BEFORE_FIRST_KEY..], &table[1..]));
    assert_eq!(before[2], table);
    ld.close();
}

/// The best phrases take the places of the rows of the table, so a character with one key does not become the first result.
/// 男王 is known for all keys, so the phrases from parts are behind the characters.
#[test]
fn the_rows_of_two_complete_keys_keep_their_places() {
    let (_folder, database) = files();
    index(&database, &[("uj", "你我 你王 內外 難忘 男王")]);
    let mut desk = Desk::new(&[("u", "一"), ("u4", "義"), ("j3", "五"), ("uj", "男王"), ("uj", "內物"), ("c", "喝")]);
    pair(&database, "一", "五");
    pair(&database, "義", "五");
    let ld = start(&mut desk, &database);
    assert_eq!(ld.texts("uj"), ["你我", "你王", "一", "義", "一五", "義五", "內外", "難忘", "男王", "內物"]);
    ld.close();
    // The other key is no code. The character follows three phrases.
    sql(&open(&database), "INSERT INTO quick VALUES('uw','你我 你王 內外 難忘 男王')").unwrap();
    let ld = start(&mut desk, &database);
    assert_eq!(ld.texts("uw"), ["你我", "你王", "內外", "一", "難忘", "男王", "義"]);
    ld.close();
}

/// The phrase is found again, also with its complete codes.
#[test]
fn a_pick_is_learned() {
    let (_folder, database) = files();
    index(&database, &[("wf", "提前 天氣")]);
    let mut desk = Desk::new(&[("wu0", "天"), ("fu4", "氣")]);
    let ld = start(&mut desk, &database);
    ld.key("wf").unwrap();
    assert_eq!((ld.choose("天氣").keys, ld.results().unwrap().0), (2, vec![]));
    crate::learn_ffi::tests::take(ld, &database);
    assert_eq!(ld.search("wf").unwrap()[0], one("天氣", 2, &[1, 1], MODEL | LEARNED, QUICK | USED));
    assert_eq!(ld.search("wu0fu").unwrap()[0], one("天氣", 5, &[3, 2], MODEL | LEARNED, USED));
    // A new phrase from two picks has its short code at once, as in the case ld-two-characters of LIME.
    desk.rows.push(("cl3".into(), "cl".into(), "好".into(), 0));
    assert_eq!(unsafe { lime_ld_table_changed(ld.0, 4, 3) }, OK);
    assert_eq!(ld.texts("wc"), [""; 0]);
    ld.key("wu0cl3").unwrap();
    ld.choose("天");
    ld.choose("好");
    crate::learn_ffi::tests::take(ld, &database);
    assert_eq!(ld.search("wc").unwrap(), [one("天好", 2, &[1, 1], LEARNED, QUICK | USED)]);
    // A row of LIME that is new
    desk.rows.push(("wf".into(), "wf".into(), "天份".into(), 0));
    assert_eq!(unsafe { lime_ld_table_changed(ld.0, 4, 3) }, OK);
    assert_eq!(ld.texts("wf"), ["天氣", "提前", "天份"]);
    ld.close();
}

#[test]
fn the_eten_keyboard_has_the_same_short_codes() {
    use crate::keys::{Keyboard, remap};
    let (_folder, database) = files();
    index(&database, &[("wf", "天氣")]);
    let typed: String = "wf".chars().map(|key| (' '..='~').find(|&one| remap(Keyboard::Eten, &one.to_string()) == [key as u16]).unwrap()).collect();
    assert_ne!(typed, "wf");
    let mut desk = Desk::new(&[("wu0", "天")]);
    let mut options = desk.options(&database, true);
    options.set_quick();
    options.set_keyboard(1);
    let ld = open_session(&options).unwrap();
    assert_eq!(ld.texts(&typed), ["天氣"]);
    ld.close();
}

/// The artificial model for LIME has the index.
#[test]
fn the_artificial_model_has_short_codes() {
    let folder = Fixture::new();
    let (path, model) = (folder.path("quick.sqlite"), folder.path("model.sqlite"));
    std::fs::write(&path, include_bytes!("../../txt/artificial_model_quick.sqlite")).unwrap();
    std::fs::write(&model, include_bytes!("../../txt/artificial_model.sqlite")).unwrap();
    let mut desk = Desk::new(&[("wu0", "天"), ("fu4", "氣")]);
    for (model, ready, list) in [(&path, 1, vec!["天氣"]), (&model, 2, vec![])] {
        let ld = start(&mut desk, model);
        assert_eq!((state(ld), ld.texts("wf")), (ready, list.into_iter().map(String::from).collect()));
        assert_eq!(ld.texts("wu0fu")[0], "天氣");
        ld.close();
    }
}

/// The cases of LIME with a short code. Hsu and ETEN26 have no 快拼.
#[cfg(feature = "continuous-cases")]
#[test]
fn cases_of_lime() {
    let mut used = Vec::new();
    for case in crate::cases::area(&["query", "split"]) {
        let id = case.id();
        if !id.contains("qp") {
            continue;
        }
        if case.keyboard().is_none() {
            used.push(format!("{id}: no 連打 with this keyboard"));
            continue;
        }
        let (_folder, database) = files();
        index(&database, &[("sj", "你我"), ("sc", "你好")]);
        let rows = case.rows();
        let mut table: Vec<(&str, &str)> = rows.iter().map(|row| (&row.0[..], &row.1[..])).collect();
        if table.is_empty() {
            table = vec![("sc", "你好"), ("ji3", "我")];
        }
        let mut desk = Desk::new(&table);
        for (row, desk) in rows.iter().zip(&mut desk.rows) {
            desk.3 = row.2 as i32;
        }
        // LIME gives the characters in the order of their score.
        desk.rows.sort_by_key(|row| std::cmp::Reverse(rows.iter().find(|one| one.1 == row.2).map_or(0, |one| one.3)));
        let ld = start(&mut desk, &database);
        let step = &case.steps()[0];
        if id == "split-qp-row" {
            ld.key(step["input"].as_str().unwrap()).unwrap();
            assert_eq!(serde_json::json!(ld.choose("你好").keys), case.expected(0, "consumed"));
        } else {
            let expected = case.expected(0, "candidates");
            let mut expected: Vec<String> = expected.as_array().unwrap()[1..].iter().map(|one| one[0].as_str().unwrap().into()).collect();
            if expected.len() == 3 {
                // The design has another order here: a phrase that the user selected comes after the first character.
                assert_eq!(expected, ["努", "怒", "你我"]);
                expected.swap(1, 2);
            }
            assert_eq!(ld.texts(step["type"].as_str().unwrap()), expected, "{id}");
        }
        ld.close();
        used.push(id);
    }
    used.sort();
    assert_eq!(used, [
        "qp-eten26-tone-key: no 連打 with this keyboard", "qp-hsu-tone-key: no 連打 with this keyboard", "query-qp-after-many-picks",
        "query-qp-equals-syllable", "query-qp-row", "split-qp-row",
    ]);
}
