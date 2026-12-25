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
