//! The numbers of the C++ header
use super::*;
use crate::fixture::{Fixture, open, rows};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The names of `PhraseMethod` in the header, in their order
fn methods() -> Vec<&'static str> {
    let header = include_str!("../../include/model.h");
    let start = "enum class PhraseMethod : int {";
    let list = header.split_once(start).unwrap().1.split_once('}').unwrap().0;
    assert!(!list.contains('='), "A name has its own number, so its place says nothing: {list}");
    list.split(',').map(str::trim).collect()
}

type Seen = Vec<i32>;

unsafe extern "C" fn on_phrase(seen: *mut std::ffi::c_void, method: i32, _state: i32, _units: *const Pair, _count: usize) {
    unsafe { &mut *seen.cast::<Seen>() }.push(method);
}

/// The position of each name in the header gives its number. The number must select the prefix of this input method.
#[test]
fn each_number_of_phrase_method_writes_its_prefix() {
    let prefixes = [("Phonetic", ""), ("Dayi", "#d/"), ("Array", "#a/"), ("DayiTwoKey", "#e/"), ("Other", "#g/"), ("Cangjie", "#c/")];
    assert_eq!(methods(), prefixes.map(|(name, _)| name));
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, true).unwrap();
    let (keys, characters) = (["ab", "a"].map(wide), ["明", "日"].map(wide));
    let units: Vec<_> = keys.iter().zip(&characters).map(|(key, ch)| Pair { context: Text::view(key), word: Text::view(ch) }).collect();
    for (number, (name, prefix)) in (0..).zip(prefixes) {
        let mut seen = Seen::new();
        unsafe {
            assert_eq!(lime_model_phrase_add(&mut model, number, units.as_ptr(), 2, 0, common::ANY_GENERATION), 0, "{name}");
            let found = rows(&open(&path), "SELECT context FROM ngram WHERE customorder=-1 AND word='明日'");
            assert_eq!(found, [format!("@{prefix}ab {prefix}a")], "{name}");
            assert_eq!(lime_model_phrase_list(&mut model, Some(on_phrase), (&mut seen as *mut Seen).cast()), 1);
            assert_eq!(lime_model_phrase_state(&mut model, number, units.as_ptr(), 2), 1, "{name}");
            assert_eq!(lime_model_phrase_remove(&mut model, number, units.as_ptr(), 2, 0, common::ANY_GENERATION), 1, "{name}");
        }
        assert_eq!(seen, [number], "{name}");
    }
    assert_eq!(unsafe { lime_model_phrase_add(&mut model, prefixes.len() as i32, units.as_ptr(), 2, 0, common::ANY_GENERATION) }, -1);
}

/// DIME opens the scores with its model and closes the model before the first search.
#[test]
fn the_scores_do_not_need_the_model_later() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    // A database without 的 has no scores, and the connection stays usable.
    crate::common::run(&open(&path), "DELETE FROM ngram").unwrap();
    let mut model = Model::open(&path, "", true, false).unwrap();
    assert!(unsafe { lime_model_scores_open(&mut model) }.is_null() && model.valid);
    assert!(unsafe { lime_model_scores_open(null_mut()) }.is_null());
    crate::common::run(&open(&path), "INSERT INTO ngram(context,word,basescore) VALUES('','的',-1),('','天天',-3),('','地',-2)").unwrap();
    let scores = unsafe { lime_model_scores_open(&mut model) };
    drop(model);
    assert!(!scores.is_null());
    std::fs::remove_file(&path).unwrap();
    let texts = ["天", "人", "地", "的"].map(crate::ffi::Utf8::view);
    let mut order = [9; 4];
    unsafe {
        assert_eq!(crate::han::scores::lime_scores_order(scores, texts.as_ptr(), 4, order.as_mut_ptr()).code, 0);
        assert_eq!(crate::han::scores::lime_scores_close(scores).code, 0);
    }
    assert_eq!(order, [3, 2, 0, 1]);
}

