//! These tests use only the C functions, as LIME does, so they run on each system.
use super::*;
use crate::fixture::{Fixture, open as open_file};
use crate::common::run as sql;
use std::sync::mpsc;

mod before;
#[cfg(windows)]
mod examples;
pub(crate) mod session;
mod many_pairs;
mod rows_only;
mod unfinished;
pub(crate) mod table;

const OK: FileResult = FileResult { code: 0, sqlite: 0 };

/// The part of LIME: a table in memory, in the order of LIME.
pub(crate) struct Desk {
    /// The code, the code without tones, the word, and the uses
    pub rows: Vec<(String, String, String, i32)>,
    pub answer: i32,
    /// The codes of each request
    pub requests: Vec<Vec<String>>,
    /// The keys of each request for longer and shorter codes
    pub near: Vec<String>,
    /// The requests for all characters with a longer code
    pub begun: Vec<String>,
    pub threads: Vec<ThreadId>,
    /// The next request does this before its answer.
    pub hook: Option<Box<dyn FnMut(*mut Answer)>>,
}

unsafe extern "C" fn read(context: *mut c_void, column: i32, codes: *const Utf8, count: usize, answer: *mut Answer) -> i32 {
    let desk = unsafe { &mut *context.cast::<Desk>() };
    let codes: Vec<String> =
        unsafe { std::slice::from_raw_parts(codes, count) }.iter().map(|c| c.text("").unwrap().to_string()).collect();
    desk.threads.push(thread::current().id());
    if let Some(mut hook) = desk.hook.take() {
        hook(answer);
    }
    let near = |code: &str| column == 2 && code != codes[0] && (code.starts_with(&codes[0]) || codes[0].starts_with(code));
    let begun = |row: &(String, String, String, i32)| row.0 != codes[0] && row.0.starts_with(&codes[0]) && row.2.chars().count() == 1;
    let mut rows: Vec<_> = desk.rows.iter().filter(|row| if column == 4 { begun(row) } else { column != 2 || near(&row.0) }).collect();
    if column == 2 {
        assert_eq!(count, 1);
        rows.sort_by_key(|row| row.0.len() < codes[0].len());
    }
    // The rows of different codes are mixed, as with one statement for all codes.
    for (code, bare, word, used) in rows {
        let value = if column == 0 { code } else { bare };
        if let Some(asked) = if column == 2 || column == 4 { Some(0) } else { codes.iter().position(|c| c == value) } {
            // LIME can free the memory of a row directly after the call.
            let (code, word) = (code.clone(), word.clone());
            let row = HostRowView { asked, code: Utf8::view(&code), word: Utf8::view(&word), used: *used };
            assert_eq!(unsafe { lime_ld_rows(answer, &row, 1) }, OK);
        }
    }
    match column {
        2 => desk.near.extend(codes),
        4 => desk.begun.extend(codes),
        _ => desk.requests.push(codes),
    }
    desk.answer
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct One {
    pub text: String,
    pub keys: i32,
    pub cuts: Vec<i32>,
    pub source: u32,
    pub flags: u32,
}

unsafe extern "C" fn visit(context: *mut c_void, list: *const View, count: usize) {
    let output = unsafe { &mut *context.cast::<Option<Vec<One>>>() };
    assert!(output.is_none());
    let list = unsafe { std::slice::from_raw_parts(list, count) };
    let one = |v: &View| One {
        text: v.text.text("").unwrap().to_string(),
        keys: v.keys,
        cuts: unsafe { std::slice::from_raw_parts(v.cuts, v.cut_count) }.to_vec(),
        source: v.source,
        flags: v.flags,
    };
    *output = Some(list.iter().map(one).collect());
}

unsafe extern "C" fn visit_codes(context: *mut c_void, list: *const View, count: usize) {
    let output = unsafe { &mut *context.cast::<Vec<[String; 2]>>() };
    let list = unsafe { std::slice::from_raw_parts(list, count) };
    output.extend(list.iter().map(|v| [&v.text, &v.code].map(|text| text.text("").unwrap().to_string())));
}

#[derive(Clone, Copy)]
pub(crate) struct Handle(pub *mut Ld);
unsafe impl Send for Handle {}

impl Handle {
    pub fn search(self, keys: &str) -> std::result::Result<Vec<One>, FileResult> {
        let mut found: Option<Vec<One>> = None;
        let result = unsafe { lime_ld_search(self.0, Utf8::view(keys), Some(visit), (&raw mut found).cast()) };
        assert_eq!(result == OK, found.is_some());
        found.ok_or(result)
    }
    pub fn texts(self, keys: &str) -> Vec<String> {
        self.search(keys).unwrap().into_iter().map(|one| one.text).collect()
    }
    /// The results without the ones that the keys only begin
    pub fn finished(self, keys: &str) -> Vec<String> {
        self.search(keys).unwrap().into_iter().filter(|one| one.flags & crate::ld::UNFINISHED == 0).map(|one| one.text).collect()
    }
    /// The key of the table for the first result with this text
    pub fn code(self, keys: &str, text: &str) -> String {
        let mut found: Vec<[String; 2]> = Vec::new();
        assert_eq!(unsafe { lime_ld_search(self.0, Utf8::view(keys), Some(visit_codes), (&raw mut found).cast()) }, OK);
        found.into_iter().find(|one| one[0] == text).unwrap_or_else(|| panic!("no {text} for {keys}"))[1].clone()
    }
    fn changed(self) -> FileResult {
        unsafe { lime_ld_table_changed(self.0, 4, 3) }
    }
    pub fn close(self) {
        assert_eq!(unsafe { lime_ld_close(self.0, std::ptr::null_mut()) }, OK);
    }
}

impl Desk {
    pub fn new(rows: &[(&str, &str)]) -> Box<Self> {
        let row = |&(code, word): &(&str, &str)| (code.into(), code.replace(['3', '4', '6', '7', ' '], ""), word.into(), 0);
        Box::new(Self { rows: rows.iter().map(row).collect(), answer: 0, requests: vec![], near: vec![], begun: vec![], threads: vec![], hook: None })
    }

    pub fn options(&mut self, database: &str, phonetic: bool) -> Options {
        Options {
            database: Utf8::view(database),
            phonetic: phonetic.into(),
            keyboard: 0,
            build: 1,
            longest_code: 4,
            longest_code3r: 3,
            read: Some(read),
            context: (self as *mut Self).cast(),
            quick: 0,
            near: 2,
        }
    }

    pub fn open(&mut self, database: &str, phonetic: bool) -> Handle {
        open_session(&self.options(database, phonetic)).unwrap()
    }
}

impl Options {
    pub fn set_quick(&mut self) {
        self.quick = 1;
    }
    pub fn set_keyboard(&mut self, keyboard: i32) {
        self.keyboard = keyboard;
    }
}

pub(crate) fn open_session(options: &Options) -> std::result::Result<Handle, FileResult> {
    let mut ld = std::ptr::dangling_mut();
    let result = unsafe { lime_ld_open(options, &mut ld) };
    assert_eq!(result == OK, !ld.is_null());
    if result == OK { Ok(Handle(ld)) } else { Err(result) }
}

/// The rows of a small phonetic table
pub(crate) const ROWS: &[(&str, &str)] = &[
    ("su3", "你"), ("su3", "妳"), ("su6", "尼"), ("cl3", "好"), ("cl4", "號"), ("wu0", "天"), ("fu4", "氣"), ("fu4", "器"),
    ("5j", "豬"), ("5j4", "住"), ("56", "植"), ("56", "職"), ("j4", "物"), ("j4", "務"), ("5j", "植物"),
];

/// A database with a model and without learning
pub(crate) fn files() -> (Fixture, String) {
    let folder = Fixture::new();
    let database = folder.database("lime.db");
    let db = open_file(&database);
    for (word, base) in [
        ("你", -2.2), ("妳", -3.1), ("尼", -4.0), ("好", -2.5), ("號", -3.5), ("天", -3.0), ("氣", -3.2), ("器", -3.6),
        ("你好", -5.7), ("植物", -3.8), ("職務", -4.5), ("植", -4.8), ("職", -4.6), ("物", -3.5), ("務", -3.9),
    ] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('','{word}',{base},0,NULL)")).unwrap();
    }
    sql(&db, "CREATE INDEX imported ON ngram(customorder) WHERE customorder IS NOT NULL").unwrap();
    (folder, database)
}

