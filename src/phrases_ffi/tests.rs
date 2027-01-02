use super::*;
use crate::fixture::{Fixture, open as open_file, rows};

#[derive(Default)]
struct Seen(Vec<String>);

unsafe extern "C" fn on_phrase(context: *mut c_void, table: Utf8, state: i32, units: *const Unit, count: usize) {
    let units = unsafe { std::slice::from_raw_parts(units, count) };
    let key = |unit: &Unit| if unit.key.is_empty() { String::new() } else { unit.key.text("").unwrap().to_string() };
    let text: Vec<_> = units.iter().map(|u| format!("{}={}", key(u), u.character.text("").unwrap())).collect();
    let table = if table.is_empty() { "?" } else { table.text("").unwrap() };
    unsafe { &mut *context.cast::<Seen>() }.0.push(format!("{table} {state} {}", text.join(" ")));
}

const OK: FileResult = FileResult { code: 0, sqlite: 0 };

fn units(text: &'static [(&'static str, &'static str)]) -> Vec<Unit> {
    text.iter().map(|(key, ch)| Unit { key: Utf8::view(key), character: Utf8::view(ch) }).collect()
}

#[test]
fn the_functions_of_the_c_interface() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let file = Utf8::view(&path);
    // Another connection of lime-core stays open, and the file stays in the mode WAL.
    let live = open_file(&path);
    let _ = rows(&live, "PRAGMA journal_mode=WAL");
    let before = rows(&live, "ngram");
    let two = units(&[("a1", "天"), ("B;", "氣")]);
    let mut state = 9;
    let mut generation = 9;
    unsafe {
        assert_eq!(lime_phrase_generation(file, &mut generation), OK);
        assert_eq!(generation, 0);
        assert_eq!(lime_phrase_state(file, Utf8::view("dayi"), two.as_ptr(), 2, &mut state), OK);
        assert_eq!(state, 0);
        assert_eq!(lime_phrase_add(file, Utf8::view("dayi"), two.as_ptr(), 2, 0, generation, &mut state), OK);
        assert_eq!(state, 0);
        assert_eq!(lime_phrase_add(file, Utf8::view("dayi"), two.as_ptr(), 2, 0, -1, std::ptr::null_mut()), OK);
        assert_eq!(lime_phrase_state(file, Utf8::view("dayi"), two.as_ptr(), 2, &mut state), OK);
        assert_eq!(state, 1);
        let mut seen = Seen::default();
        assert_eq!(lime_phrase_list(file, Some(on_phrase), (&mut seen as *mut Seen).cast()), OK);
        assert_eq!(seen.0, ["dayi 1 #d/a1=天 #d/b;=氣"]);
        // Without a callback, the list has no use.
        assert_eq!(lime_phrase_list(file, None, std::ptr::null_mut()), FileResult { code: 18, sqlite: 0 });
        assert_eq!(rows(&live, "PRAGMA journal_mode"), ["wal"]);

        // An earlier version stored these phrases. The functions accept the units of the list, but not for an add.
        for (key, character) in [("", "，"), ("#d/", "一"), ("a", "〇")] {
            crate::common::run(&live, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@{key}','{character}',NULL,0,1)")).unwrap();
            let one = [Unit { key: Utf8::view(key), character: Utf8::view(character) }];
            let table = Utf8::view(if key == "#d/" { "dayi" } else { "phonetic" });
            assert_eq!(lime_phrase_add(file, table, one.as_ptr(), 1, 0, -1, &mut state).code, 18);
            assert_eq!(lime_phrase_state(file, table, one.as_ptr(), 1, &mut state), OK);
            assert_eq!(state, 1);
            assert_eq!(lime_phrase_remove(file, table, one.as_ptr(), 1, 0, -1, &mut state), OK);
            assert_eq!(state, 1);
        }

        // A wrong call changes nothing.
        let long = units(&[("a", "天"), ("b", "")]);
        for (table, list, count, generation, code) in [
            ("dayi", two.as_ptr(), 0, -1, 18), ("dayi", std::ptr::null(), 2, -1, 18), ("dayi", two.as_ptr(), usize::MAX, -1, 18),
            ("dayi", long.as_ptr(), 2, -1, 18), ("dayi", two.as_ptr(), 2, 3, 20), ("", two.as_ptr(), 2, -1, 18),
            ("Dayi", two.as_ptr(), 2, -1, 18), ("cj6", two.as_ptr(), 2, -1, 18), ("imtable1", two.as_ptr(), 2, -1, 18),
            ("related", two.as_ptr(), 2, -1, 18), ("cj5/", two.as_ptr(), 2, -1, 18),
        ] {
            state = 9;
            assert_eq!(lime_phrase_remove(file, Utf8::view(table), list, count, 0, generation, &mut state).code, code, "{table}");
            assert_eq!(lime_phrase_add(file, Utf8::view(table), list, count, 0, generation, &mut state).code, code, "{table}");
            assert_eq!(state, 9);
        }
        assert_eq!(lime_phrase_remove(file, Utf8::view("dayi"), two.as_ptr(), 2, 0, 0, &mut state), OK);
        assert_eq!(state, 1);
        assert_eq!(rows(&live, "ngram"), before);
        assert_eq!(lime_phrase_add(file, Utf8::view("dayi"), two.as_ptr(), 2, 8, -1, &mut state).code, 18);
        let missing = folder.path("missing.db");
        assert_eq!(lime_phrase_add(Utf8::view(&missing), Utf8::view("dayi"), two.as_ptr(), 2, 0, -1, &mut state), FileResult { code: 12, sqlite: 14 });
        assert!(!std::path::Path::new(&missing).exists());
    }
}

