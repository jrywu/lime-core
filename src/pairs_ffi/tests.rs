//! The pairs through the C functions, as LIME uses them
use super::*;
use crate::common::PRETENDED_TIME as TIME;
use crate::fixture::{Fixture, open, rows};
use crate::learn_ffi::tests::{learn_pair, take_copy as take, transfer};
use crate::ld_ffi::tests::files;
use crate::next_ffi::tests::next_words;

mod any_text;

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
const ANY: i32 = -1;

type Item = (String, String, i32, i32);

unsafe extern "C" fn visit(context: *mut c_void, list: *const View, count: usize) {
    let output = unsafe { &mut *context.cast::<Vec<Item>>() };
    let text = |text: &Utf8| std::str::from_utf8(text.bytes().unwrap()).unwrap().to_string();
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

fn restore(database: &str, supplied: &str, generation: i32) -> FileResult {
    unsafe { lime_pair_restore(Utf8::view(database), Utf8::view(supplied), 0, generation) }
}

fn supplied_copy(database: &str) -> String {
    let supplied = format!("{database}.supplied");
    std::fs::copy(database, &supplied).unwrap();
    supplied
}

/// The small model with next words after 你 and 天
fn model() -> (Fixture, String) {
    let (folder, database) = files();
    let db = open(&database);
    for (context, word, base) in [("你", "好", -0.5), ("你", "天", -1.0), ("你好", "天", -0.7), ("", "你好天", -5.0)] {
        crate::common::run(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',{base},0,NULL)")).unwrap();
    }
    crate::common::run(&db, "INSERT OR REPLACE INTO metadata VALUES('ngram_data','1')").unwrap();
    (folder, database)
}

#[test]
fn restore_brings_back_one_deleted_supplied_pair_and_is_idempotent() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    assert_eq!(restore(&database, &supplied, ANY), OK);
    assert!(next_words(&database, "你").contains(&"好".to_string()));
    assert!(list(&database).is_empty(), "the restored model pair is not user-added");
    let before = rows(&open(&database), "SELECT first,second,removed,time FROM pair_decision");
    assert_eq!(restore(&database, &supplied, ANY), OK);
    assert_eq!(rows(&open(&database), "SELECT first,second,removed,time FROM pair_decision"), before);
}

fn next_order_restore_case(learn: bool) {
    let (_folder, database) = model();
    let db = open(&database);
    for (word, score) in [("甲", -2.0), ("乙", -2.0), ("丙", -2.0), ("丁", -2.0), ("戊", -2.0)] {
        crate::common::run(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('你','{word}',{score},0,NULL)")).unwrap();
    }
    drop(db);
    let all = next_words(&database, "你");
    let supplied: Vec<_> = all.iter().filter(|word| ["甲", "乙", "丙", "丁", "戊"].contains(&word.as_str())).collect();
    let pair = supplied[supplied.len() / 2].to_string();
    let supplied_file = supplied_copy(&database);
    if learn {
        let db = open(&database);
        for word in ["甲", "乙", "丙", "丁", "戊"] {
            crate::common::run(&db, &format!("UPDATE ngram SET userscore=1 WHERE context='你' AND word='{word}'")).unwrap();
        }
    }
    let before = next_words(&database, "你");
    let at = before.iter().position(|word| word == &pair).unwrap();
    assert!(at > 0 && at + 1 < before.len(), "pair must be in the middle: {before:?}");
    assert_eq!(remove(&database, "你", &pair, 0), OK);
    assert_eq!(restore(&database, &supplied_file, ANY), OK);
    assert_eq!(next_words(&database, "你"), before, "learned={learn}, pair={pair}");
}

#[test]
fn restore_keeps_the_complete_next_word_order() {
    next_order_restore_case(false);
}

#[test]
fn restore_keeps_the_complete_next_word_order_with_user_uses() {
    next_order_restore_case(true);
}

#[test]
fn restore_changes_all_matching_deletions_and_keeps_user_data() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    assert_eq!(remove(&database, "你", "天", 0), OK);
    let before = rows(&open(&database), "SELECT context,word,basescore,userscore,customorder FROM ngram ORDER BY context,word");
    assert_eq!(restore(&database, &supplied, ANY), OK);
    assert!(list(&database).is_empty());
    assert_eq!(rows(&open(&database), "SELECT context,word,basescore,userscore,customorder FROM ngram ORDER BY context,word"), before);
}

#[test]
fn restore_keeps_a_pair_that_the_new_supplied_file_does_not_have_deleted() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    crate::common::run(&open(&supplied), "DELETE FROM ngram WHERE context='你' AND word='好'").unwrap();
    assert_eq!(restore(&database, &supplied, ANY), OK);
    assert_eq!(list(&database), ["你|好|0|2"]);
}