/// The model knows the step from one word to the next, so a text from them is made.
fn pair(database: &str, word: &str, next: &str) {
    sql(&open_file(database), &format!("INSERT INTO ngram(context,word,basescore) VALUES('{word}','{next}',-4)")).unwrap();
}

fn find<'a>(list: &'a [One], text: &str) -> &'a One {
    list.iter().find(|one| one.text == text).unwrap_or_else(|| panic!("{text} in {list:?}"))
}

/// Issue 41: 植物大 needs the word pair 植物, 大. A pair of the characters 物, 大 or the word 物大 is not enough.
#[test]
fn a_character_pair_does_not_join_two_words() {
    let (_folder, database) = files();
    sql(&open_file(&database), "INSERT INTO ngram VALUES('','大',-2.5,0,NULL),('','物大',-6,0,NULL)").unwrap();
    pair(&database, "物", "大");
    pair(&database, "~物", "大");
    let mut desk = Desk::new(&[ROWS, &[("w94", "大")]].concat());
    let ld = desk.open(&database, true);
    let found = ld.texts("56j4w");
    assert!(!found.contains(&"植物大".to_string()), "{found:?}");
    ld.close();
    pair(&database, "植物", "大");
    let ld = desk.open(&database, true);
    let found = ld.texts("56j4w");
    assert!(found.contains(&"植物大".to_string()), "{found:?}");
    ld.close();
}

