//! A text of a pair can have each character and each length, see docs/DESIGN_NEXT_WORD_ANY_TEXT.md. These tests use the functions of the phones.
use super::*;
use crate::learn_ffi::{lime_learn_take, lime_learn_transfer, lime_learning_forget_table, lime_learning_move};
use crate::next_ffi::tests::next_words_after;
use crate::uses::any_text::texts;

fn all(database: &str) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    assert_eq!(unsafe { lime_pair_list(Utf8::view(database), Some(visit), (&raw mut found).cast()) }, OK);
    found
}

fn item(first: &str, second: &str, uses: i32, state: i32) -> Item {
    (first.into(), second.into(), uses, state)
}

fn after(database: &str, first: &str) -> Vec<String> {
    next_words_after(database, first, first.chars().count() as i32)
}

/// A file without next words of the model
fn empty() -> (Fixture, String) {
    let (folder, database) = files();
    crate::common::run(&open(&database), "DELETE FROM ngram WHERE context<>'' OR length(word)>1").unwrap();
    (folder, database)
}

#[test]
fn each_text_is_learned_listed_deleted_and_moved() {
    let (_folder, database) = empty();
    let texts = texts();
    for text in &texts {
        for (first, second) in [("天氣", &text[..]), (text, "店")] {
            // The user adds the pair, so the uses of a text such as - also count.
            assert_eq!(allow(&database, first, second, ADDED), OK, "{text:?}");
            learn_pair(&database, first, second, false);
            learn_pair(&database, first, second, false);
        }
        assert_eq!(after(&database, text), ["店"], "{text:?}");
    }
    let mut wanted: Vec<_> = texts.iter().flat_map(|text| [item("天氣", text, 2, 1), item(text, "店", 2, 1)]).collect();
    wanted.sort();
    let sorted = |database: &str| {
        let mut list = all(database);
        list.sort();
        list
    };
    assert_eq!(sorted(&database), wanted);
    let mut found = after(&database, "天氣");
    let mut names = texts.clone();
    (found.sort(), names.sort());
    // A search gives at most 100 results.
    assert_eq!(found, names);

    for text in &texts {
        assert_eq!((remove(&database, "天氣", text, 0), remove(&database, text, "店", 0)), (OK, OK), "{text:?}");
        learn_pair(&database, text, "店", false);
        assert_eq!(after(&database, text), [""; 0], "{text:?}");
    }
    assert_eq!(after(&database, "天氣"), [""; 0]);
    assert!(all(&database).iter().all(|one| (one.2, one.3) == (2, 2)));
    for text in &texts {
        assert_eq!((allow(&database, "天氣", text, 0), allow(&database, text, "店", 0)), (OK, OK), "{text:?}");
        assert_eq!(after(&database, text), ["店"], "{text:?}");
        // The user corrects both texts of a pair.
        let [old, new] = [[text, "店"], ["天色", text]].map(|pair| pair.map(Utf8::view));
        let result = unsafe { lime_learning_move(Utf8::view(&database), Utf8::view(""), old[0], old[1], new[0], new[1], ANY) };
        assert_eq!((result, after(&database, text)), (OK, vec![]), "{text:?}");
    }
    let mut found = after(&database, "天色");
    found.sort();
    assert_eq!(found, names);
    assert!(all(&database).iter().filter(|one| one.0 == "天色").all(|one| one.2 == 2));

    // An empty list keeps only the deleted pairs.
    assert_eq!(clear(&database, 0), OK);
    let mut wanted: Vec<_> = texts.iter().map(|text| item(text, "店", 0, 2)).collect();
    wanted.sort();
    assert_eq!(sorted(&database), wanted);
    assert_eq!(rows(&open(&database), "SELECT count(*) FROM ngram WHERE context<>'' AND userscore<>0"), ["0"]);
}

