//! The learning file, and the exchange between the keyboard and the app. A stop is an error at each step: before a commit it
//! rolls back, and after a commit it leaves the later work undone, as a stopped process does.
use super::*;
use crate::common::PRETENDED_TIME as TIME;
use crate::fixture::{Fixture, rows as read};
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::time::Instant;

type Hook = Box<dyn FnMut(&str) -> Result<()>>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    static RUN: RefCell<Option<String>> = const { RefCell::new(None) };
    static LIMITS: Cell<Option<(usize, i32, i32)>> = const { Cell::new(None) };
}

mod corrections;
mod exchange;
mod moves;
mod old_texts;
mod places;
mod random;

pub fn small_limits() -> Option<(usize, i32, i32)> {
    LIMITS.get()
}

const STOP: i32 = 9999;

pub fn step(name: &str) -> Result<()> {
    let Some(mut hook) = HOOK.take() else { return Ok(()) };
    let result = hook(name);
    HOOK.replace(Some(hook));
    result
}

pub fn pretended_run() -> Option<String> {
    RUN.with_borrow(Clone::clone)
}

/// The next work is from another process.
fn process(name: &str) {
    RUN.replace(Some(name.into()));
}

fn hooked<T>(hook: impl FnMut(&str) -> Result<()> + 'static, work: impl FnOnce() -> T) -> T {
    HOOK.replace(Some(Box::new(hook)));
    let result = work();
    HOOK.take();
    result
}

fn file(folder: &Fixture, name: &str) -> String {
    let path = folder.path(name);
    let mut db = Connection::create(&path).unwrap();
    db.write(common::create_learning).unwrap();
    for (context, word, base) in MODEL {
        run(&db, &format!("INSERT INTO ngram(context,word,basescore) VALUES('{context}','{word}',{base})")).unwrap();
    }
    path
}

/// The supplied rows in each file of these tests. No function of this module changes a score of the model or removes such a row.
const MODEL: [(&str, &str, f64); 8] = [("", "天氣", -3.5), ("", "你好", -4.5), ("", "新詞", -6.5), ("", "後來", -5.5), ("", "甲乙", -7.5),
    ("@wu0 fu4", "天氣", -3.5), ("天", "氣", -0.5), ("", "無關", -2.5)];

fn check_model(path: &str) {
    let mut found = read(&open_file(path), "SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL AND word<>'模型'");
    let mut wanted = MODEL.map(|(context, word, base)| format!("{context}|{word}|{base}"));
    wanted.sort_unstable();
    found.sort_unstable();
    assert_eq!(found, wanted, "{path}");
}

fn open_file(path: &str) -> Connection {
    Connection::open(path, false).unwrap()
}

fn sql(path: &str, text: &str) {
    run(&open_file(path), text).unwrap();
}

fn number(path: &str, text: &str) -> i32 {
    count(&open_file(path), text).unwrap()
}

/// The learned rows: context, word, uses, and mark
fn state(path: &str) -> Vec<String> {
    check_model(path);
    let db = open_file(path);
    let mut found = read(&db, "SELECT context,word,userscore,customorder FROM ngram WHERE userscore<>0 OR customorder IS NOT NULL OR basescore IS NULL
        ORDER BY context,word");
    if exists(&db, "main", pairs::TABLE).unwrap() {
        found.extend(read(&db, "SELECT 'pair',first,second,removed FROM pair_decision ORDER BY first,second"));
    }
    found
}

fn uses(path: &str, word: &str) -> i32 {
    check_model(path);
    number(path, &format!("SELECT coalesce((SELECT userscore FROM ngram WHERE context='' AND word='{word}'),0)"))
}

fn blocks(path: &str, word: &str) -> bool {
    blocked(&mut open_file(path), &wide(word)).unwrap()
}

fn try_learn(path: &str, words: &[&str]) -> Result<bool> {
    let generation = common::generation(&mut open_file(path))?;
    let uses: Vec<_> = words.iter().map(|word| Use { word: wide(word), generation, known: true, ..Use::default() }).collect();
    apply(path, &uses, true, Switches::ON)
}

fn learn(path: &str, words: &[&str]) {
    assert_eq!(try_learn(path, words), Ok(true));
}

/// A decision of the user. Each one has its own second, because a later decision has a later time. The tests about equal times set the clock.
fn change(path: &str, word: &str, block: bool, side: Side) {
    if TIME.get().is_none() {
        TIME.set(Some(common::clock()));
    }
    let context = wide(format!("@{word}"));
    let change = Change { context: &context, word: &wide(word), block, count_use: false, side, generation: -1 };
    change.write(&mut open_file(path)).unwrap();
}

fn all(mut work: impl FnMut() -> Result<bool>) -> Result<()> {
    while work()? {}
    Ok(())
}

fn send(keyboard: &str, app: &str) {
    all(|| transfer(keyboard, app)).unwrap();
}

/// The app writes a copy, and the keyboard merges it.
fn bring(folder: &Fixture, app: &str, keyboard: &str) {
    let copy = folder.path("copy.db");
    std::fs::copy(app, &copy).unwrap();
    all(|| take(&copy, keyboard)).unwrap();
}

/// Different phrases for the tests with many rows
fn word(i: usize) -> String {
    let digit = |i: usize| char::from_u32(0x4e00 + i as u32).unwrap();
    [digit(i / 100), digit(500 + i % 100)].iter().collect()
}

/// Stop the work at each step one time. After the stop, `work` runs again to its end. The result must be the same as
/// without a stop.
fn stop_everywhere(prepare: impl Fn(&Fixture) -> Vec<String>, work: impl Fn(&Fixture, &[String]) -> Result<()>) -> Vec<String> {
    let mut wanted = None;
    let mut names = Vec::new();
    for at in 0.. {
        let folder = Fixture::new();
        let files = prepare(&folder);
        let mut left = at;
        let (sender, stopped) = std::sync::mpsc::channel();
        let first = hooked(
            move |name| {
                left -= 1;
                if left == 0 {
                    sender.send(name.to_string()).unwrap();
                    return Err(STOP);
                }
                Ok(())
            },
            || if at == 0 { Ok(()) } else { work(&folder, &files) },
        );
        if at > 0 {
            match stopped.try_recv() {
                Ok(name) => names.push(name),
                // The work has no more steps.
                Err(_) => break,
            }
            assert_eq!(first, Err(STOP));
        }
        // The next process continues.
        process("next");
        assert_eq!(work(&folder, &files), Ok(()));
        let result: Vec<_> = files.iter().map(|path| state(path)).collect();
        assert_eq!(&result, wanted.get_or_insert(result.clone()), "stop {at}: {:?}", names.last());
    }
    names
}

#[test]
fn a_batch_counts_each_use_one_time() {
    let folder = Fixture::new();
    let path = file(&folder, "learning.db");
    sql(&path, "INSERT INTO ngram(context,word,customorder) VALUES('@a b','移除',-2),('@a c','加入',-1),('','匯入',7)");
    let one = |word: &str, known: bool| Use { word: wide(word), generation: 0, known, ..Use::default() };
    sql(&path, "INSERT INTO ngram(context,word,basescore) VALUES('','模型',-5)");
    // The switch of the phrases is off: the model or the learning has the phrase.
    let known_only = Switches { phrases: false, ..Switches::ON };
    let list = ["新的", "加入", "匯入", "模型", "移除"].map(|word| one(word, false));
    assert_eq!(apply(&path, &list, false, known_only), Ok(true));
    assert_eq!(["新的", "加入", "匯入", "模型", "移除"].map(|word| uses(&path, word)), [0, 1, 1, 1, 0]);
    // A blocked phrase stays blocked.
    assert_eq!(apply(&path, &[one("新的", true), one("新的", true), one("移除", true)], false, Switches::ON), Ok(true));
    assert_eq!((uses(&path, "新的"), uses(&path, "移除"), blocks(&path, "移除")), (2, 0, true));
    // Without the other file, the learning file has no new table.
    assert_eq!(number(&path, "SELECT count(*) FROM sqlite_master WHERE type='table'"), 2);
    // A restore came between the input and the write.
    let old = Use { generation: 4, ..one("新的", true) };
    assert_eq!(apply(&path, &[old.clone()], false, Switches::ON), Ok(false));
    assert_eq!(apply(&path, &[old, one("新的", true)], false, Switches::ON), Ok(true));
    assert_eq!((uses(&path, "新的"), apply(&path, &[], false, Switches::ON)), (3, Ok(true)));
}

/// The keyboard gets the complete file of the app. After that, each change goes one time in both directions.
#[test]
fn a_keyboard_starts_with_a_copy_of_the_app() {
    // 0: the app never met a keyboard. 1: it has the lists of an earlier keyboard. 2: also a reset.
    for kind in 0..3 {
        let folder = Fixture::new();
        let (app, new) = (file(&folder, "app.db"), folder.path("new.db"));
        if kind > 0 {
            let old = file(&folder, "old.db");
            learn(&old, &["天氣", "學過"]);
            change(&old, "加入", false, Side::Keyboard);
            send(&old, &app);
        }
        if kind == 2 {
            reset(&app).unwrap();
        }
        sql(&app, "INSERT INTO ngram(context,word,userscore) VALUES('','程式',4)");
        change(&app, "移除", true, Side::App);
        std::fs::copy(&app, &new).unwrap();
        // A stop leaves the copy as it was.
        let before = std::fs::read(&new).unwrap();
        assert_eq!(hooked(|_| Err(STOP), || adopt(&new)), Err(STOP));
        assert!(before == std::fs::read(&new).unwrap());
        assert_eq!(adopt(&new), Ok(()));
        assert_eq!(state(&new), state(&app));
        let name = |path: &str| read(&open_file(path), "SELECT value FROM lime_core WHERE key='learning_name'");
        assert!(name(&new).len() == 1 && name(&new) != name(&app));
        // The second call changes nothing, also with a change that waits.
        learn(&new, &["程式", "新詞"]);
        change(&new, "移除", false, Side::Keyboard);
        let before = std::fs::read(&new).unwrap();
        assert_eq!(adopt(&new), Ok(()));
        assert!(before == std::fs::read(&new).unwrap());
        // A change in the app at the same time
        change(&app, "後來", true, Side::App);
        send(&new, &app);
        assert_eq!((uses(&app, "程式"), uses(&app, "新詞"), blocks(&app, "移除"), blocks(&app, "後來")), (5, 1, false, true), "{kind}");
        bring(&folder, &app, &new);
        assert_eq!(state(&new), state(&app), "{kind}");
        // A reset of the app comes to the keyboard.
        learn(&new, &["天氣"]);
        reset(&app).unwrap();
        send(&new, &app);
        bring(&folder, &app, &new);
        assert_eq!((state(&new), state(&app)), (vec![], vec![]), "{kind}");
    }
    let folder = Fixture::new();
    assert_eq!(adopt(&folder.path("missing.db")), Err(14));
    drop(Connection::create(&folder.path("empty.db")).unwrap());
    assert_eq!(adopt(&folder.path("empty.db")), Err(1));
}

/// A new copy with equal content is another copy, and it changes nothing. A copy with a use more is seen.
#[test]
fn a_copy_is_known_by_its_time_and_size() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    let copy = folder.path("copy.db");
    let own = state(&keyboard);
    for uses_in_app in [1, 2] {
        // The app counts uses without a revision, and the size of the file stays.
        sql(&app, &format!("UPDATE ngram SET userscore={uses_in_app} WHERE word='天氣' AND context=''"));
        let _ = std::fs::remove_file(&copy);
        // Some systems have a clock of 10 ms for the time of a file. Real copies of the app are never so close.
        std::thread::sleep(std::time::Duration::from_millis(50));
        sql(&app, &format!("VACUUM INTO '{copy}'"));
        all(|| take(&copy, &keyboard)).unwrap();
        assert_eq!(uses(&keyboard, "天氣"), uses_in_app);
        assert_eq!(state(&keyboard) == own, uses_in_app == 1);
    }
}

