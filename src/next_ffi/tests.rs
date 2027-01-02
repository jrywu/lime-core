//! These tests use only the C functions, as LIME does, so they run on each system.
use super::*;
use crate::common::run as sql;
use crate::fixture::{Fixture, open, rows};
use crate::next::{COMPLETION, FOLLOWING, LEARNED, OWN};
use crate::phrases_ffi::{Unit, lime_phrase_add, lime_phrase_block};
use std::ptr::{null, null_mut};

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
const WRONG: FileResult = FileResult { code: Code::Argument as i32, sqlite: 0 };

struct Open(*mut Handle);
unsafe impl Send for Open {}
unsafe impl Sync for Open {}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe { lime_next_close(self.0) }
    }
}

type Change = unsafe extern "C" fn(Utf8, Utf8, *const Unit, usize, i32, i32, *mut i32) -> FileResult;

fn change(work: Change, learning: &str, units: [(&str, &str); 2]) {
    let units = units.map(|(key, character)| Unit { key: Utf8::view(key), character: Utf8::view(character) });
    assert_eq!(unsafe { work(Utf8::view(learning), Utf8::view("phonetic"), units.as_ptr(), 2, 0, -1, null_mut()) }, OK);
}

type List = Vec<(String, i32, i32)>;

unsafe extern "C" fn visit(context: *mut c_void, words: *const View, count: usize) {
    let output = unsafe { &mut *context.cast::<Option<List>>() };
    assert!(output.is_none());
    let words = unsafe { std::slice::from_raw_parts(words, count) };
    *output = Some(words.iter().map(|one| (one.text.text("").unwrap().to_string(), one.before, one.kind)).collect());
}

fn open_next(database: &str) -> std::result::Result<Open, FileResult> {
    let mut handle = null_mut();
    let result = unsafe { lime_next_open(Utf8::view(database), &mut handle) };
    assert_eq!(result == OK, !handle.is_null());
    if handle.is_null() { Err(result) } else { Ok(Open(handle)) }
}

impl Open {
    fn words(&self, text: &str, last: i32, pairs: &[(&str, i32, i32)], limit: i32) -> std::result::Result<List, FileResult> {
        let pairs: Vec<_> = pairs.iter().map(|&(word, before, uses)| PairView { word: Utf8::view(word), before, uses }).collect();
        let mut found: Option<List> = None;
        let context = (&raw mut found).cast();
        let result = unsafe { lime_next_words(self.0, Utf8::view(text), last, pairs.as_ptr(), pairs.len(), limit, Some(visit), context) };
        assert_eq!(result == OK, found.is_some());
        found.ok_or(result)
    }

    fn texts(&self, text: &str, last: i32) -> Vec<String> {
        self.words(text, last, &[], 100).unwrap().into_iter().map(|one| one.0).collect()
    }
}

/// All next words after this text
pub(crate) fn next_words(database: &str, text: &str) -> Vec<String> {
    open_next(database).unwrap_or_else(|_| panic!("open")).texts(text, 0)
}

pub(crate) fn next_words_after(database: &str, text: &str, last: i32) -> Vec<String> {
    open_next(database).unwrap_or_else(|_| panic!("open")).texts(text, last)
}