/// The host gets an error for a text that the file cannot keep. Nothing changes.
#[test]
fn a_text_that_the_file_cannot_keep_is_an_error() {
    let (_folder, database) = empty();
    let argument = Code::Argument as i32;
    let half = Utf8 { data: [0x61u8, 0xed, 0xa0, 0x80].as_ptr(), size: 4 };
    for bad in [Utf8::view("a\0b"), Utf8::view("\u{feff}a"), Utf8::view("\u{fffe}a"), Utf8::view(""), half] {
        for (first, second) in [(bad, Utf8::view("店")), (Utf8::view("天"), bad)] {
            let mut batch = std::ptr::null_mut();
            unsafe {
                assert_eq!(crate::learn_ffi::lime_learn_batch(Utf8::view(&database), 1, &mut batch), OK);
                assert_eq!(crate::learn_ffi::lime_learn_pair(batch, first, second).code, argument);
                assert_eq!(crate::learn_ffi::lime_learn_apply(Utf8::view(&database), batch, 0), OK);
                crate::learn_ffi::lime_learn_free(batch);
                assert_eq!(lime_pair_allow(Utf8::view(&database), first, second, ADDED, ANY).code, argument);
                assert_eq!(lime_pair_remove(Utf8::view(&database), first, second, 0, ANY).code, argument);
            }
        }
    }
    assert_eq!(all(&database), []);
}

/// The number of calls that one exchange needs
fn calls(mut call: impl FnMut(&mut i32) -> FileResult) -> usize {
    let mut more = 1;
    let mut number = 0;
    while more != 0 {
        assert_eq!(call(&mut more), OK);
        number += 1;
    }
    number
}

fn send(keyboard: &str, app: &str) -> usize {
    calls(|more| unsafe { lime_learn_transfer(Utf8::view(keyboard), Utf8::view(app), more) })
}

fn receive(folder: &Fixture, app: &str, keyboard: &str) -> usize {
    let copy = folder.path("snapshot.db");
    let _ = std::fs::remove_file(&copy);
    crate::common::run(&open(app), &format!("VACUUM INTO '{copy}'")).unwrap();
    calls(|more| unsafe { lime_learn_take(Utf8::view(&copy), Utf8::view(keyboard), more) })
}

/// The keyboard of iOS and the app exchange each text whole, in several parts if there are many long ones. One text is longer than a part.
#[test]
fn the_exchange_takes_long_texts_in_parts() {
    let (folder, app) = empty();
    let keyboard = folder.path("keyboard.db");
    std::fs::copy(&app, &keyboard).unwrap();
    let long = |i: usize| format!("@{i}\n{}a", "長".repeat(4_995));
    let mut mine: Vec<String> = (0..130).map(long).chain(texts()).collect();
    mine.push("!巨\t".repeat(crate::pairs::PART / 3 + 1) + "a");
    let word = |text: &&String| !["~", "-", "\t", "\r\n", "\u{85}"].contains(&&text[..]);
    let used: Vec<_> = mine.iter().filter(word).collect();
    let mut batch = std::ptr::null_mut();
    let learn = |batch, first: &str, second: &str| unsafe { crate::learn_ffi::lime_learn_pair(batch, Utf8::view(first), Utf8::view(second)) };
    unsafe {
        assert_eq!(crate::learn_ffi::lime_learn_batch(Utf8::view(&keyboard), 1, &mut batch), OK);
        for text in &used {
            assert_eq!((learn(batch, "天氣", text), learn(batch, text, "店")), (OK, OK));
        }
        assert_eq!(crate::learn_ffi::lime_learn_apply(Utf8::view(&keyboard), batch, 1), OK);
        crate::learn_ffi::lime_learn_free(batch);
    }
    let texts = |database: &str| all(database).into_iter().map(|one| (one.0, one.1, one.2)).collect::<Vec<_>>();
    let wanted = texts(&keyboard);
    assert_eq!(wanted.len(), 2 * used.len());
    assert!(send(&keyboard, &app) > 2);
    assert_eq!(texts(&app), wanted);
    assert!(receive(&folder, &app, &keyboard) > 2);
    assert_eq!((texts(&keyboard), rows(&open(&keyboard), "SELECT count(*) FROM learn_waiting")), (wanted.clone(), vec!["0".into()]));

    // The user deletes some pairs in the app, and others in the keyboard. Each side gets the decisions of the other one.
    for text in &used[..70] {
        assert_eq!(remove(&app, "天氣", text, APP), OK);
        assert_eq!(remove(&keyboard, text, "店", KEYBOARD), OK);
    }
    // A text without a use, only in a decision
    let huge = "巨".repeat(crate::pairs::PART + 5) + "b";
    assert_eq!(allow(&app, "天氣", &huge, APP | ADDED), OK);
    assert_eq!(allow(&keyboard, &huge, "店", KEYBOARD | ADDED), OK);
    assert!(send(&keyboard, &app) > 1);
    assert!(receive(&folder, &app, &keyboard) > 1);
    assert_eq!(all(&app), all(&keyboard));
    let count = |state: i32| all(&app).iter().filter(|one| one.3 == state).count();
    assert_eq!((count(2), count(1), all(&app).len()), (140, 2, wanted.len() + 2));
    for file in [&app, &keyboard] {
        assert_eq!((after(file, &huge), after(file, "天氣").len()), (vec!["店".to_string()], used.len() - 70 + 1));
    }
}

