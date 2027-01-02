//! The learning through the C functions, as LIME uses them.
use super::*;
use crate::fixture::{Fixture, open, rows};
use crate::ld_ffi::tests::{Desk, Handle, ROWS, files};
use crate::ld_ffi::{lime_ld_close, lime_ld_table_changed};
use std::ptr::null_mut;

mod order_of_lime6;

const OK: FileResult = FileResult { code: 0, sqlite: 0 };

struct Held(*mut Batch);

impl Drop for Held {
    fn drop(&mut self) {
        unsafe { lime_learn_free(self.0) }
    }
}

fn finish(ld: Handle, known_only: bool) -> (Held, usize) {
    let (mut batch, mut dropped) = (null_mut(), 0);
    assert_eq!(unsafe { lime_ld_finish(ld.0, known_only.into(), &mut batch, &mut dropped) }, OK);
    (Held(batch), dropped)
}

impl Held {
    /// The host joined the text.
    fn phrase(&self, text: &str) -> i32 {
        self.phrase_of(text, 0)
    }
    fn phrase_of(&self, text: &str, picked: i32) -> i32 {
        unsafe { lime_learn_phrase(self.0, Utf8::view(text), picked) }.code
    }
    fn place(&self, table: &str, code: &str, text: &str) -> i32 {
        unsafe { lime_learn_place(self.0, Utf8::view(table), Utf8::view(code), Utf8::view(text)) }.code
    }
    fn apply(&self, learning: &str, waiting: bool) -> FileResult {
        unsafe { lime_learn_apply(Utf8::view(learning), self.0, waiting.into()) }
    }
}

/// Learn the phrases that ended.
pub(crate) fn take(ld: Handle, learning: &str) {
    assert_eq!(finish(ld, false).0.apply(learning, false), OK);
}

/// One use of a pair
pub(crate) fn learn_pair(database: &str, first: &str, second: &str, waiting: bool) {
    let mut batch = null_mut();
    assert_eq!(unsafe { lime_learn_batch(Utf8::view(database), 1, &mut batch) }, OK);
    let batch = Held(batch);
    assert_eq!(unsafe { lime_learn_pair(batch.0, Utf8::view(first), Utf8::view(second)) }, OK);
    assert_eq!(batch.apply(database, waiting), OK);
}

/// The user took a result that was not the first one.
pub(crate) fn learn_place(database: &str, table: &str, code: &str, text: &str) {
    let mut batch = null_mut();
    assert_eq!(unsafe { lime_learn_batch(Utf8::view(database), 0, &mut batch) }, OK);
    let batch = Held(batch);
    assert_eq!((batch.place(table, code, text), batch.apply(database, false)), (0, OK));
}

pub(crate) fn transfer(keyboard: &str, app: &str) {
    let mut more = 1;
    while more != 0 {
        assert_eq!(unsafe { lime_learn_transfer(Utf8::view(keyboard), Utf8::view(app), &mut more) }, OK);
    }
}

/// The keyboard takes a copy of the file of the app.
pub(crate) fn take_copy(folder: &Fixture, app: &str, keyboard: &str) {
    let copy = folder.path("snapshot.db");
    let _ = std::fs::remove_file(&copy);
    crate::common::run(&open(app), &format!("VACUUM INTO '{copy}'")).unwrap();
    let mut more = 1;
    while more != 0 {
        assert_eq!(unsafe { lime_learn_take(Utf8::view(&copy), Utf8::view(keyboard), &mut more) }, OK);
    }
}

fn learned(path: &str) -> Vec<String> {
    rows(&open(path), "SELECT word,userscore FROM ngram WHERE userscore>0 ORDER BY word")
}

/// Type the keys and pick these texts.
fn input(ld: Handle, keys: &str, texts: &[&str]) {
    ld.key(keys).unwrap();
    for text in texts {
        ld.choose(text);
    }
}

#[test]
fn the_phrases_of_an_input_are_learned_and_found() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    assert_ne!(ld.texts("sucl")[0], "妳號");
    input(ld, "sucl", &["妳", "號"]);
    // The first result for all keys only confirms a known phrase. One character is no phrase.
    input(ld, "su3cl3", &["你好"]);
    input(ld, "wu0", &["天"]);
    let (batch, dropped) = finish(ld, false);
    assert_eq!((dropped, batch.apply(&database, false), learned(&database)), (0, OK, vec!["妳號|1".into()]));
    // The second call has no effect, and the batch accepts no other phrase.
    assert_eq!((batch.apply(&database, false), batch.phrase("天氣")), (OK, Code::Argument as i32));
    assert_eq!(learned(&database), ["妳號|1"]);
    // Two sources know the text now, and the open session finds it.
    let list = ld.search("sucl").unwrap();
    assert_eq!(list.iter().find(|one| one.text == "妳號").unwrap().source, 4);
    // Nothing is left for the next batch.
    assert_eq!((finish(ld, false).0.apply(&database, false), learned(&database).len()), (OK, 1));
    ld.close();
}