#[test]
fn restore_preserves_uses_taught_after_an_earlier_deletion() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    assert_eq!(allow(&database, "你", "好", 0), OK);
    learn_pair(&database, "你", "好", false);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    let learned = rows(&open(&database), "SELECT userscore FROM ngram WHERE context='你' AND word='好'");
    assert_eq!(learned, ["1"]);
    assert_eq!(restore(&database, &supplied, ANY), OK);
    assert_eq!(rows(&open(&database), "SELECT userscore FROM ngram WHERE context='你' AND word='好'"), learned);
    assert_eq!(list(&database), ["你|好|1|0"]);
}

#[test]
fn restore_keeps_the_replacement_pair_and_restores_the_old_pair() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    learn_pair(&database, "你", "新詞", false);
    assert_eq!(restore(&database, &supplied, ANY), OK);
    let next = next_words(&database, "你");
    assert!(next.contains(&"好".to_string()), "{next:?}");
    assert!(next.contains(&"新詞".to_string()), "{next:?}");
    assert!(list(&database).contains(&"你|新詞|1|0".to_string()));
}

#[test]
fn restore_retries_after_an_interrupted_transaction() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    assert_eq!(remove(&database, "你", "天", 0), OK);
    crate::common::run(&open(&database), "CREATE TRIGGER stop_restore BEFORE INSERT ON pair_decision WHEN NEW.removed=2 AND NEW.second='天' BEGIN SELECT RAISE(ABORT,'stop'); END").unwrap();
    assert_ne!(restore(&database, &supplied, ANY).code, 0);
    assert_eq!(rows(&open(&database), "SELECT removed FROM pair_decision ORDER BY second"), ["1", "1"]);
    crate::common::run(&open(&database), "DROP TRIGGER stop_restore").unwrap();
    assert_eq!(restore(&database, &supplied, ANY), OK);
    assert!(next_words(&database, "你").contains(&"好".to_string()));
    assert!(next_words(&database, "你").contains(&"天".to_string()));
}

#[test]
fn restored_decision_survives_merge_and_reaches_the_second_device() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    let older = format!("{database}.older");
    std::fs::copy(&database, &older).unwrap();
    assert_eq!(restore(&database, &supplied, ANY), OK);
    let mut current = open(&database);
    crate::common::attach_read_only(&current, "older", &older).unwrap();
    current.write(|db| crate::pairs::merge(db, "older").map(|_| ())).unwrap();
    let decisions = crate::pairs::all(&mut open(&database)).unwrap();
    let mut second = open(&older);
    second.write(|db| crate::pairs::take(db, &decisions).map(|_| ())).unwrap();
    assert!(list(&database).is_empty());
    assert!(list(&older).is_empty());
    assert!(next_words(&database, "你").contains(&"好".to_string()));
    assert!(next_words(&older, "你").contains(&"好".to_string()));
}

