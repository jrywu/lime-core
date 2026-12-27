//! The cases that the review of version 0.8.6 found: a file that cannot be read, a run that the app forgot, a rejection, two decisions
//! that did not see each other, many decisions about pairs, two copies with equal size and time, and the places after a reset.
use super::*;

/// The user picked `word`, although `rejected` was the first result.
fn pick_other(path: &str, word: &str, rejected: &str) {
    let generation = common::generation(&mut open_file(path)).unwrap();
    let one = Use { word: wide(word), generation, known: true, rejected: Some(wide(rejected)), ..Use::default() };
    assert_eq!(apply(path, &[one], true, Switches::ON), Ok(true));
}

fn two(folder: &Fixture) -> [String; 2] {
    let files = [file(folder, "keyboard.db"), file(folder, "app.db")];
    send(&files[0], &files[1]);
    files
}

fn both(files: &[String; 2], word: &str) -> [i32; 2] {
    [uses(&files[0], word), uses(&files[1], word)]
}

/// A restore needs the generation of the live file. A file that does not open is no missing file.
#[test]
fn a_restore_over_a_file_that_nobody_can_read() {
    let folder = Fixture::new();
    let (live, backup) = (file(&folder, "live.db"), file(&folder, "backup.db"));
    let far = common::LAST_TIME + 5;
    sql(&live, &format!("INSERT OR REPLACE INTO metadata VALUES('generation','{far}')"));
    let before = std::fs::read(&backup).unwrap();
    let other = open_file(&live);
    run(&other, "BEGIN EXCLUSIVE").unwrap();
    assert_eq!(restored(&backup, &live), Err(BUSY));
    run(&other, "ROLLBACK").unwrap();
    // A folder is no file.
    assert!(restored(&backup, &folder.path("")).is_err());
    assert_eq!(std::fs::read(&backup).unwrap(), before);
    restored(&backup, &live).unwrap();
    assert_eq!(common::generation(&mut open_file(&backup)), Ok(far + 1));
    // A damaged file has no generation, and a restore is the way to repair it. The clock gives the number.
    std::fs::write(&live, [7; 8192]).unwrap();
    for (name, live) in [("one.db", live), ("two.db", folder.path("missing.db"))] {
        let copy = file(&folder, name);
        restored(&copy, &live).unwrap();
        assert!(common::generation(&mut open_file(&copy)).unwrap() > 200_000_000, "{name}");
    }
}

/// A second state with the same generation would let old entries count.
#[test]
fn the_last_generation_is_an_error() {
    let folder = Fixture::new();
    let (live, backup) = (file(&folder, "live.db"), file(&folder, "backup.db"));
    sql(&live, &format!("INSERT OR REPLACE INTO metadata VALUES('generation','{}')", i32::MAX));
    learn(&live, &["天氣"]);
    let before = [&live, &backup].map(|path| std::fs::read(path).unwrap());
    assert_eq!(reset(&live), Err(TOO_LARGE));
    assert_eq!(restored(&backup, &live), Err(TOO_LARGE));
    assert_eq!([&live, &backup].map(|path| std::fs::read(path).unwrap()), before);
}

/// The app has an entry, but the keyboard stopped before it removed it. Then the app forgets the run. A use that counts two times is
/// worse than a lost use.
#[test]
fn an_entry_of_a_forgotten_run_counts_one_time() {
    let folder = Fixture::new();
    let files = two(&folder);
    process("old");
    learn(&files[0], &["天氣"]);
    let stop = |name: &str| if name == "received" { Err(STOP) } else { Ok(()) };
    assert_eq!(hooked(stop, || all(|| transfer(&files[0], &files[1]))), Err(STOP));
    LIMITS.set(Some((PART, LONGEST_LIST, 1)));
    let third = file(&folder, "third.db");
    process("third");
    learn(&third, &["天氣"]);
    send(&third, &files[1]);
    assert_eq!(number(&files[1], "SELECT count(*) FROM learn_taken WHERE run LIKE 'old%'"), 0);
    assert_eq!(uses(&files[1], "天氣"), 2);
    send(&files[0], &files[1]);
    assert_eq!(uses(&files[1], "天氣"), 2);
    // The next run of the same file has a later time, also if the clock went back.
    process("new");
    TIME.set(Some(1));
    learn(&files[0], &["天氣"]);
    send(&files[0], &files[1]);
    assert_eq!(uses(&files[1], "天氣"), 3);
    LIMITS.set(None);
}

