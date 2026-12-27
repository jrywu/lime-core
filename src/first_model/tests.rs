//! The user types while the first model comes into the file of LIME 6.
use super::*;
use crate::check::text;
use crate::fixture::{Fixture, open, rows};
use crate::ld_ffi::tests::{Handle, One, table};
use crate::ffi::{FileResult, Utf8};
use crate::learn_ffi::{lime_learn_apply, lime_learn_batch, lime_learn_free, lime_learn_phrase, lime_learning_restored};
use crate::lime_files::{lime_convert_files, lime_merge_files, lime_model_renew_with, lime_package_write};
use crate::next_ffi::tests::next_words_after;
use crate::renew::tests::with_hook;
use std::cell::RefCell;
use std::fs;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::rc::Rc;

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
/// The inputs of the report: 植物, 工作, and 天氣. The last one is a short code.
const INPUTS: [&str; 5] = ["56j4", "ej/ yji4", "wu0 fu4", "wu0 fu4ej/ yji4", "wf"];
const ROWS: [(&str, &str); 12] = [
    ("56", "直"), ("56", "值"), ("56", "植"), ("j4", "物"), ("j4", "務"), ("ej/ ", "工"), ("ej/ ", "公"), ("yji4", "作"), ("yji4", "做"),
    ("wu0 ", "天"), ("fu4", "氣"), ("fu4", "器"),
];
type Lists = Vec<Vec<One>>;
/// A step, the lists of the open and of a new session, the next words, and the number of entries
type Seen = (String, Lists, Lists, Vec<String>, usize);

/// `lime.db` is a converted file of LIME 6 with a learned word. `supplied.db` has the model with this number.
fn files(number: i32) -> (Fixture, String, String) {
    let folder = Fixture::new();
    let (live, supplied) = (folder.path("lime.db"), folder.path("supplied.db"));
    for path in [&live, &supplied] {
        let db = Connection::create(path).unwrap();
        common::create_tables(&db).unwrap();
        run(&db, "PRAGMA user_version=105").unwrap();
    }
    let db = open(&live);
    run(&db, "BEGIN").unwrap();
    for (code, word) in ROWS {
        let bare = code.replace(['3', '4', '6', '7', ' '], "");
        run(&db, &format!("INSERT INTO phonetic(code,code3r,word,score,basescore) VALUES('{code}','{bare}','{word}',0,0)")).unwrap();
    }
    run(&db, "INSERT INTO phonetic(code,code3r,word,score,basescore) VALUES('wu0 fu4','wu0fu','天器',5,0)").unwrap();
    run(&db, "COMMIT").unwrap();
    drop(db);
    make_model(&supplied, number);
    assert_eq!(unsafe { lime_convert_files(Utf8::view(&live), None, None, null_mut()) }, OK);
    (folder, live, supplied)
}

fn make_model(path: &str, number: i32) {
    let db = open(path);
    run(&db, "BEGIN").unwrap();
    common::add_ngram(&db).unwrap();
    for sql in [
        "INSERT INTO ngram(context,word,basescore) VALUES('','植物',-3),('','工作',-2.5),('','天氣',-2.7),('','天',-2),('','氣',-3),('','工',-3),('','作',-3),
            ('','植',-4),('','物',-4),('','直',-3.5),('','值',-3.6),('','公',-3),('天氣','工作',-1),('台灣','加油',-1),('~天','氣',-1),('~工','作',-1)",
        // The work has some parts.
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<15000) INSERT INTO ngram(context,word,basescore) SELECT '','一'||i,-9 FROM n",
        "CREATE TABLE quick(code TEXT PRIMARY KEY, words TEXT NOT NULL) WITHOUT ROWID",
        "CREATE TABLE quick_keys(word TEXT PRIMARY KEY, keys TEXT NOT NULL) WITHOUT ROWID",
        "INSERT INTO quick VALUES('wf','天氣'),('5j','植物')",
        "INSERT INTO quick_keys VALUES('天','w'),('氣','f'),('器','f'),('植','5'),('物','j')",
        "INSERT INTO metadata(key,value) VALUES('quick','1')",
        &format!("INSERT INTO metadata(key,value) VALUES('ngram_data','{number}')"),
        "COMMIT",
    ] {
        run(&db, sql).unwrap();
    }
}

