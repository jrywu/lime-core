//! The numbers of the C++ header
use super::*;
use crate::fixture::{Fixture, open, rows};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The names of `PhraseMethod` in the header, in their order
fn methods() -> Vec<&'static str> {
    let header = include_str!("../../include/model.h");
    let start = "enum class PhraseMethod : int {";
    let list = header.split_once(start).unwrap().1.split_once('}').unwrap().0;
    assert!(!list.contains('='), "A name has its own number, so its place says nothing: {list}");
    list.split(',').map(str::trim).collect()
}

type Seen = Vec<i32>;

unsafe extern "C" fn on_phrase(seen: *mut std::ffi::c_void, method: i32, _state: i32, _units: *const Pair, _count: usize) {
    unsafe { &mut *seen.cast::<Seen>() }.push(method);
}

/// The position of each name in the header gives its number. The number must select the prefix of this input method.
#[test]
fn each_number_of_phrase_method_writes_its_prefix() {
    let prefixes = [("Phonetic", ""), ("Dayi", "#d/"), ("Array", "#a/"), ("DayiTwoKey", "#e/"), ("Other", "#g/"), ("Cangjie", "#c/")];
    assert_eq!(methods(), prefixes.map(|(name, _)| name));
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, true).unwrap();
    let (keys, characters) = (["ab", "a"].map(wide), ["明", "日"].map(wide));
    let units: Vec<_> = keys.iter().zip(&characters).map(|(key, ch)| Pair { context: Text::view(key), word: Text::view(ch) }).collect();
    for (number, (name, prefix)) in (0..).zip(prefixes) {
        let mut seen = Seen::new();
        unsafe {
            assert_eq!(lime_model_phrase_add(&mut model, number, units.as_ptr(), 2, 0, common::ANY_GENERATION), 0, "{name}");
            let found = rows(&open(&path), "SELECT context FROM ngram WHERE customorder=-1 AND word='明日'");
            assert_eq!(found, [format!("@{prefix}ab {prefix}a")], "{name}");
            assert_eq!(lime_model_phrase_list(&mut model, on_phrase, (&mut seen as *mut Seen).cast()), 1);
            assert_eq!(lime_model_phrase_state(&mut model, number, units.as_ptr(), 2), 1, "{name}");
            assert_eq!(lime_model_phrase_remove(&mut model, number, units.as_ptr(), 2, 0, common::ANY_GENERATION), 1, "{name}");
        }
        assert_eq!(seen, [number], "{name}");
    }
    assert_eq!(unsafe { lime_model_phrase_add(&mut model, prefixes.len() as i32, units.as_ptr(), 2, 0, common::ANY_GENERATION) }, -1);
}

/// DIME opens the scores with its model and closes the model before the first search.
#[test]
fn the_scores_do_not_need_the_model_later() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    // A database without 的 has no scores, and the connection stays usable.
    crate::common::run(&open(&path), "DELETE FROM ngram").unwrap();
    let mut model = Model::open(&path, "", true, false).unwrap();
    assert!(unsafe { lime_model_scores_open(&mut model) }.is_null() && model.valid);
    assert!(unsafe { lime_model_scores_open(null_mut()) }.is_null());
    crate::common::run(&open(&path), "INSERT INTO ngram(context,word,basescore) VALUES('','的',-1),('','天天',-3),('','地',-2)").unwrap();
    let scores = unsafe { lime_model_scores_open(&mut model) };
    drop(model);
    assert!(!scores.is_null());
    std::fs::remove_file(&path).unwrap();
    let texts = ["天", "人", "地", "的"].map(crate::ffi::Utf8::view);
    let mut order = [9; 4];
    unsafe {
        assert_eq!(crate::han::scores::lime_scores_order(scores, texts.as_ptr(), 4, order.as_mut_ptr()).code, 0);
        assert_eq!(crate::han::scores::lime_scores_close(scores).code, 0);
    }
    assert_eq!(order, [3, 2, 0, 1]);
}
