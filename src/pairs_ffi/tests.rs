//! The pairs through the C functions, as LIME uses them
use super::*;
use crate::common::PRETENDED_TIME as TIME;
use crate::fixture::{Fixture, open, rows};
use crate::learn_ffi::tests::{learn_pair, take_copy as take, transfer};
use crate::ld_ffi::tests::files;
use crate::next_ffi::tests::next_words;

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
const ANY: i32 = -1;

type Item = (String, String, i32, i32);

unsafe extern "C" fn visit(context: *mut c_void, list: *const View, count: usize) {
    let output = unsafe { &mut *context.cast::<Vec<Item>>() };
    let text = |text: &Utf8| text.text("").unwrap().to_string();
    let list = unsafe { std::slice::from_raw_parts(list, count) };
    output.extend(list.iter().map(|one| (text(&one.first), text(&one.second), one.uses, one.state)));
}

fn list(database: &str) -> Vec<String> {
    let mut found: Vec<Item> = Vec::new();
    assert_eq!(unsafe { lime_pair_list(Utf8::view(database), Some(visit), (&raw mut found).cast()) }, OK);
    found.into_iter().map(|(first, second, uses, state)| format!("{first}|{second}|{uses}|{state}")).collect()
}

fn remove(database: &str, first: &str, second: &str, options: i32) -> FileResult {
    unsafe { lime_pair_remove(Utf8::view(database), Utf8::view(first), Utf8::view(second), options, ANY) }
}

fn allow(database: &str, first: &str, second: &str, options: i32) -> FileResult {
    unsafe { lime_pair_allow(Utf8::view(database), Utf8::view(first), Utf8::view(second), options, ANY) }
}

/// The small model with next words after 你 and 天
fn model() -> (Fixture, String) {
    let (folder, database) = files();
    let db = open(&database);
    for (context, word, base) in [("你", "好", -0.5), ("你", "天", -1.0), ("你好", "天", -0.7), ("", "你好天", -5.0)] {
        crate::common::run(&db, &format!("INSERT OR REPLACE INTO ngram VALUES('{context}','{word}',{base},0,NULL)")).unwrap();
    }
    (folder, database)
}

#[test]
fn a_deleted_pair_stays_away_until_the_user_adds_it() {
    let (_folder, database) = model();
    let all = next_words(&database, "你");
    assert!(all.contains(&"好".to_string()) && all.contains(&"天".to_string()), "{all:?}");
    // 好 comes as a next word and as the rest of 你好. The mark counts for both.
    assert_eq!(remove(&database, "你", "好", 0), OK);
    let wanted: Vec<_> = all.iter().filter(|word| *word != "好").cloned().collect();
    assert_eq!(next_words(&database, "你"), wanted);
    // The keys give the same results.
    assert_eq!(rows(&open(&database), "SELECT count(*) FROM ngram WHERE customorder IS NOT NULL"), ["0"]);
    // The next uses teach nothing, also not in the keyboard of iOS.
    learn_pair(&database, "你", "好", false);
    learn_pair(&database, "你", "好", true);
    assert_eq!(rows(&open(&database), "SELECT count(*) FROM learn_waiting"), ["0"]);
    assert_eq!((next_words(&database, "你"), list(&database)), (wanted, vec!["你|好|0|2".to_string()]));
    assert_eq!(allow(&database, "你", "好", 0), OK);
    assert!(next_words(&database, "你").contains(&"好".to_string()));
    learn_pair(&database, "你", "好", false);
    assert_eq!(next_words(&database, "你")[0], "好");
    assert_eq!(list(&database), ["你|好|1|1"]);
}

#[test]
fn a_deleted_pair_counts_for_its_end_and_for_shorter_ends() {
    let (_folder, database) = model();
    assert_eq!(remove(&database, "你好", "天", 0), OK);
    // 好 and 天 are no pair of the model. 你 is no end of this text.
    assert!(!next_words(&database, "你好").contains(&"天".to_string()));
    assert!(next_words(&database, "你").contains(&"天".to_string()));
    assert_eq!(allow(&database, "你好", "天", 0), OK);
    assert_eq!(remove(&database, "好", "天", 0), OK);
    // The longer end still gives the text.
    assert!(next_words(&database, "你好").contains(&"天".to_string()));
}

#[test]
fn an_added_pair_needs_no_use() {
    let (_folder, database) = model();
    let all = next_words(&database, "你");
    assert_eq!(allow(&database, "你", "OK", 0), OK);
    assert_eq!(next_words(&database, "你"), all);
    assert_eq!(allow(&database, "你", "OK", ADDED), OK);
    let found = next_words(&database, "你");
    assert_eq!((&found[0][..], found.len()), ("OK", all.len() + 1));
    learn_pair(&database, "你", "天", false);
    assert_eq!(next_words(&database, "你")[..2], ["天", "OK"]);
    assert_eq!(list(&database), ["你|OK|0|1", "你|天|1|0"]);
    assert_eq!(remove(&database, "你", "OK", 0), OK);
    assert_eq!(list(&database), ["你|OK|0|2", "你|天|1|0"]);
}