#[test]
fn a_busy_file_gives_an_error_soon_and_the_second_try_counts_one_time() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    learn(&keyboard, &["天氣", "學過"]);
    let expect = |busy: &str, work: &dyn Fn() -> Result<bool>, wanted: Result<bool>| {
        let other = open_file(busy);
        other.execute(c"BEGIN IMMEDIATE", &[]).unwrap();
        let start = Instant::now();
        assert_eq!(work().map_err(|error| error & 255), Err(5), "{busy}");
        assert!(start.elapsed().as_secs() < 2);
        other.execute(c"ROLLBACK", &[]).unwrap();
        assert_eq!(work(), wanted);
    };
    expect(&keyboard, &|| try_learn(&keyboard, &["天氣"]), Ok(true));
    assert_eq!(uses(&keyboard, "天氣"), 2);
    // The first part sends the rows, and the second one the entries.
    expect(&app, &|| transfer(&keyboard, &app), Ok(false));
    learn(&keyboard, &["天氣"]);
    expect(&app, &|| transfer(&keyboard, &app), Ok(false));
    learn(&keyboard, &["天氣"]);
    expect(&keyboard, &|| transfer(&keyboard, &app), Ok(false));
    assert_eq!((uses(&app, "天氣"), number(&keyboard, "SELECT count(*) FROM learn_waiting")), (4, 0));
    let copy = folder.path("copy.db");
    std::fs::copy(&app, &copy).unwrap();
    expect(&keyboard, &|| take(&copy, &keyboard), Ok(false));
}

/// More than one part of rows and of entries, all kinds, and two runs
fn busy_keyboard(folder: &Fixture) -> Vec<String> {
    let (keyboard, app) = (file(folder, "keyboard.db"), file(folder, "app.db"));
    let many = (0..PART + 20).map(|i| format!("('','{}',3)", word(i))).collect::<Vec<_>>().join(",");
    sql(&keyboard, &format!("INSERT INTO ngram(context,word,userscore) VALUES{many},('天','氣好',5)"));
    process("one");
    let words: Vec<_> = (0..PART - 10).map(word).collect();
    learn(&keyboard, &words.iter().map(String::as_str).collect::<Vec<_>>());
    change(&keyboard, "加入", false, Side::Keyboard);
    process("two");
    learn(&keyboard, &["加入", "天氣"]);
    change(&keyboard, "天氣", true, Side::Keyboard);
    learn(&keyboard, &words[..30].iter().map(String::as_str).collect::<Vec<_>>());
    // Deleted and added pairs, and a use of a deleted pair, which has no effect
    for (second, removed) in [("氣", true), ("空", true), ("OK", false)] {
        let (first, second) = (wide("天"), wide(second));
        let one = PairChange { first: &first, second: &second, removed, added: !removed, side: Side::Keyboard, generation: common::ANY_GENERATION };
        one.write(&keyboard).unwrap();
    }
    let one = Use { context: wide("天"), word: wide("空"), generation: 0, known: true, ..Use::default() };
    assert_eq!(apply(&keyboard, &[one], true, Switches::ON), Ok(true));
    vec![keyboard, app]
}

#[test]
fn a_stop_in_a_transfer_loses_nothing_and_counts_nothing_two_times() {
    let names = stop_everywhere(busy_keyboard, |_, files| all(|| transfer(&files[0], &files[1])));
    for name in ["named", "rows", "rows sent", "mark", "marked", "receive", "received", "remove", "removed"] {
        assert!(names.iter().filter(|found| *found == name).count() > 1, "{name}: {names:?}");
    }
    // All pairs go in one part.
    for name in ["pairs", "pairs sent", "pairs done"] {
        assert!(names.iter().any(|found| found == name), "{name}: {names:?}");
    }
    let folder = Fixture::new();
    let files = busy_keyboard(&folder);
    let own = state(&files[0]);
    send(&files[0], &files[1]);
    // Both files have the same learning now.
    assert_eq!((state(&files[0]), state(&files[1])), (own.clone(), own));
    assert_eq!((uses(&files[1], &word(0)), uses(&files[1], &word(PART - 11)), uses(&files[1], &word(PART))), (5, 4, 3));
    assert!(blocks(&files[1], "天氣") && !blocks(&files[1], "加入"));
    let pairs = ["pair|天|OK|0", "pair|天|氣|1", "pair|天|空|1"].map(String::from);
    assert!(!state(&files[1]).iter().any(|one| one.starts_with("天|空|")));
    assert!(pairs.iter().all(|one| state(&files[1]).contains(one)), "{:?}", state(&files[1]).iter().rev().take(9).collect::<Vec<_>>());
}

/// The app has other learning, and the keyboard has entries that the copy does not have.
fn two_sides(folder: &Fixture, generation: i32) -> Vec<String> {
    let files = busy_keyboard(folder);
    let (keyboard, app) = (&files[0], &files[1]);
    send(keyboard, app);
    if generation > 0 {
        reset(app).unwrap();
    }
    let many = (300..PART + 400).map(|i| format!("('','{}',9)", word(i))).collect::<Vec<_>>().join(",");
    sql(app, &format!("INSERT INTO ngram(context,word,userscore) VALUES{many} ON CONFLICT(context,word) DO UPDATE SET userscore=9"));
    change(app, "天氣", false, Side::App);
    change(app, "移除", true, Side::App);
    std::fs::copy(app, folder.path("copy.db")).unwrap();
    process("three");
    if generation == 0 {
        learn(keyboard, &[&word(300), &word(0), "新詞"]);
        change(keyboard, "移除", false, Side::Keyboard);
    }
    files
}

#[test]
fn a_stop_while_the_keyboard_takes_a_copy_changes_nothing_in_the_result() {
    for generation in [0, 1] {
        let work = |folder: &Fixture, files: &[String]| all(|| take(&folder.path("copy.db"), &files[0]));
        let names = stop_everywhere(|folder| two_sides(folder, generation), work);
        assert!(names.iter().filter(|name| *name == "taken").count() > 1, "{names:?}");
        let folder = Fixture::new();
        let files = two_sides(&folder, generation);
        let (keyboard, app) = (&files[0], &files[1]);
        work(&folder, &files).unwrap();
        if generation == 0 {
            // The larger number, or the number of the app and the new use
            assert_eq!((uses(keyboard, &word(300)), uses(keyboard, &word(0)), uses(keyboard, "新詞")), (10, 6, 1));
            // The app added 天氣 again. The keyboard added 移除 later than the removal in the app.
            assert!(!blocks(keyboard, "天氣") && !blocks(keyboard, "移除"));
            send(keyboard, app);
            assert_eq!((uses(app, &word(300)), uses(app, &word(0)), blocks(app, "移除")), (10, 6, false));
        } else {
            // The keyboard has exactly the learning of the app after its reset.
            assert_eq!(state(keyboard), state(app));
        }
        // The same copy again is no work.
        let before = std::fs::read(keyboard).unwrap();
        assert_eq!(take(&folder.path("copy.db"), keyboard), Ok(false));
        assert!(generation == 0 || std::fs::read(keyboard).unwrap() == before);
    }
}