fn session(live: &str) -> Handle {
    table::open(live, "phonetic", table::Setup { quick: 1, ..table::SETUP }).unwrap()
}

fn lists(session: Handle) -> Lists {
    INPUTS.iter().map(|keys| session.search(keys).unwrap()).collect()
}

/// The list of a new session
fn new_lists(live: &str) -> Lists {
    let session = session(live);
    let found = lists(session);
    session.close();
    found
}

fn has(lists: &Lists, words: [&str; 3]) -> bool {
    lists.iter().zip(words).all(|(list, word)| list.iter().any(|one| one.text == word))
}
const JOINED: [&str; 3] = ["植物", "工作", "天氣"];

fn bring(live: &str, supplied: &str) -> FileResult {
    unsafe { lime_model_renew_with(Utf8::view(live), Utf8::view(supplied), 1, None, None, null_mut()) }
}

fn pick(live: &str, word: &str) {
    let mut batch = null_mut();
    unsafe {
        assert_eq!(lime_learn_batch(Utf8::view(live), 0, &mut batch), OK);
        assert_eq!(lime_learn_phrase(batch, Utf8::view(word), 1), OK);
        assert_eq!(lime_learn_apply(Utf8::view(live), batch, 0), OK);
        lime_learn_free(batch);
    }
}

fn entry(live: &str) -> Vec<String> {
    rows(&open(live), "SELECT value FROM metadata WHERE key='model_file'")
}

/// The bytes of a file with this text. The entry has UTF-8 or UTF-16, and the tests need only UTF-8.
fn has_text(file: &str, text: &str) -> bool {
    fs::read(file).unwrap().windows(text.len()).any(|part| part == text.as_bytes())
}

#[test]
fn the_lists_are_complete_during_the_work() {
    let (_folder, live, supplied) = files(1);
    let open_session = session(&live);
    let before = lists(open_session);
    assert!(before.iter().take(3).all(|list| !list.is_empty()) && !has(&before, JOINED));
    assert_eq!(next_words_after(&live, "台灣", 2), [""; 0]);
    let seen = Rc::new(RefCell::new(Vec::<Seen>::new()));
    let (list, file) = (seen.clone(), live.clone());
    let hook = move |name: &str| {
        if !["part", "read", "index part", "ngram", "index", "number"].contains(&name) {
            return;
        }
        let mut list = list.borrow_mut();
        if name == "part" && !list.iter().any(|(name, ..)| name == "part") {
            // The user picks a phrase that the model does not have, and one of the model. The next search has both uses.
            assert!(!open_session.texts("56j4").contains(&"值物".to_string()) || !uses(&file, "值物"));
            pick(&file, "值物");
            pick(&file, "天氣");
        }
        list.push((name.to_string(), lists(open_session), new_lists(&file), next_words_after(&file, "台灣", 2), entry(&file).len()));
    };
    assert_eq!(with_hook(hook, || bring(&live, &supplied)), OK);
    let end = lists(open_session);
    let (seen, first) = (seen.borrow(), "part");
    let start = seen.iter().position(|one| one.0 == first).unwrap();
    assert!(seen.len() > 6 && seen[start + 1..].iter().any(|one| one.0 == first), "the work has more than one part");
    for (i, (name, open, new, next, entries)) in seen.iter().enumerate() {
        assert!(has(open, JOINED), "{name}");
        assert_eq!((open == new, next.as_slice(), *entries), (true, &["加油".to_string()][..], 1), "{name}");
        // After the pick, each list is the last one.
        assert!(i < start || *open == end, "{name} {i}");
    }
    assert_eq!(end, new_lists(&live));
    assert!(end[0].iter().any(|one| one.text == "值物" && one.flags & 1 != 0));
    assert_eq!(rows(&open(&live), "SELECT word,userscore,basescore FROM ngram WHERE userscore>0 AND context='' ORDER BY word"), ["值物|1|~", "天器|5|~", "天氣|1|-2.7"]);
    assert_eq!((entry(&live).len(), has_text(&live, &supplied)), (0, false));
    // The session closed the supplied file at its last search. Windows does not delete an open file.
    assert_eq!(fs::read_dir(Path::new(&supplied).parent().unwrap()).unwrap().count(), 2);
    fs::remove_file(&supplied).unwrap();
    assert_eq!(lists(open_session), end);
    open_session.close();
}

