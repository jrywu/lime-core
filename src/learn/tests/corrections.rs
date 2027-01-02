//! The user corrects a record or a pair, see `Correction`.
use super::*;

const ROWS: &str = "INSERT INTO ngram(context,word,userscore) VALUES('@#cj/a','日',5),('@#cj/ab','錯詞',7),('@#cj/ab','對詞',2),('@#cj5/ab','錯詞',3),
    ('','錯詞',12),('','對詞',1),('錯','字',4),('對','字',2)";

/// The user corrects a row of `cj`, or a pair if the table is empty.
pub fn correct(path: &str, table: &str, old: [&str; 2], new: [&str; 2]) -> Result<()> {
    let [old, new] = [old, new].map(|texts| texts.map(wide));
    let table = (!table.is_empty()).then_some(table);
    let [old, new] = [&old, &new].map(|texts| [&texts[0][..], &texts[1][..]]);
    Correction { table, old, new, generation: -1 }.write(path)
}

fn one_file(folder: &Fixture) -> String {
    let path = file(folder, "one.db");
    common::create_tables(&open_file(&path)).unwrap();
    sql(&path, ROWS);
    path
}

/// The state after some rows changed. A row with an empty text is not there.
fn changed(before: &[String], rows: &[(&str, &str)]) -> Vec<String> {
    let mut found: Vec<_> = before.iter().filter(|row| !rows.iter().any(|(start, _)| row.starts_with(start))).cloned().collect();
    found.extend(rows.iter().filter(|(_, rest)| !rest.is_empty()).map(|(start, rest)| format!("{start}{rest}")));
    found.sort_by_key(|row| (row.starts_with("pair|"), row.clone()));
    found
}

/// The state without the marks, because no row has one here
fn sorted(path: &str) -> Vec<String> {
    let mut found: Vec<_> = state(path).into_iter().map(|row| row.trim_end_matches('~').to_string()).collect();
    found.sort_by_key(|row| (row.starts_with("pair|"), row.clone()));
    found
}

#[test]
fn the_uses_of_a_pair_move() {
    let folder = Fixture::new();
    let path = one_file(&folder);
    let before = sorted(&path);
    correct(&path, "", ["錯", "字"], ["對", "字"]).unwrap();
    let wanted = changed(&before, &[("錯|字|", ""), ("對|字|", "6|"), ("pair|對|字|", "0"), ("pair|錯|字|", "1")]);
    assert_eq!(sorted(&path), wanted);
    // The old pair stays away, and the new one counts.
    let use_of = |first: &str| Use { context: wide(first), word: wide("字"), generation: common::generation(&mut open_file(&path)).unwrap(), known: true, ..Use::default() };
    apply(&path, &[use_of("錯"), use_of("對")], false, Switches::ON).unwrap();
    assert_eq!(sorted(&path), changed(&wanted, &[("對|字|", "7|")]));
    // The way back. A removed pair can be the new one.
    correct(&path, "", ["對", "字"], ["錯", "字"]).unwrap();
    assert_eq!(sorted(&path), changed(&before, &[("錯|字|", "7|"), ("對|字|", ""), ("pair|對|字|", "1"), ("pair|錯|字|", "0")]));
    // Equal texts change nothing.
    let last = sorted(&path);
    correct(&path, "", ["錯", "字"], ["錯", "字"]).unwrap();
    assert_eq!(sorted(&path), last);
}

/// The model has 天 and 氣 as a pair. `state` checks that its score stays.
#[test]
fn a_pair_of_the_model_goes_away() {
    for uses in [0, 3] {
        let folder = Fixture::new();
        let path = one_file(&folder);
        let before = sorted(&path);
        sql(&path, &format!("UPDATE ngram SET userscore={uses} WHERE context='天' AND word='氣'"));
        correct(&path, "", ["天", "氣"], ["天", "空"]).unwrap();
        let count = if uses > 0 { "3|" } else { "" };
        assert_eq!(sorted(&path), changed(&before, &[("天|空|", count), ("pair|天|空|", "0"), ("pair|天|氣|", "1")]));
        assert_eq!(number(&path, "SELECT userscore FROM ngram WHERE context='天' AND word='氣'"), 0);
        let after = pairs::after(&mut open_file(&path), &wide("天")).unwrap();
        assert_eq!(after, [(wide("氣"), true), (wide("空"), false)]);
    }
}