#[test]
fn a_result_has_its_source_its_keys_and_its_use() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    desk.rows[5].3 = 2; // The user selected 天 in LIME.
    let ld = desk.open(&database, true);
    let found = ld.search("56j4").unwrap();
    let one = |text: &str, keys, cuts: &[i32], source, flags| One { text: text.into(), keys, cuts: cuts.into(), source, flags };
    assert_eq!(found[0], one("植物", 4, &[2, 2], 1 | 2, 0));
    assert_eq!(found[1], one("職務", 4, &[2, 2], 2, 0));
    assert_eq!(find(&found, "植"), &one("植", 2, &[2], 1 | 2, 0));
    let found = ld.search("su3wu0").unwrap();
    // No source knows the step from 你 to 天, so lime-core does not make this text.
    assert!(found.iter().all(|one| one.text != "你天"), "{found:?}");
    assert_eq!(find(&found, "尼"), &one("尼", 3, &[3], 1 | 2, 2));
    assert_eq!(find(&ld.search("wu0").unwrap(), "天"), &one("天", 3, &[3], 1 | 2, 1));

    // A use in the learning file has an effect at once, without a message of the host.
    let requests = desk.requests.len();
    let db = open_file(&database);
    sql(&db, "INSERT INTO ngram(context,word,userscore) VALUES('','職務',3),('','你天',1)
        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore").unwrap();
    assert_eq!(ld.search("56j4").unwrap()[1], one("職務", 4, &[2, 2], 2 | 4, 1));
    assert_eq!(ld.search("su3wu0").unwrap()[0], one("你天", 6, &[3, 3], 4, 1));
    assert_eq!(desk.requests.len(), requests);
    ld.close();

    // After a reset, the search works as before.
    crate::learn::reset(&database).unwrap();
    let ld = desk.open(&database, true);
    assert!(!ld.texts("su3wu0").contains(&"你天".to_string()));
    assert_eq!(ld.search("").unwrap(), []);
    ld.close();
}

/// The keys have only the first part of the last syllable.
#[test]
fn an_unfinished_phrase_has_a_flag() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let one = |text: &str, keys, cuts: &[i32], source, flags| One { text: text.into(), keys, cuts: cuts.into(), source, flags };
    let found = ld.search("su3c").unwrap();
    // The known phrase takes all keys, so it is before 你.
    assert_eq!(found[0].text, "你好");
    assert_eq!(find(&found, "你好"), &one("你好", 4, &[3, 1], 2, 4));
    // One search asks the host one time.
    let requests = desk.requests.len();
    ld.search("su3cl3f").unwrap();
    assert_eq!(desk.requests.len(), requests + 1);
    // The table can have the phrase too. It is then the first result.
    desk.rows.push(("sucl".into(), "sucl".into(), "你好".into(), 1));
    assert_eq!(ld.changed(), OK);
    let requests = desk.requests.len();
    assert_eq!(ld.search("su3c").unwrap()[0], one("你好", 4, &[3, 1], 1 | 2, 4));
    assert_eq!(desk.requests.len(), requests + 1);
    // A learned phrase, and then a removed phrase
    let db = open_file(&database);
    sql(&db, "INSERT INTO ngram(context,word,userscore) VALUES('','你好氣',2)").unwrap();
    assert_eq!(find(&ld.search("su3cl3f").unwrap(), "你好氣"), &one("你好氣", 7, &[3, 3, 1], 4, 1 | 4));
    sql(&db, "INSERT INTO ngram(context,word,customorder) VALUES('@table','你好',-2)").unwrap();
    assert!(!ld.texts("su3c").contains(&"你好".to_string()));
    ld.close();
}

/// Many syllables without tones, and then two tones. The rule of the last tone asks the host for no part that is longer than
/// a syllable.
#[test]
fn the_last_tone_of_many_syllables_needs_no_request() {
    let (_folder, database) = files();
    pair(&database, "你", "好");
    pair(&database, "好", "天");
    pair(&database, "天", "你");
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let mut keys = String::new();
    for key in "suclwu0suclwu0sucl6".chars() {
        keys.push(key);
        ld.search(&keys).unwrap();
    }
    let requests = desk.requests.len();
    let found = ld.search(&(keys + "3")).unwrap();
    ld.close();
    assert_eq!(desk.requests[requests..], [[""; 0]; 0]);
    // The second tone counts.
    assert_eq!(found[0].keys, 20);
}

/// The setting 智慧組詞 is off.
#[test]
fn a_session_can_give_only_known_phrases() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let mut options = desk.options(&database, true);
    options.build = 0;
    let ld = open_session(&options).unwrap();
    assert_eq!(ld.texts("su3cl3wu0")[0], "你好");
    assert_eq!(ld.texts("su3wu0"), ["你", "妳", "尼"]);
    sql(&open_file(&database), "INSERT INTO ngram(context,word,userscore) VALUES('','你天',1)").unwrap();
    assert_eq!(ld.texts("su3wu0")[0], "你天");
    ld.close();
}