/// The process of a keyboard can live long. After its receipt expired, a new use counts, and an old entry that still waits does not
/// count two times.
#[test]
fn a_new_use_of_a_process_that_lives_long_counts() {
    // The other runs come from the same keyboard file, or from another one.
    for same_file in [true, false] {
        for stopped in [false, true] {
            let folder = Fixture::new();
            let files = two(&folder);
            LIMITS.set(Some((PART, LONGEST_LIST, 1)));
            process("long");
            learn(&files[0], &["天氣"]);
            let stop = |name: &str| if name == "received" { Err(STOP) } else { Ok(()) };
            if stopped {
                assert_eq!(hooked(stop, || all(|| transfer(&files[0], &files[1]))), Err(STOP));
            } else {
                send(&files[0], &files[1]);
            }
            let other = if same_file { files[0].clone() } else { file(&folder, "other.db") };
            for name in ["second", "third"] {
                process(name);
                learn(&other, &["天氣"]);
                send(&other, &files[1]);
            }
            assert_eq!(number(&files[1], "SELECT count(*) FROM learn_taken WHERE run LIKE 'long%'"), 0);
            process("long");
            learn(&files[0], &["天氣", "新詞"]);
            send(&files[0], &files[1]);
            assert_eq!((uses(&files[1], "天氣"), uses(&files[1], "新詞")), (4, 1), "{same_file} {stopped}");
            LIMITS.set(None);
        }
    }
}

/// One correction halves the count in both files one time, also after a stop at each step.
#[test]
fn a_rejection_reaches_the_app_one_time() {
    let prepare = |folder: &Fixture| {
        let files = two(folder);
        learn(&files[0], &["天氣"; 9]);
        send(&files[0], &files[1]);
        // Uses before and after the rejection wait with it.
        learn(&files[0], &["天氣"; 3]);
        pick_other(&files[0], "你好", "天氣");
        learn(&files[0], &["天氣"]);
        files.to_vec()
    };
    let work = |folder: &Fixture, files: &[String]| {
        all(|| transfer(&files[0], &files[1]))?;
        let copy = folder.path("copy.db");
        std::fs::copy(&files[1], &copy).unwrap();
        all(|| take(&copy, &files[0]))
    };
    let names = stop_everywhere(prepare, work);
    assert!(names.contains(&"received".into()) && names.contains(&"take".into()), "{names:?}");
    let folder = Fixture::new();
    let files: [String; 2] = prepare(&folder).try_into().unwrap();
    assert_eq!(both(&files, "天氣"), [7, 9]);
    work(&folder, &files).unwrap();
    assert_eq!((both(&files, "天氣"), both(&files, "你好")), ([7, 7], [1, 1]));
}

/// A copy from before the rejection has the larger count. It does not bring that count back, before and after the transfer.
#[test]
fn an_older_copy_does_not_undo_a_rejection() {
    let folder = Fixture::new();
    let files = two(&folder);
    learn(&files[0], &["天氣"; 8]);
    send(&files[0], &files[1]);
    let copy = folder.path("copy.db");
    std::fs::copy(&files[1], &copy).unwrap();
    pick_other(&files[0], "你好", "天氣");
    let first = folder.path("first.db");
    std::fs::copy(&copy, &first).unwrap();
    all(|| take(&first, &files[0])).unwrap();
    assert_eq!(uses(&files[0], "天氣"), 4);
    send(&files[0], &files[1]);
    all(|| take(&copy, &files[0])).unwrap();
    assert_eq!(both(&files, "天氣"), [4, 4]);
    // The app has a backup with more uses. A later copy counts again.
    sql(&files[1], "UPDATE ngram SET userscore=20 WHERE context='' AND word='天氣'");
    bring(&folder, &files[1], &files[0]);
    assert_eq!(uses(&files[0], "天氣"), 20);
}

/// The keyboard took a current copy after the rejection or the decision, and then the host gives it an older one.
#[test]
fn a_copy_from_before_the_last_one_changes_nothing() {
    let folder = Fixture::new();
    let files = two(&folder);
    learn(&files[0], &["天氣"; 8]);
    send(&files[0], &files[1]);
    let older = folder.path("older.db");
    std::fs::copy(&files[1], &older).unwrap();
    pick_other(&files[0], "你好", "天氣");
    send(&files[0], &files[1]);
    bring(&folder, &files[1], &files[0]);
    all(|| take(&older, &files[0])).unwrap();
    assert_eq!(both(&files, "天氣"), [4, 4]);
    // A merge of a backup in the app changes no revision, but the learning is newer.
    std::fs::copy(&files[1], &older).unwrap();
    merge_backup(&files[1], &backup_with(&folder, BLOCKED, 50));
    changed(&mut open_file(&files[1])).unwrap();
    bring(&folder, &files[1], &files[0]);
    assert!(blocks(&files[0], "天氣"));
    sql(&older, "INSERT INTO ngram(context,word,customorder) VALUES('@天氣','天氣',-1)");
    all(|| take(&older, &files[0])).unwrap();
    assert_eq!([0, 1].map(|i| blocks(&files[i], "天氣")), [true; 2]);
}