#[test]
fn restored_decision_survives_conversion_and_model_renewal() {
    let (_folder, database) = model();
    let db = open(&database);
    crate::common::run(&db, "DELETE FROM metadata WHERE key='ngram_data'").unwrap();
    drop(db);
    crate::fixture::make_common(&database);
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    assert_eq!(restore(&database, &supplied, ANY), OK);
    assert_eq!(unsafe { crate::lime_files::lime_convert_files(Utf8::view(&database), None, None, std::ptr::null_mut()) }, OK);
    assert!(list(&database).is_empty());
    let db = open(&supplied);
    crate::common::run(&db, "UPDATE metadata SET value='3' WHERE key='ngram_data'").unwrap();
    db.close().unwrap();
    let renewed = crate::renew::renew_lime(&database, &supplied, false);
    assert!(renewed.is_ok(), "{renewed:?}");
    assert!(list(&database).is_empty());
    assert!(next_words(&database, "你").contains(&"好".to_string()));
}

#[test]
fn restore_rejects_missing_wrong_and_null_inputs_without_changes() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    let before = rows(&open(&database), "SELECT first,second,removed,time FROM pair_decision");
    assert_eq!(restore(&database, &format!("{supplied}.missing"), ANY).code, Code::NoDatabase as i32);
    let wrong = format!("{supplied}.wrong");
    std::fs::File::create(&wrong).unwrap();
    assert_eq!(restore(&database, &wrong, ANY).code, Code::OtherSchema as i32);
    assert_eq!(unsafe { lime_pair_restore(Utf8::view(&database), Utf8::view(&supplied), 1, ANY) }.code, Code::Argument as i32);
    let null = Utf8 { data: std::ptr::null(), size: 1 };
    assert_eq!(unsafe { lime_pair_restore(null, Utf8::view(&supplied), 0, ANY) }.code, Code::Argument as i32);
    assert_eq!(unsafe { lime_pair_restore(Utf8::view(&database), null, 0, ANY) }.code, Code::Argument as i32);
    assert_eq!(rows(&open(&database), "SELECT first,second,removed,time FROM pair_decision"), before);
}