fn files() -> (Fixture, String) {
    let folder = Fixture::new();
    let database = folder.database("lime.db");
    let db = open(&database);
    for (context, word, base) in [
        ("", "天", -3.0), ("", "天空", -3.5), ("", "天天", -4.5), ("天", "的", -0.3), ("天", "空", -2.0), ("", "天生", -3.7),
        ("今天", "天氣", -1.0), ("", "今天", -3.0),
    ] {
        sql(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',{base},0,NULL)")).unwrap();
    }
    sql(&db, "CREATE INDEX imported ON ngram(customorder) WHERE customorder IS NOT NULL").unwrap();
    (folder, database)
}

#[test]
fn the_list_comes_from_the_model_the_learning_and_from_the_pairs_of_the_host() {
    let (_folder, database) = files();
    let next = open_next(&database).unwrap();
    assert_eq!(next.texts("天", 1), ["氣", "的", "空", "生", "天"]);
    let model = next.words("今天", 2, &[], 2).unwrap();
    assert_eq!(model, [("天氣".to_string(), 2, FOLLOWING), ("的".to_string(), 1, FOLLOWING)]);
    sql(&open(&database), "INSERT INTO ngram(context,word,userscore) VALUES('','天生',2),('天','下',7),('天','上',0)
        ON CONFLICT DO UPDATE SET userscore=excluded.userscore").unwrap();
    let wanted = [
        ("下", LEARNED | FOLLOWING), ("空", LEARNED | COMPLETION | FOLLOWING), ("生", LEARNED | COMPLETION), ("使", OWN | FOLLOWING),
        ("氣", COMPLETION), ("的", FOLLOWING), ("天", COMPLETION),
    ];
    let wanted: List = wanted.iter().map(|&(text, kind)| (text.to_string(), 1, kind)).collect();
    let pairs = [("空", 1, 3), ("使", 1, 0)];
    assert_eq!(next.words("天", 1, &pairs, 1000).unwrap(), wanted);
    assert_eq!(next.words("天", 1, &pairs, 3).unwrap(), wanted[..3]);
    // 天氣 is a word after 今天, and 的 is a word after 天. The completions of 天 come last, because 今天 is a selected word.
    assert_eq!(next.words("今天", 2, &[], 1).unwrap(), [("下".to_string(), 1, LEARNED | FOLLOWING)]);
}

/// LIME 6 has a pair after each commit, also after 3C or LINE.
#[test]
fn a_commit_without_a_chinese_character_has_the_pairs_of_the_user() {
    let (_folder, database) = files();
    let next = open_next(&database).unwrap();
    let db = open(&database);
    sql(&db, "INSERT INTO ngram(context,word,userscore) VALUES('3C','產品',2),('3C','LINE',1),('C','錯',9),('買3C','錯',9),('@x','錯',9),('Microsoft','公司',1)").unwrap();
    sql(&db, "INSERT INTO ngram(context,word,userscore) VALUES('','3C店',9)").unwrap();
    sql(&db, "CREATE TABLE pair_decision(first TEXT,second TEXT,removed INTEGER,time INTEGER,PRIMARY KEY(first,second)) WITHOUT ROWID").unwrap();
    sql(&db, "INSERT INTO pair_decision VALUES('3C','賣場',0,0)").unwrap();
    for text in ["買3C", "3C", "a3C"] {
        assert_eq!(next.texts(text, 2), ["產品", "LINE", "賣場"], "{text}");
    }
    let found = next.words("買3C", 2, &[("用品", 2, 0), ("錯", 1, 5)], 100).unwrap();
    let wanted = [("產品", LEARNED), ("LINE", LEARNED), ("用品", OWN), ("賣場", OWN)];
    assert_eq!(found, wanted.map(|(word, kind)| (word.to_string(), 2, kind | FOLLOWING)));
    // The commit can be longer than eight characters. A deleted pair is not in the list.
    assert_eq!(next.texts("用Microsoft", 9), ["公司"]);
    sql(&db, "INSERT OR REPLACE INTO pair_decision VALUES('3C','產品',1,5)").unwrap();
    assert_eq!(next.texts("3C", 2), ["LINE", "賣場"]);
    // The length is not known, it is longer than the text, or the row is one of 智慧選字.
    for (text, last) in [("3C", 0), ("3C", 3), ("@x", 2), ("", 2)] {
        assert_eq!(next.texts(text, last), Vec::<String>::new(), "{text} {last}");
    }
}

#[test]
fn the_next_call_sees_a_change_of_the_phrases() {
    let (_folder, database) = files();
    let next = open_next(&database).unwrap();
    assert_eq!(next.texts("天", 1), ["氣", "的", "空", "生", "天"]);
    change(lime_phrase_block, &database, [("wu0", "天"), ("fu4", "氣")]);
    assert_eq!(next.texts("天", 1), ["的", "空", "生", "天"]);
    // 天氣 is also no next word after 今天, and no pair of the host brings 氣 back.
    assert_eq!(next.texts("今天", 2), ["的", "空", "生", "天"]);
    assert!(next.words("今天", 2, &[("氣", 1, 90), ("天氣", 2, 90)], 100).unwrap().iter().all(|one| !one.0.contains('氣')));
    change(lime_phrase_add, &database, [("wu0", "天"), ("fu4", "氣")]);
    change(lime_phrase_add, &database, [("wu0", "天"), ("x", "龍")]);
    let own = next.words("天", 1, &[], 2).unwrap();
    assert_eq!(own, [("氣".to_string(), 1, OWN | COMPLETION), ("龍".to_string(), 1, OWN | COMPLETION)]);
}

#[test]
fn wrong_arguments_are_errors_and_the_callback_does_not_run() {
    let (folder, database) = files();
    let next = open_next(&database).unwrap();
    let text = Utf8::view("天");
    let one = PairView { word: Utf8::view("空"), before: 1, uses: 1 };
    unsafe extern "C" fn never(_: *mut c_void, _: *const View, _: usize) {
        panic!();
    }
    let call = |handle, text, last, pairs, count, limit, visit| unsafe {
        lime_next_words(handle, text, last, pairs, count, limit, visit, null_mut())
    };
    let bad_text = Utf8 { data: [0xe5u8, 0xa4].as_ptr(), size: 2 };
    let no_text = Utf8 { data: null(), size: 3 };
    assert_eq!(call(null(), text, 0, null(), 0, 10, Some(never)), WRONG);
    assert_eq!(call(next.0, text, 0, null(), 0, 10, None), WRONG);
    assert_eq!(call(next.0, bad_text, 0, null(), 0, 10, Some(never)), WRONG);
    assert_eq!(call(next.0, no_text, 0, null(), 0, 10, Some(never)), WRONG);
    assert_eq!(call(next.0, text, -1, null(), 0, 10, Some(never)), WRONG);
    assert_eq!(call(next.0, text, 0, null(), 0, 0, Some(never)), WRONG);
    assert_eq!(call(next.0, text, 0, null(), 0, LIMIT + 1, Some(never)), WRONG);
    assert_eq!(call(next.0, text, 0, null(), 1, 10, Some(never)), WRONG);
    assert_eq!(call(next.0, text, 0, &one, PAIRS + 1, 10, Some(never)), WRONG);
    for pair in [("", 1, 0), ("空", 0, 0), ("空", -1, 0)] {
        assert_eq!(next.words("天", 0, &[pair], 10), Err(WRONG));
    }
    let long = "天".repeat(5_000);
    assert!(next.words("天", 0, &[(&long, 1, 1)], 10).unwrap().iter().any(|one| one.0 == long));
    // These calls are correct and have no result.
    for text in ["", "天a", "a"] {
        assert_eq!(next.words(text, 0, &[("空", 1, 1)], 10), Ok(vec![]));
    }
    assert_eq!(next.words("天", 0, &[("空", i32::MAX, 1)], LIMIT).unwrap().len(), 5);
    // The last commit can be longer than the text, and the text can be long.
    assert_eq!(next.words(&format!("{}今天", "a天".repeat(50_000)), i32::MAX, &[], 1).unwrap()[0].0, "天氣");

    let other = folder.path("other.db");
    std::fs::File::create_new(&other).unwrap();
    sql(&open(&other), "CREATE TABLE a(b)").unwrap();
    let missing = folder.path("missing.db");
    let code = |path: &str| open_next(path).err().unwrap();
    assert_eq!(code(""), WRONG);
    // A file of LIME 6 has no model yet, so it has no next word. A table of another form is an error.
    assert_eq!(open_next(&other).unwrap().words("天", 0, &[], 10), Ok(vec![]));
    sql(&open(&other), "CREATE TABLE ngram(a)").unwrap();
    assert_eq!(code(&other).code, Code::OtherSchema as i32);
    assert_eq!(code(&missing), FileResult { code: Code::Sqlite as i32, sqlite: 14 });
    assert!(!std::path::Path::new(&missing).exists());
    assert_eq!(unsafe { lime_next_open(Utf8::view(&database), null_mut()) }, WRONG);
    unsafe { lime_next_close(null_mut()) };
}

#[test]
fn a_lock_gives_an_error_and_no_wrong_list() {
    let (_folder, database) = files();
    let next = open_next(&database).unwrap();
    let wanted = next.texts("天", 1);
    let other = open(&database);
    other.execute(c"BEGIN EXCLUSIVE", &[]).unwrap();
    assert_eq!(next.words("天", 1, &[], 10).unwrap_err().code, Code::DatabaseBusy as i32);
    other.execute(c"COMMIT", &[]).unwrap();
    assert_eq!(next.texts("天", 1), wanted);
    // The call leaves no transaction. So another connection can write at once.
    sql(&other, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('天','下',NULL,1,NULL)").unwrap();
    assert_eq!(next.texts("天", 1)[0], "下");
}

#[test]
fn all_threads_can_use_one_handle_and_no_file_changes() {
    let (_folder, database) = files();
    let content = || std::fs::read(&database).unwrap();
    let before = content();
    let next = open_next(&database).unwrap();
    let wanted = next.texts("今天", 2);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| (0..50).for_each(|_| assert_eq!(next.texts("今天", 2), wanted)));
        }
    });
    // The callback can start another search with the same handle.
    unsafe extern "C" fn again(context: *mut c_void, _: *const View, _: usize) {
        let next = unsafe { &*context.cast::<Open>() };
        assert_eq!(next.texts("天", 1).len(), 5);
    }
    let context = (&raw const next).cast_mut().cast();
    assert_eq!(unsafe { lime_next_words(next.0, Utf8::view("天"), 0, null(), 0, 5, Some(again), context) }, OK);
    drop(next);
    assert_eq!(content(), before);
    assert_eq!(rows(&open(&database), "SELECT count(*) FROM ngram WHERE userscore<>0 OR customorder IS NOT NULL"), ["0"]);
}

