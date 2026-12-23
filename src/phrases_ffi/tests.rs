use super::*;
use crate::fixture::{Fixture, open as open_file, rows};

#[derive(Default)]
struct Seen(Vec<String>);

unsafe extern "C" fn on_phrase(context: *mut c_void, method: i32, state: i32, units: *const Unit, count: usize) {
    let units = unsafe { std::slice::from_raw_parts(units, count) };
    let text: Vec<_> = units.iter().map(|u| format!("{}={}", u.key.text("").unwrap(), u.character.text("").unwrap())).collect();
    unsafe { &mut *context.cast::<Seen>() }.0.push(format!("{method} {state} {}", text.join(" ")));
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
        assert_eq!(lime_phrase_state(file, 1, two.as_ptr(), 2, &mut state), OK);
        assert_eq!(state, 0);
        assert_eq!(lime_phrase_add(file, 1, two.as_ptr(), 2, 0, generation, &mut state), OK);
        assert_eq!(state, 0);
        assert_eq!(lime_phrase_add(file, 1, two.as_ptr(), 2, 0, -1, std::ptr::null_mut()), OK);
        assert_eq!(lime_phrase_state(file, 1, two.as_ptr(), 2, &mut state), OK);
        assert_eq!(state, 1);
        let mut seen = Seen::default();
        assert_eq!(lime_phrase_list(file, on_phrase, (&mut seen as *mut Seen).cast()), OK);
        assert_eq!(seen.0, ["1 1 #d/a1=天 #d/b;=氣"]);
        assert_eq!(rows(&live, "PRAGMA journal_mode"), ["wal"]);

        // An earlier version stored these phrases. The functions accept the units of the list, but not for an add.
        for (key, character) in [("", "，"), ("#d/", "一"), ("a", "〇")] {
            crate::common::run(&live, &format!("INSERT INTO ngram VALUES('@{key}','{character}',NULL,0,1)")).unwrap();
            let one = [Unit { key: Utf8::view(key), character: Utf8::view(character) }];
            let method = i32::from(!key.is_empty() && key != "a");
            assert_eq!(lime_phrase_add(file, method, one.as_ptr(), 1, 0, -1, &mut state).code, 18);
            assert_eq!(lime_phrase_state(file, method, one.as_ptr(), 1, &mut state), OK);
            assert_eq!(state, 1);
            assert_eq!(lime_phrase_remove(file, method, one.as_ptr(), 1, 0, -1, &mut state), OK);
            assert_eq!(state, 1);
        }

        // A wrong call changes nothing.
        let long = units(&[("a", "天"), ("b", "")]);
        for (method, list, count, generation, code) in [
            (1, two.as_ptr(), 0, -1, 18), (6, two.as_ptr(), 2, -1, 18), (1, std::ptr::null(), 2, -1, 18),
            (1, two.as_ptr(), usize::MAX, -1, 18), (1, long.as_ptr(), 2, -1, 18), (1, two.as_ptr(), 2, 3, 20),
        ] {
            state = 9;
            assert_eq!(lime_phrase_remove(file, method, list, count, 0, generation, &mut state).code, code);
            assert_eq!(state, 9);
        }
        assert_eq!(lime_phrase_remove(file, 1, two.as_ptr(), 2, 0, 0, &mut state), OK);
        assert_eq!(state, 1);
        assert_eq!(rows(&live, "ngram"), before);
        assert_eq!(lime_phrase_add(file, 1, two.as_ptr(), 2, 2, -1, &mut state).code, 18);
        let missing = folder.path("missing.db");
        assert_eq!(lime_phrase_add(Utf8::view(&missing), 1, two.as_ptr(), 2, 0, -1, &mut state), FileResult { code: 12, sqlite: 14 });
        assert!(!std::path::Path::new(&missing).exists());
    }
}

/// The numbers of `lime_phrases.h` and the prefixes that they write
#[test]
fn each_number_of_the_header_writes_its_prefix() {
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    let file = Utf8::view(&path);
    let two = units(&[("ab", "明"), ("a", "日")]);
    for (method, first) in [(0, "ab"), (1, "#d/ab"), (2, "#a/ab"), (3, "#e/ab"), (4, "#g/ab"), (5, "#c/ab")] {
        let mut state = 9;
        let mut seen = Seen::default();
        unsafe {
            assert_eq!(lime_phrase_add(file, method, two.as_ptr(), 2, 0, -1, &mut state), OK);
            assert_eq!(lime_phrase_list(file, on_phrase, (&mut seen as *mut Seen).cast()), OK);
            assert_eq!(lime_phrase_remove(file, method, two.as_ptr(), 2, 0, -1, &mut state), OK);
        }
        assert_eq!(state, 1);
        assert_eq!(seen.0.len(), 1);
        assert!(seen.0[0].starts_with(&format!("{method} 1 {first}=明 ")), "{:?}", seen.0);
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
            lime_phrase_add(Utf8::view(&path), 0, two.as_ptr(), 2, 0, -1, &mut state),
            lime_phrase_remove(Utf8::view(&path), 0, two.as_ptr(), 2, 0, -1, &mut state),
            lime_phrase_state(Utf8::view(&path), 0, two.as_ptr(), 2, &mut state),
        ]
    };
    std::fs::set_permissions(&path, old).unwrap();
    assert_eq!(results.map(|r| r.code), [16, 16, 0]);
    assert_eq!(state, 0);
}