/// The texts of a table have the contexts from `@#table/` to `@#table0`. No pair has such a context.
#[test]
fn a_cleared_table_keeps_each_pair() {
    let (_folder, database) = empty();
    let db = open(&database);
    crate::common::run(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#cj/ab','明',NULL,2,NULL),('@#cj/abc','天',NULL,1,NULL),('@#cj5/a','日',NULL,1,NULL)").unwrap();
    for (first, second) in [("@#cj/ab", "店"), ("@#cj/", "店"), ("@#cj0", "店"), ("天氣", "@#cj/ab"), ("#cj/ab", "店")] {
        learn_pair(&database, first, second, false);
    }
    let pairs = all(&database);
    assert_eq!(pairs.len(), 5);
    assert_eq!(unsafe { lime_learning_forget_table(Utf8::view(&database), Utf8::view("cj")) }, OK);
    assert_eq!(all(&database), pairs);
    assert_eq!(rows(&db, "SELECT context,word FROM ngram WHERE context GLOB '@#*'"), ["@#cj5/a|日"]);
    assert_eq!(after(&database, "@#cj/ab"), ["店"]);
}

/// The list of the phrases and the marks take no pair, also if its text has the form of a key.
#[test]
fn a_pair_is_no_phrase_of_the_user() {
    let (_folder, database) = empty();
    let phrases = |database: &str| {
        unsafe extern "C" fn count(context: *mut c_void, _: Utf8, _: i32, _: *const crate::phrases_ffi::Unit, _: usize) {
            unsafe { *context.cast::<usize>() += 1 };
        }
        let mut number = 0usize;
        assert_eq!(unsafe { crate::phrases_ffi::lime_phrase_list(Utf8::view(database), Some(count), (&raw mut number).cast()) }, OK);
        number
    };
    for (first, second) in [("@wu0 fu4", "天氣"), ("天", "@>氣"), ("@", "天氣")] {
        assert_eq!(allow(&database, first, second, ADDED), OK);
        learn_pair(&database, first, second, false);
    }
    assert_eq!(phrases(&database), 0);
    let marks = "SELECT count(*) FROM ngram WHERE customorder IS NOT NULL";
    assert_eq!(rows(&open(&database), marks), ["0"]);
    // The phrase 天氣 is a decision of its own, and clearing the pairs keeps it.
    crate::common::run(&open(&database), "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@wu0 fu4','天氣',NULL,0,-1)").unwrap();
    assert_eq!((phrases(&database), all(&database).len()), (1, 3));
    assert_eq!(clear(&database, 0), OK);
    assert_eq!((phrases(&database), all(&database).len()), (1, 0));
}