#[test]
fn the_next_words_and_their_learning() {
    use std::ffi::c_void;
    unsafe extern "C" fn take(context: *mut c_void, words: *const NextWord, count: usize) {
        let found = unsafe { &mut *context.cast::<Vec<Vec<(String, i32, i32)>>>() };
        let words = if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(words, count) } };
        found.push(words.iter().map(|one| (String::from_utf16(one.text.units()).unwrap(), one.before, one.kind)).collect());
    }
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let folder = Fixture::new();
    let mut model = Model::open(&folder.database("lime.db"), "", false, false).unwrap();
    let (text, word, qing) = (wide("今天"), wide("氣"), wide("晴"));
    let own = [NextPair { word: Text::view(&qing), before: 1, uses: 0 }];
    let mut found: Vec<Vec<(String, i32, i32)>> = Vec::new();
    let mut list = |text: &[u16], count: usize, limit: i32| unsafe {
        lime_model_next(&mut model, Text::view(text), 1, own.as_ptr(), count, limit, Some(take), (&raw mut found).cast())
    };
    assert_eq!([list(&text, 1, 10), list(&text, 0, 10), list(&[], 0, 10), list(&text, 0, -1), list(&text, 0, 1001)], [1, 1, 1, 0, 0]);
    // 0 is no limit.
    assert_eq!([list(&text, 1, 0), list(&[], 0, 0)], [1, 1]);
    assert_eq!(unsafe { lime_model_next(null_mut(), Text::view(&text), 1, null_mut(), 0, 10, Some(take), null_mut()) }, 0);
    let one = |text: &str, kind| (text.to_string(), 1, kind);
    let all = vec![one("晴", next::OWN | next::FOLLOWING), one("氣", next::COMPLETION)];
    assert_eq!(found, [all.clone(), vec![one("氣", next::COMPLETION)], vec![], all, vec![]]);
    unsafe {
        assert_eq!(lime_model_next_typed(&mut model, Text::view(&text), Text::view(&word), -1), 1);
        assert_eq!(lime_model_next_picked(&mut model, Text::view(&text), 1, Text::view(&word), next::COMPLETION, -1), 1);
        assert_eq!(lime_model_next_typed(&mut model, Text::view(&text), Text::view(&word), 7), 0);
        assert_eq!(lime_model_next_picked(null_mut(), Text::view(&text), 1, Text::view(&word), next::COMPLETION, -1), 0);
    }
    assert!(model.valid);
    assert_eq!(model.lookup(&wide("@>天"), &word).unwrap().uses, 1);
    // The kind 0: the word comes from the list of an input method, and the last commit is OK.
    let ok = wide("今天OK");
    assert_eq!(unsafe { lime_model_next_picked(&mut model, Text::view(&ok), 2, Text::view(&word), 0, -1) }, 1);
    assert_eq!(unsafe { lime_model_next_picked(&mut model, Text::view(&ok), -1, Text::view(&word), 0, -1) }, 1);
    assert_eq!(model.lookup(&wide("@>OK"), &word).unwrap().uses, 1);
    assert_eq!(model.lookup(&[], &wide("天氣")).unwrap().uses, 1);
}

unsafe extern "C" fn take_texts(context: *mut std::ffi::c_void, words: *const NextWord, count: usize) {
    let words = if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(words, count) } };
    unsafe { &mut *context.cast::<Vec<String>>() }.extend(words.iter().map(|one| String::from_utf16(one.text.units()).unwrap()));
}

fn next_texts(model: &mut Model, text: &str, own: &[NextPair], limit: i32) -> Vec<String> {
    let (text, mut found) = (wide(text), Vec::new());
    let last = 1;
    let done = unsafe {
        lime_model_next(model, Text::view(&text), last, own.as_ptr(), own.len(), limit, Some(take_texts), (&raw mut found).cast())
    };
    assert_eq!(done, 1);
    found
}