fn uses(live: &str, word: &str) -> bool {
    !rows(&open(live), &format!("SELECT 1 FROM ngram WHERE word='{word}' AND userscore>0")).is_empty()
}

/// The test program works on the model in another process. It stops at the step in `LIME_FIRST_STOP`, or it waits there for the parent.
#[test]
fn another_process_does_the_work() {
    if let (Ok(live), Ok(step)) = (std::env::var("LIME_FIRST_LIVE"), std::env::var("LIME_FIRST_STEP")) {
        let wait = std::env::var("LIME_FIRST_WAIT").is_ok();
        let mut done = false;
        let hook = move |name: &str| {
            if name == step && !std::mem::replace(&mut done, true) {
                if !wait {
                    std::process::abort();
                }
                println!("\nready.");
                std::io::Write::flush(&mut std::io::stdout()).unwrap();
                std::io::stdin().read_line(&mut String::new()).unwrap();
            }
        };
        assert_eq!(with_hook(hook, || bring(&live, &std::env::var("LIME_FIRST_SUPPLIED").unwrap())), OK);
        return;
    }
    // The open session of this process finds the entry of the other one.
    let (_folder, live, supplied) = files(1);
    let session = session(&live);
    assert!(!has(&lists(session), JOINED));
    let mut child = other(&live, &supplied, "part").env("LIME_FIRST_WAIT", "1").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while line.trim() != "ready." {
        line.clear();
        assert!(std::io::BufRead::read_line(&mut output, &mut line).unwrap() > 0);
    }
    let during = lists(session);
    assert!(has(&during, JOINED));
    pick(&live, "天氣");
    let during = (during[0].clone(), lists(session)[2].clone());
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"\n").unwrap();
    std::io::copy(&mut output, &mut std::io::sink()).unwrap();
    assert!(child.wait().unwrap().success());
    let end = lists(session);
    assert_eq!((end[0].clone(), end[2].clone()), during);
    assert_eq!(rows(&open(&live), "SELECT userscore,basescore FROM ngram WHERE context='' AND word='天氣'"), ["1|-2.7"]);
    session.close();
}

fn other(live: &str, supplied: &str, step: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "first_model::tests::another_process_does_the_work", "--nocapture"]);
    command.envs([("LIME_FIRST_LIVE", live), ("LIME_FIRST_SUPPLIED", supplied), ("LIME_FIRST_STEP", step)]);
    command
}

#[test]
fn a_stop_leaves_the_path_and_the_next_start_checks_the_file() {
    for step in ["read", "part", "ngram", "index part", "index", "number"] {
        let (folder, live, supplied) = files(3);
        let before = new_lists(&live);
        assert!(!other(&live, &supplied, step).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success(), "{step}");
        assert_eq!(entry(&live), [format!("3 {supplied}")], "{step}");
        let during = new_lists(&live);
        assert!(has(&during, JOINED), "{step}");
        // The file is missing, no database, another version, without a model, or a folder. The session works as before the work.
        let good = folder.path("good.db");
        fs::rename(&supplied, &good).unwrap();
        assert_eq!(new_lists(&live), before, "{step} missing");
        fs::write(&supplied, vec![7; 9000]).unwrap();
        assert_eq!(new_lists(&live), before, "{step} no database");
        for sql in ["UPDATE metadata SET value='4' WHERE key='ngram_data'", "DROP TABLE ngram"] {
            fs::copy(&good, &supplied).unwrap();
            run(&open(&supplied), sql).unwrap();
            assert_eq!(new_lists(&live), before, "{step} {sql}");
        }
        fs::remove_file(&supplied).unwrap();
        fs::create_dir(&supplied).unwrap();
        assert_eq!(new_lists(&live), before, "{step} a folder");
        fs::remove_dir(&supplied).unwrap();
        // The next call continues. It can have another file.
        pick(&live, "天氣");
        assert_eq!(bring(&live, &good), OK);
        assert_eq!((entry(&live).len(), has_text(&live, &supplied), has_text(&live, &good)), (0, false, false), "{step}");
        assert!(has(&new_lists(&live), JOINED));
        assert_eq!(rows(&open(&live), "SELECT word,userscore FROM ngram WHERE userscore>0 AND context='' ORDER BY word"), ["天器|5", "天氣|1"], "{step}");
        let count = "SELECT count(*),count(basescore) FROM ngram WHERE context NOT LIKE '@%'";
        assert_eq!(rows(&open(&live), count), ["15017|15016"], "{step}");
    }
}

