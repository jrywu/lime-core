//! The text before the input: it changes the order of the results, and nothing else.
use super::session::Outcome;
use super::*;
use crate::learn_ffi::tests::take;
use std::fs;

impl Handle {
    pub fn before(self, text: &str) -> Outcome<u64> {
        self.before_view(Utf8::view(text))
    }
    fn before_view(self, text: Utf8) -> Outcome<u64> {
        let mut revision = 0;
        let result = unsafe { lime_ld_before(self.0, text, &mut revision) };
        if result == OK { Ok(revision) } else { Err(result) }
    }
    fn kept(self) -> String {
        String::from_utf16(lock(&unsafe { &*self.0 }.typing).before()).unwrap()
    }
    fn after(self, text: &str, keys: &str) -> Vec<One> {
        self.before(text).unwrap();
        self.search(keys).unwrap()
    }
}

/// `files` with pairs after 公 and after 公家
fn pairs() -> (Fixture, String) {
    let (folder, database) = files();
    let db = open_file(&database);
    for (context, word, base) in [
        ("", "公", -3.4), ("", "家", -3.0), ("", "公家", -4.6), ("公", "職務", -0.4), ("公", "職", -0.3), ("公", "氣", -0.2),
        ("公家", "器", -0.2), ("公家", "妳", -0.1), ("~公", "家", -0.5),
    ] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',{base},0,NULL)")).unwrap();
    }
    (folder, database)
}

/// The rows of `ROWS` with one character. The last row there is a phrase.
fn characters() -> Box<Desk> {
    let (last, rows) = ROWS.split_last().unwrap();
    assert_eq!(last.1, "植物");
    Desk::new(rows)
}

const INPUTS: [&str; 9] = ["5", "56", "56j", "56j4", "su3cl3", "wu0fu4", "wu0fu456j4", "su3", "fu4cl4su6"];

fn texts(list: &[One]) -> Vec<&str> {
    list.iter().map(|one| &one.text[..]).collect()
}

fn sorted(list: &[One]) -> Vec<&str> {
    let mut texts = texts(list);
    texts.sort_unstable();
    texts
}

/// Build = 0, as LIME has it for the confirmed first candidates
#[test]
fn the_text_before_the_input_selects_the_word_that_fits() {
    let (_folder, database) = pairs();
    let mut desk = characters();
    let mut options = desk.options(&database, true);
    options.build = 0;
    let ld = open_session(&options).unwrap();
    assert_eq!(texts(&ld.search("56j4").unwrap())[..2], ["植物", "職務"]);
    assert_eq!(texts(&ld.after("他公", "56j4"))[..2], ["職務", "植物"]);
    // Only the Chinese characters directly before the input count.
    for text in ["公。", "公 ", "公A", "公\n", "公。他", "A", "，"] {
        assert_eq!(texts(&ld.after(text, "56j4"))[..2], ["植物", "職務"], "{text}");
    }
    ld.close();
    // The longest word at the end counts too, and 公家器 needs the pair of 公家.
    for word in ["氣", "器"] {
        sql(&open_file(&database), &format!("INSERT INTO ngram(context,word,basescore) VALUES('{word}','植物',-4)")).unwrap();
    }
    let ld = desk.open(&database, true);
    assert_eq!(ld.search("fu456j4").unwrap()[0].text, "氣植物");
    assert_eq!(ld.after("公家", "fu456j4")[0].text, "器植物");
    assert_eq!(ld.after("他家", "fu456j4")[0].text, "氣植物");
    ld.close();
    // A phrase of the table stays before the phrases of the model.
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    assert_eq!(texts(&ld.after("公", "56j4"))[..2], ["植物", "職務"]);
    ld.close();
}

/// A list after an empty text is the list of a session that never had a text. So a private field gets the results of today.
#[test]
fn an_empty_text_gives_the_list_without_the_call() {
    let (_folder, database) = pairs();
    for (keyboard, phonetic, quick) in [(0, true, 0), (0, true, 1), (1, true, 0), (4, true, 0), (5, true, 0), (0, false, 0)] {
        let mut desk = Desk::new(ROWS);
        let mut open = || {
            let mut options = desk.options(&database, phonetic);
            (options.keyboard, options.quick) = (keyboard, quick);
            open_session(&options).unwrap()
        };
        let (plain, ld) = (open(), open());
        for keys in INPUTS {
            let list = plain.search(keys).unwrap();
            assert_eq!(ld.after("", keys), list, "{keys}");
            // No result is lost or new with a text, and an empty text also removes the last one.
            let other = ld.after("一家公家", keys);
            if keyboard == 0 && phonetic && keys.len() < 7 {
                assert_eq!(sorted(&other), sorted(&list), "{keys}");
            }
            assert_eq!(ld.after("", keys), list, "{keys} after a text");
            assert_eq!(ld.kept(), "");
        }
        plain.close();
        ld.close();
    }
}