/// A restored phone has an older file of the app. Its copies are older than the last one, but they count again after a transfer. The
/// copies of a new file, of a restored file, and of a reset file count at once.
#[test]
fn a_copy_counts_again_after_the_app_went_back() {
    let folder = Fixture::new();
    let files = two(&folder);
    let old = folder.path("old.db");
    std::fs::copy(&files[1], &old).unwrap();
    for _ in 0..5 {
        change(&files[1], "你好", true, Side::App);
    }
    bring(&folder, &files[1], &files[0]);
    std::fs::copy(&old, &files[1]).unwrap();
    change(&files[1], "新詞", true, Side::App);
    send(&files[0], &files[1]);
    bring(&folder, &files[1], &files[0]);
    assert!(blocks(&files[0], "新詞"));
    let backup = folder.path("backup.db");
    std::fs::copy(&old, &backup).unwrap();
    change(&backup, "後來", true, Side::App);
    restored(&backup, &files[1]).unwrap();
    std::fs::copy(&backup, &files[1]).unwrap();
    bring(&folder, &files[1], &files[0]);
    assert!(blocks(&files[0], "後來") && !blocks(&files[0], "新詞"));
    reset(&files[1]).unwrap();
    bring(&folder, &files[1], &files[0]);
    assert!(!blocks(&files[0], "後來"));
    std::fs::remove_file(&files[1]).unwrap();
    file(&folder, "app.db");
    send(&files[0], &files[1]);
    change(&files[1], "甲乙", true, Side::App);
    bring(&folder, &files[1], &files[0]);
    assert!(blocks(&files[0], "甲乙"));
}

/// The app does not know the keyboard, or it lost its file. The rejection waits together with the uses from before it.
#[test]
fn a_new_file_of_the_app_gets_a_rejection_one_time() {
    for known in [false, true] {
        let folder = Fixture::new();
        let files = [file(&folder, "keyboard.db"), file(&folder, "app.db")];
        if known {
            learn(&files[0], &["天氣"; 4]);
            send(&files[0], &files[1]);
        }
        learn(&files[0], &["天氣"; 5]);
        pick_other(&files[0], "你好", "天氣");
        learn(&files[0], &["天氣"; 2]);
        let own = uses(&files[0], "天氣");
        assert_eq!(own, if known { 6 } else { 4 });
        if known {
            std::fs::remove_file(&files[1]).unwrap();
            file(&folder, "app.db");
        }
        for _ in 0..2 {
            send(&files[0], &files[1]);
            bring(&folder, &files[1], &files[0]);
        }
        assert_eq!(both(&files, "天氣"), [own, own], "{known}");
    }
}

/// The later decision counts, although the side of it did not see the earlier one.
#[test]
fn the_later_decision_wins_in_each_order() {
    for (first, second) in [(Side::App, Side::Keyboard), (Side::Keyboard, Side::App)] {
        for block in [true, false] {
            for copy_first in [true, false] {
                let folder = Fixture::new();
                let files = two(&folder);
                let path = |side| &files[usize::from(side == Side::App)];
                change(path(first), "天氣", !block, first);
                change(path(second), "天氣", block, second);
                if copy_first {
                    bring(&folder, &files[1], &files[0]);
                }
                send(&files[0], &files[1]);
                bring(&folder, &files[1], &files[0]);
                assert_eq!([0, 1].map(|i| blocks(&files[i], "天氣")), [block; 2], "{second:?} {block} {copy_first}");
                assert_eq!(time_of(&files[0], "天氣"), time_of(&files[1], "天氣"));
                assert_eq!(number(&files[0], "SELECT count(*) FROM learn_waiting"), 0);
            }
        }
    }
}

fn decide(path: &str, i: usize, removed: bool) {
    let (first, second) = (wide(word(i)), wide("後"));
    PairChange { first: &first, second: &second, removed, added: true, side: Side::Keyboard, generation: common::ANY_GENERATION }.write(path).unwrap();
}

