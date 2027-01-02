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
fn a_text_without_a_word_counts_nothing() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    for (before, word) in [
        ("", "天"), ("天", ""), ("天", "，"), ("，", "天"), ("天", "……"), ("天", "!?"), ("天", " "), ("天", "\u{3000}、"), ("天", "\n"),
        ("\t", "天"), ("天", "-"),
    ] {
        assert_eq!(model.typed_next(&wide(before), &wide(word), ANY_GENERATION), Ok(false), "{before} {word}");
        // The host knows the last commit, and the result is the same.
        assert_eq!(model.picked_next(&wide(before), 1, &wide(word), 0, ANY_GENERATION), Ok(false), "{before} {word}");
    }
    // The host does not know the last commit, so the text can be one that the user typed letter by letter.
    for before in ["天1", "a", "my secret", "天氣OK", "😀"] {
        assert_eq!(model.typed_next(&wide(before), &wide("店"), ANY_GENERATION), Ok(false), "{before}");
        assert_eq!(model.picked_next(&wide(before), 0, &wide("店"), 0, ANY_GENERATION), Ok(false), "{before}");
        assert_eq!(model.picked_next(&wide(before), 99, &wide("店"), 0, ANY_GENERATION), Ok(false), "{before}");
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

/// The user picks texts from the lists of the input methods, one after the other. Each one counts after the one before it, whatever its
/// characters are, and then it has its place in the list. Only punctuation starts and ends no pair.
#[test]
fn each_picked_text_counts_after_the_last_commit() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    let mut text = String::new();
    let mut last = 0;
    for (word, counted) in [
        ("天氣", false), ("OK", true), ("店", true), ("😀", true), ("👨‍👩‍👧", true), ("1234", true), ("卡拉", true), ("OK", true), ("好", true),
        ("，", false), ("3C", false), ("3C店", true), ("家", true),
    ] {
        assert_eq!(model.picked_next(&wide(&text), last, &wide(word), 0, ANY_GENERATION), Ok(counted), "{text} {word}");
        text += word;
        last = word.chars().count();
    }
    let mut wanted = [
        "@>氣|OK|1", "@>天氣|OK|1", "@>OK|店|1", "@>店|😀|1", "@>😀|👨‍👩‍👧|1", "@>👨‍👩‍👧|1234|1", "@>1234|卡拉|1", "@>拉|OK|1",
        "@>卡拉|OK|1", "@>OK|好|1", "@>3C|3C店|1", "@>店|家|1",
    ].map(String::from).to_vec();
    let mut found = rows(&open(&path), LEARNED);
    wanted.sort();
    found.sort();
    assert_eq!(found, wanted);

    let list = |model: &mut Model, text: &str, last| -> Vec<String> {
        model.next(&wide(text), last, &[], 10).unwrap().iter().map(|one| String::from_utf16(&one.text).unwrap()).collect()
    };
    assert_eq!(list(&mut model, "今天天氣", 2), ["OK"]);
    assert_eq!(list(&mut model, "去卡拉", 2), ["OK"]);
    assert_eq!(list(&mut model, "天氣OK", 2), ["好", "店"]);
    assert_eq!(list(&mut model, "好😀", 1), ["👨‍👩‍👧"]);
    assert_eq!(list(&mut model, "好👨‍👩‍👧", 5), ["1234"]);
    // 店 has a pair of its own, also at the end of 3C店.
    assert_eq!(list(&mut model, "去3C店", 3), ["家", "😀"]);
    assert_eq!(list(&mut model, "，", 1), [""; 0]);
}

