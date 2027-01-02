//! The typing session through the C functions, with the session cases of LIME.
use super::*;
use crate::typing::Typing;
use std::sync::Weak;

pub(crate) type Outcome<T> = std::result::Result<T, FileResult>;

/// The list, and its revision
pub(crate) type Listed = (Vec<One>, u64);

impl Handle {
    fn change(self, work: impl FnOnce(*const Ld, *mut u64) -> FileResult) -> Outcome<u64> {
        let mut revision = 0;
        let result = work(self.0, &mut revision);
        if result == OK { Ok(revision) } else { Err(result) }
    }
    pub fn key(self, keys: &str) -> Outcome<u64> {
        self.change(|ld, revision| unsafe { lime_ld_key(ld, Utf8::view(keys), revision) })
    }
    pub fn backspace(self) -> Outcome<u64> {
        self.change(|ld, revision| unsafe { lime_ld_backspace(ld, revision) })
    }
    pub fn confirm(self, action: u64, applied: i32) -> Outcome<u64> {
        self.change(|ld, revision| unsafe { lime_ld_confirm(ld, action, applied, revision) })
    }
    pub fn results(self) -> Outcome<Listed> {
        let mut found: Option<Vec<One>> = None;
        let revision = self.change(|ld, revision| unsafe { lime_ld_results(ld, Some(visit), (&raw mut found).cast(), revision) });
        assert_eq!(revision.is_ok(), found.is_some());
        revision.map(|revision| (found.unwrap(), revision))
    }
    pub fn pick(self, revision: u64, index: usize) -> Outcome<Edit> {
        let mut edit = Edit::default();
        let result = unsafe { lime_ld_pick(self.0, revision, index, &mut edit) };
        if result == OK { Ok(edit) } else { Err(result) }
    }
    pub fn end(self) {
        assert_eq!(unsafe { lime_ld_end_input(self.0) }, OK);
    }
    /// Pick this text in a new list, and commit it.
    pub fn choose(self, text: &str) -> Edit {
        let (list, revision) = self.results().unwrap();
        let index = list.iter().position(|one| one.text == text).unwrap_or_else(|| panic!("{text} in {list:?}"));
        let edit = self.pick(revision, index).unwrap();
        self.confirm(edit.action, 1).unwrap();
        edit
    }
    fn typing<T>(self, read: impl FnOnce(&Typing) -> T) -> T {
        read(&lock(&unsafe { &*self.0 }.typing))
    }
    pub fn learned(self) -> Vec<String> {
        self.typing(|typing| typing.ended().filter_map(|phrase| phrase.learned()).map(|text| String::from_utf16(&text).unwrap()).collect())
    }
}

fn code(result: Outcome<impl Sized>) -> i32 {
    result.map_or_else(|error| error.code, |_| 0)
}

/// The host closes the session when it has the list. The rows stay valid until the callback returns.
#[test]
fn the_host_can_close_the_session_in_the_callback() {
    struct Closing {
        ld: *mut Ld,
        database: String,
        texts: Vec<String>,
        result: FileResult,
        removed: bool,
        memory: Weak<Ld>,
        owners: usize,
    }
    unsafe extern "C" fn close(context: *mut c_void, list: *const View, count: usize) {
        let closing = unsafe { &mut *context.cast::<Closing>() };
        closing.result = unsafe { lime_ld_close(closing.ld, std::ptr::null_mut()) };
        // The function that called this one still uses the session.
        closing.owners = closing.memory.strong_count();
        // The connection is closed, so the file can go.
        closing.removed = std::fs::remove_file(&closing.database).is_ok();
        let list = unsafe { std::slice::from_raw_parts(list, count) };
        closing.texts.extend(list.iter().map(|one| one.text.text("text").unwrap().to_string()));
    }
    for (text, typed) in [("", true), ("\u{6211}\u{5011}", true), ("\u{6211}\u{5011}", false)] {
        for _ in 0..3 {
            let (_folder, database) = files();
            let mut desk = Desk::new(ROWS);
            let ld = desk.open(&database, true);
            ld.before(text).unwrap();
            ld.key("su3cl3").unwrap();
            let wanted: Vec<_> = ld.results().unwrap().0.into_iter().map(|one| one.text).collect();
            let memory = Arc::downgrade(&unsafe { keep(ld.0) }.unwrap());
            let result = FileResult { code: 1, sqlite: 1 };
            let mut closing = Closing { ld: ld.0, database, texts: Vec::new(), result, removed: false, memory, owners: 0 };
            let (context, mut revision) = ((&raw mut closing).cast(), 0);
            let result = if typed {
                // With a text before the input, the function also searches without it after the callback.
                unsafe { lime_ld_results(ld.0, Some(close), context, &mut revision) }
            } else {
                unsafe { lime_ld_search(ld.0, Utf8::view("su3cl3"), Some(close), context) }
            };
            assert_eq!((result, closing.result, closing.removed), (OK, OK, true));
            assert_eq!(closing.texts, wanted);
            // lime_ld_search does not need the session after the callback.
            assert_eq!((closing.owners, closing.memory.strong_count()), (usize::from(typed), 0));
        }
    }
}