#[test]
fn the_uses_of_a_row_follow_its_code() {
    let folder = Fixture::new();
    let path = one_file(&folder);
    let before = sorted(&path);
    correct(&path, "cj", ["a", "日"], ["aa", "日"]).unwrap();
    assert_eq!(sorted(&path), changed(&before, &[("@#cj/a|日|", ""), ("@#cj/aa|日|", "5|")]));
    // Only the code changed, so the phrase keeps its uses, also if no table has it.
    correct(&path, "cj", ["ab", "錯詞"], ["ac", "錯詞"]).unwrap();
    assert_eq!(uses(&path, "錯詞"), 12);
    // A row without uses has nothing to move, and the uses of the other row stay.
    correct(&path, "cj", ["zz", "月"], ["aa", "日"]).unwrap();
    let wanted = changed(&before, &[("@#cj/a|日|", ""), ("@#cj/aa|日|", "5|"), ("@#cj/ab|錯詞|", ""), ("@#cj/ac|錯詞|", "7|")]);
    assert_eq!(sorted(&path), wanted);
}

/// Both words have uses. The uses of the phrase move only if no source has the old word.
#[test]
fn the_uses_of_a_phrase_follow_its_word() {
    for source in ["", "INSERT INTO cj5(code,word) VALUES('ab','錯詞')", "INSERT INTO ngram(context,word,basescore) VALUES('','錯詞',-5)"] {
        let folder = Fixture::new();
        let path = one_file(&folder);
        let before = sorted(&path);
        if source.contains("cj5") {
            sql(&path, source);
        } else if !source.is_empty() {
            sql(&path, "UPDATE ngram SET basescore=-5 WHERE context='' AND word='錯詞'");
        }
        correct(&path, "cj", ["ab", "錯詞"], ["ab", "對詞"]).unwrap();
        let read_state = |path: &str| {
            sql(path, "UPDATE ngram SET basescore=NULL WHERE context='' AND word='錯詞'");
            sorted(path)
        };
        let mut rows = vec![("@#cj/ab|錯詞|", ""), ("@#cj/ab|對詞|", "9|")];
        if source.is_empty() {
            rows.extend([("|錯詞|", ""), ("|對詞|", "13|")]);
        }
        // The place in another table is another record.
        assert_eq!(read_state(&path), changed(&before, &rows), "{source}");
    }
    // The limit
    let folder = Fixture::new();
    let path = one_file(&folder);
    sql(&path, "UPDATE ngram SET userscore=999995 WHERE word='錯詞'");
    correct(&path, "cj", ["ab", "錯詞"], ["ab", "對詞"]).unwrap();
    assert_eq!((uses(&path, "對詞"), number(&path, "SELECT userscore FROM ngram WHERE context='@#cj/ab'")), (999_996, 999_997));
}

#[test]
fn an_error_moves_nothing_and_the_same_call_is_safe() {
    let corrections = [("cj", ["ab", "錯詞"], ["ac", "對詞"]), ("", ["錯", "字"], ["對", "字"])];
    for (table, old, new) in corrections {
        let folder = Fixture::new();
        let path = one_file(&folder);
        let before = state(&path);
        for name in ["place moved", "pair moved", "move"].into_iter().filter(|name| *name == "move" || name.starts_with("pair") == table.is_empty()) {
            let result = hooked(move |step| if step == name { Err(STOP) } else { Ok(()) }, || correct(&path, table, old, new));
            assert_eq!((result, state(&path)), (Err(STOP), before.clone()), "{name}");
            assert_eq!(forget::markers(&open_file(&path), "main").unwrap(), Markers::default());
        }
        let other = open_file(&path);
        run(&other, "BEGIN IMMEDIATE").unwrap();
        assert_eq!(correct(&path, table, old, new), Err(BUSY));
        run(&other, "ROLLBACK").unwrap();
        correct(&path, table, old, new).unwrap();
        let once = sorted(&path);
        assert_ne!(once, before);
        // The first call reached the file, but the host did not see its result.
        correct(&path, table, old, new).unwrap();
        assert_eq!(sorted(&path), once);
    }
    // LIME read the record before a reset.
    let folder = Fixture::new();
    let path = one_file(&folder);
    let old = common::generation(&mut open_file(&path)).unwrap();
    reset(&path).unwrap();
    let texts = [wide("a"), wide("日"), wide("b")];
    let change = Correction { table: Some("cj"), old: [&texts[0], &texts[1]], new: [&texts[2], &texts[1]], generation: old };
    assert_eq!(change.write(&path), Err(common::OUTDATED));
    assert_eq!(sorted(&path), [""; 0]);
}

