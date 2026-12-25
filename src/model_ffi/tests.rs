//! The C functions for DIME
use super::*;
use crate::fixture::{Fixture, open};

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

#[test]
fn the_next_words_and_their_learning() {
    use std::ffi::c_void;
    unsafe extern "C" fn take(context: *mut c_void, words: *const NextWord, count: usize) {
        let found = unsafe { &mut *context.cast::<Vec<Vec<(String, i32, i32)>>>() };
        let words = if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(words, count) } };
        found.push(words.iter().map(|one| (String::from_utf16(one.text.units()).unwrap(), one.before, one.kind)).collect());
    }
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let folder = Fixture::new();
    let mut model = Model::open(&folder.database("lime.db"), "", false, false).unwrap();
    let (text, word, qing) = (wide("今天"), wide("氣"), wide("晴"));
    let own = [NextPair { word: Text::view(&qing), before: 1, uses: 0 }];
    let mut found: Vec<Vec<(String, i32, i32)>> = Vec::new();
    let mut list = |text: &[u16], count: usize, limit: i32| unsafe {
        lime_model_next(&mut model, Text::view(text), 1, own.as_ptr(), count, limit, Some(take), (&raw mut found).cast())
    };
    assert_eq!([list(&text, 1, 10), list(&text, 0, 10), list(&[], 0, 10), list(&text, 0, 0), list(&text, 0, 1001)], [1, 1, 1, 0, 0]);
    assert_eq!(unsafe { lime_model_next(null_mut(), Text::view(&text), 1, null_mut(), 0, 10, Some(take), null_mut()) }, 0);
    let one = |text: &str, kind| (text.to_string(), 1, kind);
    assert_eq!(found, [vec![one("晴", next::OWN | next::FOLLOWING), one("氣", next::COMPLETION)], vec![one("氣", next::COMPLETION)], vec![]]);
    unsafe {
        assert_eq!(lime_model_next_typed(&mut model, Text::view(&text), Text::view(&word), -1), 1);
        assert_eq!(lime_model_next_picked(&mut model, Text::view(&text), 1, Text::view(&word), next::COMPLETION, -1), 1);
        assert_eq!(lime_model_next_typed(&mut model, Text::view(&text), Text::view(&word), 7), 0);
        assert_eq!(lime_model_next_picked(null_mut(), Text::view(&text), 1, Text::view(&word), next::COMPLETION, -1), 0);
    }
    assert!(model.valid);
    assert_eq!(model.lookup(&wide("@>天"), &word).unwrap().uses, 1);
    // The kind 0: the word comes from the list of an input method, and the last commit is OK.
    let ok = wide("今天OK");
    assert_eq!(unsafe { lime_model_next_picked(&mut model, Text::view(&ok), 2, Text::view(&word), 0, -1) }, 1);
    assert_eq!(unsafe { lime_model_next_picked(&mut model, Text::view(&ok), -1, Text::view(&word), 0, -1) }, 1);
    assert_eq!(model.lookup(&wide("@>OK"), &word).unwrap().uses, 1);
    assert_eq!(model.lookup(&[], &wide("天氣")).unwrap().uses, 1);
}