#[test]
fn restore_leaves_the_database_unchanged_when_it_is_locked() {
    let (_folder, database) = model();
    let supplied = supplied_copy(&database);
    assert_eq!(remove(&database, "你", "好", 0), OK);
    let before = rows(&open(&database), "SELECT first,second,removed,time FROM pair_decision");
    let lock = open(&database);
    lock.execute(c"BEGIN EXCLUSIVE", &[]).unwrap();
    assert_eq!(restore(&database, &supplied, ANY).code, Code::DatabaseBusy as i32);
    lock.execute(c"ROLLBACK", &[]).unwrap();
    assert_eq!(rows(&open(&database), "SELECT first,second,removed,time FROM pair_decision"), before);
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

/// The host gives the complete text. The library takes the Chinese characters at its end, as the search does.
#[test]
fn a_pair_before_and_after_a_word_with_letters() {
    let (_folder, database) = model();
    learn_pair(&database, "我去", "3C店", false);
    learn_pair(&database, "3C店", "家", false);
    learn_pair(&database, "一二三四五六七八九", "家", false);
    learn_pair(&database, "我去", "，", false); // No word
    assert_eq!(list(&database), ["二三四五六七八九|家|1|0", "店|家|1|0", "我去|3C店|1|0"]);
    assert_eq!(next_words(&database, "我去")[0], "3C店");
    for text in ["3C店", "我去3C店", "店"] {
        assert_eq!(next_words(&database, text)[0], "家", "{text}");
    }
    assert_eq!(remove(&database, "3C店", "家", 0), OK);
    learn_pair(&database, "3C店", "家", false);
    assert_eq!(list(&database)[1], "店|家|1|2");
    assert_eq!(allow(&database, "3C店", "家", ADDED), OK);
    assert_eq!(next_words(&database, "3C店")[0], "家");
}

#[test]
fn wrong_input_has_stable_codes() {
    let (_folder, database) = model();
    let argument = FileResult { code: Code::Argument as i32, sqlite: 0 };
    for (first, second) in [("", "好"), ("A\0", "好"), ("你", ""), ("你", "a\0b"), ("你", "\u{feff}好"), ("\u{fffe}a", "好")] {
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

/// A merge takes each text of a package. The user sees these pairs in the list, so LIME can also change them.
#[test]
fn each_decision_of_the_file_can_change() {
    let (_folder, database) = model();
    assert_eq!(allow(&database, "你", "OK", ADDED), OK);
    let long = "長".repeat(65);
    let db = open(&database);
    for (first, second) in [("你", &long[..]), (&long, "好"), ("你", "a\nb"), ("你", "@x"), ("你", "x\0y"), ("3C店", "家"), ("店", "家")] {
        let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        db.execute(c"INSERT INTO pair_decision VALUES(?,?,0,5)", &[&units(first), &units(second)]).unwrap();
    }
    let listed = |state: i32| list(&database).iter().filter(|one| one.ends_with(&format!("|{state}"))).count();
    assert_eq!((listed(1), listed(2)), (8, 0));
    for (first, second) in [("你", &long[..]), (&long, "好"), ("你", "a\nb"), ("你", "@x"), ("你", "x\0y"), ("3C店", "家")] {
        assert_eq!(remove(&database, first, second, 0), OK);
    }
    // The pair 店 and 家 is another row.
    assert_eq!((listed(1), listed(2)), (2, 6));
    assert_eq!(allow(&database, "你", &long, 0), OK);
    assert_eq!((listed(1), listed(2)), (3, 5));
    // Without such a row, the texts have the usual rules.
    let argument = FileResult { code: Code::Argument as i32, sqlite: 0 };
    assert_eq!(remove(&database, "我", "x\0y", 0), argument);
    assert_eq!(allow(&database, "你", "x\0y", ADDED), argument);
    assert_eq!((remove(&database, "我", &long, 0), allow(&database, "你", &long, ADDED)), (OK, OK));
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

fn clear(database: &str, options: i32) -> FileResult {
    unsafe { lime_pair_clear(Utf8::view(database), options, ANY) }
}

/// The user empties the list. This is no deletion, so LIME learns the pairs again, and the model keeps its pairs.
#[test]
fn an_empty_list_blocks_nothing() {
    let (_folder, database) = model();
    let db = open(&database);
    for text in ["INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','你們',NULL,3,NULL)", "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@su3 a','你們',NULL,2,-1)",
        // The order of a list, and the start and the end of a sentence
        "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#cj/ab','明',NULL,2,NULL),('^^','我',NULL,1,NULL),('$$','了',NULL,1,NULL)"] {
        crate::common::run(&db, text).unwrap();
    }
    let next = next_words(&database, "你");
    learn_pair(&database, "你", "天", false);
    learn_pair(&database, "你", "們", false);
    learn_pair(&database, "3C", "產品", false);
    assert_eq!(allow(&database, "天", "空", ADDED), OK);
    assert_eq!(remove(&database, "你好", "天", 0), OK);
    let others = "SELECT context,word,basescore,userscore,customorder FROM ngram WHERE context='' OR context LIKE '@%' OR context IN ('^^','$$') ORDER BY context,word";
    let before = rows(&db, others);
    assert_eq!(list(&database).len(), 5);
    // The user can also type the sign for the start of a sentence. This pair is another row.
    assert_eq!(allow(&database, "^^", "我", ADDED), OK);
    learn_pair(&database, "^^", "我", false);
    assert_eq!(rows(&db, "SELECT context,userscore FROM ngram WHERE word='我' AND context GLOB '*^^'"), ["@>^^|1", "^^|1"]);
    assert_eq!(clear(&database, 0), OK);
    assert_eq!(list(&database), ["你好|天|0|2"], "only the deleted pair stays away");
    assert_eq!((next_words(&database, "你"), rows(&db, others)), (next, before));
    learn_pair(&database, "你", "們", false);
    assert_eq!(list(&database), ["你|們|1|0", "你好|天|0|2"]);
    for options in [ADDED, KEYBOARD, APP | KEYBOARD, 8] {
        assert_eq!(clear(&database, options).code, Code::Argument as i32);
    }
    assert_eq!(unsafe { lime_pair_clear(Utf8::view(&database), 0, 77) }.code, Code::Outdated as i32);
    assert_eq!(clear(&format!("{database}.none"), 0).code, Code::NoDatabase as i32);
}

/// DIME counts the texts that the user typed in rows with the context `@>`. They have pairs of the user too, so they also go away. The
/// corrections of 智慧選字 and the marks of phrases stay.
#[test]
fn an_empty_list_has_no_typed_pairs() {
    let (_folder, database) = model();
    let db = open(&database);
    for row in ["'@>我','家',NULL,3,NULL", "'@>回我','家',NULL,3,NULL", "'@>天','氣',NULL,1,NULL"] {
        crate::common::run(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES({row})")).unwrap();
    }
    for row in ["'@su3','你',NULL,2,NULL", "'@?a','你',NULL,2,NULL", "'@=a','你',NULL,2,NULL", "'@#cj/ab','明',NULL,2,NULL", "'~你','好',NULL,2,NULL", "'+你','好',NULL,2,NULL",
        "'@>a','們好',NULL,0,-1", "'@>a','們天',NULL,0,-2", "'@>','？',NULL,2,NULL"] {
        crate::common::run(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES({row})")).unwrap();
    }
    learn_pair(&database, "你", "天", false);
    let others = "SELECT * FROM ngram WHERE context NOT GLOB '@>[^a]*' AND context<>'你' ORDER BY context,word";
    let before = rows(&db, others);
    assert_eq!(clear(&database, 0), OK);
    assert_eq!((rows(&db, "SELECT count(*) FROM ngram WHERE context GLOB '@>[^a]*'"), rows(&db, others)), (vec!["0".to_string()], before));
}

/// The two files of iOS can have typed pairs from a package of DIME.
#[test]
fn the_keyboard_forgets_the_typed_pairs_too() {
    let typed = |path: &str| rows(&open(path), "SELECT context,word,userscore FROM ngram WHERE context GLOB '@>*'");
    let type_one = |path: &str, waiting: bool| {
        let text = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let generation = crate::common::generation(&mut open(path)).unwrap();
        let one = crate::learn::Use { context: text("@>你"), word: text("天"), generation, known: true, ..Default::default() };
        crate::learn::apply(path, &[one], waiting, crate::uses::Switches::ON).unwrap();
    };
    // The keyboard sends its uses first, it takes the copy first, or the app does not know it.
    for way in 0..3 {
        let (folder, app) = model();
        let keyboard = folder.path("keyboard.db");
        std::fs::copy(&app, &keyboard).unwrap();
        type_one(&keyboard, true);
        transfer(&keyboard, &app);
        take(&folder, &app, &keyboard);
        assert_eq!([typed(&app), typed(&keyboard)], [["@>你|天|1"], ["@>你|天|1"]]);
        let old = folder.path("old.db");
        std::fs::copy(&app, &old).unwrap();
        // This use waits while the user empties the list.
        type_one(&keyboard, true);
        assert_eq!(clear(&app, APP), OK);
        assert_eq!(typed(&app), [""; 0]);
        if way == 2 {
            crate::common::run(&open(&app), "DELETE FROM learn_files").unwrap();
        }
        for turn in 0..3 {
            if way != 1 || turn > 0 {
                transfer(&keyboard, &app);
            }
            take(&folder, &app, &keyboard);
            assert_eq!([typed(&app), typed(&keyboard)], [[""; 0], [""; 0]], "{way} {turn}");
        }
        assert_eq!(rows(&open(&keyboard), "SELECT count(*) FROM learn_waiting"), ["0"]);
        // An older copy brings nothing back, and a new use counts.
        take(&folder, &old, &keyboard);
        assert_eq!(typed(&keyboard), [""; 0]);
        type_one(&keyboard, true);
        take(&folder, &app, &keyboard);
        transfer(&keyboard, &app);
        take(&folder, &app, &keyboard);
        assert_eq!([typed(&app), typed(&keyboard)], [["@>你|天|1"], ["@>你|天|1"]], "{way}");
    }
}

/// The app empties the list, and the keyboard still has uses and added pairs from before it.
#[test]
fn the_keyboard_follows_an_empty_list() {
    // The keyboard sends its uses first, or it takes the copy first.
    for send_first in [true, false] {
        let (folder, app) = model();
        let keyboard = folder.path("keyboard.db");
        std::fs::copy(&app, &keyboard).unwrap();
        TIME.set(Some(1000));
        learn_pair(&keyboard, "你", "天", true);
        assert_eq!(allow(&keyboard, "天", "空", ADDED | KEYBOARD), OK);
        assert_eq!(remove(&keyboard, "你", "好", KEYBOARD), OK);
        transfer(&keyboard, &app);
        take(&folder, &app, &keyboard);
        let old = folder.path("old.db");
        std::fs::copy(&app, &old).unwrap();
        // These two wait while the user empties the list.
        learn_pair(&keyboard, "你", "天", true);
        assert_eq!(allow(&keyboard, "天", "下", ADDED | KEYBOARD), OK);
        TIME.set(Some(2000));
        assert_eq!(clear(&app, APP), OK);
        assert_eq!(list(&app), ["你|好|0|2"]);
        for turn in 0..3 {
            if send_first || turn > 0 {
                transfer(&keyboard, &app);
            }
            take(&folder, &app, &keyboard);
            assert_eq!([list(&app), list(&keyboard)], [["你|好|0|2"], ["你|好|0|2"]], "{send_first} {turn}");
        }
        // A copy from before it brings nothing back.
        take(&folder, &old, &keyboard);
        assert_eq!(list(&keyboard), ["你|好|0|2"]);
        // Each pair can come again.
        TIME.set(Some(3000));
        learn_pair(&keyboard, "你", "天", true);
        assert_eq!(allow(&keyboard, "天", "空", ADDED | KEYBOARD), OK);
        take(&folder, &app, &keyboard);
        transfer(&keyboard, &app);
        take(&folder, &app, &keyboard);
        let wanted = ["你|天|1|0", "你|好|0|2", "天|空|0|1"];
        assert_eq!([list(&app), list(&keyboard)], [wanted, wanted], "{send_first}");
        TIME.set(None);
    }
}

/// The app does not know this keyboard yet, so the keyboard sends all of its rows.
#[test]
fn a_new_keyboard_does_not_bring_old_pairs_back() {
    let (folder, app) = model();
    let keyboard = folder.path("keyboard.db");
    std::fs::copy(&app, &keyboard).unwrap();
    learn_pair(&keyboard, "你", "天", true);
    transfer(&keyboard, &app);
    assert_eq!(clear(&app, APP), OK);
    crate::common::run(&open(&app), "DELETE FROM learn_files").unwrap();
    transfer(&keyboard, &app);
    take(&folder, &app, &keyboard);
    assert_eq!([list(&app), list(&keyboard)], [[""; 0], [""; 0]]);
}

/// The numbers of the header are the numbers of the library.
#[test]
fn the_header_has_the_same_numbers() {
    let header = include_str!("../../include/lime_pairs.h");
    let wanted = format!("enum {{ LIME_PAIR_ADDED = {ADDED}, LIME_PAIR_KEYBOARD = {KEYBOARD}, LIME_PAIR_APP = {APP} }};");
    assert!(header.contains(&wanted), "{wanted}");
    assert!(header.contains("enum { LIME_PAIR_LEARNED = 0, LIME_PAIR_OF_USER = 1, LIME_PAIR_REMOVED = 2 };"));
}