#[test]
fn the_host_gets_one_request_for_all_new_codes() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    for end in 1..=6 {
        ld.search(&"su3cl3"[..end]).unwrap();
    }
    // The third request also has the syllables that start with `c`, for a phrase with an unfinished last syllable.
    let mut requests = desk.requests.clone();
    let third = requests[2].split_off(2);
    assert_eq!(requests, [vec!["s"], vec!["u", "su"], vec!["c", "suc"], vec!["l"]]);
    let (ends, phrases): (Vec<_>, Vec<_>) = third.into_iter().partition(|code| code.starts_with('c'));
    assert!(ends.len() == 19 && ends.contains(&"cl".to_string()));
    // The phrases of the table with these ends
    assert!(phrases.iter().zip(&ends).all(|(phrase, end)| *phrase == format!("su{end}")) && phrases.len() == 19);
    assert!(desk.threads.iter().all(|&id| id == thread::current().id()));
    // Backspace, the same keys again, and the next input need no request.
    for keys in ["su3c", "su3cl3", "cl3"] {
        ld.search(keys).unwrap();
        assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
    }
    assert_eq!(desk.requests.len(), 4);
    // A long new text is one request too.
    ld.search("wu0fu456j4").unwrap();
    assert_eq!(desk.requests.len(), 5);
    ld.close();

    let mut desk = Desk::new(&[("a", "日"), ("ab", "明"), ("abcd", "晶")]);
    let ld = desk.open(&database, false);
    ld.search("abcda").unwrap();
    ld.search("abcdab").unwrap();
    assert_eq!(desk.requests.len(), 2);
    assert_eq!(desk.requests[1], ["dab", "cdab", "abcdab"]);
    ld.close();
}

/// Two readings of one character with different numbers of keys. The pick must take the keys of the phrase.
#[test]
fn a_front_character_with_other_keys_does_not_move() {
    let folder = Fixture::new();
    let database = folder.database("lime.db");
    let db = open_file(&database);
    // The best phrase starts with a character of one key, and the second one with a character of three keys.
    for (word, base) in [("資", -3.0), ("仔", -5.0), ("細", -3.5), ("愛", -3.0), ("資愛細", -2.0), ("仔細", -6.0)] {
        sql(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','{word}',{base},0,NULL)")).unwrap();
    }
    let mut table = vec![("y", "資"), ("y93", "仔"), ("93", "愛"), ("vu4", "細")];
    table.extend(["茲", "滋", "姿", "諮", "孜", "茲", "咨", "孳", "吱", "仔"].map(|word| ("y", word)));
    let mut desk = Desk::new(&table);
    let ld = desk.open(&database, true);
    let found = ld.search("y93vu").unwrap();
    assert_eq!(find(&found, "仔細").cuts, [3, 2]);
    assert_eq!((find(&found, "資愛細").cuts.len(), find(&found, "資").keys), (3, 1));
    let keys = find(&found, "仔").keys;
    ld.close();
    assert_eq!(keys, 3, "{found:?}");
}

/// The host does not call lime_ld_end_input. The memory has only the last input.
#[test]
fn a_new_input_frees_the_memory_of_the_last_one() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let size = |keys: &str| {
        ld.search(keys).unwrap();
        lock(&unsafe { &*ld.0 }.inner).as_ref().unwrap().0.size()
    };
    let one = size("wu0fu4");
    assert!(size("su3cl3su3cl3") > 0 && size("56j4") > 0);
    assert_eq!(size("wu0fu4"), one);
    ld.close();
}

/// The rows of the table have a limit, also if the host forgets lime_ld_end_input.
#[test]
fn a_new_input_frees_the_rows_of_many_codes() {
    let (_folder, database) = files();
    let mut desk = Desk::new(&[("a", "日")]);
    let ld = desk.open(&database, false);
    let mut state = 1u32;
    let mut key = || {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
        char::from(b'b' + (state >> 16) as u8 % 25)
    };
    assert_eq!(ld.texts("a"), ["日"]);
    // Inputs of 200 keys with different codes
    let mut last = String::new();
    while desk.requests.iter().map(Vec::len).sum::<usize>() <= 4096 {
        last = (0..200).map(|_| key()).collect();
        ld.search(&last).unwrap();
        assert!(desk.requests.len() < 50);
    }
    // The next key and Backspace are the same input, so the rows stay.
    let requests = desk.requests.len();
    ld.search(&last[..198]).unwrap();
    ld.search(&last[..199]).unwrap();
    assert_eq!(desk.requests.len(), requests);
    // A new input asks again, one time.
    for _ in 0..2 {
        assert_eq!(ld.texts("a"), ["日"]);
        assert_eq!(desk.requests[requests..], [["a"]]);
    }
    ld.close();
}