/// The numbers of the header are the numbers of the library.
#[test]
fn the_header_has_the_same_numbers() {
    let header = include_str!("../../include/lime_next.h");
    let names = [("LEARNED", LEARNED), ("OWN", OWN), ("COMPLETION", COMPLETION), ("FOLLOWING", FOLLOWING)];
    let wanted = names.map(|(name, number)| format!("LIME_NEXT_{name} = {number}")).join(", ");
    assert!(header.contains(&format!("enum {{ {wanted} }};")), "{wanted}");
    let model = include_str!("../../include/model.h");
    let wanted = "NextLearned = 1, NextOwn = 2, NextCompletion = 4, NextFollowing = 8 }";
    assert!(model.contains(wanted));
}

/// iOS ends a process that has a lock on a file in the shared folder when it stops the process.
#[test]
fn no_lock_stays_after_a_call() {
    let (_folder, database) = files();
    let next = open_next(&database).unwrap();
    let free = || {
        let db = open(&database);
        sql(&db, "BEGIN EXCLUSIVE").unwrap();
        sql(&db, "ROLLBACK").unwrap();
    };
    free();
    assert!(!next.texts("今天", 2).is_empty());
    free();
    assert_eq!(next.words("天", 1, &[], 0), Err(WRONG));
    free();
    // A call that cannot read the file leaves no lock too.
    let db = open(&database);
    sql(&db, "BEGIN EXCLUSIVE").unwrap();
    assert_eq!(next.words("天", 1, &[], 10).err().map(|error| error.code), Some(Code::DatabaseBusy as i32));
    sql(&db, "ROLLBACK").unwrap();
    drop(db);
    free();
}