/// 自動學習新詞 = off: only a phrase that a source has
#[test]
fn a_batch_can_have_only_known_phrases() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    desk.rows.push(("sucl".into(), "sucl".into(), "妳號".into(), 0));
    let ld = desk.open(&database, true);
    // 妳號 is only in the table, and 植物 is in the model. The user picks them in two parts.
    input(ld, "sucl", &["妳", "號"]);
    input(ld, "56j4", &["植", "物"]);
    input(ld, "su3wu0", &["你", "天"]);
    input(ld, "suwu0", &["妳", "天"]);
    let (batch, _) = finish(ld, true);
    assert_eq!((batch.phrase("職務"), batch.phrase("王小明")), (0, 0));
    assert_eq!((batch.apply(&database, false), learned(&database)), (OK, ["妳號|1", "植物|1", "職務|1"].map(String::from).to_vec()));
    ld.close();
}

/// The switch 自動學習新詞 stops only the new phrases that the program makes. A picked result of a source always counts.
#[test]
fn a_picked_result_counts_also_without_new_phrases() {
    let longest = "天氣天氣天氣天氣";
    for known_only in [false, true] {
        let (_folder, database) = files();
        let mut desk = Desk::new(ROWS);
        // The model has none of these phrases. The first row of each code is only there so that the pick is not the first result.
        // A built text needs a pair. 妳號 has one, but the model does not have it as a phrase, so it stays a built text.
        crate::common::run(&open(&database), "INSERT INTO ngram(context,word,basescore) VALUES('妳','號',-4)").unwrap();
        for (code, word) in [("x0", "你氣"), ("x0", "妳氣"), ("x8", "天好"), ("x8", "3C店"), ("x9", "你"), ("x9", longest), ("sucl", "你號"), ("sucl", "尼號")] {
            desk.rows.push((code.into(), code.into(), word.into(), 0));
        }
        let ld = desk.open(&database, true);
        let teach = |keys: &str, texts: &[&str]| {
            input(ld, keys, texts);
            let before = learned(&database);
            assert_eq!(finish(ld, known_only).0.apply(&database, false), OK);
            learned(&database).into_iter().filter(|row| !before.contains(row)).collect::<Vec<_>>()
        };
        // A phrase of the table, a phrase with other signs, and the longest phrase
        assert_eq!(teach("x0", &["妳氣"]), ["妳氣|1"]);
        assert_eq!(teach("x8", &["3C店"]), ["3C店|1"]);
        assert_eq!(teach("x9", &[longest]), [format!("{longest}|1")]);
        // A built text, and one that the table also has
        let built = teach("sucl", &["妳號"]);
        assert_eq!(built, if known_only { vec![] } else { vec!["妳號|1".to_string()] });
        assert_eq!(ld.search("sucl").unwrap().iter().find(|one| one.text == "尼號").unwrap().source & 1, 1);
        assert_eq!(teach("sucl", &["尼號"]), ["尼號|1"]);
        // A learned phrase without uses is still known.
        crate::common::run(&open(&database), "UPDATE ngram SET userscore=0 WHERE word='妳氣'").unwrap();
        let (batch, _) = finish(ld, known_only);
        assert_eq!((batch.phrase("妳氣"), batch.apply(&database, false)), (0, OK));
        assert!(learned(&database).contains(&"妳氣|1".to_string()));
        // Each pick counts alone if the complete text is too long, has another sign, or is not known. The first result teaches nothing.
        assert_eq!(teach("x8x8", &["3C店", "3C店"]), ["3C店|3"]);
        assert_eq!(teach("x8x0", &["天好", "妳氣"]), if known_only { vec!["妳氣|2"] } else { vec!["天好妳氣|1"] });
        // A list of the host: a word of the related list, and a text that the host joined
        let (batch, _) = finish(ld, known_only);
        assert_eq!((batch.phrase_of("卡拉OK", 1), batch.phrase_of("外甥女", 1), batch.phrase_of("王小明", 0)), (0, 0, 0));
        assert_eq!(batch.apply(&database, false), OK);
        let now = learned(&database);
        assert_eq!(["卡拉OK|1", "外甥女|1", "王小明|1"].map(|row| now.contains(&row.to_string())), [true, true, !known_only]);
        // A removed phrase stays away, also with a pick from another source.
        crate::common::run(&open(&database), "INSERT INTO ngram(context,word,customorder) VALUES('@x','3C店',-2)").unwrap();
        let (batch, _) = finish(ld, known_only);
        assert_eq!((batch.phrase_of("3C店", 1), batch.apply(&database, false), learned(&database)), (0, OK, now));
        ld.close();
    }
}