/// The host gives equal characters in a random order, and mixes the rows of the codes.
#[test]
fn the_order_of_the_host_stays() {
    let (_folder, database) = files();
    let words: Vec<char> = ('\u{4e00}'..'\u{5200}').chain('\u{20bb7}'..'\u{20c50}').collect();
    let mut state = 7u32;
    for (phonetic, keys) in [(true, "ru"), (false, "ab")] {
        let mut desk = Desk::new(&[]);
        for &word in &words {
            desk.rows.push((keys.into(), keys.into(), word.into(), 0));
        }
        for i in (1..desk.rows.len()).rev() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            desk.rows.swap(i, (state >> 8) as usize % (i + 1));
        }
        let wanted: Vec<String> = desk.rows.iter().map(|row| row.2.clone()).collect();
        assert!(wanted.len() > 1_100);
        let ld = desk.open(&database, phonetic);
        assert_eq!(ld.finished(keys), wanted);
        // The characters of the first code have this order behind a second code too.
        desk.rows.push(("5".into(), "5".into(), "豬".into(), 0));
        assert_eq!(ld.changed(), OK);
        let texts = ld.texts(&format!("{keys}5"));
        let texts: Vec<_> = texts.into_iter().filter(|text| text.chars().count() == 1 && text != "豬").collect();
        assert_eq!(texts, wanted);
        // The host changes its order.
        desk.rows.reverse();
        assert_eq!(ld.changed(), OK);
        assert!(ld.finished(keys).iter().eq(wanted.iter().rev()));
        ld.close();
    }
}

#[test]
fn an_error_of_the_host_gives_no_result_and_keeps_nothing() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    ld.search("su3").unwrap();
    for (answer, result) in [(1, (1, 0)), (2, (22, 2)), (-7, (22, -7))] {
        desk.answer = answer;
        let requests = desk.requests.len();
        for _ in 0..2 {
            let (code, sqlite) = result;
            assert_eq!(ld.search("su3cl3"), Err(FileResult { code, sqlite }));
        }
        // The library asked again.
        assert_eq!(desk.requests.len(), requests + 2);
    }
    desk.answer = 0;
    // The host does not look at the error for a bad row.
    let bad = [0xf0u8, 0x9f, 0x98];
    for row in [
        HostRowView { asked: 99, code: Utf8::view("c"), word: Utf8::view("好"), used: 0 },
        HostRowView { asked: 0, code: Utf8::view("c"), word: Utf8 { data: bad.as_ptr(), size: 3 }, used: 0 },
        HostRowView { asked: 0, code: Utf8::view("c"), word: Utf8 { data: std::ptr::null(), size: 3 }, used: 0 },
    ] {
        desk.hook = Some(Box::new(move |answer| assert_eq!(unsafe { lime_ld_rows(answer, &row, 1) }.code, 18)));
        assert_eq!(ld.search("su3cl3"), Err(FileResult { code: 22, sqlite: 0 }));
    }
    // A row without a word has no effect.
    desk.rows.push(("cl3".into(), "cl".into(), String::new(), 0));
    assert_eq!(ld.texts("su3cl3")[0], "你好");
    ld.close();
}

#[test]
fn a_change_during_a_search_makes_the_result_invalid() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    desk.hook = Some(Box::new(move |_| assert_eq!(ld.changed(), OK)));
    assert_eq!(ld.search("su3"), Err(FileResult { code: 20, sqlite: 0 }));
    desk.rows.insert(0, ("su3".into(), "su".into(), "擬".into(), 0));
    assert_eq!(ld.texts("su3")[0], "擬");
    // Without a message, the library cannot know a change.
    desk.rows.remove(0);
    assert_eq!(ld.texts("su3")[0], "擬");
    assert_eq!(ld.changed(), OK);
    assert_eq!(ld.texts("su3")[0], "你");
    // The longest code belongs to the change.
    desk.rows.push(("abcde".into(), "abcde".into(), "長".into(), 0));
    // A text from parts needs a pair.
    pair(&database, "天", "長");
    assert_eq!(unsafe { lime_ld_table_changed(ld.0, 0, 5) }, OK);
    assert!(ld.texts("wu0abcde").contains(&"天長".to_string()));
    assert_eq!(unsafe { lime_ld_table_changed(ld.0, 5, 0) }.code, 18);
    ld.close();
}

#[test]
fn another_thread_can_stop_a_search() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    let cancelled = Err(FileResult { code: 17, sqlite: 9 });
    let (inside, wait) = mpsc::channel();
    let (go, gate) = mpsc::channel();
    desk.hook = Some(Box::new(move |_| {
        inside.send(()).unwrap();
        gate.recv().unwrap();
    }));
    thread::scope(|scope| {
        let first = scope.spawn(move || {
            let ld = ld;
            ld.search("su3cl3")
        });
        wait.recv().unwrap();
        // The first search waits in its callback. These calls do not wait for it.
        assert_eq!(unsafe { lime_ld_cancel(ld.0) }, OK);
        assert_eq!(ld.changed(), OK);
        let second = scope.spawn(move || {
            let ld = ld;
            ld.search("su3cl3")
        });
        go.send(()).unwrap();
        assert_eq!(first.join().unwrap(), cancelled);
        // The second search started after the stop, so it is normal.
        assert_eq!(second.join().unwrap().unwrap()[0].text, "你好");
    });
    ld.close();
}

#[test]
fn the_callback_cannot_use_the_same_session() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    desk.hook = Some(Box::new(move |_| {
        assert_eq!(ld.search("su").unwrap_err().code, 18);
        assert_eq!(unsafe { lime_ld_end_input(ld.0) }.code, 18);
        assert_eq!(unsafe { lime_ld_close(ld.0, std::ptr::null_mut()) }.code, 18);
    }));
    assert_eq!(ld.texts("su3cl3")[0], "你好");
    ld.close();
}