/// A phrase of a table can have letters and digits. The user can also remove what a pick taught, in both files of iOS.
#[cfg(feature = "continuous")] // For the functions of learn_ffi
#[test]
fn a_phrase_with_letters_can_be_added_and_removed() {
    use crate::learn_ffi::tests::{take_copy, transfer};
    let folder = Fixture::new();
    let (keyboard, app) = (folder.database("keyboard.db"), folder.database("app.db"));
    let (file, mut state) = (Utf8::view(&keyboard), 9);
    let without = units(&[("", "3"), ("", "C"), ("", "店")]);
    let with = units(&[("", "3"), ("", "C"), ("2u04", "店")]);
    let table = Utf8::view("phonetic");
    unsafe {
        // Only an add needs the key of the Chinese character.
        assert_eq!(lime_phrase_add(file, table, without.as_ptr(), 3, 0, -1, &mut state).code, 18);
        assert_eq!(lime_phrase_add(file, table, with.as_ptr(), 3, 2, -1, &mut state), OK);
        assert_eq!((lime_phrase_state(file, table, with.as_ptr(), 3, &mut state), state), (OK, 1));
        let mut seen = Seen::default();
        assert_eq!(lime_phrase_list(file, Some(on_phrase), (&mut seen as *mut Seen).cast()), OK);
        assert_eq!(seen.0, ["phonetic 1 =3 =C 2u04=店"]);
        transfer(&keyboard, &app);
        assert_eq!(rows(&open_file(&app), "SELECT context,word,customorder FROM ngram WHERE customorder<0"), ["@  2u04|3C店|-1"]);
        for (block, list) in [(true, &without), (false, &with), (true, &without)] {
            let change = if block { lime_phrase_block } else { lime_phrase_add };
            assert_eq!(change(Utf8::view(&app), table, list.as_ptr(), 3, 4, -1, &mut state), OK);
            take_copy(&folder, &app, &keyboard);
            for path in [&app, &keyboard] {
                assert_eq!(crate::phrases::blocked(&mut open_file(path), &"3C店".encode_utf16().collect::<Vec<_>>()), Ok(block), "{path}");
            }
        }
        assert_eq!((lime_phrase_state(file, table, without.as_ptr(), 3, &mut state), state), (OK, 2));
        // Two characters in one unit, and no Chinese character
        for wrong in [units(&[("", "3C"), ("", "店")]), units(&[("", "3"), ("", "C")])] {
            assert_eq!(lime_phrase_block(file, table, wrong.as_ptr(), 2, 0, -1, &mut state).code, 18);
        }
    }
}