#[test]
fn without_a_limit_each_text_comes_except_the_deleted_ones() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    // 4,000 texts of the model after 的, and two words that the user deleted: one as a pair, and one as a phrase
    crate::common::run(&open(&path), "WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM n WHERE i<3999)
        INSERT INTO ngram(context,word,basescore) SELECT CASE i%2 WHEN 0 THEN '的' ELSE '' END,
            CASE i%2 WHEN 0 THEN '' ELSE '的' END||char(20000+i)||'字',-2-i/1000.0 FROM n").unwrap();
    let mut model = Model::open(&path, "", false, true).unwrap();
    let text = |i: u32| format!("{}字", char::from_u32(20000 + i).unwrap());
    let (pair, whole) = (wide(&text(3990)), wide(&format!("的{}", text(3991))));
    common::run(&open(&path), "CREATE TABLE IF NOT EXISTS pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL,
        time INTEGER NOT NULL, PRIMARY KEY(first,second)) WITHOUT ROWID").unwrap();
    model.db.write(|db| {
        db.query(c"INSERT INTO pair_decision VALUES('的',?,1,1)", &[&pair])?.finish()?;
        db.query(c"INSERT INTO ngram(context,word,basescore,customorder) VALUES('',?,-100,-2) ON CONFLICT DO UPDATE SET customorder=-2", &[&whole])?.finish()
    }).unwrap();
    // The last word of the host is not in the model. The user deleted the first one.
    let host = wide("主機的字詞");
    let own = [&pair, &host].map(|word| NextPair { word: Text::view(word), before: 1, uses: 0 });
    let all = next_texts(&mut model, "的", &own, 0);
    let known: std::collections::HashSet<_> = all.iter().cloned().collect();
    assert_eq!(known.len(), all.len(), "a text comes two times");
    let missing: Vec<_> = (0..4000).map(text).filter(|one| !known.contains(one)).collect();
    assert_eq!(missing, [text(3990), text(3991)]);
    assert!(all.iter().position(|one| one == "主機的字詞").unwrap() < 9);
    // A limit only cuts the same list, so the first pages do not depend on it.
    for limit in [1, 9, 1000] {
        assert_eq!(next_texts(&mut model, "的", &own, limit), all[..limit as usize]);
    }
}

type Found = Vec<(String, String, Vec<String>, [i32; 4])>;

unsafe extern "C" fn take_table(context: *mut std::ffi::c_void, one: *const InputTable) {
    let one = unsafe { &*one };
    let text = |text: &Text| String::from_utf16(text.units()).unwrap();
    let values = one.values.iter().map(text).collect();
    unsafe { &mut *context.cast::<Found>() }.push((text(&one.table), text(&one.code), values, [one.missing, one.rows, one.longest, one.ready]));
}

fn input_tables(model: &mut Model) -> Found {
    let mut found = Found::new();
    assert_eq!(unsafe { lime_model_tables(model, Some(take_table), (&raw mut found).cast()) }, 1);
    found
}