#[test]
fn a_removed_phrase_does_not_come_back() {
    let (_folder, database) = files();
    let db = open_file(&database);
    let mut desk = Desk::new(ROWS);
    // One more phrase in the table only, and one without a use that the user added in DIME
    desk.rows.push(("sucl".into(), "sucl".into(), "妳好".into(), 1));
    let ld = desk.open(&database, true);
    sql(&db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('','天氣',9,NULL),('@#d/a #d/b','尼號',0,-1)
        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore").unwrap();
    pair(&database, "你", "天");
    pair(&database, "天", "好");
    let phrases = [("su3cl3", "你好"), ("56j4", "植物"), ("sucl", "妳好"), ("wu0fu4", "天氣"), ("su3wu0", "你天"), ("sucl", "尼號")];
    for (keys, phrase) in phrases {
        assert!(ld.texts(keys).contains(&phrase.to_string()), "{phrase}");
    }
    assert_eq!(find(&ld.search("sucl").unwrap(), "尼號").source, 4);
    for (_, phrase) in phrases {
        sql(&db, &format!("INSERT INTO ngram(context,word,userscore,customorder) VALUES('@','{phrase}',0,-2)")).unwrap();
    }
    for (keys, phrase) in phrases {
        for keys in [keys.to_string(), format!("{keys} "), format!("{keys}wu0")] {
            let texts = ld.texts(&keys);
            assert!(!texts.contains(&phrase.to_string()), "{phrase} in {texts:?}");
            // Its characters stay.
            assert!(texts.contains(&phrase.chars().next().unwrap().to_string()), "{phrase} in {texts:?}");
        }
    }
    // The start of a longer result can have the same characters.
    assert!(ld.texts("su3wu0cl3").contains(&"你天好".to_string()));
    // A mark on one character has no effect.
    sql(&db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('@','你',0,-2)").unwrap();
    assert_eq!(ld.texts("su3")[0], "你");
    // A new add removes the mark.
    sql(&db, "DELETE FROM ngram WHERE context='@' AND word='植物'").unwrap();
    assert_eq!(ld.texts("56j4")[0], "植物");
    ld.close();
}

/// The keyboard of iOS can have only the right to read.
#[test]
fn the_database_can_be_in_a_folder_without_write_access() {
    let (folder, database) = files();
    let special = folder.path("50% of #1.db");
    std::fs::copy(&database, &special).unwrap();
    let files = || {
        let mut names: Vec<_> = std::fs::read_dir(&folder.0).unwrap().map(|file| file.unwrap().file_name()).collect();
        names.sort();
        names
    };
    let before = (files(), std::fs::read(&special).unwrap());
    let lock = |locked: bool| {
        let mut rights = std::fs::metadata(&special).unwrap().permissions();
        rights.set_readonly(locked);
        std::fs::set_permissions(&special, rights).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = if locked { 0o555 } else { 0o755 };
            std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    lock(true);
    let mut desk = Desk::new(ROWS);
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let ld = desk.open(&special, true);
        assert_eq!(ld.texts("su3cl3")[0], "你好");
        assert_eq!((files(), std::fs::read(&special).unwrap()), before);
        ld.close();
    }));
    lock(false);
    result.unwrap();
}

/// Without write access, SQLite reads a file in the mode WAL only with its two other files.
#[cfg(unix)]
#[test]
fn a_log_in_a_folder_without_write_access() {
    use std::os::unix::fs::PermissionsExt;
    let (folder, database) = files();
    let lock = |mode: u32| std::fs::set_permissions(&folder.0, std::fs::Permissions::from_mode(mode)).unwrap();
    let app = open_file(&database);
    let mut mode = app.once(c"PRAGMA journal_mode=WAL").unwrap();
    assert!(mode.next().unwrap());
    drop(mode);
    sql(&app, "UPDATE ngram SET userscore=userscore").unwrap();
    let mut desk = Desk::new(ROWS);
    lock(0o555);
    // The user root can write in each folder.
    let root = std::fs::write(folder.path("probe"), "").is_ok();
    // The app has the file open, so both files are there.
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let ld = desk.open(&database, true);
        assert_eq!(ld.texts("su3cl3")[0], "你好");
        ld.close();
    }));
    lock(0o755);
    result.unwrap();
    app.delete_log_at_close();
    app.close().unwrap();
    assert!(!std::path::Path::new(&format!("{database}-wal")).exists());
    lock(0o555);
    let mut ld = std::ptr::dangling_mut();
    let result = unsafe { lime_ld_open(&desk.options(&database, true), &mut ld) };
    if result == OK {
        Handle(ld).close();
    }
    lock(0o755);
    assert_eq!(result == OK, root, "{result:?}");
}