/// The host can keep the old score of LIME 6 in the corrected record.
#[test]
fn an_old_score_in_the_corrected_record_does_not_count_again() {
    let folder = Fixture::new();
    let path = file(&folder, "lime.db");
    common::create_tables(&open_file(&path)).unwrap();
    // LIME raises its file to version 105 before the conversion. A file below this number waits.
    sql(&path, "PRAGMA user_version=105");
    sql(&path, "INSERT INTO cj(code,word,score) VALUES('ab','錯詞',9)");
    sql(&path, "INSERT INTO related(pword,cword,score) VALUES('錯','字',8)");
    let update = || {
        converter::convert(&mut open_file(&path)).unwrap();
        converter::update(&mut open_file(&path)).unwrap();
    };
    update();
    // The user wanted another first result, so the counts are smaller than the scores.
    sql(&path, "UPDATE ngram SET userscore=4 WHERE userscore>0");
    sql(&path, "UPDATE cj SET word='對詞'");
    sql(&path, "UPDATE related SET pword='對'");
    correct(&path, "cj", ["ab", "錯詞"], ["ab", "對詞"]).unwrap();
    correct(&path, "", ["錯", "字"], ["對", "字"]).unwrap();
    let wanted = ["@#cj/ab|對詞|4|", "|對詞|4|", "對|字|4|", "pair|對|字|0", "pair|錯|字|1"];
    let mut wanted = wanted.map(String::from).to_vec();
    wanted.sort_by_key(|row| (row.starts_with("pair|"), row.clone()));
    assert_eq!(sorted(&path), wanted);
    update();
    assert_eq!(sorted(&path), wanted);
    // Later uses in the tables count, as after a reset: only the part of the score that is larger than the base.
    sql(&path, "UPDATE cj SET score=score+6");
    sql(&path, "UPDATE related SET score=score+6");
    update();
    assert_eq!(sorted(&path), wanted.iter().map(|row| row.replace("|4|", "|6|")).collect::<Vec<_>>());
}

/// iOS: the keyboard has the same rows, and more uses wait there.
#[test]
fn a_correction_in_the_app_reaches_the_keyboard() {
    let corrections = [("cj", ["ab", "錯詞"], ["ac", "對詞"]), ("", ["錯", "字"], ["對", "字"])];
    // With full access, the keyboard sends its uses first. Without it, only the copy comes.
    for (full, waiting) in [(true, true), (true, false), (false, true), (false, false)] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        for path in [&keyboard, &app] {
            common::create_tables(&open_file(path)).unwrap();
        }
        sql(&keyboard, ROWS);
        process("one");
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        std::fs::copy(&app, folder.path("old.db")).unwrap();
        assert_eq!(state(&app), state(&keyboard));
        let pick = |context: &str, word: &str| {
            let one = Use { context: wide(context), word: wide(word), generation: common::generation(&mut open_file(&keyboard)).unwrap(), known: true, ..Use::default() };
            assert_eq!(apply(&keyboard, &[one], true, Switches::ON), Ok(true));
        };
        if waiting {
            ["@#cj/ab", ""].iter().for_each(|context| pick(context, "錯詞"));
            pick("錯", "字");
        }
        if full {
            send(&keyboard, &app);
        }
        for (table, old, new) in corrections {
            correct(&app, table, old, new).unwrap();
        }
        let more = i32::from(waiting && full);
        // Without full access, the waiting uses follow the correction in the keyboard, and the app gets them later.
        let waits = i32::from(waiting && !full);
        let wanted = |later: i32| {
            let mut rows = vec![
                "@#cj/a|日|5|".to_string(), format!("@#cj/ac|對詞|{}|", 7 + more + later), "@#cj/ab|對詞|2|".into(), "@#cj5/ab|錯詞|3|".into(),
                format!("|對詞|{}|", 13 + more + later), format!("對|字|{}|", 6 + more + later), "pair|對|字|0".into(), "pair|錯|字|1".into(),
            ];
            rows.sort_by_key(|row| (row.starts_with("pair|"), row.clone()));
            rows
        };
        assert_eq!(sorted(&app), wanted(0), "{full} {waiting}");
        if full {
            send(&keyboard, &app);
        }
        // An older copy brings the count of a removed pair back to the keyboard. It has no effect.
        let of_keyboard = || sorted(&keyboard).into_iter().filter(|row| !row.starts_with("錯|字|")).collect::<Vec<_>>();
        bring(&folder, &app, &keyboard);
        assert_eq!((of_keyboard(), sorted(&app)), (wanted(waits), wanted(0)), "{full} {waiting}");
        // An older copy says nothing, and later uses count on both sides.
        all(|| take(&folder.path("old.db"), &keyboard)).unwrap();
        assert_eq!(of_keyboard(), wanted(waits), "{full} {waiting}");
        pick("@#cj/ac", "對詞");
        pick("", "對詞");
        pick("對", "字");
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        assert_eq!((of_keyboard(), sorted(&app)), (wanted(1 + waits), wanted(1 + waits)), "{full} {waiting}");
        // A reset removes the count of the phrase, and no marker brings it back.
        reset(&app).unwrap();
        bring(&folder, &app, &keyboard);
        assert_eq!((uses(&app, "對詞"), state(&keyboard)), (0, state(&app)));
    }
}