/// The user types between two parts of the merge.
#[test]
fn a_phrase_that_the_user_learns_during_a_merge_stays() {
    for generation in [0, 1] {
        let folder = Fixture::new();
        let files = two_sides(&folder, generation);
        let (keyboard, path) = (files[0].clone(), folder.path("copy.db"));
        // These words are in the part of the merge that is done, in the next part, and in no part.
        let words = [word(300), word(PART + 399), "剛學".to_string()];
        let before = words.clone().map(|word| if generation == 0 { uses(&keyboard, &word).max(uses(&path, &word)) } else { uses(&path, &word) });
        let own = i32::from(generation == 0);
        let typed = words.clone();
        let live = keyboard.clone();
        let mut done = false;
        hooked(
            move |name| {
                if name == "taken" && !std::mem::replace(&mut done, true) {
                    HOOK.take();
                    learn(&live, &typed.iter().map(String::as_str).collect::<Vec<_>>());
                }
                Ok(())
            },
            || all(|| take(&path, &keyboard)).unwrap(),
        );
        // word(300) has one more use that waited before.
        assert_eq!(words.clone().map(|word| uses(&keyboard, &word)), [before[0] + 1 + if own == 1 && before[0] == 9 { 1 } else { 0 }, before[1] + 1, 1]);
        send(&keyboard, &files[1]);
        assert_eq!(words.map(|word| uses(&files[1], &word)), [before[0] + 1 + if own == 1 && before[0] == 9 { 1 } else { 0 }, before[1] + 1, 1]);
    }
}

#[test]
fn a_removal_and_a_use_in_each_order() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    // An older use of the keyboard arrives after the removal in the app.
    learn(&keyboard, &["甲乙"]);
    change(&app, "甲乙", true, Side::App);
    send(&keyboard, &app);
    assert!(blocks(&app, "甲乙") && uses(&app, "甲乙") == 0);
    bring(&folder, &app, &keyboard);
    assert!(blocks(&keyboard, "甲乙"));
    // A newer use does not unblock it.
    learn(&keyboard, &["甲乙"]);
    send(&keyboard, &app);
    assert!(blocks(&app, "甲乙") && uses(&app, "甲乙") == 0);
    // The keyboard saw the removal, so its addition is newer.
    change(&keyboard, "甲乙", false, Side::Keyboard);
    bring(&folder, &app, &keyboard);
    assert!(!blocks(&keyboard, "甲乙"), "the copy is older than the addition");
    learn(&keyboard, &["甲乙"]);
    send(&keyboard, &app);
    assert_eq!((blocks(&app, "甲乙"), uses(&app, "甲乙")), (false, 1));

    // A removal in the keyboard, with a use before it. Then the user adds the phrase in the app.
    learn(&keyboard, &["丙丁"]);
    change(&keyboard, "丙丁", true, Side::Keyboard);
    change(&app, "丙丁", false, Side::App);
    send(&keyboard, &app);
    assert_eq!((blocks(&app, "丙丁"), uses(&app, "丙丁")), (false, 1));
    bring(&folder, &app, &keyboard);
    assert!(!blocks(&keyboard, "丙丁"));
    // Without a later change in the app, the removal of the keyboard counts.
    change(&keyboard, "丙丁", true, Side::Keyboard);
    send(&keyboard, &app);
    assert!(blocks(&app, "丙丁"));
    // A phrase that the app does not have is no removal. The mark keeps the count, so the keyboard has the older use too.
    sql(&app, "DELETE FROM ngram WHERE word='甲乙'");
    bring(&folder, &app, &keyboard);
    assert_eq!((blocks(&keyboard, "甲乙"), uses(&keyboard, "甲乙")), (false, 2));
}

/// The app has the entries up to 120, and a restored phone has the file of the keyboard with 100.
#[test]
fn a_restored_phone_sends_its_new_entries_and_no_old_one() {
    for new in [0, 5, 25] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        send(&keyboard, &app);
        process("before");
        for _ in 0..100 {
            learn(&keyboard, &["天氣"]);
        }
        let backup = folder.path("backup.db");
        std::fs::copy(&keyboard, &backup).unwrap();
        for _ in 0..20 {
            learn(&keyboard, &["天氣"]);
        }
        send(&keyboard, &app);
        assert_eq!(uses(&app, "天氣"), 120);
        std::fs::copy(&backup, &keyboard).unwrap();
        process("after");
        for _ in 0..new {
            learn(&keyboard, &["天氣"]);
        }
        send(&keyboard, &app);
        assert_eq!(uses(&app, "天氣"), 120 + new);
        bring(&folder, &app, &keyboard);
        assert_eq!(uses(&keyboard, "天氣"), 120 + new);
    }
}

/// The app forgets the oldest runs, but it keeps the time of the last one for each file. An entry of a forgotten run does not count again,
/// and an entry of a later run counts.
#[test]
fn an_entry_of_a_forgotten_run_does_not_count_again() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    process("old");
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    let runs = (1..RUNS).map(|i| format!("('r{i}',1,{})", i + 1)).collect::<Vec<_>>().join(",");
    sql(&app, &format!("INSERT INTO learn_taken VALUES{runs}"));
    // The transfer ended the run. So this use of the same process has a new one, and the app forgets the first one.
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    let known = |run: &str| number(&app, &format!("SELECT count(*) FROM learn_taken WHERE run LIKE '{run}'"));
    assert_eq!((uses(&app, "天氣"), known("old%"), known("r1")), (2, 1, 1));
    process("new");
    learn(&keyboard, &["天氣"]);
    // The entry waits while many other runs come.
    process("r1");
    sql(&app, "DELETE FROM learn_taken WHERE run='r1'");
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    assert_eq!((uses(&app, "天氣"), number(&app, "SELECT count(*) FROM learn_taken WHERE run NOT LIKE '*%'")), (4, RUNS));
}