/// Start the work and stop it at once, so that the path stays.
fn stopped(live: &str, supplied: &str) {
    unsafe extern "C" fn stop(_: *mut std::ffi::c_void, _: i32, done: u64, _: u64) -> i32 {
        i32::from(done > 0)
    }
    let result = unsafe { lime_model_renew_with(Utf8::view(live), Utf8::view(supplied), 1, Some(stop), None, null_mut()) };
    assert_eq!(result.code, crate::failure::Code::Cancelled as i32);
}

/// The host stopped the work, or the disk was full. The sessions keep the supplied file until the next call.
#[test]
fn an_error_keeps_the_path_and_a_wrong_supplied_file_does_not() {
    let (folder, live, supplied) = files(1);
    let before = new_lists(&live);
    stopped(&live, &supplied);
    assert_eq!(entry(&live).len(), 1);
    assert!(has(&new_lists(&live), JOINED));
    let bad = folder.path("bad.db");
    fs::copy(&supplied, &bad).unwrap();
    run(&open(&bad), "CREATE TRIGGER t AFTER INSERT ON cj BEGIN DELETE FROM cj; END").unwrap();
    assert_ne!(bring(&live, &bad), OK);
    assert_eq!((entry(&live).len(), new_lists(&live)), (0, before));
}

/// A supplied file always has a model with a number. A call with another file must not look like a complete one.
#[test]
fn a_supplied_file_without_a_model_is_an_error() {
    for sql in ["", "DELETE FROM metadata WHERE key='ngram_data'", "UPDATE metadata SET value='?' WHERE key='ngram_data'", "DELETE FROM ngram", "DROP TABLE ngram"] {
        for complete in [false, true] {
            let (folder, live, supplied) = files(1);
            if complete {
                assert_eq!(bring(&live, &supplied), OK);
            } else {
                stopped(&live, &supplied);
            }
            let before = rows(&open(&live), "SELECT count(*),count(basescore) FROM ngram");
            let bad = folder.path("bad.db");
            if sql.is_empty() {
                // For example, the disk was full when the host copied the file.
                fs::write(&bad, []).unwrap();
            } else {
                fs::copy(&supplied, &bad).unwrap();
                run(&open(&bad), sql).unwrap();
            }
            assert_eq!(bring(&live, &bad), FileResult { code: crate::failure::Code::OtherSchema as i32, sqlite: 0 }, "{sql} {complete}");
            assert_eq!((entry(&live).len(), rows(&open(&live), "SELECT count(*),count(basescore) FROM ngram")), (0, before), "{sql} {complete}");
            assert_eq!(bring(&live, &supplied), OK);
        }
    }
}

/// The model has the wrong word, but the live file does not have this row yet. A correction leaves the uses of the phrase, as after the
/// work.
#[test]
fn a_correction_knows_the_words_of_the_supplied_file() {
    for start in [false, true] {
        let (_folder, live, supplied) = files(1);
        for _ in 0..3 {
            pick(&live, "台灣加油");
            pick(&live, "植物");
        }
        if start {
            stopped(&live, &supplied);
        } else {
            assert_eq!(bring(&live, &supplied), OK);
        }
        for (code, word) in [("56j4", "植物"), ("w96", "台灣加油")] {
            let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
            let (code, word, new) = (units(code), units(word), units("新詞"));
            let correction = crate::learn::Correction { table: Some("phonetic"), old: [&code, &word], new: [&code, &new], generation: -1 };
            correction.write(&live).unwrap();
        }
        let found = rows(&open(&live), "SELECT word,userscore FROM ngram WHERE userscore>0 AND context='' ORDER BY word");
        assert_eq!(found, ["天器|5", "新詞|3", "植物|3"], "{start}");
    }
}

