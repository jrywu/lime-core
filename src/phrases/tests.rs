use super::*;
use crate::common::ANY_GENERATION;
use crate::fixture::{Fixture, open, rows};

fn units(text: &[(&str, &str)]) -> Vec<(String, String)> {
    text.iter().map(|(key, ch)| (key.to_string(), ch.to_string())).collect()
}

fn phrase(method: Method, text: &[(&str, &str)]) -> Option<(String, String)> {
    let found = Phrase::new(method, &units(text))?;
    Some((String::from_utf16(&found.contexts[0]).unwrap(), String::from_utf16(&found.word).unwrap()))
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
        (Method::Cangjie, "@#c/ab #c/c;"),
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
    for (key, ch) in [("", "天"), ("a b", "天"), ("a\t", "天"), ("a", ""), ("a", "天氣"), ("#d/", "天"), ("#e/", "天"), ("a", "\n"), ("a b", "x")] {
        assert_eq!(phrase(Method::Dayi, &[("a", "天"), (key, ch)]), None, "{key} {ch}");
    }
    // Another character needs no key, but the phrase needs a Chinese one.
    for (key, ch) in [("a", "，"), ("a", "x"), ("", "x"), ("#d/", "x"), ("a", "ㄅ"), ("a", "〇")] {
        assert!(phrase(Method::Dayi, &[("a", "天"), (key, ch)]).is_some(), "{key} {ch}");
    }
    assert_eq!((phrase(Method::Dayi, &[("a", "x"), ("a", "y")]), phrase(Method::Dayi, &[("a", "@"), ("a", "天")])), (None, None));
    for (count, good) in [(0, false), (1, false), (2, true), (8, true), (9, false)] {
        assert_eq!(phrase(Method::Dayi, &vec![("a", "天"); count]).is_some(), good, "{count}");
    }
    assert_eq!((Method::from_number(-1), Method::from_number(6)), (None, None));
}

