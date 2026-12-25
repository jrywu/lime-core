//! The learning of the next words for DIME, with its functions of the model
use crate::fixture::{Fixture, open, rows};
use crate::model::{ANY_GENERATION, Model, OUTDATED};
use crate::next::{COMPLETION, FOLLOWING};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

const LEARNED: &str = "SELECT context,word,userscore FROM ngram WHERE userscore<>0 ORDER BY context,word";

#[test]
fn a_typed_text_counts_after_the_last_character_only_for_the_next_words() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    for (before, word) in [("我在台", "灣"), ("台", "灣"), ("台", "北"), ("𠀀", "中華民國")] {
        assert_eq!(model.typed_next(&wide(before), &wide(word), ANY_GENERATION), Ok(true), "{before} {word}");
    }
    // A second text after the same one takes no use from the first text, as a correction with keys does.
    assert_eq!(rows(&open(&path), LEARNED), ["@>台|北|1", "@>台|灣|2", "@>在台|灣|1", "@>𠀀|中華民國|1"]);
    // 智慧選字 reads the word and the pair, and it finds no use.
    assert_eq!(model.lookup(&wide("台"), &wide("灣")).unwrap().uses, 0);
    assert_eq!(model.lookup(&[], &wide("台灣")).unwrap().uses, 0);
}

#[test]
fn a_typed_text_needs_a_chinese_character() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    let long = "字".repeat(65);
    for (before, word) in [
        ("", "天"), ("天", ""), ("天", "，"), ("，", "天"), ("天1", "天"), ("天", "1"), ("天", "abc"), ("a", "b"), ("天", "😀"), ("天", "ㄅ"),
        ("天", "天\n"), ("天", "2025"), ("天", " "), ("天\n", "天"), ("天", "@天"), ("天", &long),
    ] {
        assert_eq!(model.typed_next(&wide(before), &wide(word), ANY_GENERATION), Ok(false), "{before} {word}");
    }
    assert_eq!(model.typed_next(&[0x5929, 0xd840], &wide("天"), ANY_GENERATION), Ok(false));
    assert_eq!(rows(&open(&path), LEARNED), [""; 0]);
}

/// The user selected the word from a list of an input method, so it counts and then has its place in the list.
#[test]
fn a_selected_word_with_letters_and_digits_counts() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    for (before, word) in [("我去", "3C店"), ("去唱", "卡拉OK"), ("3C店", "家")] {
        assert_eq!(model.typed_next(&wide(before), &wide(word), ANY_GENERATION), Ok(true), "{before} {word}");
    }
    assert_eq!(rows(&open(&path), LEARNED), ["@>去|3C店|1", "@>去唱|卡拉OK|1", "@>唱|卡拉OK|1", "@>店|家|1", "@>我去|3C店|1"]);
    let list = model.next(&wide("我去"), 1, &[], 10).unwrap();
    assert_eq!(list.iter().map(|one| String::from_utf16(&one.text).unwrap()).collect::<Vec<_>>(), ["3C店"]);
}

#[test]
fn a_pick_counts_as_a_word_or_as_a_pair() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    let pick = |model: &mut Model, before: &str, characters, word: &str, kind| {
        model.picked_next(&wide(before), characters, &wide(word), kind, ANY_GENERATION).unwrap()
    };
    assert!(pick(&mut model, "我在中華", 2, "民國", COMPLETION));
    assert!(pick(&mut model, "我在中華", 2, "電信", FOLLOWING));
    assert!(pick(&mut model, "我在中華", 1, "山", COMPLETION | FOLLOWING));
    // A pair of the user can have another text.
    assert!(pick(&mut model, "3C", 2, "產品", FOLLOWING));
    // The list does not give such results.
    assert!(!pick(&mut model, "中", 2, "華", FOLLOWING));
    assert!(!pick(&mut model, "中", 1, "華", 0));
    assert!(!pick(&mut model, "中", 1, "@華", FOLLOWING));
    assert!(!pick(&mut model, "@a", 2, "華", FOLLOWING));
    assert!(!pick(&mut model, "", 0, "華", FOLLOWING));
    assert_eq!(rows(&open(&path), LEARNED), ["|中華民國|1", "3C|產品|1", "中華|電信|1", "華|山|1"]);
}

#[test]
fn a_text_that_the_user_removed_counts_nothing() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let db = open(&path);
    db.execute(c"CREATE TABLE pair_decision(first TEXT, second TEXT, removed INTEGER, time INTEGER, PRIMARY KEY(first,second)) WITHOUT ROWID", &[]).unwrap();
    db.execute(c"INSERT INTO pair_decision VALUES('台','獨',1,5),('台','灣',0,5)", &[]).unwrap();
    db.execute(c"INSERT INTO ngram VALUES('@ab','天空',NULL,0,-2)", &[]).unwrap();
    let mut model = Model::open(&path, "", false, false).unwrap();
    assert_eq!(model.typed_next(&wide("台"), &wide("獨"), ANY_GENERATION), Ok(false));
    assert_eq!(model.picked_next(&wide("台"), 1, &wide("獨"), FOLLOWING, ANY_GENERATION), Ok(false));
    assert_eq!(model.picked_next(&wide("台"), 1, &wide("獨"), COMPLETION, ANY_GENERATION), Ok(false));
    assert_eq!(model.picked_next(&wide("天"), 1, &wide("空"), COMPLETION, ANY_GENERATION), Ok(false));
    assert_eq!(model.typed_next(&wide("台"), &wide("灣"), ANY_GENERATION), Ok(true));
    assert_eq!(rows(&db, LEARNED), ["@>台|灣|1"]);
}

#[test]
fn learning_needs_a_writable_file_of_the_same_generation() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    assert_eq!(model.typed_next(&wide("台"), &wide("灣"), 5), Err(OUTDATED));
    assert_eq!(model.picked_next(&wide("台"), 1, &wide("灣"), FOLLOWING, 5), Err(OUTDATED));
    let mut reader = Model::open(&path, "", true, false).unwrap();
    assert_eq!(reader.typed_next(&wide("台"), &wide("灣"), ANY_GENERATION), Err(8));
    assert_eq!(rows(&open(&path), LEARNED), [""; 0]);
}