/// 10,000 entries are the limit. The sums stay, and the order of a removal stays.
fn long_list(folder: &Fixture) -> Vec<String> {
    let (keyboard, app) = (file(folder, "keyboard.db"), file(folder, "app.db"));
    send(&keyboard, &app);
    process("one");
    learn(&keyboard, &["甲乙", "天氣"]);
    change(&keyboard, "甲乙", true, Side::Keyboard);
    change(&keyboard, "甲乙", false, Side::Keyboard);
    learn(&keyboard, &["甲乙", "甲乙"]);
    let left = LONGEST_LIST - number(&keyboard, "SELECT count(*) FROM learn_waiting");
    let words: Vec<_> = (0..left as usize).map(|i| word(i % 700)).collect();
    learn(&keyboard, &words.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(number(&keyboard, "SELECT count(*) FROM learn_waiting"), LONGEST_LIST);
    vec![keyboard, app]
}

#[test]
fn a_list_of_ten_thousand_entries_is_joined() {
    let names = stop_everywhere(long_list, |_, files| {
        // The user types one more phrase if the first try did not write it.
        process("two");
        if number(&files[0], "SELECT count(*) FROM learn_waiting") == LONGEST_LIST && uses(&files[0], "天氣") == 1 {
            learn_or_stop(&files[0], &["天氣"])?;
        }
        all(|| transfer(&files[0], &files[1]))
    });
    assert!(names.contains(&"apply".to_string()) && names.contains(&"received".to_string()), "{names:?}");
    let folder = Fixture::new();
    let files = long_list(&folder);
    let (keyboard, app) = (&files[0], &files[1]);
    let last = number(keyboard, "SELECT max(number) FROM learn_waiting");
    process("two");
    learn(keyboard, &["天氣"]);
    // One entry for each phrase, and 甲乙 has a use, a removal, an addition, and two uses.
    let db = open_file(keyboard);
    assert_eq!(read(&db, "SELECT kind,uses FROM learn_waiting WHERE word='甲乙' ORDER BY number"), ["1|1", "3|0", "2|0", "1|2"]);
    assert_eq!(read(&db, "SELECT count(*),count(DISTINCT run),substr(max(run),1,3) FROM learn_waiting"), ["705|1|two"]);
    assert_eq!(read(&db, &format!("SELECT min(number)>{last},total(uses) FROM learn_waiting")), [format!("1|{}.0", LONGEST_LIST - 1)]);
    drop(db);
    let own = state(keyboard);
    send(keyboard, app);
    // A removal is a mark. It keeps the count of the use before it, in both files.
    assert_eq!((uses(app, "甲乙"), uses(app, "天氣")), (3, 2));
    assert_eq!(state(app), own);
}

fn learn_or_stop(path: &str, words: &[&str]) -> Result<()> {
    try_learn(path, words).map(|_| ())
}

/// The app has a part of the list, but the keyboard stopped before it removed this part. A join must not count it again.
#[test]
fn a_join_leaves_the_entries_that_the_app_can_have() {
    let folder = Fixture::new();
    let files = long_list(&folder);
    let (keyboard, app) = (&files[0], &files[1]);
    let stopped = hooked(|name| if name == "received" { Err(STOP) } else { Ok(()) }, || transfer(keyboard, app));
    assert_eq!(stopped, Err(STOP));
    assert_eq!((uses(app, "天氣"), number(keyboard, "SELECT count(*) FROM learn_waiting")), (1, LONGEST_LIST));
    process("two");
    learn(keyboard, &["天氣"]);
    let waiting = number(keyboard, "SELECT count(*) FROM learn_waiting");
    assert!(waiting > PART as i32 && waiting < 2_000, "{waiting}");
    send(keyboard, app);
    assert_eq!(uses(app, "天氣"), 2);
    for i in [0, 1, 490, 699] {
        assert_eq!(uses(app, &word(i)), uses(keyboard, &word(i)), "{i}");
    }
}

/// With many different phrases, a join does not make the list short. It must not run again for each word.
#[test]
fn a_long_list_of_different_phrases_is_not_joined_each_time() {
    let folder = Fixture::new();
    let keyboard = file(&folder, "keyboard.db");
    let words: Vec<_> = (0..LONGEST_LIST as usize + 1).map(|i| word(i)).collect();
    learn(&keyboard, &words.iter().map(String::as_str).collect::<Vec<_>>());
    let first = number(&keyboard, "SELECT min(number) FROM learn_waiting");
    assert_eq!(number(&keyboard, "SELECT value FROM lime_core WHERE key='learning_joined'"), LONGEST_LIST + 1);
    learn(&keyboard, &["天氣"]);
    assert_eq!(number(&keyboard, "SELECT min(number) FROM learn_waiting"), first);
}

const CHILD: &str = "LIME_LEARN_CHILD";

/// Two keyboards on an iPad write at the same time.
#[test]
fn two_processes_use_different_numbers_and_different_runs() {
    const TIMES: i32 = 60;
    if let Ok(path) = std::env::var(CHILD) {
        for _ in 0..TIMES {
            while let Err(error) = try_learn(&path, &["天氣"]) {
                assert_eq!(error & 255, 5);
            }
        }
        return;
    }
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    let start = || {
        let name = "learn::tests::two_processes_use_different_numbers_and_different_runs";
        Command::new(std::env::current_exe().unwrap()).args([name, "--exact"]).env(CHILD, &keyboard).spawn().unwrap()
    };
    let children = [start(), start()];
    // The app takes the entries during this time.
    let mut tries = 0;
    while number_or_busy(&keyboard) < TIMES && tries < 10_000 {
        let _ = transfer(&keyboard, &app);
        tries += 1;
    }
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    send(&keyboard, &app);
    assert_eq!((uses(&keyboard, "天氣"), uses(&app, "天氣")), (2 * TIMES, 2 * TIMES));
    assert_eq!(number(&keyboard, "SELECT value FROM lime_core WHERE key='learning_counter'"), 2 * TIMES);
    // A new run begins each time when the other process writes, and after a transfer.
    assert!(number(&app, "SELECT count(*) FROM learn_taken") >= 2);
}

fn number_or_busy(path: &str) -> i32 {
    Connection::open(path, true).and_then(|db| count(&db, "SELECT total(userscore) FROM ngram")).unwrap_or(0)
}

/// Another SQLite code and an older lime-core do not know the new tables.
#[test]
fn a_function_without_the_new_tables_keeps_them() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    learn(&keyboard, &["天氣"]);
    // These are the statements of version 0.3.0.
    sql(&keyboard, "INSERT INTO ngram(context,word,userscore) VALUES('','天氣',1) ON CONFLICT(context,word) DO UPDATE SET userscore=userscore+1");
    sql(&keyboard, "INSERT INTO ngram(context,word,userscore) VALUES('','舊版',1)");
    send(&keyboard, &app);
    assert_eq!((uses(&app, "天氣"), uses(&app, "舊版")), (2, 1));
}

#[test]
fn a_reset_and_a_restore_make_the_old_entries_invalid() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    sql(&app, "INSERT INTO metadata VALUES('lime_learning','1-a')");
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    let backup = folder.path("backup.db");
    std::fs::copy(&app, &backup).unwrap();
    learn(&keyboard, &["天氣", "舊的"]);
    change(&app, "刪掉", true, Side::App);
    reset(&app).unwrap();
    // No word of the user is in the file, also not in its free pages.
    let bytes = std::fs::read(&app).unwrap();
    for word in ["學過", "刪掉"] {
        assert!(!bytes.windows(6).any(|part| part == word.as_bytes()), "{word}");
    }
    assert_eq!((state(&app).len(), number(&app, "SELECT count(*) FROM metadata WHERE key='lime_learning'")), (0, 1));
    send(&keyboard, &app);
    assert_eq!((state(&app).len(), number(&keyboard, "SELECT count(*) FROM learn_waiting")), (0, 0));
    // The keyboard learns before it gets the new state. It still knows only the old generation.
    learn(&keyboard, &["舊的"]);
    bring(&folder, &app, &keyboard);
    assert_eq!(state(&keyboard).len(), 0);
    learn(&keyboard, &["新的"]);
    send(&keyboard, &app);
    assert_eq!((uses(&app, "新的"), uses(&app, "舊的")), (1, 0));
    // The restore of the backup has a generation that neither file had.
    let generation = |path: &str| number(path, "SELECT value FROM metadata WHERE key='generation'");
    let before = generation(&app);
    restored(&backup, &app).unwrap();
    assert!(generation(&backup) > before);
    std::fs::copy(&backup, &app).unwrap();
    bring(&folder, &app, &keyboard);
    assert_eq!((uses(&keyboard, "天氣"), uses(&keyboard, "新的")), (1, 0));
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    assert_eq!(uses(&app, "天氣"), 2);
    // The live file is missing.
    restored(&backup, &folder.path("missing.db")).unwrap();
    assert!(number(&backup, "SELECT value FROM metadata WHERE key='generation'") > 1000);
    assert!(!std::path::Path::new(&folder.path("missing.db")).exists());
}

/// Finding 1 of the review: a take after a reset stops, or it waits for its next call. A transfer then sent the old words back.
#[test]
fn a_transfer_waits_for_the_end_of_a_take_after_a_reset() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    learn(&keyboard, &["舊詞"]);
    send(&keyboard, &app);
    reset(&app).unwrap();
    let copy = folder.path("copy.db");
    std::fs::copy(&app, &copy).unwrap();
    assert_eq!((take(&copy, &keyboard), uses(&keyboard, "舊詞")), (Ok(true), 1));
    learn(&keyboard, &["新詞"]);
    assert_eq!(transfer(&keyboard, &app), Ok(false));
    assert_eq!((state(&app).len(), number(&keyboard, "SELECT count(*) FROM learn_waiting")), (0, 1));
    // A newer copy can finish the work.
    sql(&app, "INSERT INTO ngram(context,word,userscore) VALUES('','後來',2) ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore");
    bring(&folder, &app, &keyboard);
    send(&keyboard, &app);
    assert_eq!((state(&app), state(&keyboard)), (vec!["|後來|2|~".into(), "|新詞|1|~".into()], state(&app)));
}

/// Finding 2: the app wrote its copy before a transfer. The copy must not undo the decision of the user in the keyboard.
#[test]
fn an_older_copy_does_not_undo_a_decision() {
    for block in [true, false] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        change(&app, "天氣", !block, Side::App);
        bring(&folder, &app, &keyboard);
        // The app also changes another phrase. The copy has this change, and the keyboard did not see it yet.
        change(&app, "別的", true, Side::App);
        let copy = folder.path("copy.db");
        std::fs::copy(&app, &copy).unwrap();
        change(&keyboard, "天氣", block, Side::Keyboard);
        // The keyboard stops after the app has the change. The next call finishes the transfer.
        let stopped = hooked(|name| if name == "received" { Err(STOP) } else { Ok(()) }, || all(|| transfer(&keyboard, &app)));
        assert_eq!(stopped, Err(STOP));
        send(&keyboard, &app);
        assert_eq!(blocks(&app, "天氣"), block);
        all(|| take(&copy, &keyboard)).unwrap();
        assert_eq!((blocks(&keyboard, "天氣"), blocks(&keyboard, "別的")), (block, true));
        learn(&keyboard, &["天氣"]);
        send(&keyboard, &app);
        assert_eq!(uses(&app, "天氣"), i32::from(!block));
        // A new copy has the decision, and a later change in the app counts again.
        bring(&folder, &app, &keyboard);
        assert_eq!((blocks(&keyboard, "天氣"), number(&keyboard, "SELECT count(*) FROM learn_decided")), (block, 0));
        change(&app, "天氣", !block, Side::App);
        bring(&folder, &app, &keyboard);
        assert_eq!(blocks(&keyboard, "天氣"), !block);
    }
}