/// iOS ends a process that has a lock on a file in the shared folder when it stops the process.
#[test]
fn no_lock_stays_after_a_search() {
    let (_folder, database) = files();
    let free = || {
        let db = open_file(&database);
        crate::common::run(&db, "BEGIN EXCLUSIVE").unwrap();
        crate::common::run(&db, "ROLLBACK").unwrap();
    };
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    free();
    assert_eq!(ld.texts("su3cl3")[0], "你好");
    free();
    ld.close();
    free();
}

#[test]
fn wrong_options_have_stable_codes() {
    let (folder, database) = files();
    let mut version = 0;
    assert_eq!(unsafe { lime_sqlite_version(&mut version) }, OK);
    assert!(version >= sqlite::OLDEST);
    let empty = folder.path("empty.db");
    std::fs::write(&empty, "").unwrap();
    let missing = folder.path("missing.db");
    let mut desk = Desk::new(ROWS);
    let mut code = |change: &dyn Fn(&mut Options)| {
        let mut options = desk.options(&database, true);
        change(&mut options);
        open_session(&options).map(|ld| ld.close()).err().map_or((0, 0), |e| (e.code, e.sqlite))
    };
    assert_eq!(code(&|_| ()), (0, 0));
    assert_eq!(code(&|o| o.database = Utf8::view("")), (18, 0));
    assert_eq!(code(&|o| o.database = Utf8::view(&missing)), (12, 14));
    // A file without `ngram` has no model yet. A table of another form is an error.
    assert_eq!(code(&|o| o.database = Utf8::view(&empty)), (0, 0));
    sql(&open_file(&empty), "CREATE TABLE ngram(a)").unwrap();
    assert_eq!(code(&|o| o.database = Utf8::view(&empty)), (10, 0));
    assert_eq!(code(&|o| o.keyboard = 9), (18, 0));
    assert_eq!(code(&|o| o.longest_code3r = 65), (18, 0));
    assert_eq!(code(&|o| o.longest_code = 0), (0, 0));
    assert_eq!(code(&|o| o.read = None), (18, 0));
    assert!(!std::path::Path::new(&missing).exists());
    unsafe {
        assert_eq!(lime_ld_open(std::ptr::null(), std::ptr::null_mut()).code, 18);
        assert_eq!(lime_ld_search(std::ptr::null(), Utf8::view("a"), Some(visit), std::ptr::null_mut()).code, 18);
        assert_eq!(lime_ld_rows(std::ptr::null_mut(), std::ptr::null(), 0).code, 18);
        assert_eq!(lime_ld_close(std::ptr::null_mut(), std::ptr::null_mut()), OK);
    }
}

/// The ETEN keys and the keys of a table without digits.
#[test]
fn the_keyboard_changes_the_typed_keys() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let mut options = desk.options(&database, true);
    options.keyboard = 1;
    let ld = open_session(&options).unwrap();
    assert_eq!(ld.texts("ne3hz3")[0], "你好");
    ld.close();
}

/// A table without tones has the order of LIME: its rows for the full code, the longer codes, and the shorter ones.
#[test]
fn a_table_without_tones_has_its_own_order() {
    let (_folder, database) = files();
    // The author has a word before a character. 天 and 氣 are 天氣 together, and `abx` is an unfinished code.
    let rows = &[("ab", "你好"), ("ab", "尼"), ("ab", "好"), ("a", "天"), ("b", "氣"), ("abcd", "妳"), ("abce", "號"), ("abx", "豬")];
    let mut desk = Desk::new(rows);
    desk.rows[5].3 = 2;
    let ld = desk.open(&database, false);
    let list = ld.search("ab").unwrap();
    let texts: Vec<_> = list.iter().map(|one| one.text.as_str()).collect();
    // The known phrase is second, so the second row of the table is third.
    assert_eq!(texts, ["你好", "天氣", "尼", "好", "妳", "號", "豬", "天"]);
    let one = |text: &str, keys, cuts: &[i32], source, flags| One { text: text.into(), keys, cuts: cuts.to_vec(), source, flags };
    assert_eq!(*find(&list, "妳"), one("妳", 2, &[2], 3, 4 | 1));
    assert_eq!(*find(&list, "豬"), one("豬", 2, &[2], 1, 4));
    assert_eq!(*find(&list, "天"), one("天", 1, &[1], 3, 0));
    assert_eq!(find(&list, "天氣").cuts, [1, 1]);
    // No row has these keys. Longer codes are there, so no phrase from parts comes before them.
    assert_eq!(ld.texts("abc")[..3], ["妳", "號", "你好"]);
    // No code starts with these keys and no pair is known, so the known phrase is first.
    let list = ld.search("abab").unwrap();
    assert_eq!((list[0].keys, list[0].text.as_str()), (2, "你好"));
    ld.close();
}