#[test]
fn the_graph_uses_the_same_characters() {
    for ch in (0..=0x10ffff).filter_map(char::from_u32) {
        let mut buffer = [0; 2];
        let text = ch.encode_utf16(&mut buffer);
        assert_eq!(crate::chinese::is(ch as u32), crate::selection::tail(text, 1) == text, "{ch:?}");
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
        crate::common::run(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@wu0 fu4','天氣',{base},{uses},NULL)")).unwrap();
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
    db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#d/ab #d/c','天氣',NULL,2,1),('@#e/ab #e/c','甲乙',NULL,0,1),('@wu0 fu4','天氣',-1,0,1),
        ('','句子',NULL,0,1),('@one','字',NULL,5,NULL),('@a b','學習',NULL,5,NULL),('@c d','未知',NULL,0,-2)", &[]).unwrap();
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

/// `lime_model_add` of earlier versions has no check, so the file can have each of these rows.
#[test]
fn state_and_remove_accept_each_listed_phrase() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    let before = rows(&db, "ngram");
    let nine = ("@a b c d e f g h i", "一二三四五六七八九");
    let stored = [
        ("@a b", "一二"), ("@a b", "二〇"), ("@#e/a #e/, #e/b", "你，好"), ("@a", "一"), ("@#d/a", "，"), ("@#g/A #g/b", "大小"),
        ("@x y", "三個字"), ("@#d/ #d/b", "空鍵"), ("@", "無"), ("@a  b", "雙空格"), ("@g #d/a", "混合"), nine,
    ];
    let long = (format!("@{}", ["k"; 70].join(" ")), "長".repeat(70));
    let stored: Vec<_> = stored.into_iter().chain([(long.0.as_str(), long.1.as_str())]).collect();
    for mark in [-1, -3, 1] {
        for (context, word) in &stored {
            crate::common::run(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',NULL,0,{mark})")).unwrap();
        }
        let found = list(&mut db).unwrap();
        assert_eq!(found.len(), stored.len());
        for (i, listed) in found.iter().enumerate() {
            assert!(listed.units.len() <= UNITS);
            let phrase = Phrase::stored(listed.method, &listed.units).unwrap();
            assert_eq!(phrase.state(&mut db), Ok(State::Added), "{listed:?}");
            assert_eq!(change(&mut db, &phrase, Change::Remove), State::Added);
            assert_eq!(phrase.state(&mut db), Ok(State::None));
            assert_eq!(list(&mut db).unwrap().len(), found.len() - i - 1);
        }
        assert_eq!(rows(&db, "ngram"), before);
    }
    // The units of the host have no prefix, and a wrong method finds no row.
    change(&mut db, &Phrase::new(Method::Dayi, &units(&[("A", "天"), ("b", "氣")])).unwrap(), Change::Add);
    let same = units(&[("A", "天"), ("b", "氣")]);
    assert_eq!(Phrase::stored(Method::Dayi, &same).unwrap().state(&mut db), Ok(State::Added));
    assert_eq!(Phrase::stored(Method::Phonetic, &same).unwrap().state(&mut db), Ok(State::None));
    assert_eq!((Phrase::stored(Method::Dayi, &[]), Phrase::stored(Method::Dayi, &units(&[("a", "")]))), (None, None));
}

/// 倉頡 has its own prefix. The other tables keep `#g/`, and no method finds the phrase of another one.
#[test]
fn a_phrase_of_cangjie_does_not_mix_with_other_tables() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    let keys = units(&[("AB", "明"), ("a", "日")]);
    let make = |method| Phrase::new(method, &keys).unwrap();
    let methods = [Method::Phonetic, Method::Dayi, Method::Array, Method::DayiTwoKey, Method::Other];
    assert_eq!(change(&mut db, &make(Method::Cangjie), Change::Add), State::None);
    assert_eq!(rows(&db, "SELECT context,word FROM ngram WHERE word='明日'"), ["@#c/ab #c/a|明日"]);
    assert_eq!(make(Method::Cangjie).state(&mut db), Ok(State::Added));
    for method in methods {
        assert_eq!(make(method).state(&mut db), Ok(State::None), "{method:?}");
        assert_eq!(change(&mut db, &make(method), Change::Remove), State::None);
    }
    assert_eq!(change(&mut db, &make(Method::Other), Change::Add), State::None);
    let found: Vec<_> = list(&mut db).unwrap().into_iter().map(|p| (p.method, p.units)).collect();
    let listed = |method, prefix: &str| {
        (method, units(&[(&format!("{prefix}ab"), "明"), (&format!("{prefix}a"), "日")]))
    };
    assert_eq!(found, [listed(Method::Cangjie, "#c/"), listed(Method::Other, "#g/")]);
    assert_eq!(change(&mut db, &make(Method::Cangjie), Change::Remove), State::Added);
    assert_eq!(rows(&db, "SELECT context FROM ngram WHERE word='明日'"), ["@#g/ab #g/a"]);
}

/// LIME can block a phrase with other keys than those of the add. The add takes the removal back, and nothing stays after an undo.
#[test]
fn an_add_takes_back_a_removal_with_other_keys() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#a/x #a/y','天氣',NULL,0,-2),('@#a/z','天氣',NULL,3,-2)", &[]).unwrap();
    assert_eq!(weather().state(&mut db), Ok(State::Blocked));
    assert_eq!(change(&mut db, &weather(), Change::Remove), State::Blocked);
    assert_eq!(rows(&db, "SELECT count(*) FROM ngram WHERE customorder=-2"), ["2"]);
    assert_eq!(change(&mut db, &weather(), Change::Add), State::Blocked);
    let all = "SELECT context,userscore,customorder FROM ngram WHERE word='天氣' AND context<>'' ORDER BY context";
    assert_eq!(rows(&db, all), ["@#a/z|3|~", "@wu0 fu4|0|-1"]);
    assert_eq!(rows(&db, "SELECT word,time>0 FROM phrase_time"), ["天氣|1"]);
    assert_eq!(change(&mut db, &weather(), Change::Remove), State::Added);
    assert_eq!(rows(&db, all), ["@#a/z|3|~"]);
    assert_eq!(rows(&db, "SELECT * FROM phrase_time").len(), 0);
}

/// A merge by version 0.5.0 can leave an addition and a removal of the same text with different keys. The phrase is removed.
#[test]
fn the_list_has_no_removed_phrase() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#a/x #a/y','天氣',NULL,0,-2),('@wu0 fu4','天氣',NULL,0,-1),('@a b','明日',NULL,0,-1)", &[]).unwrap();
    assert_eq!(weather().state(&mut db), Ok(State::Blocked));
    let listed: Vec<_> = list(&mut db).unwrap().into_iter().map(|phrase| phrase.units).collect();
    assert_eq!(listed, [[("a".to_string(), "明".to_string()), ("b".to_string(), "日".to_string())]]);
}