/// These phrases are not in the model. LIME gives them after its related pair has the score 21.
#[test]
fn phrases_from_separate_inputs() {
    let words = [
        ("陳", "tp6"), ("醫", "u"), ("師", "g"), ("我", "ji3"), ("們", "ap6"), ("公", "ej/"), ("司", "n"), ("王", "j;6"), ("小", "vul3"),
        ("明", "au/6"), ("板", "103"), ("橋", "ful6"), ("高", "el"), ("中", "5j/"),
        // Other characters with the same keys, which the model prefers
        ("成", "tp6"), ("一", "u"), ("詩", "g"), ("斯", "n"), ("名", "au/6"), ("巧", "ful6"), ("鐘", "5j/"),
    ];
    let folder = Fixture::new();
    let database = folder.database("lime.db");
    for (word, _) in words {
        let score = if "成一詩斯名巧鐘".contains(word) { -2.0 } else { -4.0 };
        crate::common::run(&open(&database), &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','{word}',{score},0,NULL)")).unwrap();
    }
    let mut desk = Desk::new(&words.map(|(word, code)| (code, word)));
    let ld = desk.open(&database, true);
    let phrases = [("陳醫師", "tpug"), ("我們公司", "jiapej/n"), ("王小明", "j;vulau/"), ("板橋高中", "10fulel5j/")];
    for (phrase, keys) in phrases {
        assert_ne!(ld.texts(keys)[0], phrase);
        let (batch, _) = finish(ld, false);
        assert_eq!((batch.phrase(phrase), batch.apply(&database, false)), (0, OK));
        assert_eq!(ld.texts(keys)[0], phrase);
    }
    // A removed phrase stays away.
    crate::common::run(&open(&database), "INSERT INTO ngram(context,word,customorder) VALUES('@x','王小明',-2)").unwrap();
    let (batch, _) = finish(ld, false);
    assert_eq!((batch.phrase("王小明"), batch.apply(&database, false)), (0, OK));
    assert!(!ld.texts("j;vulau/").contains(&"王小明".to_string()));
    assert_eq!(batch.phrase("我們"), Code::Argument as i32);
    // These texts have no effect.
    let before = learned(&database);
    let (batch, _) = finish(ld, false);
    for text in ["我", "我們公司的", "我a", "我，", ""] {
        assert_eq!(batch.phrase(text), 0, "{text}");
    }
    for text in ["我", "3C", "一二三四五六七八九", "@我們", ""] {
        assert_eq!(batch.phrase_of(text, 1), 0, "{text}");
    }
    assert_eq!((batch.phrase_of("我們", 2), batch.phrase_of("我們", -1)), (Code::Argument as i32, Code::Argument as i32));
    assert_eq!((batch.apply(&database, false), learned(&database)), (OK, before));
    ld.close();
}

/// Learned phrases can have eight characters. A removed text is not built from its parts.
#[test]
fn a_long_added_phrase_is_found_and_a_removed_one_is_not_built() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let (text, keys) = ("你好天氣你好天氣", "su3cl3wu0fu4su3cl3wu0fu4");
    let sql = |text: &str| crate::common::run(&open(&database), text).unwrap();
    sql(&format!("INSERT INTO ngram(context,word,customorder) VALUES('@x','{text}',-1)"));
    assert_eq!(ld.search(keys).unwrap()[0].text, text);
    assert_eq!(ld.search(keys).unwrap()[0].source & 4, 4);
    sql(&format!("UPDATE ngram SET customorder=-2 WHERE word='{text}'"));
    let texts = ld.texts(keys);
    assert!(!texts.contains(&text.to_string()) && texts.len() > 3, "{texts:?}");
    ld.close();
}

#[test]
fn the_session_reports_the_phrases_that_it_lost() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    for _ in 0..70 {
        input(ld, "sucl", &["妳", "號"]);
    }
    let (batch, dropped) = finish(ld, false);
    assert_eq!((dropped, batch.apply(&database, true), learned(&database)), (6, OK, vec!["妳號|64".into()]));
    assert_eq!(finish(ld, false).1, 0);
    // Nobody takes the next phrase, and an open phrase with two picks ends with the session.
    input(ld, "sucl", &["妳", "號"]);
    input(ld, "suclwu0", &["妳", "號"]);
    let mut lost = 9;
    assert_eq!((unsafe { lime_ld_close(ld.0, &mut lost) }, lost), (OK, 2));
    lost = 9;
    assert_eq!((unsafe { lime_ld_close(null_mut(), &mut lost) }, lost), (OK, 0));
}

/// The keyboard finishes a phrase, and the user resets the learning before the write.
#[test]
fn a_reset_makes_a_batch_old() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    input(ld, "sucl", &["妳", "號"]);
    let (batch, _) = finish(ld, false);
    assert_eq!(unsafe { lime_learning_reset(Utf8::view(&database)) }, OK);
    assert_eq!((batch.apply(&database, false).code, learned(&database).len()), (Code::Outdated as i32, 0));
    // The session continues. Its next list has the new number.
    input(ld, "sucl", &["妳", "號"]);
    assert_eq!((finish(ld, false).0.apply(&database, false), learned(&database).len()), (OK, 1));
    ld.close();
}