/// The complete way of a pair after a commit without a Chinese character
#[test]
fn a_pair_after_another_commit_is_learned_shown_and_deleted() {
    let (_folder, database) = model();
    learn_pair(&database, "3C", "產品", true);
    assert_eq!(allow(&database, "3C", "賣場", ADDED), OK);
    assert_eq!(list(&database), ["3C|產品|1|0", "3C|賣場|0|1"]);
    let next = |last| crate::next_ffi::tests::next_words_after(&database, "買3C", last);
    assert_eq!((next(2), next(0)), (vec!["產品".to_string(), "賣場".into()], vec![]));
    assert_eq!(remove(&database, "3C", "產品", 0), OK);
    assert_eq!(next(2), ["賣場"]);
}

#[test]
fn wrong_input_has_stable_codes() {
    let (_folder, database) = model();
    let argument = FileResult { code: Code::Argument as i32, sqlite: 0 };
    for (first, second) in [("", "好"), ("@A", "好"), ("你", ""), ("你", "@x")] {
        assert_eq!(remove(&database, first, second, 0), argument);
        assert_eq!(allow(&database, first, second, ADDED), argument);
    }
    assert_eq!(remove(&database, "你", "好", ADDED), argument);
    assert_eq!(allow(&database, "你", "好", 8), argument);
    assert_eq!(remove(&format!("{database}.none"), "你", "好", 0).code, Code::NoDatabase as i32);
    let old = unsafe { lime_pair_remove(Utf8::view(&database), Utf8::view("你"), Utf8::view("好"), 0, 77) };
    assert_eq!(old.code, Code::Outdated as i32);
    assert!(list(&database).is_empty());
}

#[test]
fn the_keyboard_and_the_app_have_the_same_pairs() {
    let (folder, app) = model();
    let keyboard = folder.path("keyboard.db");
    std::fs::copy(&app, &keyboard).unwrap();
    TIME.set(Some(1000));
    assert_eq!(allow(&app, "天", "空", ADDED | APP), OK);
    assert_eq!(remove(&keyboard, "你", "好", KEYBOARD), OK);
    learn_pair(&keyboard, "你", "天", true);
    transfer(&keyboard, &app);
    assert_eq!(list(&app), ["你|天|1|0", "你|好|0|2", "天|空|0|1"]);
    take(&folder, &app, &keyboard);
    assert_eq!(list(&keyboard), list(&app));
    // A use comes one time. The app does not count the uses of a pair that it deleted, also if the keyboard did not know it.
    assert_eq!(allow(&app, "你", "好", APP), OK);
    take(&folder, &app, &keyboard);
    TIME.set(Some(1005));
    learn_pair(&keyboard, "你", "好", true);
    learn_pair(&keyboard, "你", "天", true);
    assert_eq!(list(&keyboard), ["你|天|2|0", "你|好|1|1", "天|空|0|1"]);
    TIME.set(Some(1006));
    assert_eq!(remove(&app, "你", "好", APP), OK);
    for _ in 0..2 {
        transfer(&keyboard, &app);
        take(&folder, &app, &keyboard);
        assert_eq!(list(&app), ["你|天|2|0", "你|好|0|2", "天|空|0|1"]);
        // The keyboard keeps its own use, and the mark hides it.
        assert_eq!(list(&keyboard), ["你|天|2|0", "你|好|1|2", "天|空|0|1"]);
    }
    // After a reset, only later decisions stay.
    assert_eq!(remove(&keyboard, "你", "天", KEYBOARD), OK);
    TIME.set(Some(2000));
    crate::learn::reset(&app).unwrap();
    assert!(list(&app).is_empty());
    TIME.set(Some(3000));
    assert_eq!(remove(&keyboard, "天", "天", KEYBOARD), OK);
    transfer(&keyboard, &app);
    take(&folder, &app, &keyboard);
    assert_eq!(list(&keyboard), ["天|天|0|2"]);
    transfer(&keyboard, &app);
    assert_eq!(list(&app), ["天|天|0|2"]);
    TIME.set(None);
}

/// The numbers of the header are the numbers of the library.
#[test]
fn the_header_has_the_same_numbers() {
    let header = include_str!("../../include/lime_pairs.h");
    let wanted = format!("enum {{ LIME_PAIR_ADDED = {ADDED}, LIME_PAIR_KEYBOARD = {KEYBOARD}, LIME_PAIR_APP = {APP} }};");
    assert!(header.contains(&wanted), "{wanted}");
    assert!(header.contains("enum { LIME_PAIR_LEARNED = 0, LIME_PAIR_OF_USER = 1, LIME_PAIR_REMOVED = 2 };"));
}