/// A sign such as % or ° is a text as each other one. Only punctuation and spaces are no word.
#[test]
fn a_picked_sign_counts_and_punctuation_does_not() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    let signs = [
        "%", "％", "‰", "＋", "－１", "=", "＝", "±", "°", "℃", "※", "→", "★", "×", "㈱", "©", "®", "§", "¶", "•", "†", "′", "″", "$", "＄", "￥", "¥", "£", "¢",
        "€", "NT$", "#", "＃", "&", "＆", "＊", "＠", "/", "／", "＼", "<", ">", "＜", "＞", "|", "｜", "^", "^_^", "`", "〒", "〓", "〃", "﹪", "﹢", "﹟", "%。",
    ];
    for sign in signs {
        let last = sign.chars().count();
        assert_eq!(model.picked_next(&wide("天氣"), 2, &wide(sign), 0, ANY_GENERATION), Ok(true), "{sign}");
        assert_eq!(model.picked_next(&wide(sign), last, &wide("店"), 0, ANY_GENERATION), Ok(true), "{sign}");
        let list = model.next(&wide(&format!("好{sign}")), last, &[], 10).unwrap();
        assert_eq!(list.iter().map(|one| String::from_utf16(&one.text).unwrap()).collect::<Vec<_>>(), ["店"], "{sign}");
    }
    let list = model.next(&wide("天氣"), 2, &[], 100).unwrap();
    let mut found: Vec<_> = list.iter().map(|one| String::from_utf16(&one.text).unwrap()).collect();
    found.sort();
    let mut wanted = signs.map(String::from).to_vec();
    wanted.sort();
    assert_eq!(found, wanted);

    let marks = "，。、；：？！…‥—–‧·・．「」『』（）〔〕【】《》〈〉｛｝［］〝〞“”‘’«»‹›¿¡﹏＿～〜,.;:?!\"'()[]{}_︰﹐﹔﹙﹚｡､｢｣‼⁉";
    for mark in marks.chars().map(String::from).chain(["……", "——", "：）", "。　", "\u{3000}", "\u{a0}", "\u{200b}"].map(String::from)) {
        assert_eq!(model.picked_next(&wide("天氣"), 2, &wide(&mark), 0, ANY_GENERATION), Ok(false), "{mark}");
        assert_eq!(model.picked_next(&wide(&mark), mark.chars().count(), &wide("店"), 0, ANY_GENERATION), Ok(false), "{mark}");
    }
    // A sign that starts the internal rows of `ngram` changes nothing. ~ and - alone are punctuation.
    for text in ["~", "-"] {
        assert_eq!(model.picked_next(&wide("天氣"), 2, &wide(text), 0, ANY_GENERATION), Ok(false), "{text}");
        assert_eq!(model.picked_next(&wide(text), 1, &wide("店"), 0, ANY_GENERATION), Ok(false), "{text}");
    }
    for text in ["@", "*", "+", "+1", "@a", "!#e/", "^^", "$$", "^#a"] {
        assert_eq!(model.picked_next(&wide("天氣"), 2, &wide(text), 0, ANY_GENERATION), Ok(true), "{text}");
        assert_eq!(model.picked_next(&wide(text), text.chars().count(), &wide("店"), 0, ANY_GENERATION), Ok(true), "{text}");
    }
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
    assert!(pick(&mut model, "中", 1, "@華", FOLLOWING));
    assert!(pick(&mut model, "@a", 2, "華", FOLLOWING));
    // The list does not give such results.
    assert!(!pick(&mut model, "中", 2, "華", FOLLOWING));
    assert!(!pick(&mut model, "", 0, "華", FOLLOWING));
    assert_eq!(rows(&open(&path), LEARNED), ["|中華民國|1", "3C|產品|1", "@>@a|華|1", "中|@>@華|1", "中華|電信|1", "華|山|1"]);
}

#[test]
fn a_text_that_the_user_removed_counts_nothing() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let db = open(&path);
    db.execute(c"CREATE TABLE pair_decision(first TEXT, second TEXT, removed INTEGER, time INTEGER, PRIMARY KEY(first,second)) WITHOUT ROWID", &[]).unwrap();
    db.execute(c"INSERT INTO pair_decision VALUES('台','獨',1,5),('台','灣',0,5),('台','OK',1,5),('OK','店',1,5),('OK','😀',0,5)", &[]).unwrap();
    db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@ab','天空',NULL,0,-2)", &[]).unwrap();
    let mut model = Model::open(&path, "", false, false).unwrap();
    assert_eq!(model.typed_next(&wide("台"), &wide("獨"), ANY_GENERATION), Ok(false));
    assert_eq!(model.picked_next(&wide("台"), 1, &wide("獨"), FOLLOWING, ANY_GENERATION), Ok(false));
    assert_eq!(model.picked_next(&wide("台"), 1, &wide("獨"), COMPLETION, ANY_GENERATION), Ok(false));
    assert_eq!(model.picked_next(&wide("天"), 1, &wide("空"), COMPLETION, ANY_GENERATION), Ok(false));
    assert_eq!(model.typed_next(&wide("台"), &wide("OK"), ANY_GENERATION), Ok(false));
    assert_eq!(model.picked_next(&wide("台OK"), 2, &wide("店"), 0, ANY_GENERATION), Ok(false));
    assert_eq!(rows(&db, LEARNED), [""; 0]);
    let list = |model: &mut Model, text: &str, last| -> Vec<String> {
        model.next(&wide(text), last, &[], 10).unwrap().iter().map(|one| String::from_utf16(&one.text).unwrap()).collect()
    };
    assert_eq!((list(&mut model, "台", 1), list(&mut model, "台OK", 2)), (vec!["灣".into()], vec!["😀".into()]));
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