/// The app changed the phrase later than the keyboard, so the transfer has no effect. An older copy with the change counts.
#[test]
fn a_decision_that_the_app_refused_does_not_stay() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    change(&keyboard, "天氣", true, Side::Keyboard);
    change(&keyboard, "你好", true, Side::Keyboard);
    change(&app, "天氣", false, Side::App);
    let copy = folder.path("copy.db");
    std::fs::copy(&app, &copy).unwrap();
    send(&keyboard, &app);
    all(|| take(&copy, &keyboard)).unwrap();
    for path in [&app, &keyboard] {
        assert_eq!((blocks(path, "天氣"), blocks(path, "你好")), (false, true));
    }
}

/// Finding 4: LIME puts a damaged file aside. The numbers of the new file start at 1 in the same process.
#[test]
fn a_new_file_of_the_keyboard_in_the_same_process_loses_nothing() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    process("one");
    for _ in 0..10 {
        learn(&keyboard, &["天氣"]);
    }
    send(&keyboard, &app);
    std::fs::remove_file(&keyboard).unwrap();
    file(&folder, "keyboard.db");
    for _ in 0..6 {
        learn(&keyboard, &["新詞"]);
    }
    send(&keyboard, &app);
    assert_eq!((uses(&app, "天氣"), uses(&app, "新詞")), (10, 6));
}

/// Finding 5: the app has a new file with the generation 0, and the keyboard knows a larger one.
#[test]
fn a_new_file_of_the_app_gets_the_learning_of_the_keyboard() {
    for take_first in [false, true] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        learn(&keyboard, &["舊詞"]);
        send(&keyboard, &app);
        reset(&app).unwrap();
        bring(&folder, &app, &keyboard);
        learn(&keyboard, &["天氣", "新詞"]);
        change(&keyboard, "移除", true, Side::Keyboard);
        send(&keyboard, &app);
        learn(&keyboard, &["天氣"]);
        let own = state(&keyboard);
        std::fs::remove_file(&app).unwrap();
        file(&folder, "app.db");
        if take_first {
            bring(&folder, &app, &keyboard);
            assert_eq!(state(&keyboard), own);
        }
        send(&keyboard, &app);
        assert_eq!(state(&app), own);
        bring(&folder, &app, &keyboard);
        assert_eq!(state(&keyboard), own);
        // The user resets a new file before the keyboard sees it. The keyboard must follow the reset.
        std::fs::remove_file(&app).unwrap();
        file(&folder, "app.db");
        reset(&app).unwrap();
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        assert_eq!((state(&app).len(), state(&keyboard).len()), (0, 0));
    }
}

/// The app has a new file, and no reset came before, so both generations are 0. The revision of the lost file is high. A change
/// of the user in the new file must still win against an older entry of the keyboard.
#[test]
fn the_revisions_of_a_lost_file_do_not_count() {
    for take_first in [false, true] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        for word in ["你好", "公園", "朋友"] {
            change(&app, word, true, Side::App);
        }
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        change(&keyboard, "天氣", false, Side::Keyboard);
        change(&keyboard, "別的", true, Side::Keyboard);
        let old = folder.path("old.db");
        std::fs::copy(&app, &old).unwrap();
        std::fs::remove_file(&app).unwrap();
        file(&folder, "app.db");
        change(&app, "天氣", true, Side::App);
        if take_first {
            bring(&folder, &app, &keyboard);
            // The keyboard did not send its change yet, so it keeps it.
            assert!(!blocks(&keyboard, "天氣"));
        }
        send(&keyboard, &app);
        // A copy of the lost file has no effect on the changes.
        change(&keyboard, "你好", false, Side::Keyboard);
        all(|| take(&old, &keyboard)).unwrap();
        assert!(!blocks(&keyboard, "你好"));
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        for path in [&app, &keyboard] {
            assert_eq!(["天氣", "別的", "公園", "你好"].map(|word| blocks(path, word)), [true, true, true, false], "{path}");
        }
    }
}

/// The keyboard has a waiting removal, and a later addition in the app replaced it. The new file must not get this removal.
#[test]
fn a_new_file_gets_no_replaced_change() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    change(&keyboard, "天氣", true, Side::Keyboard);
    change(&keyboard, "別的", true, Side::Keyboard);
    change(&app, "天氣", false, Side::App);
    bring(&folder, &app, &keyboard);
    std::fs::remove_file(&app).unwrap();
    file(&folder, "app.db");
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    for path in [&app, &keyboard] {
        assert_eq!((blocks(path, "天氣"), blocks(path, "別的")), (false, true), "{path}");
    }
}

/// The app lost its file after a reset. Its last copy has a larger generation than the new file. The copy is no restore.
#[test]
fn the_copy_of_a_lost_file_is_no_restore() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    reset(&app).unwrap();
    bring(&folder, &app, &keyboard);
    learn(&keyboard, &["新詞"]);
    change(&keyboard, "移除", true, Side::Keyboard);
    send(&keyboard, &app);
    let old = folder.path("old.db");
    std::fs::copy(&app, &old).unwrap();
    std::fs::remove_file(&app).unwrap();
    file(&folder, "app.db");
    send(&keyboard, &app);
    learn(&keyboard, &["新詞"]);
    change(&keyboard, "移除", false, Side::Keyboard);
    send(&keyboard, &app);
    let before = state(&keyboard);
    all(|| take(&old, &keyboard)).unwrap();
    assert_eq!((state(&keyboard), uses(&keyboard, "新詞"), blocks(&keyboard, "移除")), (before, 2, false));
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    assert_eq!(state(&keyboard), state(&app));
    // A new keyboard gets the words of this copy.
    let other = file(&folder, "other.db");
    all(|| take(&old, &other)).unwrap();
    assert_eq!(uses(&other, "新詞"), 1);
}

/// A restored file keeps the changes of the user with their revisions. A change in the keyboard after the restore is later.
#[test]
fn a_change_after_a_restore_is_later_than_the_backup() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    change(&app, "天氣", true, Side::App);
    let backup = folder.path("backup.db");
    std::fs::copy(&app, &backup).unwrap();
    send(&keyboard, &app);
    restored(&backup, &app).unwrap();
    std::fs::copy(&backup, &app).unwrap();
    bring(&folder, &app, &keyboard);
    change(&keyboard, "天氣", false, Side::Keyboard);
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    assert_eq!((blocks(&app, "天氣"), blocks(&keyboard, "天氣")), (false, false));
}

/// A keyboard without Full Access reads the copies of the app and never makes a transfer. The app had a reset, and then it got a
/// new file with the generation 0 and other words. This keyboard has the uses 天氣 3, 新詞 2, and two changes of the user.
fn no_full_access(folder: &Fixture) -> [String; 2] {
    let (keyboard, app) = (file(folder, "keyboard.db"), file(folder, "app.db"));
    // The generation of a reset comes from the clock. Here, all resets would be in the same second.
    TIME.set(Some(1000));
    learn(&keyboard, &["舊詞"]);
    reset(&app).unwrap();
    learn(&app, &["天氣"]);
    change(&app, "公園", true, Side::App);
    bring(folder, &app, &keyboard);
    reset(&app).unwrap();
    // The app has a use of its own. The keyboard gets it with the copy.
    sql(&app, "INSERT INTO ngram(context,word,userscore) VALUES('','天氣',1) ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore");
    change(&app, "公園", true, Side::App);
    bring(folder, &app, &keyboard);
    learn(&keyboard, &["天氣", "新詞", "天氣", "新詞"]);
    change(&keyboard, "移除", true, Side::Keyboard);
    change(&keyboard, "加入", false, Side::Keyboard);
    assert_eq!((uses(&keyboard, "天氣"), uses(&keyboard, "舊詞"), blocks(&keyboard, "公園")), (3, 0, true));
    std::fs::remove_file(&app).unwrap();
    file(folder, "app.db");
    sql(&app, "INSERT INTO ngram(context,word,userscore) VALUES('','天氣',1),('','後來',2) ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore");
    change(&app, "別的", true, Side::App);
    // The copies of the new file look like old ones, so the keyboard keeps its words.
    let before = state(&keyboard);
    bring(folder, &app, &keyboard);
    assert_eq!(state(&keyboard), before);
    [keyboard, app]
}

#[test]
fn a_reset_or_a_restore_reaches_a_keyboard_without_full_access() {
    for restore in [false, true] {
        let folder = Fixture::new();
        let [keyboard, app] = no_full_access(&folder);
        TIME.set(Some(2000));
        if restore {
            let backup = folder.path("backup.db");
            std::fs::copy(&app, &backup).unwrap();
            sql(&app, "INSERT INTO ngram(context,word,userscore) VALUES('','晚的',1)");
            restored(&backup, &app).unwrap();
            std::fs::copy(&backup, &app).unwrap();
        } else {
            reset(&app).unwrap();
        }
        bring(&folder, &app, &keyboard);
        assert_eq!(state(&keyboard), state(&app));
        assert_eq!((uses(&keyboard, "新詞"), uses(&keyboard, "後來"), blocks(&keyboard, "別的")), (0, if restore { 2 } else { 0 }, restore));
        // The next copies arrive too, and the words that the user learns now stay.
        learn(&keyboard, &["天氣"]);
        change(&app, "明天", true, Side::App);
        bring(&folder, &app, &keyboard);
        assert_eq!((blocks(&keyboard, "明天"), uses(&keyboard, "天氣")), (true, if restore { 2 } else { 1 }));
    }
}