/// The supplied file cannot be read during a correction, so the origin of the word is not known. Nothing changes, and the same call works
/// later.
#[test]
fn a_correction_without_the_supplied_file_changes_nothing() {
    let (_folder, live, supplied) = files(1);
    for _ in 0..3 {
        pick(&live, "植物");
    }
    stopped(&live, &supplied);
    let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let (code, word, new) = (units("56j4"), units("植物"), units("新詞"));
    let correct = || crate::learn::Correction { table: Some("phonetic"), old: [&code, &word], new: [&code, &new], generation: -1 }.write(&live);
    let state = || rows(&open(&live), "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY context,word");
    let before = state();
    let away = supplied.clone() + ".away";
    fs::rename(&supplied, &away).unwrap();
    assert_eq!(correct(), Err(14));
    // A folder, a file of another program, and a model with another number
    fs::create_dir(&supplied).unwrap();
    assert!(correct().is_err());
    fs::remove_dir(&supplied).unwrap();
    fs::write(&supplied, [7; 8192]).unwrap();
    assert_eq!(correct(), Err(14));
    fs::copy(&away, &supplied).unwrap();
    run(&open(&supplied), "UPDATE metadata SET value=value+1 WHERE key='ngram_data'").unwrap();
    assert!(correct().is_err());
    assert_eq!(state(), before);
    fs::rename(&away, &supplied).unwrap();
    correct().unwrap();
    assert_eq!(rows(&open(&live), "SELECT word,userscore FROM ngram WHERE userscore>0 AND context='' ORDER BY word"), ["天器|5", "植物|3"]);
}

/// A page of the supplied file is damaged, and only a search finds it. The session continues without the file.
#[test]
fn a_damaged_page_takes_only_the_model_away() {
    let (_folder, live, supplied) = files(1);
    let before = new_lists(&live);
    stopped(&live, &supplied);
    let mut data = fs::read(&supplied).unwrap();
    let size = usize::from(u16::from_be_bytes([data[16], data[17]]));
    // The check at the start reads the first rows, and they are in another page.
    let words = ["植物", "工作", "天氣"].map(str::as_bytes);
    let mut damaged = 0;
    for page in data.chunks_mut(size).skip(1) {
        if page[0] == 10 && words.iter().any(|word| page.windows(word.len()).any(|part| part == *word)) {
            page[..8].fill(0xff);
            damaged += 1;
        }
    }
    assert!(damaged > 0);
    fs::write(&supplied, data).unwrap();
    let session = session(&live);
    for _ in 0..2 {
        assert_eq!(lists(session), before);
    }
    assert_eq!(next_words_after(&live, "台灣", 2), [""; 0]);
    // The entry stays, and a pick changes the file. The session does not try the damaged file again.
    pick(&live, "值物");
    assert!(lists(session)[0].iter().any(|one| one.text == "值物"));
    session.close();
}

#[test]
fn a_backup_and_a_restore_have_no_path() {
    let (folder, live, supplied) = files(1);
    stopped(&live, &supplied);
    assert_eq!(entry(&live).len(), 1);
    let (output, package) = (folder.path("out.limedb"), folder.path("package.db"));
    let none = Utf8 { data: null(), size: 0 };
    assert_eq!(unsafe { lime_package_write(Utf8::view(&live), none, Utf8::view(&output), None, None, null_mut()) }, OK);
    crate::lime_files::copy_of_user(Path::new(&live), Path::new(&package)).unwrap();
    assert_eq!((entry(&package).len(), has_text(&package, &supplied), has_text(&output, &supplied)), (0, false, false));
    // A copy that another program made has the path. The function for a restored copy deletes it.
    let copy = folder.path("copy.db");
    fs::copy(&live, &copy).unwrap();
    assert_eq!(unsafe { lime_learning_restored(Utf8::view(&copy), Utf8::view(&live)) }, OK);
    assert_eq!((entry(&copy).len(), has_text(&copy, &supplied)), (0, false));
    // A merge of a package into a private copy deletes it too.
    fs::copy(&live, &copy).unwrap();
    let temp = folder.path("temp");
    fs::create_dir(&temp).unwrap();
    let merged = unsafe { lime_merge_files(Utf8::view(&copy), Utf8::view(&output), Utf8::view(&temp), None, None, null_mut()) };
    assert_eq!((merged, entry(&copy).len(), has_text(&copy, &supplied)), (OK, 0, false));
    fs::remove_dir(&temp).unwrap();
    // Without this function, the first conversion on another phone deletes it, because the file is not there.
    fs::copy(&live, &copy).unwrap();
    let convert = |path: &str| assert_eq!(unsafe { lime_convert_files(Utf8::view(path), None, None, null_mut()) }, OK);
    convert(&copy);
    assert_eq!(entry(&copy).len(), 1);
    fs::rename(&supplied, folder.path("other.db")).unwrap();
    convert(&copy);
    assert_eq!((entry(&copy).len(), has_text(&copy, &supplied)), (0, false));
    assert!(text(Path::new(&copy)).is_ok());
}