/// Each table with its prefix. The list gives the name back.
#[test]
fn each_table_has_its_own_prefix() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let file = Utf8::view(&path);
    let two = units(&[("ab", "明"), ("A", "日")]);
    let special = [("phonetic", ""), ("dayi", "#d/"), ("dayi_two_key", "#e/"), ("array", "#a/"), ("custom", "#g/"), ("cj", "#c/")];
    let names: Vec<_> = common::TABLES.into_iter().chain(["dayi_two_key"]).collect();
    let mut wanted = Vec::new();
    for name in &names {
        let mut state = 9;
        unsafe {
            // No other table has the phrase.
            assert_eq!(lime_phrase_state(file, Utf8::view(name), two.as_ptr(), 2, &mut state), OK);
            assert_eq!(state, 0, "{name}");
            assert_eq!(lime_phrase_add(file, Utf8::view(name), two.as_ptr(), 2, 0, -1, &mut state), OK);
            assert_eq!(state, 0, "{name}");
        }
        let prefix = special.iter().find(|s| s.0 == *name).map_or(format!("#{name}/"), |s| s.1.to_string());
        wanted.push(format!("{name} 1 {prefix}ab=明 {prefix}a=日"));
    }
    let list = || {
        let mut seen = Seen::default();
        assert_eq!(unsafe { lime_phrase_list(file, Some(on_phrase), (&mut seen as *mut Seen).cast()) }, OK);
        seen.0.sort();
        seen.0
    };
    wanted.sort();
    assert_eq!(list(), wanted);
    for name in &names {
        let mut state = 9;
        assert_eq!(unsafe { lime_phrase_remove(file, Utf8::view(name), two.as_ptr(), 2, 0, -1, &mut state) }, OK);
        assert_eq!(state, 1);
        wanted.retain(|line| !line.starts_with(&format!("{name} ")));
        assert_eq!(list(), wanted);
    }
}

/// A later version can have more tables. The host can show and remove such a phrase, but not add one.
#[test]
fn a_phrase_with_an_unknown_prefix_stays_in_the_list() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let file = Utf8::view(&path);
    crate::common::run(&open_file(&path), "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#new9/ab #new9/a','明日',NULL,0,-1)").unwrap();
    let mut seen = Seen::default();
    let same = units(&[("#new9/ab", "明"), ("#new9/a", "日")]);
    let mut state = 9;
    unsafe {
        assert_eq!(lime_phrase_list(file, Some(on_phrase), (&mut seen as *mut Seen).cast()), OK);
        assert_eq!(seen.0, ["? 1 #new9/ab=明 #new9/a=日"]);
        for table in ["", "phonetic", "cj5"] {
            assert_eq!(lime_phrase_add(file, Utf8::view(table), same.as_ptr(), 2, 0, -1, &mut state).code, 18);
        }
        for table in ["phonetic", "cj5"] {
            assert_eq!(lime_phrase_state(file, Utf8::view(table), same.as_ptr(), 2, &mut state).code, 18);
        }
        assert_eq!(state, 9);
        assert_eq!(lime_phrase_state(file, Utf8::view(""), same.as_ptr(), 2, &mut state), OK);
        assert_eq!(state, 1);
        assert_eq!(lime_phrase_remove(file, Utf8::view(""), same.as_ptr(), 2, 0, -1, &mut state), OK);
        assert_eq!(lime_phrase_state(file, Utf8::view(""), same.as_ptr(), 2, &mut state), OK);
        assert_eq!(state, 0);
    }
}

#[test]
fn a_file_without_write_access_refuses_a_change() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let mut access = std::fs::metadata(&path).unwrap().permissions();
    let old = access.clone();
    access.set_readonly(true);
    std::fs::set_permissions(&path, access).unwrap();
    let two = units(&[("a1", "天"), ("b", "氣")]);
    let mut state = 9;
    let results = unsafe {
        [
            lime_phrase_add(Utf8::view(&path), Utf8::view("phonetic"), two.as_ptr(), 2, 0, -1, &mut state),
            lime_phrase_remove(Utf8::view(&path), Utf8::view("phonetic"), two.as_ptr(), 2, 0, -1, &mut state),
            lime_phrase_state(Utf8::view(&path), Utf8::view("phonetic"), two.as_ptr(), 2, &mut state),
        ]
    };
    std::fs::set_permissions(&path, old).unwrap();
    assert_eq!(results.map(|r| r.code), [16, 16, 0]);
    assert_eq!(state, 0);
}