/// The owner decided that the order of the table stays for one syllable.
#[test]
fn one_syllable_keeps_the_order_of_the_table() {
    let (_folder, database) = pairs();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    for (keys, first) in [("56", ["植", "職"]), ("fu4", ["氣", "器"]), ("su3", ["你", "妳"])] {
        for text in ["", "公", "公家", "他"] {
            assert_eq!(texts(&ld.after(text, keys))[..2], first, "{text} {keys}");
        }
    }
    ld.close();
}

/// A text can arrive late, change, and go away. The list is always the one of a new session with this text.
#[test]
fn a_late_text_gives_the_list_of_a_new_session() {
    let (_folder, database) = pairs();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let keys = "wu0fu456j4su3cl3";
    let lengths = [1, 3, 6, 6, 8, 10, 10, 13, 16, 13, 6, 10];
    for (length, text) in lengths.into_iter().zip(["", "公", "公", "公家", "公家", "", "公", "公", "他公家", "公家", "公", ""]) {
        let mut desk = Desk::new(ROWS);
        let new = desk.open(&database, true);
        assert_eq!(ld.after(text, &keys[..length]), new.after(text, &keys[..length]), "{text} {length}");
        new.close();
    }
    ld.close();
}

/// The model can be missing or incomplete, for example in a file of LIME 6.
#[test]
fn a_file_without_a_model_has_the_same_list_with_a_text() {
    let (_folder, database) = pairs();
    sql(&open_file(&database), "DROP TABLE ngram").unwrap();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    for keys in INPUTS {
        let list = ld.after("", keys);
        assert_eq!(ld.after("公家", keys), list, "{keys}");
    }
    ld.close();
}

/// A pick belongs to the list that the user sees. Another text gives another list.
#[test]
fn another_text_gives_a_new_revision() {
    let (_folder, database) = pairs();
    let mut desk = characters();
    let ld = desk.open(&database, true);
    ld.key("56j4").unwrap();
    let (list, old) = ld.results().unwrap();
    assert_eq!(list[0].text, "植物");
    let new = ld.before("公").unwrap();
    assert!(new > old);
    assert_eq!(ld.pick(old, 0), Err(FileResult { code: Code::Outdated as i32, sqlite: 0 }));
    let (list, revision) = ld.results().unwrap();
    assert_eq!((&list[0].text[..], revision), ("職務", new));
    // The same characters change nothing, so the list on the screen stays valid.
    assert_eq!(ld.before("一。公"), Ok(new));
    let edit = ld.pick(new, 0).unwrap();
    // A text during a pick does not stop the pick.
    ld.before("公家").unwrap();
    ld.confirm(edit.action, 1).unwrap();
    assert_eq!(ld.learned(), [""; 0]);
    ld.close();
}

/// Without a new call, the next search has no text. An old text would be wrong there.
#[test]
fn a_pick_the_end_and_a_wrong_text_remove_the_text() {
    let (_folder, database) = pairs();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    ld.key("su356j4").unwrap();
    // A key and a Backspace do not move the start of the input.
    ld.before("一二三四五六七八九公").unwrap();
    ld.key("5").unwrap();
    ld.backspace().unwrap();
    assert_eq!(ld.kept(), "三四五六七八九公");
    let (list, revision) = ld.results().unwrap();
    let edit = ld.pick(revision, list.iter().position(|one| one.text == "你").unwrap()).unwrap();
    // The application did not take the text, so nothing moved.
    ld.confirm(edit.action, 0).unwrap();
    assert_eq!(ld.kept(), "三四五六七八九公");
    ld.choose("你");
    assert_eq!(ld.kept(), "");
    ld.before("公").unwrap();
    ld.end();
    assert_eq!(ld.kept(), "");
    assert!(unsafe { &*ld.0 }.inner.lock().unwrap().as_ref().unwrap().0.before.is_empty());

    ld.before("公").unwrap();
    let wrong = Utf8 { data: b"\xe5\x85".as_ptr(), size: 2 };
    assert_eq!(ld.before_view(wrong), Err(FileResult { code: Code::Argument as i32, sqlite: 0 }));
    assert_eq!(ld.kept(), "");
    assert_eq!(unsafe { lime_ld_before(std::ptr::null(), Utf8::view("公"), std::ptr::null_mut()) }.code, Code::Argument as i32);
    assert_eq!(unsafe { lime_ld_before(ld.0, Utf8::view("公"), std::ptr::null_mut()) }, OK);
    ld.close();
}