#[test]
fn the_list_has_each_input_table_with_rows() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let db = open(&path);
    common::create(&db, |_| Ok(())).unwrap();
    common::create_desktop(&db).unwrap();
    let mut model = Model::open(&path, "", true, false).unwrap();
    assert_eq!(input_tables(&mut model), []);
    for sql in [
        "INSERT INTO ez(code,word) VALUES('ab','一'),('abcd','二三')",
        "INSERT INTO im(code,title,desc) VALUES('ez','name','輕鬆'),('ez','selkey','123'),('ez','endkey','-'),('ez','imkeys','ab'),('ez','imkeynames','日|月'),('ez','name','later')",
        // A table without values, an empty value, and an empty code
        "INSERT INTO imtable10(code,word) VALUES('a','一'),(NULL,'二')",
        "INSERT INTO im(code,title,desc) VALUES('imtable10','imkeys',''),('imtable10','selkey',NULL)",
        "INSERT INTO array40(code,word) VALUES('1','一')",
        // The table of a LIME user that DIME keeps
        "CREATE TABLE lime_cj5 AS SELECT * FROM ez",
        "INSERT INTO im(code,title,desc) VALUES('lime_cj5','name','倉頡五代')",
        // An upgrade fills this one now.
        "INSERT INTO phonetic(code,word) VALUES('a','一')",
        "INSERT OR REPLACE INTO metadata(key,value) VALUES('unfinished_tables','phonetic')",
        // The helper tables are no input method.
        "INSERT INTO array_shortcode(code,position,word) VALUES('a',1,'一')",
        "INSERT INTO related(pword,cword) VALUES('一','二')",
        "CREATE TABLE lime_array_shortcode AS SELECT * FROM array_shortcode",
    ] {
        common::run(&db, sql).unwrap();
    }
    let row = |table: &str, code: &str, values: [&str; 5], numbers| (table.to_string(), code.to_string(), values.map(String::from).to_vec(), numbers);
    let none = [""; 5];
    let wanted = [
        row("ez", "ez", ["輕鬆", "123", "-", "ab", "日|月"], [0, 2, 4, 1]),
        row("phonetic", "phonetic", none, [31, 1, 1, 0]),
        row("imtable10", "imtable10", none, [31, 2, 1, 1]),
        row("array40", "array40", none, [31, 1, 1, 1]),
        row("lime_cj5", "cj5", ["倉頡五代", "", "", "", ""], [30, 2, 4, 1]),
    ];
    let before = std::fs::read(&path).unwrap();
    assert_eq!(input_tables(&mut model), wanted);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // Each name of the list is a name for the searches, and the values have the same source.
    for (table, _, values, [.., ready]) in &wanted {
        let (name, title) = (wide(table), wide("name"));
        let source = TableSource { name: Text::view(&name), order: 0, supplied: 0 };
        let null = std::ptr::null_mut();
        assert_eq!(unsafe { lime_model_table_rows(&mut model, &source, 1, 0, Text::view(&wide("ab")), None, null) }, *ready, "{table}");
        let mut found = Vec::<Vec<u16>>::new();
        unsafe extern "C" fn take(context: *mut std::ffi::c_void, value: Text) {
            unsafe { &mut *context.cast::<Vec<Vec<u16>>>() }.push(value.units().to_vec());
        }
        unsafe { lime_model_table_info(&mut model, Text::view(&name), Text::view(&title), Some(take), (&raw mut found).cast()) };
        assert_eq!(found.concat(), wide(&values[0]), "{table}");
    }
    // A database without `im`, and a call without a visitor
    common::run(&db, "DROP TABLE im").unwrap();
    assert_eq!(input_tables(&mut model)[0], row("ez", "ez", none, [31, 2, 4, 1]));
    assert_eq!(unsafe { lime_model_tables(&mut model, None, null_mut()) }, 0);
    assert_eq!(unsafe { lime_model_tables(null_mut(), Some(take_table), null_mut()) }, 0);
}

/// The time of the list for the settings. LIME_TEST_SEED is the database of a release.
#[test]
#[ignore = "needs LIME_TEST_SEED and a release build"]
fn how_long_is_the_list_of_the_tables() {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    std::fs::copy(std::env::var("LIME_TEST_SEED").expect("LIME_TEST_SEED"), &path).unwrap();
    for round in 0..3 {
        let mut model = Model::open(&path, "", true, false).unwrap();
        let start = std::time::Instant::now();
        let found = input_tables(&mut model);
        println!("round {round}: {} tables in {:?}", found.len(), start.elapsed());
        if round == 0 {
            found.iter().for_each(|one| println!("{} {} {} {:?}", one.0, one.1, one.2[0], one.3));
        }
    }
}

/// The time of the complete list of 聯想字 with the supplied model of a release. LIME_TEST_SEED is this database.
#[test]
#[ignore = "needs LIME_TEST_SEED and a release build"]
fn how_long_is_the_complete_list() {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    std::fs::copy(std::env::var("LIME_TEST_SEED").expect("LIME_TEST_SEED"), &path).unwrap();
    let mut model = Model::open(&path, "", false, true).unwrap();
    for text in ["的", "一", "不", "他的", "今天天氣很好的"] {
        for limit in [1000, 0] {
            let mut times = Vec::new();
            let mut count = 0;
            for _ in 0..41 {
                model.cache.clear();
                let start = std::time::Instant::now();
                count = next_texts(&mut model, text, &[], limit).len();
                times.push(start.elapsed());
            }
            times.sort();
            println!("{text}, limit {limit}: {count} texts, median {:?}, longest {:?}", times[20], times[40]);
        }
    }
}