#[test]
fn full_access_brings_all_words_to_a_new_file() {
    let work = |files: &[String]| {
        send(&files[0], &files[1]);
        let copy = format!("{}.copy", files[1]);
        std::fs::copy(&files[1], &copy).map_err(|_| 10)?;
        all(|| take(&copy, &files[0]))
    };
    let folder = Fixture::new();
    let files = no_full_access(&folder);
    work(&files).unwrap();
    for path in &files {
        // The new file has one use of 天氣, and the keyboard has three. The larger number counts, together with the waiting uses.
        assert_eq!(["天氣", "新詞", "後來"].map(|word| uses(path, word)), [3, 2, 2], "{path}");
        assert_eq!(["移除", "公園", "別的", "加入"].map(|word| blocks(path, word)), [true, true, true, false], "{path}");
    }
    assert_eq!(state(&files[0]), state(&files[1]));
    // Nothing comes a second time, and the exchange goes on.
    work(&files).unwrap();
    assert_eq!(uses(&files[1], "天氣"), 3);
    learn(&files[0], &["天氣"]);
    change(&files[1], "明天", true, Side::App);
    work(&files).unwrap();
    assert_eq!((uses(&files[1], "天氣"), blocks(&files[0], "明天"), state(&files[0])), (4, true, state(&files[1])));
}

/// The app has an older state of the same file. The keyboard saw later changes there, and these are gone.
#[test]
fn the_revision_of_the_keyboard_follows_an_older_app() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    change(&app, "公園", true, Side::App);
    send(&keyboard, &app);
    let old = folder.path("old.db");
    std::fs::copy(&app, &old).unwrap();
    for _ in 0..5 {
        change(&app, "公園", true, Side::App);
    }
    bring(&folder, &app, &keyboard);
    std::fs::copy(&old, &app).unwrap();
    change(&keyboard, "天氣", false, Side::Keyboard);
    send(&keyboard, &app);
    change(&keyboard, "天氣", false, Side::Keyboard);
    change(&app, "天氣", true, Side::App);
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    assert_eq!((blocks(&app, "天氣"), blocks(&keyboard, "天氣")), (true, true));
}

/// The app has a new file, and the user resets it at once. This reset must not have the number of an earlier one.
#[test]
fn a_reset_of_a_new_file_is_a_new_generation() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    TIME.set(Some(1000));
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    reset(&app).unwrap();
    bring(&folder, &app, &keyboard);
    learn(&keyboard, &["新詞"]);
    send(&keyboard, &app);
    std::fs::remove_file(&app).unwrap();
    file(&folder, "app.db");
    reset(&app).unwrap();
    TIME.set(None);
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    send(&keyboard, &app);
    assert_eq!((state(&app).len(), state(&keyboard).len()), (0, 0));
}

/// Finding 6: the user removes a phrase while the keyboard takes a copy. The copy has an earlier change of the phrase.
#[test]
fn a_decision_during_a_take_is_later_than_the_copy() {
    for after_reset in [true, false] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        if after_reset {
            reset(&app).unwrap();
        }
        let many = (0..PART).map(|i| format!("('','{}',1)", word(i))).collect::<Vec<_>>().join(",");
        sql(&app, &format!("INSERT INTO ngram(context,word,userscore) VALUES{many}"));
        change(&app, "天氣", false, Side::App);
        let copy = folder.path("copy.db");
        std::fs::copy(&app, &copy).unwrap();
        assert_eq!(take(&copy, &keyboard), Ok(true));
        change(&keyboard, "天氣", true, Side::Keyboard);
        all(|| take(&copy, &keyboard)).unwrap();
        send(&keyboard, &app);
        assert_eq!((blocks(&keyboard, "天氣"), blocks(&app, "天氣")), (true, true));
    }
}

/// The user empties the list of the pairs. A stop at each step loses no later use, and no earlier use comes back.
#[test]
fn a_stop_while_the_keyboard_follows_an_empty_list() {
    let pair = |path: &str, word: &str| {
        let generation = common::generation(&mut open_file(path)).unwrap();
        apply(path, &[Use { context: wide("天"), word: wide(word), generation, known: true, ..Use::default() }], true, Switches::ON).unwrap();
    };
    let prepare = |folder: &Fixture| {
        let (keyboard, app) = (file(folder, "keyboard.db"), file(folder, "app.db"));
        pair(&keyboard, "下");
        learn(&keyboard, &["天氣"]);
        send(&keyboard, &app);
        pair(&keyboard, "氣");
        learn(&keyboard, &["天氣"]);
        clear_pairs(&app, Side::App, -1).unwrap();
        let copy = folder.path("copy.db");
        std::fs::copy(&app, &copy).unwrap();
        all(|| take(&copy, &keyboard)).unwrap();
        // After the keyboard follows, the same pair counts from one.
        pair(&keyboard, "下");
        vec![keyboard, app, copy]
    };
    let work = |_: &Fixture, files: &[String]| {
        all(|| transfer(&files[0], &files[1]))?;
        std::fs::copy(&files[1], &files[2]).unwrap();
        all(|| take(&files[2], &files[0]))
    };
    let names = stop_everywhere(prepare, work);
    assert!(names.contains(&"receive".into()) && names.contains(&"take".into()), "{names:?}");
    let folder = Fixture::new();
    let files = prepare(&folder);
    work(&folder, &files).unwrap();
    for path in &files[..2] {
        assert_eq!(state(path), ["|天氣|2|~", "天|下|1|~"], "{path}");
    }
}

/// One use of a pair in the keyboard (`waiting`) or in the app
fn pair(path: &str, first: &str, word: &str, waiting: bool) {
    let generation = common::generation(&mut open_file(path)).unwrap();
    let one = Use { context: wide(first), word: wide(word), generation, known: true, ..Use::default() };
    apply(path, &[one], waiting, Switches::ON).unwrap();
}

/// The keyboard followed an empty list. Then the app has an older state of its file, for example on a restored phone without
/// lime_learning_restored. The pairs of the app still come to the keyboard.
#[test]
fn an_older_file_of_the_app_still_gives_its_pairs() {
    for emptied_before in [true, false] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        learn(&keyboard, &["天氣"]);
        send(&keyboard, &app);
        if emptied_before {
            clear_pairs(&app, Side::App, -1).unwrap();
            bring(&folder, &app, &keyboard);
        }
        (0..3).for_each(|_| pair(&app, "天", "下", false));
        let old = folder.path("old.db");
        std::fs::copy(&app, &old).unwrap();
        clear_pairs(&app, Side::App, -1).unwrap();
        bring(&folder, &app, &keyboard);
        assert_eq!(state(&keyboard), ["|天氣|1|~"]);
        // The keyboard learns a pair after it.
        pair(&keyboard, "地", "方", true);
        std::fs::copy(&old, &app).unwrap();
        pair(&app, "後", "來", false);
        for _ in 0..2 {
            send(&keyboard, &app);
            bring(&folder, &app, &keyboard);
            assert_eq!(state(&keyboard), ["|天氣|1|~", "地|方|1|~", "天|下|3|~", "後|來|1|~"], "{emptied_before}");
            assert_eq!(state(&app), state(&keyboard));
        }
        // The next empty list works as before.
        clear_pairs(&app, Side::App, -1).unwrap();
        bring(&folder, &app, &keyboard);
        send(&keyboard, &app);
        assert_eq!((state(&keyboard), state(&app)), (vec!["|天氣|1|~".to_string()], vec!["|天氣|1|~".to_string()]));
    }
}

/// A file of the app has no name before its first exchange. A copy from that time is older than the empty list.
#[test]
fn a_copy_without_a_name_brings_no_pair_back() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    (0..3).for_each(|_| pair(&app, "天", "下", false));
    bring(&folder, &app, &keyboard);
    let old = folder.path("old.db");
    std::fs::copy(&app, &old).unwrap();
    clear_pairs(&app, Side::App, -1).unwrap();
    bring(&folder, &app, &keyboard);
    assert!(state(&keyboard).is_empty());
    for _ in 0..2 {
        all(|| take(&old, &keyboard)).unwrap();
        assert!(state(&keyboard).is_empty(), "{:?}", state(&keyboard));
        send(&keyboard, &app);
        assert!(state(&app).is_empty());
    }
    // The next pair of the app comes.
    pair(&app, "天", "下", false);
    bring(&folder, &app, &keyboard);
    assert_eq!(state(&keyboard), ["天|下|1|~"]);
}

/// Finding 7: a restored phone has an older file of the app than of the keyboard.
#[test]
fn an_older_file_of_the_app_gets_the_missing_uses() {
    let prepare = |folder: &Fixture| {
        let (keyboard, app) = (file(folder, "keyboard.db"), file(folder, "app.db"));
        process("one");
        learn(&keyboard, &["天氣", "天氣", "天氣"]);
        send(&keyboard, &app);
        let old = folder.path("old.db");
        std::fs::copy(&app, &old).unwrap();
        learn(&keyboard, &["天氣", "天氣", "天氣", "天氣", "新詞"]);
        send(&keyboard, &app);
        std::fs::copy(&old, &app).unwrap();
        process("two");
        learn(&keyboard, &["天氣"]);
        vec![keyboard, app]
    };
    let names = stop_everywhere(prepare, |_, files| all(|| transfer(&files[0], &files[1])));
    assert!(names.contains(&"forgotten".into()) && names.contains(&"again".into()), "{names:?}");
    let folder = Fixture::new();
    let files = prepare(&folder);
    send(&files[0], &files[1]);
    assert_eq!((uses(&files[1], "天氣"), uses(&files[1], "新詞")), (8, 1));
}