/// The row `sc` for 你好 does not show the keys of the two characters, so LIME has no keys for the removal.
#[test]
fn a_removal_needs_no_keys() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let (db, file) = (open_file(&path), Utf8::view(&path));
    let keys = units(&[("su3", "你"), ("cl3", "好")]);
    let none = units(&[("", "你"), ("", "好")]);
    let some = units(&[("su3", "你"), ("", "好")]);
    let marks = || rows(&db, "SELECT customorder FROM ngram WHERE word='你好' AND context<>''");
    let mut state = 9;
    for table in ["phonetic", "array"] {
        let table = Utf8::view(table);
        unsafe {
            for units in [&none, &some] {
                assert_eq!(lime_phrase_add(file, table, keys.as_ptr(), 2, 0, -1, std::ptr::null_mut()), OK);
                // The removal also takes back the mark with the keys.
                assert_eq!(lime_phrase_block(file, table, units.as_ptr(), 2, 0, -1, &mut state), OK);
                assert_eq!(marks(), ["-2"]);
                // The same empty keys give the state. An add needs the keys.
                assert_eq!((lime_phrase_state(file, table, units.as_ptr(), 2, &mut state), state), (OK, State::Blocked as i32));
                assert_eq!(lime_phrase_add(file, table, units.as_ptr(), 2, 0, -1, &mut state).code, Code::Argument as i32);
                let mut seen = Seen::default();
                assert_eq!(lime_phrase_list(file, Some(on_phrase), (&raw mut seen).cast()), OK);
                assert!(!seen.0.iter().any(|line| line.contains('好')), "{:?}", seen.0);
            }
            assert_eq!(lime_phrase_add(file, table, keys.as_ptr(), 2, 0, -1, &mut state), OK);
            assert_eq!(marks(), ["-1"]);
        }
    }
    // The other rules for the units stay.
    for wrong in [units(&[("", "你")]), units(&[("", "你"), ("", "好嗎")]), units(&[("", "，"), ("", "a")]), units(&[("", "你"), (" ", "好")])] {
        assert_eq!(unsafe { lime_phrase_block(file, Utf8::view("phonetic"), wrong.as_ptr(), wrong.len(), 0, -1, &mut state) }.code, Code::Argument as i32);
    }
}

/// Finding 9 of the review: a removed row leaves no text in the free pages.
#[test]
fn a_change_leaves_no_deleted_text() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let (file, table) = (Utf8::view(&path), Utf8::view("phonetic"));
    let two = units(&[("su3", "罕"), ("cl3", "僻")]);
    let has = || std::fs::read(&path).unwrap().windows(6).any(|part| part == "罕僻".as_bytes());
    unsafe {
        assert_eq!(lime_phrase_add(file, table, two.as_ptr(), 2, 0, -1, std::ptr::null_mut()), OK);
        assert!(has());
        assert_eq!(lime_phrase_remove(file, table, two.as_ptr(), 2, 0, -1, std::ptr::null_mut()), OK);
        assert!(!has());
    }
}

/// The options for the two files of iOS, and a removal that stays
#[test]
fn a_removed_phrase_and_the_two_files() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let db = open_file(&path);
    let file = Utf8::view(&path);
    let table = Utf8::view("phonetic");
    let two = units(&[("wu0", "天"), ("fu4", "空")]);
    let call = |block: bool, options: i32| {
        let mut before = 9;
        let work = if block { lime_phrase_block } else { lime_phrase_add };
        (unsafe { work(file, table, two.as_ptr(), 2, options, -1, &mut before) }.code, before)
    };
    // Android: no new table
    assert_eq!((call(true, 0), call(true, 0)), ((0, 0), (0, 2)));
    assert_eq!(rows(&db, "SELECT customorder FROM ngram WHERE word='天空'"), ["-2"]);
    assert_eq!((call(false, 1), call(false, 1)), ((0, 2), (0, 1)));
    assert_eq!(rows(&db, "SELECT context='',userscore,customorder FROM ngram WHERE word='天空' ORDER BY context"), ["1|1|~", "0|0|-1"]);
    assert_eq!(rows(&db, "SELECT count(*) FROM sqlite_master WHERE name LIKE 'learn%'"), ["0"]);
    // The keyboard
    assert_eq!((call(true, 2), call(false, 3)), ((0, 1), (0, 2)));
    assert_eq!(rows(&db, "SELECT number,kind,word,uses,generation FROM learn_waiting ORDER BY number"),
        ["1|3|天空|0|-1", "2|2|天空|0|-1", "3|1|天空|1|-1"]);
    // The app
    assert_eq!((call(true, 4), call(false, 4)), ((0, 1), (0, 2)));
    assert_eq!(rows(&db, "SELECT word,revision FROM learn_changed"), ["天空|2"]);
    // Wrong options change nothing.
    let before = rows(&db, "ngram");
    for (block, options) in [(true, 1), (true, 3), (true, 6), (false, 6), (false, 8), (true, 8), (false, -1)] {
        assert_eq!(call(block, options), (18, 9), "{block} {options}");
    }
    for options in [2, 4] {
        assert_eq!(unsafe { lime_phrase_remove(file, table, two.as_ptr(), 2, options, -1, std::ptr::null_mut()) }.code, 18);
    }
    assert_eq!(rows(&db, "ngram"), before);
}