/// A file with a complete model keeps its model until the new one is there, as before.
#[test]
fn an_update_of_a_complete_model_has_no_path() {
    let (folder, live, supplied) = files(1);
    assert_eq!(bring(&live, &supplied), OK);
    let newer = folder.path("newer.db");
    fs::copy(&supplied, &newer).unwrap();
    run(&open(&newer), "UPDATE metadata SET value='2' WHERE key='ngram_data'").unwrap();
    run(&open(&newer), "UPDATE ngram SET basescore=basescore-0.5").unwrap();
    let (file, seen) = (live.clone(), Rc::new(RefCell::new(0)));
    let count = seen.clone();
    let hook = move |name: &str| {
        if name == "part" {
            *count.borrow_mut() += 1;
            assert!(entry(&file).is_empty() && has(&new_lists(&file), JOINED));
        }
    };
    assert_eq!(with_hook(hook, || bring(&live, &newer)), OK);
    // The parts of an update keep their size of 4,000 rows.
    assert_eq!(*seen.borrow(), 4);
    // An older supplied file changes nothing.
    assert_eq!((bring(&live, &supplied), entry(&live).len()), (OK, 0));
}

/// iOS: the folder of the installed app has no write permission, and SQLite makes no file there.
#[test]
fn the_folder_can_be_without_write_permission() {
    let (folder, live, supplied) = files(1);
    let app = folder.path("app");
    fs::create_dir(&app).unwrap();
    let inside = format!("{app}/lime.db");
    fs::rename(&supplied, &inside).unwrap();
    let close = |closed: bool| {
        let mut file = fs::metadata(&inside).unwrap().permissions();
        file.set_readonly(closed);
        #[cfg(unix)]
        std::os::unix::fs::PermissionsExt::set_mode(&mut file, if closed { 0o444 } else { 0o644 });
        fs::set_permissions(&inside, file).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&app, std::os::unix::fs::PermissionsExt::from_mode(if closed { 0o555 } else { 0o755 })).unwrap();
    };
    close(true);
    let (file, place) = (live.clone(), app.clone());
    let hook = move |name: &str| {
        if name == "part" {
            assert!(has(&new_lists(&file), JOINED));
            assert_eq!(fs::read_dir(&place).unwrap().count(), 1);
        }
    };
    let result = with_hook(hook, || bring(&live, &inside));
    close(false);
    assert_eq!((result, fs::read_dir(&app).unwrap().count()), (OK, 1));
    assert!(has(&new_lists(&live), JOINED));
    fs::remove_dir_all(&app).unwrap();
}

/// A process without permission for the file works as before.
#[test]
fn a_file_that_this_process_cannot_open() {
    let (_folder, live, supplied) = files(1);
    let before = new_lists(&live);
    stopped(&live, &supplied);
    #[cfg(windows)]
    let lock = std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 0).open(&supplied).unwrap();
    #[cfg(unix)]
    fs::set_permissions(&supplied, std::os::unix::fs::PermissionsExt::from_mode(0)).unwrap();
    // The user `root` of a test computer can read each file.
    if fs::File::open(&supplied).is_err() {
        assert_eq!(new_lists(&live), before);
    }
    #[cfg(windows)]
    drop(lock);
    #[cfg(unix)]
    fs::set_permissions(&supplied, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    assert!(has(&new_lists(&live), JOINED));
}