/// Without rows from the host for the longer codes, the list has only the exact ones and the other results.
#[test]
fn the_host_decides_about_unfinished_codes() {
    let (_folder, database) = files();
    let mut desk = Desk::new(&[("ab", "尼"), ("abc", "好")]);
    let ld = desk.open(&database, false);
    assert_eq!(ld.texts("ab"), ["尼", "好"]);
    // The same keys need no new request.
    assert_eq!(ld.texts("ab"), ["尼", "好"]);
    assert_eq!(desk.near, ["ab"]);
    desk.rows.pop();
    assert_eq!(ld.texts("ab"), ["尼", "好"]);
    assert_eq!(ld.changed(), OK);
    assert_eq!(ld.texts("ab"), ["尼"]);
    ld.close();
}

/// A callback of an older host gives an error for a number that it does not know. This error must stay an error, so lime-core
/// sends the number only to a host that asks for it.
#[test]
fn a_callback_gets_no_request_that_the_host_did_not_choose() {
    let (_folder, database) = files();
    let mut desk = Desk::new(&[("ab", "尼"), ("abc", "好")]);
    let mut options = desk.options(&database, false);
    options.near = 0;
    let ld = open_session(&options).unwrap();
    assert_eq!(ld.texts("ab"), ["尼"]);
    assert!(desk.near.is_empty() && !desk.requests.is_empty());
    // A real error of the callback still ends the search.
    desk.answer = 7;
    assert_eq!(ld.search("x").unwrap_err(), FileResult { code: Code::Host as i32, sqlite: 7 });
    ld.close();
}

/// If this test fails, a structure of `lime_ld.h` has another form. Then a host with an older header reads wrong addresses. Each
/// commit gives another version, so change the numbers here and in tests/binding.cpp in the commit that changes the structure.
#[cfg(target_pointer_width = "64")]
#[test]
fn the_structures_keep_their_sizes() {
    let sizes = [size_of::<Options>(), size_of::<TableOptions>(), size_of::<View>(), size_of::<HostRowView>()];
    assert_eq!(sizes, [64, 56, 64, 48]);
}

/// A key that another table has only with Shift
#[test]
fn a_keyboard_without_a_map_keeps_the_keys() {
    let (_folder, database) = files();
    let mut desk = Desk::new(&[("!", "驚"), ("1", "一"), ("a<", "好")]);
    let mut options = desk.options(&database, false);
    options.keyboard = 3;
    let ld = open_session(&options).unwrap();
    assert_eq!(ld.texts("!"), ["驚"]);
    assert_eq!(ld.texts("A<"), ["好"]);
    ld.close();
}

/// LIME learns with this code. It has no map of a keyboard for it.
#[test]
fn each_result_has_the_code_of_the_table() {
    let (_folder, database) = files();
    let mut desk = Desk::new(&[("ab", "尼"), ("abcd", "好"), ("a", "天"), ("b,", "氣")]);
    let ld = desk.open(&database, false);
    assert_eq!([("AB", "尼"), ("ab", "好"), ("ab", "天"), ("ab<", "天氣")].map(|(keys, text)| ld.code(keys, text)), ["ab", "abcd", "a", "ab,"]);
    ld.close();
    let mut desk = Desk::new(ROWS);
    let mut options = desk.options(&database, true);
    options.keyboard = 1;
    let ld = open_session(&options).unwrap();
    assert_eq!([("ne3hz3", "你好"), ("ne3hz3", "你")].map(|(keys, text)| ld.code(keys, text)), ["su3cl3", "su3"]);
    ld.close();
}

/// 許氏 and 倚天 26 keys: the typed keys, the readings, and what a use of a row does
#[test]
fn a_keyboard_whose_keys_have_two_meanings() {
    let (_folder, database) = files();
    for (keyboard, keys, one_key) in [(4, "nefhwf", "nef"), (5, "nejhzj", "nej")] {
        let mut desk = Desk::new(ROWS);
        desk.rows[1].3 = 1;
        let mut options = desk.options(&database, true);
        (options.keyboard, options.quick) = (keyboard, 1);
        let ld = open_session(&options).unwrap();
        let mut state = 9;
        assert_eq!((unsafe { lime_ld_quick(ld.0, &mut state) }, state), (OK, 0), "no 快拼");
        let list = ld.search(keys).unwrap();
        assert_eq!((&*list[0].text, list[0].keys, &list[0].cuts[..], list[0].source), ("你好", 6, &[3, 3][..], 2));
        assert_eq!([ld.code(keys, "你好"), ld.code(one_key, "妳")], ["su3cl3", "su3"]);
        let list = ld.search(one_key).unwrap();
        assert_eq!((find(&list, "妳").flags, find(&list, "妳").source, find(&list, "你").flags), (1, 3, 0));
        // The same keys ask for nothing again, and each part of the way only one time.
        desk.requests.clear();
        ld.search(keys).unwrap();
        assert_eq!(desk.requests, Vec::<Vec<String>>::new());
        assert_eq!(ld.changed(), OK);
        desk.rows.retain(|row| row.2 != "妳");
        assert!(!ld.texts(one_key).contains(&"妳".into()));
        ld.close();
    }
    // Another table has no such keyboard.
    let mut desk = Desk::new(ROWS);
    let mut options = desk.options(&database, false);
    options.keyboard = 4;
    assert_eq!(open_session(&options).err().map(|e| e.code), Some(18));
}
mod known;