/// Finding 3 of the review: a host that never calls lime_ld_results
#[test]
fn a_session_without_a_list_learns_after_a_reset() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let try_batch = || {
        let (batch, _) = finish(ld, false);
        assert_eq!(batch.phrase("妳號"), 0);
        batch.apply(&database, false).code
    };
    let renew: [&dyn Fn(); 2] = [&|| drop(ld.search("su3").unwrap()), &|| ld.end()];
    for (i, renew) in renew.into_iter().enumerate() {
        assert_eq!(unsafe { lime_learning_reset(Utf8::view(&database)) }, OK);
        assert_eq!(try_batch(), Code::Outdated as i32, "{i}");
        renew();
        assert_eq!((try_batch(), learned(&database)), (0, vec!["妳號|1".into()]), "{i}");
    }
    ld.close();
}

/// 許氏, 倚天 26, and the tables without 連打 have no session.
#[test]
fn a_batch_needs_no_session() {
    let (folder, database) = files();
    let batch = |path: &str, known_only: i32| {
        let mut batch = null_mut();
        (unsafe { lime_learn_batch(Utf8::view(path), known_only, &mut batch) }, Held(batch))
    };
    let (result, new) = batch(&database, 0);
    assert_eq!((result, new.phrase("妳號"), new.phrase("妳號"), new.apply(&database, false)), (OK, 0, 0, OK));
    assert_eq!(learned(&database), ["妳號|2"]);
    // 自動學習新詞 = off: the model or the learning must know the phrase.
    let (_, known) = batch(&database, 1);
    assert_eq!((known.phrase("妳號"), known.phrase("職務"), known.phrase("天號"), known.apply(&database, false)), (0, 0, 0, OK));
    assert_eq!(learned(&database), ["妳號|3", "職務|1"]);
    // The batch is from before a reset. The next one has the new number, so the host only makes another batch.
    let (_, old) = batch(&database, 0);
    assert_eq!((old.phrase("妳號"), unsafe { lime_learning_reset(Utf8::view(&database)) }), (0, OK));
    assert_eq!(old.apply(&database, false).code, Code::Outdated as i32);
    let (_, new) = batch(&database, 0);
    assert_eq!((new.phrase("妳號"), new.apply(&database, true), learned(&database)), (0, OK, vec!["妳號|1".into()]));
    // The order of the characters, with the switches
    for options in [NO_ORDER, 0] {
        let (_, new) = batch(&database, options);
        assert_eq!((new.place("cj", "ab", "明"), new.apply(&database, true)), (0, OK));
    }
    let order = "SELECT context,word,userscore FROM ngram WHERE context LIKE '@#%'";
    assert_eq!(rows(&open(&database), order), ["@#cj/ab|明|1"]);
    let app = folder.path("app.db");
    std::fs::copy(files().1, &app).unwrap();
    transfer(&database, &app);
    assert_eq!(rows(&open(&app), order), ["@#cj/ab|明|1"]);
    // Wrong inputs
    let (_, new) = batch(&database, 0);
    for [table, code, text] in [["", "a", "明"], ["C j", "a", "明"], ["cj", "", "明"], ["cj", "a", ""], ["cj", "a\n", "明"]] {
        assert_eq!(new.place(table, code, text), Code::Argument as i32, "{table} {code} {text}");
    }
    assert_eq!(batch(&database, 8).0.code, Code::Argument as i32);
    let missing = folder.path("missing.db");
    let (result, held) = batch(&missing, 0);
    assert_eq!((result.code, held.0.is_null()), (Code::NoDatabase as i32, true));
    assert_eq!(unsafe { lime_learn_batch(Utf8::view(&database), 0, null_mut()) }.code, Code::Argument as i32);
}

/// A learned phrase needs a row for each character. The user adds the missing row later.
#[test]
fn a_learned_phrase_comes_after_its_last_character_has_a_row() {
    let (_folder, database) = files();
    let rows: Vec<_> = ROWS.iter().copied().filter(|(_, word)| *word != "天").collect();
    let mut desk = Desk::new(&rows);
    let ld = desk.open(&database, true);
    let (batch, _) = finish(ld, false);
    assert_eq!((batch.phrase("你好天"), batch.apply(&database, false)), (0, OK));
    assert!(!ld.texts("suclwu0").contains(&"你好天".to_string()));
    desk.rows.push(("wu0".into(), "wu0".into(), "天".into(), 0));
    // The session still has the old rows.
    assert!(!ld.texts("suclwu0").contains(&"你好天".to_string()));
    assert_eq!(unsafe { lime_ld_table_changed(ld.0, 4, 3) }, OK);
    let list = ld.search("suclwu0").unwrap();
    let one = list.iter().find(|one| one.text == "你好天").unwrap();
    assert_eq!((one.keys, one.source), (7, 4));
    ld.close();
}

