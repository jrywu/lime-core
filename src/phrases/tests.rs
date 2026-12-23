use super::*;
use crate::common::ANY_GENERATION;
use crate::fixture::{Fixture, open, rows};

fn units(text: &[(&str, &str)]) -> Vec<(String, String)> {
    text.iter().map(|(key, ch)| (key.to_string(), ch.to_string())).collect()
}

fn phrase(method: Method, text: &[(&str, &str)]) -> Option<(String, String)> {
    let found = Phrase::new(method, &units(text))?;
    Some((String::from_utf16(&found.context).unwrap(), String::from_utf16(&found.word).unwrap()))
}

fn weather() -> Phrase {
    Phrase::new(Method::Phonetic, &units(&[("wu0", "天"), ("fu4", "氣")])).unwrap()
}

fn change(db: &mut Connection, phrase: &Phrase, change: Change) -> State {
    phrase.change(db, change, 0, ANY_GENERATION).unwrap()
}

#[test]
fn units_become_one_context_and_one_word() {
    let two = [("AB", "天"), ("c;", "氣")];
    for (method, context) in [
        (Method::Phonetic, "@ab c;"),
        (Method::Dayi, "@#d/ab #d/c;"),
        (Method::Array, "@#a/ab #a/c;"),
        (Method::DayiTwoKey, "@#e/ab #e/c;"),
        (Method::Other, "@#g/ab #g/c;"),
    ] {
        assert_eq!(phrase(method, &two), Some((context.into(), "天氣".into())));
        assert_eq!(Method::from_number(method as i32), Some(method));
    }
    // The keys of a stored phrase stay.
    let stored = [("#d/ab", "天"), ("#a/c", "氣")];
    assert_eq!(phrase(Method::Dayi, &stored), Some(("@#d/ab #a/c".into(), "天氣".into())));
    assert_eq!(phrase(Method::Phonetic, &stored), phrase(Method::Dayi, &stored));
    // A character outside the first plane is one character.
    assert!(phrase(Method::Dayi, &[("a", "𠀀"), ("b", "㐀")]).is_some());
    for (key, ch) in [("", "天"), ("a b", "天"), ("a\t", "天"), ("a", ""), ("a", "天氣"), ("a", "，"), ("a", "x"), ("a", "ㄅ")] {
        assert_eq!(phrase(Method::Dayi, &[("a", "天"), (key, ch)]), None, "{key} {ch}");
    }
    for (count, good) in [(0, false), (1, false), (2, true), (8, true), (9, false)] {
        assert_eq!(phrase(Method::Dayi, &vec![("a", "天"); count]).is_some(), good, "{count}");
    }
    assert_eq!((Method::from_number(-1), Method::from_number(5)), (None, None));
}

#[cfg(windows)]
#[test]
fn the_graph_uses_the_same_characters() {
    for ch in (0..=0x10ffff).filter_map(char::from_u32) {
        let mut buffer = [0; 2];
        let text = ch.encode_utf16(&mut buffer);
        assert_eq!(ideograph(ch), crate::selection::tail(text, 1) == text, "{ch:?}");
    }
}

#[test]
fn undo_on_a_new_row_and_on_an_older_row() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    let before = rows(&db, "ngram");
    // A new row
    assert_eq!(change(&mut db, &weather(), Change::Add), State::None);
    assert_eq!(rows(&db, "SELECT * FROM ngram WHERE word='天氣' AND context<>''"), ["@wu0 fu4|天氣|~|0|-1"]);
    assert_eq!(weather().state(&mut db), Ok(State::Added));
    assert_eq!(change(&mut db, &weather(), Change::Add), State::Added);
    assert_eq!(change(&mut db, &weather(), Change::Remove), State::Added);
    assert_eq!(rows(&db, "ngram"), before);
    assert_eq!(change(&mut db, &weather(), Change::Remove), State::None);
    // An older row with a supplied score, with learning, or with both
    for (base, uses) in [("-2.5", 0), ("NULL", 3), ("-2.5", 3)] {
        crate::common::run(&db, &format!("INSERT INTO ngram VALUES('@wu0 fu4','天氣',{base},{uses},NULL)")).unwrap();
        let before = rows(&db, "ngram");
        assert_eq!(weather().state(&mut db), Ok(State::None));
        assert_eq!(change(&mut db, &weather(), Change::Add), State::None);
        assert_eq!(rows(&db, "SELECT count(*) FROM ngram WHERE customorder=-1"), ["1"]);
        assert_eq!(change(&mut db, &weather(), Change::Remove), State::Added);
        assert_eq!(rows(&db, "ngram"), before);
        db.execute(c"DELETE FROM ngram WHERE context='@wu0 fu4'", &[]).unwrap();
    }
    // The user used the phrase after the add. The learning stays.
    change(&mut db, &weather(), Change::Add);
    db.execute(c"UPDATE ngram SET userscore=4 WHERE context='@wu0 fu4'", &[]).unwrap();
    assert_eq!(change(&mut db, &weather(), Change::Remove), State::Added);
    assert_eq!(rows(&db, "SELECT * FROM ngram WHERE context='@wu0 fu4'"), ["@wu0 fu4|天氣|~|4|~"]);
}