/// A name can have a surrogate without its partner. Its text form would be the name of another file.
#[test]
fn a_path_that_is_not_utf_16_opens_no_other_file() {
    let folder = Fixture::new();
    let good = folder.database("lime-\u{fffd}.db");
    let mut bad = wide(&good);
    let place = bad.iter().position(|&unit| unit == 0xfffd).unwrap();
    bad[place] = 0xd800;
    let (bad, good) = (Text::view(&bad), wide(&good));
    let none = || Text::view(&[]);
    unsafe {
        assert!(lime_model_open(Text::view(bad.units()), none(), 0, 1).is_null());
        assert_eq!(lime_model_upgrade(bad, none()), 0);
        let model = lime_model_open(Text::view(&good), none(), 0, 1);
        assert_eq!(lime_model_valid(model), 1);
        lime_model_close(model);
    }
}

/// A null pointer or an impossible length is a mistake of the host. The call fails, and the model stays usable.
#[test]
fn a_wrong_argument_changes_nothing() {
    let folder = Fixture::new();
    let mut model = Model::open(&folder.database("lime.db"), "", false, true).unwrap();
    let m = &raw mut model;
    let (code, null) = (wide("ab"), std::ptr::null::<u8>());
    let text = || Text::view(&code);
    let wrong = |len| Text { data: std::ptr::null(), len };
    let huge = || Text { data: code.as_ptr(), len: usize::MAX };
    let none: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut entry = Entry::default();
    unsafe {
        assert_eq!(lime_model_lookup(m, wrong(2), text(), &mut entry), 0);
        assert_eq!(lime_model_lookup(m, huge(), text(), &mut entry), 0);
        assert_eq!(lime_model_lookup(m, text(), text(), none.cast()), 0);
        assert!(lime_model_scan(m, text(), text(), 0, none.cast(), none.cast()).is_null());
        assert!(lime_model_scan(m, wrong(1), text(), 0, &mut null.cast(), &mut 0).is_null());
        assert_eq!(lime_model_learn(m, null.cast(), 1, 0, common::ANY_GENERATION), 0);
        let pair = Pair { context: text(), word: text() };
        assert_eq!(lime_model_learn(m, &pair, usize::MAX, 0, common::ANY_GENERATION), 0);
        assert_eq!(lime_model_sync(m, text(), null.cast(), 1), 0);
        assert_eq!(lime_model_phrase_add(m, 0, null.cast(), 1, 0, common::ANY_GENERATION), -1);
        assert_eq!(lime_model_phrase_list(m, None, none), 0);
        assert_eq!(lime_model_cj_rows(m, 1, text(), None, none), 0);
        assert_eq!(lime_model_dayi_rows(m, text(), 0, text(), None, none), 0);
        assert_eq!(lime_model_dayi2_rows(m, 1, text(), None, none), 0);
        assert_eq!(lime_model_emoji_recent(m, 1, None, none), 0);
        assert_eq!(lime_model_table_info(m, text(), text(), None, none), -1);
        assert_eq!(lime_model_table_rows(m, null.cast(), 1, 0, text(), None, none), -1);
        lime_dayi2_table_rows(null.cast(), text(), None, none);
        assert_eq!(lime_model_valid(m), 1);
        assert_eq!(lime_model_lookup(m, text(), text(), &mut entry), 1);
    }
}

type Rows = Vec<String>;

unsafe extern "C" fn on_row(context: *mut std::ffi::c_void, _id: i32, code: Text, word: Text) {
    let rows = unsafe { &mut *context.cast::<Rows>() };
    rows.push(String::from_utf16_lossy(code.units()) + &String::from_utf16_lossy(word.units()));
}

unsafe extern "C" fn on_table_row(context: *mut std::ffi::c_void, row: *const TableRow) -> i32 {
    let row = unsafe { &*row };
    unsafe { on_row(context, row.id, Text::view(row.code.units()), Text::view(row.word.units())) };
    1
}