#[test]
fn a_busy_file_keeps_the_batch() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    input(ld, "sucl", &["妳", "號"]);
    let (batch, _) = finish(ld, false);
    let other = open(&database);
    crate::common::run(&other, "BEGIN IMMEDIATE").unwrap();
    assert_eq!(batch.apply(&database, true).code, Code::DatabaseBusy as i32);
    crate::common::run(&other, "ROLLBACK").unwrap();
    assert_eq!((batch.apply(&database, true), learned(&database)), (OK, vec!["妳號|1".into()]));
    ld.close();
}

/// The two files of iOS with an open session of the keyboard
#[test]
fn the_exchange_works_beside_an_open_session() {
    let (folder, keyboard) = files();
    let (app, copy) = (folder.path("app.db"), folder.path("copy.db"));
    crate::sqlite::Connection::create(&app).unwrap().write(crate::common::create_learning).unwrap();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&keyboard, true);
    input(ld, "sucl", &["妳", "號"]);
    assert_eq!(finish(ld, false).0.apply(&keyboard, true), OK);
    let mut more = 9;
    assert_eq!(unsafe { lime_learn_transfer(Utf8::view(&keyboard), Utf8::view(&app), &mut more) }, OK);
    assert_eq!((more, learned(&app)), (0, vec!["妳號|1".into()]));
    // The app adds a phrase. The keyboard finds it after the merge.
    crate::common::run(&open(&app), "INSERT INTO ngram(context,word,userscore) VALUES('','尼好',3)").unwrap();
    std::fs::copy(&app, &copy).unwrap();
    assert!(ld.search("su6cl3").unwrap().iter().all(|one| one.text != "尼好" || one.source != 4));
    assert_eq!((unsafe { lime_learn_take(Utf8::view(&copy), Utf8::view(&keyboard), &mut more) }, more), (OK, 0));
    assert_eq!(ld.search("su6cl3").unwrap()[0].source, 4);
    ld.close();
}