#[test]
fn the_list_and_the_pick_belong_to_the_same_keys() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    assert_eq!(ld.results().unwrap().0, []);
    ld.key("su3").unwrap();
    let new = ld.key("cl3").unwrap();
    let (list, revision) = ld.results().unwrap();
    assert_eq!((revision, &list), (new, &ld.search("su3cl3").unwrap()));
    // An unknown place, an old list, and a wrong action
    assert_eq!(code(ld.pick(revision, list.len())), Code::Argument as i32);
    assert_eq!(code(ld.confirm(revision, 1)), Code::Argument as i32);
    ld.key("w").unwrap();
    assert_eq!(code(ld.pick(revision, 0)), Code::Outdated as i32);
    let edit = ld.choose("你好");
    assert_eq!((edit.keys, edit.rest), (6, 1));
    // Backspace removes the rest. The phrase has only one pick.
    ld.backspace().unwrap();
    ld.backspace().unwrap();
    assert_eq!((ld.results().unwrap().0, ld.typing(|typing| typing.ended().count())), (vec![], 0));
    // Only printable ASCII is a key.
    for keys in ["", "天", "a\n"] {
        assert_eq!(code(ld.key(keys)), Code::Argument as i32);
    }
    // The other pointers
    assert_eq!(unsafe { lime_ld_key(ld.0, Utf8::view("a"), std::ptr::null_mut()) }, OK);
    let none = std::ptr::null_mut();
    assert_eq!(unsafe { lime_ld_results(ld.0, Some(visit), none, std::ptr::null_mut()) }.code, Code::Argument as i32);
    assert_eq!(unsafe { lime_ld_pick(ld.0, 1, 0, std::ptr::null_mut()) }.code, Code::Argument as i32);
    assert_eq!(unsafe { lime_ld_backspace(std::ptr::null(), std::ptr::null_mut()) }.code, Code::Argument as i32);
    ld.close();
}

/// The last tone of a syllable counts. A pick takes all of its typed keys, and Backspace removes one typed key.
#[test]
fn several_tones_in_the_session() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    desk.rows.extend([("cl6", "豪"), ("cl", "蒿")].map(|(code, word)| (code.into(), "cl".into(), word.into(), 0)));
    let ld = desk.open(&database, true);
    let texts = || ld.results().unwrap().0.into_iter().map(|one| one.text).collect::<Vec<_>>();
    // One key at a time, and at once
    ld.key("cl6").unwrap();
    assert_eq!(texts(), ld.texts("cl6"));
    ld.key("3").unwrap();
    assert_eq!((texts(), texts()[0].as_str()), (ld.texts("cl3"), "好"));
    assert_eq!(texts(), ld.texts("cl63"));
    ld.backspace().unwrap();
    assert_eq!((texts(), texts()[0].as_str()), (ld.texts("cl6"), "豪"));
    ld.key(" 3").unwrap();
    assert_eq!(texts(), ld.texts("cl3"));
    let edit = ld.choose("好");
    assert_eq!((edit.keys, edit.rest), (5, 0));
    // The rest of a pick keeps its typed keys, so the next pick takes all of them.
    ld.key("su3cl63").unwrap();
    let edit = ld.choose("你");
    assert_eq!((edit.keys, edit.rest, ld.typing(|typing| typing.keys().to_string())), (3, 4, "cl63".into()));
    let edit = ld.choose("好");
    assert_eq!((edit.keys, edit.rest, ld.learned()), (4, 0, vec!["你好".to_string()]));
    ld.key("cl 3").unwrap();
    assert_eq!((texts(), ld.choose("好").keys), (ld.texts("cl3"), 4));
    // The Space after the last tone goes with the pick.
    ld.key("cl63 su3").unwrap();
    let edit = ld.choose("好");
    assert_eq!((edit.keys, edit.rest), (5, 3));
    ld.end();
    // The rule needs no request of its own.
    assert_eq!(ld.changed(), OK);
    desk.requests.clear();
    ld.search("su63cl6 3wu0").unwrap();
    assert_eq!(desk.requests.len(), 1, "{:?}", desk.requests);
    ld.close();
}

/// LIME writes the score of a character during the input, and then it calls lime_ld_table_changed.
#[test]
fn a_change_of_the_table_keeps_the_keys_and_the_phrase() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    ld.key("su3wu0").unwrap();
    ld.choose("你");
    let (_, revision) = ld.results().unwrap();
    assert_eq!(ld.changed(), OK);
    assert_eq!(code(ld.pick(revision, 0)), Code::Outdated as i32);
    ld.choose("天");
    assert_eq!(ld.learned(), ["你天"]);
    ld.close();
}