/// Finding 8: the join read all earlier entries of the same phrase for each entry. This took seconds for one phrase.
#[test]
fn a_join_of_one_phrase_is_fast() {
    let folder = Fixture::new();
    let keyboard = file(&folder, "keyboard.db");
    learn(&keyboard, &["天氣"]);
    let name = random();
    sql(&keyboard, &format!("WITH RECURSIVE n(i) AS (SELECT 2 UNION ALL SELECT i+1 FROM n WHERE i<{LONGEST_LIST})
        INSERT INTO learn_waiting SELECT i,'{name}',1,'','天氣',1,0,-1 FROM n"));
    sql(&keyboard, &format!("UPDATE lime_core SET value={LONGEST_LIST} WHERE key='learning_counter'"));
    let start = Instant::now();
    learn(&keyboard, &["天氣"]);
    let time = start.elapsed().as_secs_f64();
    assert_eq!(read(&open_file(&keyboard), "SELECT kind,uses FROM learn_waiting"), [format!("1|{}", LONGEST_LIST + 1)]);
    // The old query needed about 4 seconds in a release build.
    assert!(time < 1.0, "{time}");
}

/// Finding 9: after a reset, the file of the keyboard has no text of the user, also not in its free pages.
#[test]
fn the_keyboard_keeps_no_text_after_a_reset() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    let words: Vec<_> = (0..300).map(word).collect();
    learn(&keyboard, &words.iter().map(String::as_str).collect::<Vec<_>>());
    change(&keyboard, &words[0], true, Side::Keyboard);
    send(&keyboard, &app);
    reset(&app).unwrap();
    bring(&folder, &app, &keyboard);
    for path in [&keyboard, &app] {
        let bytes = std::fs::read(path).unwrap();
        let left = words.iter().filter(|word| bytes.windows(6).any(|part| part == word.as_bytes())).count();
        assert_eq!((left, state(path).len()), (0, 0), "{path}");
    }
}

/// A backup of DIME or of another phone with one decision about 天氣
fn backup_with(folder: &Fixture, mark: i32, time: i32) -> String {
    let path = file(folder, &format!("backup{mark}{time}.db"));
    sql(&path, &format!("INSERT INTO ngram(context,word,customorder) VALUES('@#d/a #d/b','天氣',{mark})"));
    sql(&path, "CREATE TABLE phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)");
    sql(&path, &format!("INSERT INTO phrase_time VALUES('天氣',{time})"));
    path
}

fn merge_backup(path: &str, backup: &str) {
    let mut db = open_file(path);
    attach(&db, "pack", backup).unwrap();
    db.write(|db| crate::merge::merge_model(db, "pack").map(drop)).unwrap();
}

fn time_of(path: &str, word: &str) -> i32 {
    let known = exists(&open_file(path), "main", phrases::TIMES).unwrap();
    if known { number(path, &format!("SELECT coalesce((SELECT time FROM phrase_time WHERE word='{word}'),0)")) } else { 0 }
}

/// The app loses its file. The keyboard gives the new file its decisions with their times.
#[test]
fn a_new_file_of_the_app_gets_the_times_from_the_keyboard() {
    for change_in_app in [true, false] {
        // The backup comes before or after the first transfer to the new file, or the keyboard takes a copy first.
        for order in 0..3 {
            let folder = Fixture::new();
            let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
            let older = backup_with(&folder, -1, 500);
            TIME.set(Some(1000));
            if change_in_app { change(&app, "天氣", true, Side::App) } else { change(&keyboard, "天氣", true, Side::Keyboard) }
            send(&keyboard, &app);
            bring(&folder, &app, &keyboard);
            let time = time_of(&app, "天氣");
            assert_eq!((time, time_of(&keyboard, "天氣")), (1000, 1000));
            std::fs::remove_file(&app).unwrap();
            file(&folder, "app.db");
            if order > 0 {
                merge_backup(&app, &older);
            }
            if order == 2 {
                sql(&app, "CREATE TABLE lime_core(key TEXT PRIMARY KEY, value TEXT)");
                sql(&app, "INSERT INTO lime_core VALUES('learning_name','new')");
                bring(&folder, &app, &keyboard);
            }
            send(&keyboard, &app);
            merge_backup(&app, &older);
            bring(&folder, &app, &keyboard);
            TIME.set(None);
            assert_eq!((blocks(&app, "天氣"), blocks(&keyboard, "天氣")), (true, true), "{change_in_app} {order}");
            assert_eq!((time_of(&app, "天氣"), time_of(&keyboard, "天氣")), (time, time));
        }
    }
}

/// A phrase can have the keys of two tables. A new file of the app gets both marks.
#[test]
fn a_new_file_of_the_app_gets_all_keys_of_a_phrase() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    let marks = |path: &str| read(&open_file(path), "SELECT context FROM ngram WHERE word='你好' AND customorder=-1 ORDER BY context");
    send(&keyboard, &app);
    for keys in ["@su3 cl3", "@xz yz"] {
        let change = Change { context: &wide(keys), word: &wide("你好"), block: false, count_use: false, side: Side::Keyboard, generation: -1 };
        change.write(&mut open_file(&keyboard)).unwrap();
    }
    send(&keyboard, &app);
    assert_eq!(marks(&app), ["@su3 cl3", "@xz yz"]);
    std::fs::remove_file(&app).unwrap();
    file(&folder, "app.db");
    send(&keyboard, &app);
    assert_eq!(marks(&app), ["@su3 cl3", "@xz yz"]);
    bring(&folder, &app, &keyboard);
    assert_eq!(marks(&keyboard), ["@su3 cl3", "@xz yz"]);
}

/// The app removed a phrase, and the keyboard added it later. Then an older file of the app comes back. The later decision wins,
/// if both times are known.
#[test]
fn an_older_file_of_the_app_does_not_undo_a_later_decision() {
    for (app_time, keyboard_time, blocked) in [(1000, 2000, false), (2000, 1000, true), (0, 2000, true), (1000, 0, true)] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        send(&keyboard, &app);
        TIME.set(Some(app_time.max(1)));
        change(&app, "天氣", true, Side::App);
        if app_time == 0 {
            sql(&app, "DELETE FROM phrase_time");
        }
        bring(&folder, &app, &keyboard);
        let old = folder.path("old.db");
        std::fs::copy(&app, &old).unwrap();
        change(&keyboard, "天氣", false, Side::Keyboard);
        send(&keyboard, &app);
        assert!(!blocks(&app, "天氣"));
        // The keyboard keeps a later time than the one that it had. So write the time of the case.
        sql(&keyboard, "DELETE FROM phrase_time");
        if keyboard_time > 0 {
            sql(&keyboard, &format!("INSERT INTO phrase_time VALUES('天氣',{keyboard_time})"));
        }
        std::fs::copy(&old, &app).unwrap();
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        TIME.set(None);
        assert_eq!([&app, &keyboard].map(|path| blocks(path, "天氣")), [blocked; 2], "{app_time} {keyboard_time}");
    }
}

/// The app takes a change of the keyboard late. The change has the time of the user, so a later decision in DIME wins.
#[test]
fn a_change_of_the_keyboard_keeps_its_own_time() {
    for merge_first in [true, false] {
        for (time, wanted) in [(500, true), (1500, false)] {
            let folder = Fixture::new();
            let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
            let backup = backup_with(&folder, -1, time);
            send(&keyboard, &app);
            TIME.set(Some(1000));
            change(&keyboard, "天氣", true, Side::Keyboard);
            TIME.set(Some(2000));
            if merge_first {
                merge_backup(&app, &backup);
            }
            send(&keyboard, &app);
            merge_backup(&app, &backup);
            bring(&folder, &app, &keyboard);
            TIME.set(None);
            assert_eq!((blocks(&app, "天氣"), blocks(&keyboard, "天氣")), (wanted, wanted), "{merge_first} {time}");
            assert_eq!([&app, &keyboard].map(|path| time_of(path, "天氣")), [time.max(1000); 2]);
        }
    }
}

/// A keyboard of version 0.6.0 has marks and waiting entries without a time.
#[test]
fn a_waiting_change_without_a_time_gets_no_time() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    change(&keyboard, "天氣", true, Side::Keyboard);
    sql(&keyboard, "DROP TABLE IF EXISTS phrase_time");
    send(&keyboard, &app);
    assert!(blocks(&app, "天氣"));
    assert_eq!(time_of(&app, "天氣"), 0);
    // The app has a time that the keyboard of version 0.6.0 does not have. The next copy brings it.
    change(&app, "明天", true, Side::App);
    bring(&folder, &app, &keyboard);
    sql(&keyboard, "DROP TABLE IF EXISTS phrase_time");
    learn(&app, &["你好"]);
    bring(&folder, &app, &keyboard);
    assert!(time_of(&app, "明天") > 0);
    assert_eq!(time_of(&keyboard, "明天"), time_of(&app, "明天"));
}