#[test]
fn wrong_inputs_have_stable_codes() {
    let (folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let missing = folder.path("missing.db");
    let (path, none) = (Utf8::view(&database), Utf8::view(&missing));
    let (batch, _) = finish(ld, false);
    let mut more = 0;
    let argument = Code::Argument as i32;
    unsafe {
        assert_eq!(lime_ld_finish(ld.0, 0, null_mut(), null_mut()).code, argument);
        let mut output = std::ptr::dangling_mut();
        assert_eq!((lime_ld_finish(std::ptr::null(), 0, &mut output, null_mut()).code, output.is_null()), (argument, true));
        assert_eq!(lime_learn_phrase(null_mut(), Utf8::view("天氣"), 0).code, argument);
        assert_eq!(lime_learn_apply(path, null_mut(), 0).code, argument);
        lime_learn_free(null_mut());
        assert_eq!(lime_learn_transfer(path, path, &mut more).code, argument);
        assert_eq!(lime_learn_take(path, path, &mut more).code, argument);
        assert_eq!(lime_learning_restored(path, path).code, argument);
        assert_eq!(lime_learn_transfer(path, path, null_mut()).code, argument);
        let wanted = Code::NoDatabase as i32;
        assert_eq!(batch.apply(&missing, false).code, wanted);
        for result in [
            lime_learn_transfer(path, none, &mut more), lime_learn_transfer(none, path, &mut more),
            lime_learn_take(none, path, &mut more), lime_learn_take(path, none, &mut more),
            lime_learning_reset(none), lime_learning_restored(none, path), lime_learning_adopt(none),
            lime_learning_forget_table(none, Utf8::view("cj")),
            lime_learning_move(none, Utf8::view("cj"), Utf8::view("a"), Utf8::view("日"), Utf8::view("b"), Utf8::view("日"), -1),
        ] {
            assert_eq!(result.code, wanted);
        }
        assert_eq!(lime_learning_adopt(Utf8::view("")).code, argument);
        // The live file can be missing.
        let copy = folder.path("copy.db");
        std::fs::copy(&database, &copy).unwrap();
        assert_eq!(lime_learning_restored(Utf8::view(&copy), none), OK);
        assert!(!std::path::Path::new(&missing).exists());
    }
    assert_eq!(batch.apply(&database, false), OK);
    ld.close();
}

fn correct(database: &str, table: &str, old: [&str; 2], new: [&str; 2]) -> FileResult {
    let [old, new] = [old, new].map(|texts| texts.map(Utf8::view));
    unsafe { lime_learning_move(Utf8::view(database), Utf8::view(table), old[0], old[1], new[0], new[1], -1) }
}

#[test]
fn a_correction_of_a_record_and_of_a_pair() {
    let (_folder, database) = files();
    let argument = Code::Argument as i32;
    for (table, code, word) in [("CJ", "a", "日"), ("cj", "", "日"), ("cj", "a", ""), ("cj", "a\tb", "日"), ("cj", "a", "日\n"), ("", "", "日"), ("", "明", ""), ("", "明", "a\0")] {
        let good = if table.is_empty() { ["明", "日"] } else { ["b", "日"] };
        assert_eq!(correct(&database, table, [code, word], good).code, argument, "{table} {code} {word}");
        assert_eq!(correct(&database, table, good, [code, word]).code, argument, "{table} {code} {word}");
    }
    learn_place(&database, "cj", "a", "日");
    learn_place(&database, "cj", "b", "日");
    assert_eq!(correct(&database, "cj", ["a", "日"], ["b", "日"]), OK);
    learn_pair(&database, "明", "日", false);
    // The first text is the Chinese end of the committed text, as for lime_learn_pair.
    assert_eq!(correct(&database, "", ["3C明", "日"], ["明", "月"]), OK);
    let learned = "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY context";
    assert_eq!(rows(&open(&database), learned), ["@#cj/b|日|2", "明|月|1"]);
    let old = unsafe { lime_learning_move(Utf8::view(&database), Utf8::view("cj"), Utf8::view("b"), Utf8::view("日"), Utf8::view("a"), Utf8::view("日"), 12345) };
    assert_eq!(old.code, Code::Outdated as i32);
    assert_eq!(rows(&open(&database), learned), ["@#cj/b|日|2", "明|月|1"]);
}

/// The learning cases of LIME. LIME saves a phrase with a code from its table. The learning file needs no code, so it also
/// learns a phrase whose code LIME does not know.
#[cfg(feature = "continuous-cases")]
#[test]
fn area_learning() {
    use crate::cases::area;
    use crate::ld::Found;
    use crate::typing::Typing;

    fn pick(typing: &mut Typing, text: &str, keys: usize, source: u32) {
        let revision = typing.revision();
        let one = Found { text: text.encode_utf16().collect(), keys, cuts: vec![], source, flags: 0, code: Vec::new() };
        typing.show(revision, 1, 0, vec![one]).unwrap();
        let edit = typing.pick(revision, 1, 0).unwrap();
        typing.confirm(edit.action, true).unwrap();
    }

    let (mut used, mut more) = (0, Vec::new());
    for case in area(&["learning"]) {
        let (id, folder) = (case.id(), Fixture::new());
        let path = folder.path("learning.db");
        crate::sqlite::Connection::create(&path).unwrap().write(crate::common::create_learning).unwrap();
        let (mut typing, mut separate) = (Typing::new(false, 0), Vec::new());
        for (i, step) in case.steps().iter().enumerate() {
            if let Some(units) = step["phrase"].as_array() {
                // A character of the related list has no typed key. It is an input of its own. LIME gives the phrase if the score
                // of the pair is more than 20, also if it cannot save the phrase itself because a code is missing.
                if units.iter().any(|unit| unit["kind"] == "related") {
                    let words: String = units.iter().map(|unit| unit["word"].as_str().unwrap()).collect();
                    for unit in units.iter().filter(|unit| unit["kind"] != "related") {
                        typing.key(unit["code"].as_str().unwrap()).unwrap();
                        pick(&mut typing, unit["word"].as_str().unwrap(), unit["code"].as_str().unwrap().len(), 1);
                    }
                    separate.push(Use { word: words.encode_utf16().collect(), generation: 0, known: true, ..Use::default() });
                    continue;
                }
                let keys = |unit: &serde_json::Value| unit["code"].as_str().unwrap().to_string();
                typing.key(&units.iter().map(keys).collect::<String>()).unwrap();
                for unit in units {
                    // English text and the typed code are no picks. LIME ends the input.
                    if ["english", "composing"].contains(&unit["kind"].as_str().unwrap()) {
                        typing.end();
                    } else {
                        pick(&mut typing, unit["word"].as_str().unwrap(), keys(unit).len(), 1);
                    }
                }
            } else if let Some(keys) = step["type"].as_str() {
                typing.key(keys).unwrap();
            } else if let Some(word) = step["pick"].as_str() {
                let keys = case.expected(i, "consumed").as_u64().unwrap();
                pick(&mut typing, word, keys as usize, 1);
            }
        }
        let known_only = case.setting("learn_phrase") == Some(false);
        // The lists of the cases have one result, so `teaches` has no meaning here.
        let mut uses: Vec<Use> = typing.take_ended().0.iter()
            .map(|one| Use { word: one.text(), generation: 0, known: one.known, ..Use::default() })
            .filter(|one| chinese::is_joined(&one.word)).collect();
        // LIME saves the related pair, and it gives the phrase if the score is more than 20.
        for (first, second, score) in case.related() {
            if score > 20 {
                uses.push(Use { word: format!("{first}{second}").encode_utf16().collect(), generation: 0, known: true, ..Use::default() });
            }
        }
        // Without this call, the pair is not learned.
        let single: Vec<String> = separate.iter().map(|one| String::from_utf16(&one.word).unwrap()).collect();
        learn::apply(&path, &uses, false, Switches { phrases: !known_only, ..Switches::ON }).unwrap();
        let before: Vec<String> = rows(&open(&path), "SELECT word FROM ngram");
        assert!(single.iter().all(|word| !before.contains(word)), "{id}: {before:?}");
        learn::apply(&path, &separate, false, Switches::ON).unwrap();
        let mut expected: Vec<String> = case.saved().into_iter().filter(|word| word.chars().count() > 1).collect();
        expected.sort();
        expected.dedup();
        let found: Vec<String> = rows(&open(&path), "SELECT word FROM ngram ORDER BY word");
        let extra: Vec<_> = found.iter().filter(|word| !expected.contains(word)).cloned().collect();
        assert!(expected.iter().all(|word| found.contains(word)), "{id}: {expected:?} {found:?}");
        assert!(crate::common::count(&open(&path), "SELECT max(0,coalesce(max(userscore),0)) FROM ngram").unwrap() < 2, "{id}");
        if !extra.is_empty() {
            more.push((id, extra.join(" ")));
        }
        used += 1;
    }
    let wanted = [
        ("learn-second-word-lookup-fails", "你好天"),
        ("learn-second-word-empty-code", "你好天"),
        ("learn-first-word-lookup-fails", "你好天氣"),
        ("learn-first-word-empty-code", "好天你"),
        ("learn-single-second-empty-code", "你天"),
        ("learn-single-first-empty-code", "天好"),
        ("learn-unknown-first-character-skips-rest", "孩好"),
    ];
    assert_eq!((used, more), (25, wanted.map(|(id, text)| (id.to_string(), text.to_string())).to_vec()));
}

/// The tables of LIME, and the one that only the desktop programs fill
fn tables() -> impl Iterator<Item = &'static str> {
    crate::common::TABLES.into_iter().chain([crate::common::ARRAY40])
}