/// ONE_LEARNING_RULE.md, section 5: the text before the input makes no other phrase weaker. 植物 is first without a text, and 職務 is first
/// after 公.
#[test]
fn a_result_that_only_the_text_brought_keeps_its_count() {
    // The pick, and the counts of 植物, 職務, and 植務 after it, without a text and with the text
    let cases = [("職務", [3, 7, 6], [6, 6, 6]), ("植物", [6, 6, 6], [7, 6, 6]), ("植務", [3, 6, 7], [3, 6, 7])];
    for (pick, without, with) in cases {
        for (text, expected) in [("", without), ("公", with), ("他", without)] {
            for parts in [false, true] {
                let (_folder, database) = pairs();
                let db = open_file(&database);
                sql(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','植務',-6,0,NULL)").unwrap();
                sql(&db, "UPDATE ngram SET userscore=6 WHERE context='' AND word IN ('植物','職務','植務')").unwrap();
                let mut desk = characters();
                let ld = desk.open(&database, true);
                ld.before(text).unwrap();
                // The keys come one by one, and the text can arrive late.
                for key in ["5", "6", "j", "4"] {
                    ld.key(key).unwrap();
                    ld.results().unwrap();
                }
                if parts {
                    ld.before("").unwrap();
                    ld.results().unwrap();
                    ld.before(text).unwrap();
                }
                ld.choose(pick);
                take(ld, &database);
                ld.close();
                let uses = |word: &str| crate::fixture::rows(&db, &format!("SELECT userscore FROM ngram WHERE context='' AND word='{word}'"));
                let found = ["植物", "職務", "植務"].map(|word| uses(word)[0].parse::<i32>().unwrap());
                assert_eq!(found, expected, "{pick} after {text:?}");
            }
        }
    }
}

/// The text goes to no file, also not with the learning. The learning is the same as without it if the order is the same.
/// With 公, 職務 is the first result, so its pick only confirms the order. ONE_LEARNING_RULE.md has this rule for each list.
#[test]
fn the_text_is_never_stored_or_learned() {
    let learned = ["", "祕密他", "祕密公"].map(|text| {
        let (folder, database) = pairs();
        let mut desk = characters();
        let ld = desk.open(&database, true);
        for picks in [&["職務"][..], &["你", "職務"], &["天", "氣"], &["職務"]] {
            let keys = match picks { ["職務"] => "56j4", ["天", ..] => "wu0fu4", _ => "su356j4" };
            ld.before(text).unwrap();
            ld.key(keys).unwrap();
            for pick in picks {
                ld.choose(pick);
                ld.before(text).unwrap();
            }
            ld.end();
            take(ld, &database);
        }
        ld.close();
        for file in fs::read_dir(&folder.0).unwrap() {
            let content = fs::read(file.unwrap().path()).unwrap();
            for secret in ["祕密", "密公", "密他", "祕"] {
                let utf16: Vec<u8> = secret.encode_utf16().flat_map(u16::to_le_bytes).collect();
                assert!(!content.windows(secret.len()).any(|part| part == secret.as_bytes()));
                assert!(!content.windows(utf16.len()).any(|part| part == utf16));
            }
        }
        let mut db = open_file(&database);
        let mut rows = Vec::new();
        let mut stmt = db.query(c"SELECT context,word,userscore,coalesce(customorder,0) FROM ngram ORDER BY context,word", &[]).unwrap();
        while stmt.next().unwrap() {
            rows.push((stmt.text(0).unwrap(), stmt.text(1).unwrap(), stmt.int(2), stmt.int(3)));
        }
        rows
    });
    assert!(learned[0].iter().any(|row| row.2 > 0), "the inputs teach something");
    assert_eq!(learned[0], learned[1]);
    let uses = |i: usize, word: &str| {
        let word: Word = word.encode_utf16().collect();
        learned[i].iter().filter(|row| row.0.is_empty() && row.1 == word).map(|row| row.2).sum::<i32>()
    };
    assert_eq!([0, 2].map(|i| ["職務", "你職務", "天氣"].map(|word| uses(i, word))), [[1, 1, 1], [0, 1, 1]]);
    let keys = |i: usize| learned[i].iter().map(|row| (&row.0, &row.1)).collect::<Vec<_>>();
    assert_eq!(keys(0), keys(2));
}