/// The keyboard gets a key while another thread searches. The key does not wait, and the old list does not appear.
#[test]
fn a_key_does_not_wait_for_a_search() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    ld.key("su3").unwrap();
    let (started, wait) = mpsc::channel();
    let (go, stop) = mpsc::channel::<()>();
    desk.hook = Some(Box::new(move |_| {
        started.send(()).unwrap();
        stop.recv().unwrap();
    }));
    thread::scope(|scope| {
        let search = scope.spawn(move || { let ld = ld; ld.results() });
        wait.recv().unwrap();
        // The search is in the callback until `go`. A function that waits for it would never return.
        ld.key("cl3").unwrap();
        ld.backspace().unwrap();
        ld.key("3").unwrap();
        go.send(()).unwrap();
        assert_eq!(code(search.join().unwrap()), Code::Outdated as i32);
    });
    assert_eq!(ld.results().unwrap().0[0].text, "你好");
    // A BUSY table keeps the keys.
    assert_eq!(ld.changed(), OK);
    desk.answer = 1;
    assert_eq!(code(ld.results()), Code::Busy as i32);
    desk.answer = 0;
    assert_eq!(ld.results().unwrap().0[0].text, "你好");
    ld.close();
}

/// In the callback, the end of the input is an error without an effect. The next key is possible there.
#[test]
fn the_callback_and_the_typing_session() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = desk.open(&database, true);
    ld.key("su3").unwrap();
    desk.hook = Some(Box::new(move |_| {
        assert_eq!(unsafe { lime_ld_end_input(ld.0) }.code, Code::Argument as i32);
        assert_eq!(code(ld.results()), Code::Argument as i32);
    }));
    assert_eq!(ld.results().unwrap().0[0].text, "你");
    ld.close();
}

/// The session cases of LIME: the keys of each pick, the rest, and the phrase that learning saves.
/// A phrase that LIME saves only for 快拼 has no part here.
#[cfg(feature = "continuous-cases")]
#[test]
fn area_session() {
    use crate::cases::area;
    let (mut picks, mut phrases, mut left_out) = (0, 0, Vec::new());
    for case in area(&["session"]) {
        let id = case.id();
        let units = case.steps().iter().any(|step| !step["phrase"].is_null());
        // Android loses the rest in this case, and its next steps need the loss.
        let lost = id == "ld-tones-typed-joins-next";
        let Some(keyboard) = case.keyboard().filter(|_| !units && !lost) else {
            left_out.push(id);
            continue;
        };
        let folder = Fixture::new();
        let database = folder.database("lime.db");
        let db = open_file(&database);
        let mut desk = Desk::new(&[]);
        let phonetic = case.table() == "phonetic";
        for (code, word, _, base) in case.rows() {
            let bare = if phonetic { code.replace(['3', '4', '6', '7', ' '], "") } else { code.clone() };
            desk.rows.push((code, bare, word.clone(), 0));
            let score = (base.max(1) as f64 / 10_000_000.0).log10();
            sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('','{word}',{score},0,NULL)")).unwrap();
        }
        let mut options = desk.options(&database, phonetic);
        options.keyboard = if keyboard == Keyboard::Eten { 1 } else { 0 };
        let ld = open_session(&options).unwrap();
        // The expected results do not count the end of an input.
        let mut i = 0;
        for step in case.steps() {
            if let Some(keys) = step["type"].as_str() {
                for key in keys.split_inclusive(|_: char| true) {
                    ld.key(key).unwrap();
                }
            } else if let Some(text) = step["pick"].as_str() {
                let keys = ld.typing(|typing| typing.keys().to_string());
                let edit = ld.choose(text);
                // LIME removes the Space after the pick in another step, and it does not count this key.
                let consumed = case.expected(i, "consumed").as_i64().unwrap();
                let space = i64::from(keys[consumed as usize..].starts_with(' '));
                assert_eq!(i64::from(edit.keys), consumed + space, "{id} {i}");
                picks += 1;
            } else if let Some(count) = step["backspace"].as_u64() {
                for _ in 0..count {
                    ld.backspace().unwrap();
                }
            } else {
                ld.end();
                continue;
            }
            if let Some(buffer) = case.expected(i, "buffer").as_str() {
                assert_eq!(ld.typing(|typing| typing.keys().to_string()), buffer, "{id} {i}");
            }
            i += 1;
        }
        let mut expected: Vec<String> = Vec::new();
        for row in case.saved() {
            if row.chars().count() > 1 && !expected.contains(&row) {
                expected.push(row);
            }
        }
        assert_eq!(ld.learned(), expected, "{id}");
        phrases += expected.len();
        ld.close();
    }
    println!("{picks} picks, {phrases} phrases, without {left_out:?}");
    assert_eq!(left_out, ["ld-tones-typed-joins-next", "ld-polyphone-taipei", "ld-hsu-session"]);
}