const KEYS: [&str; 2] = ["ab", "cd"];
const KEYBOARD: i32 = 2;
const APP: i32 = 4;

fn phrase<T>(text: &str, work: impl FnOnce(&[crate::phrases_ffi::Unit]) -> T) -> T {
    let words: Vec<String> = text.chars().map(String::from).collect();
    let units: Vec<_> = KEYS.iter().zip(&words).map(|(key, word)| crate::phrases_ffi::Unit { key: Utf8::view(key), character: Utf8::view(word) }).collect();
    work(&units)
}

/// The user adds or removes a phrase with its keys in this table.
fn decide(path: &str, table: &str, text: &str, block: bool, side: i32) {
    use crate::phrases_ffi::{lime_phrase_add, lime_phrase_block};
    let work = if block { lime_phrase_block } else { lime_phrase_add };
    assert_eq!(phrase(text, |units| unsafe { work(Utf8::view(path), Utf8::view(table), units.as_ptr(), 2, side, -1, null_mut()) }), OK, "{table}");
}

/// 1: the user added the phrase. 2: the user removed it.
fn decision(path: &str, table: &str, text: &str) -> i32 {
    let mut state = -1;
    assert_eq!(phrase(text, |units| unsafe { crate::phrases_ffi::lime_phrase_state(Utf8::view(path), Utf8::view(table), units.as_ptr(), 2, &mut state) }), OK);
    state
}

fn places(path: &str, table: &str) -> Vec<String> {
    rows(&open(path), &format!("SELECT word,userscore FROM ngram WHERE context='@#{table}/ab' AND userscore>0 ORDER BY word"))
}

fn forget(path: &str, table: &str) -> FileResult {
    unsafe { lime_learning_forget_table(Utf8::view(path), Utf8::view(table)) }
}

/// A phrase of a table without a short prefix has the context `@#cj5/ab #cj5/cd`. This is no place.
#[test]
fn a_deletion_of_the_places_keeps_the_phrases_of_each_table() {
    let header = include_str!("../../include/lime_learn.h").replace('\r', "").replace("\n *", "\n");
    let start = header.find("  CREATE TABLE IF NOT EXISTS lime_core").unwrap();
    let end = start + header[start..].find("1577836800));").unwrap();
    let statements = format!("{}1577836800))", &header[start..end]);
    for table in tables() {
        for host in [false, true] {
            let folder = Fixture::new();
            let path = folder.database("lime.db");
            decide(&path, table, "測詞", false, 0);
            decide(&path, table, "刪除", true, 0);
            learn_place(&path, table, "ab", "日");
            // A place can have a mark too, and other tables have the same start.
            let other = format!("{table}0");
            crate::common::run(&open(&path), &format!("INSERT INTO ngram(context,word,userscore,customorder) VALUES('@#{table}/ab','單字',3,-2),('@#{other}/ab','日',4,NULL)")).unwrap();
            if host {
                open(&path).write(|db| statements.replace("array", table).split(';').try_for_each(|sql| crate::common::run(db, sql))).unwrap();
            } else {
                assert_eq!(forget(&path, table), OK);
            }
            assert_eq!((decision(&path, table, "測詞"), decision(&path, table, "刪除")), (1, 2), "{table} {host}");
            assert_eq!((places(&path, table), places(&path, &other)), (vec![], vec!["日|4".to_string()]), "{table} {host}");
            assert_eq!(rows(&open(&path), "SELECT userscore,customorder FROM ngram WHERE word='單字'"), ["0|-2"], "{table} {host}");
        }
    }
}