/// One call of a transfer has a small number of decisions about pairs. A decision during the transfer arrives too.
#[test]
fn many_decisions_about_pairs_come_in_parts() {
    TIME.set(Some(1000));
    let folder = Fixture::new();
    let files = two(&folder);
    let list = (0..2 * PART + 10).map(|i| format!("('{}','後',1,{})", word(i), 2000 + i % 7)).collect::<Vec<_>>().join(",");
    decide(&files[0], 0, true);
    sql(&files[0], &format!("INSERT OR REPLACE INTO pair_decision(first,second,removed,time) VALUES{list}"));
    learn(&files[0], &["天氣"]);
    let there = || number(&files[1], "SELECT count(*) FROM pair_decision");
    // The app has other work between the calls.
    assert_eq!(transfer(&files[0], &files[1]), Ok(true));
    assert_eq!(there() as usize, PART);
    let stop = |name: &str| if name == "pairs sent" { Err(STOP) } else { Ok(()) };
    assert_eq!(hooked(stop, || transfer(&files[0], &files[1])), Err(STOP));
    assert_eq!((there() as usize, uses(&files[1], "天氣")), (2 * PART, 0));
    // The app has this pair already, and the user takes the decision back.
    TIME.set(Some(5000));
    decide(&files[0], 0, false);
    send(&files[0], &files[1]);
    let decisions = "SELECT first,second,removed,time FROM pair_decision ORDER BY first";
    assert_eq!(read(&open_file(&files[1]), decisions), read(&open_file(&files[0]), decisions));
    assert_eq!((there() as usize, uses(&files[1], "天氣")), (2 * PART + 10, 1));
    assert_eq!(number(&files[1], &format!("SELECT removed FROM pair_decision WHERE first='{}'", word(0))), 0);
    assert_eq!(transfer(&files[0], &files[1]), Ok(false));
}

/// Some systems keep the time of a file with a precision of one or two seconds, and the size of a database changes in large steps.
#[test]
fn two_copies_with_equal_size_and_time_are_different() {
    let folder = Fixture::new();
    let files = two(&folder);
    let copy = folder.path("copy.db");
    let time = SystemTime::now();
    let mut sizes = Vec::new();
    let mut bring = |count: i32| {
        let one = Use { word: wide("天氣"), generation: 0, known: true, ..Use::default() };
        assert_eq!(apply(&files[1], &[one], false, Switches::ON), Ok(true));
        std::fs::copy(&files[1], &copy).unwrap();
        std::fs::File::options().write(true).open(&copy).unwrap().set_modified(time).unwrap();
        sizes.push(std::fs::metadata(&copy).unwrap().len());
        all(|| take(&copy, &files[0])).unwrap();
        assert_eq!(uses(&files[0], "天氣"), count);
    };
    bring(1);
    bring(2);
    bring(3);
    assert_eq!(sizes[1], sizes[2]);
}

/// A reset removes the counts of the tables in the app, and the keyboard follows with the next copy. The empty list of the pairs keeps them.
#[test]
fn a_reset_removes_the_places_in_both_files() {
    let folder = Fixture::new();
    let files = two(&folder);
    let place = |code: &str, word: &str| Use { context: uses::order("cj", &wide(code)), word: wide(word), generation: 0, known: true, ..Use::default() };
    assert_eq!(apply(&files[0], &[place("a", "日"), place("a", "曰"), place("a", "日")], true, Switches::ON), Ok(true));
    pair(&files[0], "天", "下", true);
    send(&files[0], &files[1]);
    bring(&folder, &files[1], &files[0]);
    clear_pairs(&files[1], Side::App, common::ANY_GENERATION).unwrap();
    bring(&folder, &files[1], &files[0]);
    for path in &files {
        assert_eq!(state(path), ["@#cj/a|日|2|~", "@#cj/a|曰|1|~"], "{path}");
    }
    // The use waits, and the reset comes first.
    assert_eq!(apply(&files[0], &[place("a", "日")], true, Switches::ON), Ok(true));
    reset(&files[1]).unwrap();
    assert_eq!(state(&files[1]), [""; 0]);
    bring(&folder, &files[1], &files[0]);
    send(&files[0], &files[1]);
    for path in &files {
        assert_eq!(state(path), [""; 0], "{path}");
        assert_eq!(number(path, "SELECT count(*) FROM lime_core WHERE key LIKE 'lime_place/%' OR key LIKE 'lime_moved/%'"), 0);
    }
}
