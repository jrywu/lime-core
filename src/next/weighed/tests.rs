use super::super::tests::{Memory, model, pair, wide};
use super::*;

fn list(db: &mut Memory, text: &str, last: usize, pairs: &[Pair], limit: usize) -> Vec<(String, usize, i32)> {
    let found = find(db, &wide(text), last, pairs, limit).unwrap();
    found.into_iter().map(|one| (String::from_utf16(&one.text).unwrap(), one.before, one.kind)).collect()
}

fn texts(db: &mut Memory, text: &str, last: usize, pairs: &[Pair]) -> Vec<String> {
    list(db, text, last, pairs, 1000).into_iter().map(|one| one.0).collect()
}

fn typed(db: &mut Memory, first: &str, word: &str, uses: i32) {
    db.row(&format!("@>{first}"), word, -100.0, uses, 0);
}

#[test]
fn without_uses_the_model_decides() {
    let mut db = model();
    // The same order as in `super::find`
    for text in ["電", "的", "中華", "大中華", "大電"] {
        for last in [0, 1] {
            let wanted: Vec<_> = super::super::find(&mut db, &wide(text), last, &[], 1000).unwrap().into_iter().map(|one| (one.text, one.before, one.kind)).collect();
            let found: Vec<_> = find(&mut db, &wide(text), last, &[], 1000).unwrap().into_iter().map(|one| (one.text, one.before, one.kind)).collect();
            assert_eq!(found, wanted, "{text}");
        }
    }
    // After a complete word, the next words come before the completions, and 華人 comes last.
    assert_eq!(texts(&mut db, "中華", 2, &[]), ["電信", "民國", "山", "人"]);
}

#[test]
fn a_text_moves_up_step_by_step() {
    let place = |uses: i32| {
        let mut db = model();
        typed(&mut db, "電", "視", uses);
        texts(&mut db, "電", 1, &[]).iter().position(|word| word == "視").unwrap()
    };
    // The model does not know 視 here. One accident stays behind the usual texts.
    let places: Vec<_> = [1, 2, 5, 20, 60, 400].map(place).to_vec();
    assert!(places.windows(2).all(|two| two[0] >= two[1]), "{places:?}");
    assert!(places[0] > 1 && places[5] == 0, "{places:?}");
}

#[test]
fn all_uses_of_a_text_count_together() {
    let mut db = model();
    typed(&mut db, "電", "動", 3);
    db.row("電", "動", -100.0, 2, 0);
    typed(&mut db, "電", "器", 4);
    // 話 is a word of the model, and the user corrected 電話 in 智慧選字.
    db.row("", "電腦", -3.2, 0, 0);
    let found = list(&mut db, "電", 1, &[], 1000);
    let kinds: Vec<_> = found.iter().filter(|one| one.2 & LEARNED != 0).map(|one| (one.0.as_str(), one.2)).collect();
    assert_eq!(kinds, [("動", LEARNED | FOLLOWING), ("器", LEARNED | FOLLOWING)]);
}

#[test]
fn two_characters_before_the_cursor_say_more_than_one() {
    let mut db = model();
    typed(&mut db, "華", "山", 40);
    typed(&mut db, "華", "隊", 40);
    typed(&mut db, "中華", "隊", 40);
    let found = texts(&mut db, "中華", 1, &[]);
    assert_eq!(found[0], "隊");
    let place = |word: &str| found.iter().position(|one| one == word).unwrap();
    assert!(place("隊") < place("山"));
}

#[test]
fn a_text_of_the_host_has_a_place_on_the_first_page() {
    let mut db = model();
    for i in 0..30u16 {
        db.row("", &format!("電{}", char::from_u32(0x5000 + u32::from(i)).unwrap()), -3.0 - f64::from(i) / 50.0, 0, 0);
    }
    let own = [pair("燈泡", 1, 0), pair("腦", 1, 0), pair("鍋", 1, 0), pair("空", 2, 0)];
    let found = list(&mut db, "電", 1, &own, 1000);
    let place = |word: &str| found.iter().position(|one| one.0 == word).unwrap();
    // The unknown rows have the same value, so the order of the file counts. They start at the place `OWN_PLACE`.
    assert!(place("燈泡") <= OWN_PLACE && place("燈泡") < place("鍋") && place("鍋") < 10, "{found:?}");
    assert!(!found.iter().any(|one| one.0 == "空"));
    assert_eq!(found[place("燈泡")].2, super::super::OWN | FOLLOWING);
    // A row that the model puts higher keeps the score of the model.
    let before = texts(&mut db, "電", 1, &[]);
    assert_eq!(found[0].0, before[0]);
    // The uses move an own row up as each other text.
    typed(&mut db, "電", "鍋", 30);
    assert_eq!(texts(&mut db, "電", 1, &own)[0], "鍋");
    // The host has rows, and the model knows nothing.
    assert_eq!(texts(&mut db, "龘", 1, &[pair("乙", 1, 0), pair("甲", 1, 0)]), ["乙", "甲"]);
}

#[test]
fn a_deleted_pair_stays_away_although_the_user_types_it() {
    let mut db = model();
    typed(&mut db, "華", "山", 9);
    typed(&mut db, "中華", "山", 9);
    assert!(texts(&mut db, "中華", 1, &[]).contains(&"山".to_string()));
    db.decided = vec![("華".into(), "山".into(), true), ("華".into(), "語".into(), false)];
    let found = texts(&mut db, "中華", 1, &[]);
    assert!(!found.contains(&"山".to_string()) && found.contains(&"語".to_string()), "{found:?}");
    db.blocked = vec!["中華隊".into()];
    typed(&mut db, "華", "隊", 9);
    assert!(!texts(&mut db, "中華", 1, &[]).contains(&"隊".to_string()));
}

#[test]
fn a_learned_completion_does_not_count_inside_a_finished_word() {
    let mut db = Memory::default();
    for (context, word, base, uses) in [
        ("", "今天", -3.0, 9), ("今天", "下午", -1.0, 0), ("", "天", -3.0, 0), ("", "天氣", -3.5, 60), ("天", "的", -0.5, 0),
    ] {
        db.row(context, word, base, uses, 0);
    }
    assert_eq!(texts(&mut db, "今天", 2, &[]), ["下午", "的", "氣"]);
    assert_eq!(texts(&mut db, "天", 1, &[])[0], "氣");
}

#[test]
fn the_list_is_the_same_each_time_and_a_limit_only_cuts_it() {
    let mut db = model();
    for (first, word, uses) in [("華", "山", 3), ("中華", "隊", 3), ("華", "隊", 1), ("華", "語", 1), ("華", "僑", 1)] {
        typed(&mut db, first, word, uses);
    }
    let own = [pair("航", 1, 0), pair("郵政", 2, 0)];
    let all = list(&mut db, "中華", 1, &own, 1000);
    db.reverse = true;
    for limit in 1..=all.len() + 1 {
        assert_eq!(list(&mut db, "中華", 1, &own, limit), all[..limit.min(all.len())]);
    }
    // Only the pairs of the user count after another text.
    db.row("3C", "產品", -100.0, 2, 0);
    assert_eq!(list(&mut db, "買3C", 2, &[], 1000), [("產品".to_string(), 2, LEARNED | FOLLOWING)]);
    assert_eq!(list(&mut db, "，", 0, &own, 1000), []);
}