/// The same on iOS, with phrases and uses that wait in the keyboard
#[test]
fn a_deletion_of_the_places_keeps_the_phrases_in_both_files() {
    for table in tables() {
        let folder = Fixture::new();
        let [app, keyboard] = ["app.db", "keyboard.db"].map(|name| folder.database(name));
        decide(&app, table, "測詞", false, APP);
        decide(&app, table, "刪除", true, APP);
        learn_place(&app, table, "ab", "日");
        transfer(&keyboard, &app);
        take_copy(&folder, &app, &keyboard);
        let check = |path: &str, wanted: &[(&str, i32)], places_left: &[&str]| {
            for (text, state) in wanted {
                assert_eq!(decision(path, table, text), *state, "{table} {text} {path}");
            }
            assert_eq!(places(path, table), places_left, "{table} {path}");
        };
        check(&keyboard, &[("測詞", 1), ("刪除", 2)], &["日|1"]);
        // These wait in the keyboard.
        decide(&keyboard, table, "等待", false, KEYBOARD);
        decide(&keyboard, table, "不要", true, KEYBOARD);
        let place = Use { context: uses::order(table, &wide("ab")), word: wide("月"), generation: 0, known: true, ..Use::default() };
        assert_eq!(learn::apply(&keyboard, &[place], true, crate::uses::Switches::ON), Ok(true));
        assert_eq!(forget(&app, table), OK);
        let all = [("測詞", 1), ("刪除", 2), ("等待", 1), ("不要", 2)];
        // The copy comes first, as without full access.
        take_copy(&folder, &app, &keyboard);
        check(&keyboard, &all, &[]);
        transfer(&keyboard, &app);
        take_copy(&folder, &app, &keyboard);
        check(&keyboard, &all, &[]);
        check(&app, &all, &[]);
        // The keyboard has a later deletion than the copy. The new phrases of the copy still come.
        decide(&app, table, "新的", false, APP);
        decide(&app, table, "舊的", true, APP);
        learn_place(&app, table, "ab", "火");
        assert_eq!(forget(&keyboard, table), OK);
        take_copy(&folder, &app, &keyboard);
        check(&keyboard, &[&all[..], &[("新的", 1), ("舊的", 2)]].concat(), &[]);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[test]
fn a_reset_removes_the_phrases_and_the_places_of_each_table() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    for table in tables() {
        decide(&path, table, "測詞", false, 0);
        decide(&path, table, "刪除", true, 0);
        learn_place(&path, table, "ab", "日");
        assert_eq!(unsafe { lime_learning_reset(Utf8::view(&path)) }, OK);
        assert_eq!((decision(&path, table, "測詞"), decision(&path, table, "刪除")), (0, 0), "{table}");
        assert_eq!(places(&path, table), [""; 0], "{table}");
        assert_eq!(rows(&open(&path), "SELECT count(*) FROM ngram WHERE customorder IS NOT NULL"), ["0"], "{table}");
    }
}

/// `e` and `c` are the prefixes of 智慧選字.
#[test]
fn a_wrong_name_is_no_table() {
    let (_folder, path) = files();
    crate::common::run(&open(&path), "INSERT INTO ngram(context,word,userscore,customorder) VALUES('@#e/k1 #e/k2','乙丁',3,NULL),('@#e/k1','乙',2,NULL),('@#c/a','日',2,NULL)").unwrap();
    let before = rows(&open(&path), "ngram");
    let argument = Code::Argument as i32;
    for table in ["", "e", "c", "a", "d", "g", "arry", "cj6", "CJ5", "array_user", "lime_cj", "dayi_two_key", "imtable1", "imtable11", "related", "cj/"] {
        assert_eq!(forget(&path, table).code, argument, "{table}");
        let mut batch = null_mut();
        assert_eq!(unsafe { lime_learn_batch(Utf8::view(&path), 0, &mut batch) }, OK);
        assert_eq!(Held(batch).place(table, "a", "日"), argument, "{table}");
        // An empty name is a pair.
        if !table.is_empty() {
            assert_eq!(correct(&path, table, ["a", "日"], ["b", "日"]).code, argument, "{table}");
        }
    }
    // The keys of a phrase are no code.
    assert_eq!(correct(&path, "cj5", ["ab #cj5/cd", "測詞"], ["ab", "測詞"]).code, argument);
    for table in tables() {
        assert_eq!(forget(&path, table), OK, "{table}");
    }
    assert_eq!(rows(&open(&path), "ngram"), before);
}