/// Rule of the owner for a desktop: a selection of the user moves no candidate of an input method. The same `lime.db` can come
/// from a phone and have counts for each table.
#[test]
fn the_counts_of_a_phone_move_no_row_on_a_desktop() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    common::create(&open(&path), |_| Ok(())).unwrap();
    let mut model = Model::open(&path, "", false, false).unwrap();
    let mut lists = || {
        let (m, mut found) = (&raw mut model, Rows::new());
        let context = (&raw mut found).cast();
        let name = wide("cj");
        for (search, text) in [(0, "ab"), (1, "ab"), (2, "a*"), (3, "a*"), (4, "明")] {
            assert_eq!(unsafe { lime_model_cj_rows(m, search, Text::view(&wide(text)), Some(on_row), context) }, 1);
        }
        for order in [0, 3] {
            for (search, text) in [(0, "ab"), (1, "ab"), (2, "a*"), (3, "a*"), (4, "明"), (5, "a")] {
                let source = TableSource { name: Text::view(&name), order, supplied: 0 };
                let state = unsafe { lime_model_table_rows(m, &source, 1, search, Text::view(&wide(text)), Some(on_table_row), context) };
                assert_eq!(state, 1);
            }
        }
        // The orders of a phone do not exist here.
        for order in [1, 2] {
            let source = TableSource { name: Text::view(&name), order, supplied: 0 };
            assert_eq!(unsafe { lime_model_table_rows(m, &source, 1, 0, Text::view(&wide("ab")), Some(on_table_row), context) }, -1);
        }
        found
    };
    let db = open(&path);
    let sql = "DELETE FROM cj; INSERT INTO cj(code,word,score,basescore) VALUES('ab','明',0,7),('ab','冐',0,1),('ab','门',0,-1),('abc','暝',0,3),('a','日',0,9)";
    for sql in sql.split(';') {
        common::run(&db, sql).unwrap();
    }
    let before = lists();
    assert_eq!(before[..3], ["ab明", "ab冐", "ab门"]);
    common::run(&db, "INSERT INTO ngram(context,word,userscore) VALUES('@#cj/ab','冐',50),('@#cj/ab','门',90),('@#cj/abc','暝',70)").unwrap();
    assert_eq!(lists(), before);
}


#[test]
fn array_desktop_uses_the_same_reader_for_all_tables() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let db = open(&path);
    common::create(&db, |_| Ok(())).unwrap();
    common::create_desktop(&db).unwrap();
    for sql in [
        "INSERT INTO array(code,word,basescore) VALUES('ab','二',1),('ab','一',8)",
        "INSERT INTO array_shortcode(code,position,word) VALUES('ab',2,'三'),('ab',1,'⎔')",
        "INSERT INTO array_special(code,position,word) VALUES('xy',1,'四')",
        "INSERT INTO array_phrase(code,position,word) VALUES('ab',1,'天氣')",
        "INSERT INTO array_ext_b(code,position,word) VALUES('ab',1,'𠀀')",
        "INSERT INTO array_ext_cd(code,position,word) VALUES('ab',1,'𪜀')",
        "INSERT INTO array_ext_ej(code,position,word) VALUES('ab',1,'𫠠')",
    ] {
        common::run(&db, sql).unwrap();
    }
    let mut model = Model::open(&path, "", false, false).unwrap();
    let mut search = |mode, extensions, text: &str| {
        let mut found = Rows::new();
        let context = (&raw mut found).cast();
        let state = unsafe {
            lime_model_array_rows(&mut model, mode, extensions, Text::view(&wide(text)), Some(on_table_row), context)
        };
        assert_eq!(state, 1);
        found
    };
    assert_eq!(search(0, 0, "ab"), ["ab一", "ab二"]);
    common::run(&db, "INSERT INTO ngram(context,word,userscore) VALUES('@#array/ab','二',99)").unwrap();
    assert_eq!(search(0, 0, "ab"), ["ab一", "ab二"]);
    assert_eq!(search(0, 1, "a?"), ["ab一", "ab二", "ab𠀀"]);
    assert_eq!(search(1, 2, "a*"), ["ab一", "ab二", "ab𠀀", "ab𪜀"]);
    assert_eq!(search(0, 3, "ab"), ["ab一", "ab二", "ab𠀀", "ab𪜀", "ab𫠠"]);
    assert_eq!(search(1, 3, "ab"), ["ab⎔", "ab三"]);
    assert_eq!(search(2, 0, "xy"), ["xy四"]);
    assert_eq!(search(3, 0, "四"), ["xy四"]);
    assert_eq!(search(4, 3, "𠀀"), ["ab𠀀"]);
    assert_eq!(search(0, 3, "ab'"), ["ab天氣"]);
    assert_eq!(search(0, 3, "a?'"), ["ab天氣"]);
}