#[test]
fn rows_of_trial_versions_are_added_phrases() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    db.execute(c"INSERT INTO ngram VALUES('@#d/ab #d/c','天氣',NULL,2,1),('@#e/ab #e/c','甲乙',NULL,0,1),('@wu0 fu4','天氣',-1,0,1),
        ('','句子',NULL,0,1),('@x y','三個字',NULL,0,1),('@one','字',NULL,5,NULL),('@a b','學習',NULL,5,NULL),('@c d','未知',NULL,0,-2)", &[]).unwrap();
    let found = list(&mut db).unwrap();
    let wanted = [
        (Method::DayiTwoKey, [("#e/ab", "甲"), ("#e/c", "乙")]),
        (Method::Dayi, [("#d/ab", "天"), ("#d/c", "氣")]),
        (Method::Phonetic, [("wu0", "天"), ("fu4", "氣")]),
    ];
    let mut found: Vec<_> = found.iter().map(|p| (p.method, p.units.clone())).collect();
    let mut wanted: Vec<_> = wanted.iter().map(|(method, text)| (*method, units(text))).collect();
    found.sort_by_key(|p| p.1.clone());
    wanted.sort_by_key(|p| p.1.clone());
    assert_eq!(found, wanted);
    // Each function accepts the units of the list.
    for (method, units) in &found {
        let phrase = Phrase::new(*method, units).unwrap();
        assert_eq!(phrase.state(&mut db), Ok(State::Added));
        assert_eq!(change(&mut db, &phrase, Change::Remove), State::Added);
        assert_eq!(phrase.state(&mut db), Ok(State::None));
    }
    assert_eq!(list(&mut db).unwrap(), []);
    let left = "SELECT context,word,userscore FROM ngram WHERE context IN('@#d/ab #d/c','@#e/ab #e/c','@wu0 fu4') ORDER BY 1";
    assert_eq!(rows(&db, left), ["@#d/ab #d/c|天氣|2", "@wu0 fu4|天氣|0"]);
    assert_eq!(rows(&db, "SELECT customorder FROM ngram WHERE word='句子'"), ["1"]);
}

#[test]
fn a_different_generation_and_a_read_only_file_refuse_a_change() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut db = open(&path);
    db.execute(c"INSERT INTO metadata VALUES('generation','7')", &[]).unwrap();
    assert_eq!(weather().change(&mut db, Change::Add, 0, 7), Ok(State::None));
    for step in [Change::Add, Change::Remove] {
        assert_eq!(weather().change(&mut db, step, 0, 6), Err(crate::common::OUTDATED));
        let mut reader = Connection::open(&path, true).unwrap();
        assert_eq!(weather().change(&mut reader, step, 0, 7).map_err(|e| e & 255), Err(8));
        assert_eq!(weather().state(&mut reader), Ok(State::Added));
    }
}

#[test]
fn one_counted_use_and_its_undo() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    let text = "SELECT * FROM ngram WHERE context='' AND word='天氣'";
    for (row, counted) in [
        ("", "|天氣|~|1|~"), ("'','天氣',-2.75,0,NULL", "|天氣|-2.75|1|~"), ("'','天氣',NULL,4,NULL", "|天氣|~|5|~"),
        ("'','天氣',NULL,0,3", "|天氣|~|1|3"),
    ] {
        db.execute(c"DELETE FROM ngram WHERE word='天氣'", &[]).unwrap();
        if !row.is_empty() {
            crate::common::run(&db, &format!("INSERT INTO ngram VALUES({row})")).unwrap();
        }
        let before = rows(&db, "ngram");
        assert_eq!(weather().change(&mut db, Change::Add, COUNT_USE, ANY_GENERATION), Ok(State::None));
        assert_eq!(rows(&db, text), [counted]);
        // A second add does not count a second use.
        assert_eq!(weather().change(&mut db, Change::Add, COUNT_USE, ANY_GENERATION), Ok(State::Added));
        assert_eq!(rows(&db, text), [counted]);
        assert_eq!(weather().change(&mut db, Change::Remove, COUNT_USE, ANY_GENERATION), Ok(State::Added));
        assert_eq!(rows(&db, "ngram"), before);
        // A second undo does nothing.
        assert_eq!(weather().change(&mut db, Change::Remove, COUNT_USE, ANY_GENERATION), Ok(State::None));
        assert_eq!(rows(&db, "ngram"), before);
    }
    assert_eq!(weather().change(&mut db, Change::Add, 2, ANY_GENERATION), Err(MISUSE));
}