/// The time of a backup is in the future, because the clock of its computer was wrong. A later decision of the user wins
/// against the same backup, now and after this time.
#[test]
fn a_time_in_the_future_wins_one_time_only() {
    for side in [Side::One, Side::App, Side::Keyboard] {
        let folder = Fixture::new();
        let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
        let backup = backup_with(&folder, -1, 5000);
        TIME.set(Some(1000));
        change(&app, "天氣", true, side_of_app(side));
        merge_backup(&app, &backup);
        assert!(!blocks(&app, "天氣"));
        bring(&folder, &app, &keyboard);
        if side == Side::Keyboard {
            change(&keyboard, "天氣", true, side);
            send(&keyboard, &app);
        } else {
            change(&app, "天氣", true, side);
        }
        for now in [2000, 6000] {
            TIME.set(Some(now));
            merge_backup(&app, &backup);
            assert!(blocks(&app, "天氣"), "{side:?} {now}");
        }
        TIME.set(None);
    }
}

/// The backup and the next decision have the same second. The backup does not undo this decision.
#[test]
fn a_backup_of_the_same_second_does_not_undo_a_decision() {
    for block in [true, false] {
        let folder = Fixture::new();
        let app = file(&folder, "app.db");
        let decide = |block: bool| {
            TIME.set(Some(1000));
            change(&app, "天氣", block, Side::App);
            TIME.set(None);
        };
        decide(!block);
        let backup = folder.path("backup.db");
        std::fs::copy(&app, &backup).unwrap();
        decide(block);
        assert_eq!(time_of(&app, "天氣"), 1001);
        merge_backup(&app, &backup);
        assert_eq!(blocks(&app, "天氣"), block);
        // The newer file wins on the other side too.
        merge_backup(&backup, &app);
        assert_eq!(blocks(&backup, "天氣"), block);
    }
}

fn side_of_app(side: Side) -> Side {
    if side == Side::One { Side::One } else { Side::App }
}

/// Only the file of the app goes into a backup, but the file of the keyboard has the times too. They must survive a new file
/// of the app.
#[test]
fn both_files_keep_the_time_of_a_decision() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    let times = |path: &str| read(&open_file(path), "SELECT word,time>0 FROM phrase_time ORDER BY word");
    change(&keyboard, "天氣", true, Side::Keyboard);
    send(&keyboard, &app);
    change(&app, "明天", false, Side::App);
    bring(&folder, &app, &keyboard);
    assert_eq!([times(&app), times(&keyboard)], [["天氣|1", "明天|1"], ["天氣|1", "明天|1"]]);
    assert!(blocks(&keyboard, "天氣") && blocks(&app, "天氣"));
    // A restored copy keeps the times, and a reset removes them.
    let copy = folder.path("backup.db");
    std::fs::copy(&app, &copy).unwrap();
    restored(&copy, &app).unwrap();
    assert_eq!(number(&copy, "SELECT count(*) FROM phrase_time"), 2);
    reset(&app).unwrap();
    bring(&folder, &app, &keyboard);
    assert_eq!((times(&app).len(), times(&keyboard).len()), (0, 0));
}

/// 10,000 rows of the app. The parts are small, so each write is short.
#[test]
fn ten_thousand_rows_come_in_small_parts() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    let many = (0..10_000).map(|i| format!("('','{}',{})", word(i), i % 7 + 1)).collect::<Vec<_>>().join(",");
    sql(&app, &format!("INSERT INTO ngram(context,word,userscore) VALUES{many}"));
    learn(&keyboard, &["天氣"]);
    let copy = folder.path("copy.db");
    std::fs::copy(&app, &copy).unwrap();
    let (mut parts, mut longest) = (0, 0.0_f64);
    loop {
        let start = Instant::now();
        let more = take(&copy, &keyboard).unwrap();
        longest = longest.max(start.elapsed().as_secs_f64());
        parts += 1;
        if !more {
            break;
        }
    }
    assert_eq!((parts, number(&keyboard, "SELECT count(*) FROM ngram WHERE userscore<>0")), (10_000 / PART + 1, 10_001));
    println!("{parts} parts, the longest one {:.1} ms", longest * 1000.0);
}

/// A restored phone has a file of the app from before a reset, and a file of the keyboard from after it. The older file has a
/// smaller generation, and it knows the keyboard already.
#[test]
fn an_older_file_from_before_a_reset_gets_all_rows() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    let old = folder.path("old.db");
    std::fs::copy(&app, &old).unwrap();
    reset(&app).unwrap();
    bring(&folder, &app, &keyboard);
    learn(&keyboard, &["天氣"]);
    change(&keyboard, "移除", true, Side::Keyboard);
    send(&keyboard, &app);
    std::fs::copy(&old, &app).unwrap();
    send(&keyboard, &app);
    assert_eq!((uses(&app, "天氣"), blocks(&app, "移除")), (1, true));
}

/// The app has a new file, and then the first file comes back. Its copies must count again.
#[test]
fn the_lost_file_can_come_back() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    reset(&app).unwrap();
    bring(&folder, &app, &keyboard);
    learn(&keyboard, &["天氣"]);
    send(&keyboard, &app);
    let first = folder.path("first.db");
    std::fs::copy(&app, &first).unwrap();
    std::fs::remove_file(&app).unwrap();
    file(&folder, "app.db");
    send(&keyboard, &app);
    std::fs::copy(&first, &app).unwrap();
    for _ in 0..2 {
        send(&keyboard, &app);
        bring(&folder, &app, &keyboard);
        learn(&keyboard, &["新詞"]);
    }
    send(&keyboard, &app);
    assert!(uses(&app, "新詞") > 0);
}

/// Two decisions in one second. The later one wins in the app, and with equal times of two devices the removal wins on both.
#[test]
fn decisions_in_one_second_end_equal() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    send(&keyboard, &app);
    for list in [&[true, false][..], &[false, true, false], &[true, false, true]] {
        for sent in [true, false] {
            for &block in list {
                // Each decision has this second in the clock.
                TIME.set(Some(2000));
                change(&keyboard, "天氣", block, Side::Keyboard);
                if sent {
                    send(&keyboard, &app);
                }
            }
            send(&keyboard, &app);
            bring(&folder, &app, &keyboard);
            let last = *list.last().unwrap();
            assert_eq!([&app, &keyboard].map(|path| blocks(path, "天氣")), [last; 2], "{list:?} {sent}");
            assert_eq!(time_of(&app, "天氣"), time_of(&keyboard, "天氣"));
        }
    }
    TIME.set(None);
    for (own, other) in [(-1, -2), (-2, -1)] {
        let (path, backup) = (backup_with(&folder, own, 7000 + own), backup_with(&folder, other, 7000 + own));
        merge_backup(&path, &backup);
        assert!(blocks(&path, "天氣"), "{own}");
    }
}

/// The app was reset. The old scores in the tables of the keyboard do not come back.
#[test]
fn a_reset_of_the_app_counts_for_the_tables_of_the_keyboard() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    sql(&keyboard, "CREATE TABLE cj(_id INTEGER PRIMARY KEY, code TEXT, word TEXT, score INTEGER, basescore INTEGER)");
    sql(&keyboard, "INSERT INTO cj(code,word,score) VALUES('a','舊詞',900)");
    crate::converter::convert(&mut open_file(&keyboard)).unwrap();
    bring(&folder, &app, &keyboard);
    send(&keyboard, &app);
    reset(&app).unwrap();
    bring(&folder, &app, &keyboard);
    assert_eq!(uses(&keyboard, "舊詞"), 0);
    sql(&keyboard, "UPDATE cj SET score=901");
    crate::converter::update(&mut open_file(&keyboard)).unwrap();
    assert_eq!(uses(&keyboard, "舊詞"), 1);
}

/// The owner decided that the number of pairs has no limit. Many pairs with one use, rows with keys, and new pairs: nothing is lost,
/// also not in the exchange.
#[test]
fn no_pair_leaves_a_full_file() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    let db = open_file(&keyboard);
    let numbers = "WITH RECURSIVE c(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM c WHERE n+1<";
    run(&db, &format!("INSERT INTO ngram(context,word,userscore) {numbers}25000) SELECT char(20000+n%5000)||'一',char(26000+n),1 FROM c")).unwrap();
    run(&db, &format!("INSERT INTO ngram(context,word,userscore) {numbers}300) SELECT char(20000+n)||'一','@#e/k'||n||':丙',1 FROM c")).unwrap();
    drop(db);
    let generation = common::generation(&mut open_file(&keyboard)).unwrap();
    let second = |n: u32| wide(char::from_u32(0x4e00 + n).unwrap());
    for part in 0..6 {
        let uses: Vec<_> = (0..200)
            .map(|n| Use { context: wide("新的"), word: second(part * 200 + n), generation, known: true, ..Use::default() })
            .collect();
        apply(&keyboard, &uses, true, Switches::ON).unwrap();
    }
    let pairs = "SELECT count(*),sum(userscore) FROM ngram WHERE context>='一' AND userscore>0 AND basescore IS NULL";
    assert_eq!(read(&open_file(&keyboard), pairs), ["26500|26500"]);
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    for path in [&keyboard, &app] {
        assert_eq!(read(&open_file(path), pairs), ["26500|26500"], "{path}");
    }
}
