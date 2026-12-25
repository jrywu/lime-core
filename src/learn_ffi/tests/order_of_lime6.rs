//! The lists of an input table: the phones keep the order of LIME 6, and no row moves on a desktop.
use super::*;
use crate::common::run as sql;
use crate::fixture::open as open_file;
use crate::ld_ffi::tests::table::{SETUP, Setup, common_file, open, select};
use serde_json::Value;

/// The function that counts a pick: `lime_learn_word` for Android and `lime_learn_place` for the iPhone
type Pick = unsafe extern "C" fn(*mut Batch, Utf8, Utf8, Utf8) -> FileResult;

fn pick(database: &str, function: Pick, options: i32, waiting: i32, [table, code, word]: [&str; 3]) -> [i32; 2] {
    let mut batch = std::ptr::null_mut();
    assert_eq!(unsafe { lime_learn_batch(Utf8::view(database), options, &mut batch) }, OK);
    let result = unsafe { function(batch, Utf8::view(table), Utf8::view(code), Utf8::view(word)) };
    let applied = unsafe { lime_learn_apply(Utf8::view(database), batch, waiting) };
    unsafe { lime_learn_free(batch) };
    [result.code, applied.code]
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// The database with the rows of a table
fn table_file(table: &str, rows: &Value) -> (Fixture, String) {
    let (folder, database) = common_file();
    fill(&database, table, rows);
    (folder, database)
}

/// Give the table these rows and no others. An old score of LIME 6 is a count of the place.
fn fill(database: &str, table: &str, rows: &Value) {
    let db = open_file(database);
    sql(&db, "BEGIN").unwrap();
    sql(&db, &format!("DELETE FROM {table}")).unwrap();
    sql(&db, "DELETE FROM ngram WHERE context LIKE '@#%'").unwrap();
    for row in rows.as_array().unwrap() {
        let (code, word) = (text(&row[0]), text(&row[1]));
        let bare = code.replace(['3', '4', '6', '7', ' '], "");
        let base = row[3].as_i64().map_or("NULL".to_string(), |base| base.to_string());
        sql(&db, &format!("INSERT INTO {table}(code,code3r,word,score,basescore) VALUES('{code}','{bare}','{word}',0,{base})")).unwrap();
        let score = row[2].as_i64().unwrap();
        if score > 0 {
            select(&db, table, code, word, score as i32);
        }
    }
    sql(&db, "COMMIT").unwrap();
}

/// LIME wrote the cases with the SQL of LIME 6, see the text at the start of the file.
#[test]
fn the_phones_keep_the_order_of_lime6() {
    let file: Value = serde_json::from_str(include_str!("../../../txt/order_as_lime6.json")).unwrap();
    let cases = file["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 24);
    let files = ["cj", "phonetic"].map(|table| (table, table_file(table, &file["rows"][table])));
    let mut wrong = Vec::new();
    for case in cases {
        let table = text(&case["table"]);
        let rows = &file["rows"][table];
        let database = &files.iter().find(|one| one.0 == table).unwrap().1.1;
        for (phone, function) in [("android", lime_learn_word as Pick), ("iphone", lime_learn_place)] {
            fill(database, table, rows);
            let count = |code: &str, word: &str| assert_eq!(pick(database, function, 0, 0, [table, code, word]), [0; 2]);
            let (mut soft, mut physical) = (true, true);
            let mut lists = Vec::new();
            for step in case["steps"].as_array().unwrap() {
                match text(&step["do"]) {
                    "pick" => (0..step["times"].as_i64().unwrap()).for_each(|_| count(text(&step["code"]), text(&step["word"]))),
                    "built" => step["parts"].as_array().unwrap().iter().for_each(|part| count(text(&part[0]), text(&part[1]))),
                    "switch" => match text(&step["name"]) {
                        "learning_switch" => soft = step["on"].as_bool().unwrap(),
                        "physical_keyboard_sort" => physical = step["on"].as_bool().unwrap(),
                        other => panic!("{other}"),
                    },
                    "none" => {}
                    "list" => {
                        let keys = text(&step["keys"]);
                        let on = if phone == "android" && text(&step["keyboard"]) == "physical" { physical } else { soft };
                        let ld = open(database, table, Setup { sort: on.into(), near: (table != "phonetic").into(), ..SETUP }).unwrap();
                        let shown = |word: &str| rows.as_array().unwrap().iter().any(|row| {
                            let code = text(&row[0]);
                            text(&row[1]) == word && (table != "phonetic" || code == keys || code.trim_end_matches(['3', '4', '6', '7']) == keys)
                        });
                        lists.push(ld.texts(keys).into_iter().filter(|word| shown(word)).collect::<Vec<_>>());
                        ld.close();
                    }
                    other => panic!("{other}"),
                }
            }
            // The phrase that LIME built is a row in LIME 6 and no row here.
            let phrases: Vec<&str> =
                case["steps"].as_array().unwrap().iter().filter(|step| step["do"] == "built").map(|step| text(&step["parts"].as_array().unwrap().last().unwrap()[1])).collect();
            let expected: Vec<Vec<String>> = case[phone].as_array().unwrap().iter()
                .map(|list| list.as_array().unwrap().iter().map(text).filter(|word| !phrases.contains(word)).map(String::from).collect())
                .collect();
            if lists != expected {
                wrong.push(format!("{phone}, {}: {lists:?} and not {expected:?}", case["name"]));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// DIME and LIME for macOS: `sort` 0. The counts have no effect, whoever wrote them.
#[test]
fn no_row_moves_on_a_desktop() {
    let file: Value = serde_json::from_str(include_str!("../../../txt/order_as_lime6.json")).unwrap();
    for table in ["cj", "phonetic"] {
        let rows = file["rows"][table].as_array().unwrap();
        let (_folder, database) = table_file(table, &file["rows"][table]);
        let mut keys: Vec<&str> = rows.iter().map(|row| text(&row[0])).collect();
        keys.dedup();
        keys.extend(["a", "su", "bbz"]);
        let lists = |sort: i32| -> Vec<Vec<String>> {
            let ld = open(&database, table, Setup { sort, ..SETUP }).unwrap();
            let found = keys.iter().map(|keys| ld.texts(keys)).collect();
            ld.close();
            found
        };
        let (fixed, sorted) = (lists(0), lists(1));
        for (at, row) in rows.iter().enumerate() {
            let function = if at % 2 == 0 { lime_learn_word as Pick } else { lime_learn_place };
            for _ in 0..=at {
                assert_eq!(pick(&database, function, 0, 0, [table, text(&row[0]), text(&row[1])]), [0; 2]);
            }
            assert_eq!(lists(0), fixed, "{table} {row}");
        }
        assert_ne!(lists(1), sorted);
        // The order of the rows of one code is the order of the table.
        for (keys, list) in keys.iter().zip(&fixed) {
            let mut words: Vec<&str> = Vec::new();
            for row in rows.iter().filter(|row| row[0] == **keys) {
                if !words.contains(&text(&row[1])) {
                    words.push(text(&row[1]));
                }
            }
            assert!(list.iter().map(String::as_str).filter(|word| words.contains(word)).eq(words.iter().copied()), "{table} {keys} {list:?}");
        }
    }
}

#[test]
fn a_word_counts_in_the_lists_of_all_its_codes() {
    let rows: Value = serde_json::from_str(r#"[["aa","明",0,9],["ab","明",7,0],["ac","明",999999,0],["ac","明",0,3],["ad","日",0,0]]"#).unwrap();
    let (folder, database) = table_file("cj", &rows);
    let counts = |path: &str| crate::fixture::rows(&open_file(path), "SELECT context,word,userscore FROM ngram WHERE context LIKE '@#%' ORDER BY context,word");
    let row = |context: &str, word: &str, count: i32| format!("@#cj/{context}|{word}|{count}");
    let word = |options: i32, code: &str, word: &str| assert_eq!(pick(&database, lime_learn_word, options, 0, ["cj", code, word]), [0; 2]);
    // The count of the picked row is 0. Each other row gets one more.
    word(0, "aa", "明");
    let mut now = vec![row("aa", "明", 1), row("ab", "明", 8), row("ac", "明", 1_000_000)];
    assert_eq!(counts(&database), now);
    // The picked row has 8, and the limit stays.
    word(0, "ab", "明");
    now[0] = row("aa", "明", 9);
    now[1] = row("ab", "明", 9);
    assert_eq!(counts(&database), now);
    // The switch for the order, a word without a row, and another table change nothing.
    word(4, "aa", "明");
    word(0, "aa", "月");
    word(0, "ad", "月");
    assert_eq!(pick(&database, lime_learn_word, 0, 0, ["array", "aa", "明"]), [0; 2]);
    assert_eq!(counts(&database), now);
    // The other switches have no effect here.
    word(3, "ad", "日");
    now.push(row("ad", "日", 1));
    assert_eq!(counts(&database), now);
    for [table, code, text] in [["", "a", "明"], ["C j", "a", "明"], ["cj", "", "明"], ["cj", "a", ""], ["cj", "a\n", "明"]] {
        assert_eq!(pick(&database, lime_learn_word, 0, 0, [table, code, text])[0], Code::Argument as i32, "{table} {code} {text}");
    }
    assert_eq!(counts(&database), now);
    // The keyboard keeps the same uses for the file of the app.
    let app = folder.path("app.db");
    crate::common::run(&open_file(&database), &format!("VACUUM INTO '{app}'")).unwrap();
    assert_eq!(pick(&database, lime_learn_word, 0, 1, ["cj", "ad", "日"]), [0; 2]);
    let mut more = 1;
    while more != 0 {
        assert_eq!(unsafe { lime_learn_transfer(Utf8::view(&database), Utf8::view(&app), &mut more) }, OK);
    }
    now[3] = row("ad", "日", 2);
    assert_eq!((counts(&database), counts(&app)), (now.clone(), now));
}