/// The host makes an undo only after the state None. Thus the undo does not delete a mark of a later version.
#[test]
fn a_mark_of_a_later_version_has_its_own_state() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    db.execute(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@wu0 fu4','天氣',NULL,0,-2)", &[]).unwrap();
    let row = "SELECT customorder FROM ngram WHERE context='@wu0 fu4'";
    assert_eq!(weather().state(&mut db), Ok(State::Blocked));
    assert_eq!(list(&mut db).unwrap(), []);
    assert_eq!(change(&mut db, &weather(), Change::Remove), State::Blocked);
    assert_eq!(rows(&db, row), ["-2"]);
    assert_eq!(change(&mut db, &weather(), Change::Add), State::Blocked);
    assert_eq!(rows(&db, row), ["-1"]);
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
            crate::common::run(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES({row})")).unwrap();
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

#[cfg(feature = "backup")]
#[test]
fn a_prefix_belongs_to_one_table() {
    let mut prefixes: Vec<_> = Table::all().map(Table::prefix).collect();
    for table in Table::all() {
        assert_eq!(Table::named(table.name()), Some(table));
        assert_eq!(Table::of(&format!("{}ab", table.prefix())), Some(table));
        assert_eq!(Table::of(&table.prefix()), Some(table));
    }
    prefixes.sort();
    prefixes.dedup();
    // The table array40 of the desktop is not in the list of LIME.
    assert_eq!(Table::named("array40").map(Table::prefix).as_deref(), Some("#array40/"));
    assert_eq!(prefixes.len(), TABLES.len() + 2);
    for name in ["", "cj6", "CJ5", "cj5 ", "#cj5/", "imtable1", "imtable11", "related", "keyboard", "other"] {
        assert_eq!(Table::named(name), None, "{name}");
    }
    // Only the prefix of the list is correct for these tables, and other prefixes are from a later version.
    for key in ["#cj/a", "#dayi/a", "#phonetic/a", "#custom/a", "#cj6/a", "#cj50/a", "#x/"] {
        assert_eq!(Table::of(key), None, "{key}");
    }
    for key in ["", "#", "#/", "#/a", "a#c/", "/", "cj5/a", "# /a", "#C/a"] {
        assert_eq!(Table::of(key).map(Table::name), Some("phonetic"), "{key}");
    }
}

/// The keys of the tables cj, cj4, and cj5 never mix, and DIME sees the own names of LIME as they are.
#[cfg(feature = "backup")]
#[test]
fn a_table_refuses_the_keys_of_another_table() {
    let make = |name: &str, key: &str| Phrase::new_in(Table::named(name).unwrap(), &units(&[(key, "明"), ("b", "日")]));
    let first = |name: &str, key: &str| make(name, key).map(|p| String::from_utf16(&p.contexts[0]).unwrap());
    let tables = [("cj", "#c/"), ("cj4", "#cj4/"), ("cj5", "#cj5/"), ("custom", "#g/"), ("phonetic", ""), ("dayi_two_key", "#e/")];
    for (name, prefix) in tables {
        assert_eq!(first(name, "A;"), Some(format!("@{prefix}a; {prefix}b")));
        for (other, start) in tables {
            let expected = (other == name || start.is_empty()).then(|| format!("@{prefix}a {prefix}b"));
            assert_eq!(first(name, &format!("{start}A")), expected, "{name} {other}");
            // Each function for a phrase in the file has the same rule.
            let keys = units(&[(&format!("{start}a"), "明"), (&format!("{start}b"), "日")]);
            let found = Phrase::stored_in(Table::named(name), &keys);
            assert_eq!(found.is_some(), other == name || start.is_empty(), "{name} {other}");
        }
        assert_eq!((make(name, &format!("{prefix}#later/a")).is_some(), make(name, prefix)), (!prefix.is_empty(), None));
    }
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    change(&mut db, &make("cj5", "a").unwrap(), Change::Add);
    let found = list(&mut db).unwrap();
    assert_eq!(found, [Listed { method: Method::Phonetic, units: units(&[("#cj5/a", "明"), ("#cj5/b", "日")]) }]);
    // DIME can remove the phrase with the method and the units of its list.
    let phrase = Phrase::stored(found[0].method, &found[0].units).unwrap();
    assert_eq!(change(&mut db, &phrase, Change::Remove), State::Added);
}
