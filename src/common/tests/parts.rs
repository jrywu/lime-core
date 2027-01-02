//! The upgrade adds the tables in parts. These tests look at the database between two parts.
use super::*;
use crate::renew::tests::with_hook;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::Instant;

thread_local! {
    /// The number of pages that the database can have. It imitates a full disk.
    static PAGES: Cell<i32> = const { Cell::new(0) };
}

pub fn limit(db: &Connection) {
    if PAGES.get() != 0 {
        count(db, &format!("PRAGMA max_page_count={}", PAGES.get())).unwrap();
    }
}

/// Stop the upgrade after two of the three rows of `cj`.
pub(crate) fn stop_in_a_table(live: &str, seed: &str) {
    let stop = |name: &str| if name == "part" { panic!("the upgrade stops here") };
    let result = with_hook(stop, || catch_unwind(AssertUnwindSafe(|| upgrade_tables(live, seed, 2, Duration::ZERO))));
    assert!(result.is_err());
    let db = open(live);
    assert_eq!(rows(&db, "SELECT code,word FROM cj"), ["a|日", "ab|明"]);
    assert_eq!((is_common(&db), db.number(c"PRAGMA user_version")), (Ok(false), Ok(3)));
}

/// Fill `cj` and `related` of the seed with many rows.
fn large(files: &Files, size: i32) {
    let db = open(&files.seed);
    let numbers = format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{size})");
    for sql in [
        "BEGIN".to_string(),
        "DELETE FROM cj".to_string(),
        "DELETE FROM related".to_string(),
        "DELETE FROM sqlite_sequence WHERE name IN ('cj','related')".to_string(),
        format!("INSERT INTO cj(code,word,basescore) {numbers} SELECT 'c'||i%977,char(19968+i%20000),i FROM n"),
        format!("INSERT INTO related(pword,cword,basescore) {numbers} SELECT char(19968+i%5000),char(19968+i/7),i FROM n"),
        format!("UPDATE metadata SET value='{size}' WHERE key='related_rows'"),
        "COMMIT".to_string(),
    ] {
        run(&db, &sql).unwrap();
    }
}

/// The database has all supplied rows, and the learning did not change.
fn check_large(files: &Files) {
    let (live, seed) = (open(&files.live), open(&files.seed));
    assert!(is_common(&live).unwrap());
    assert_eq!(rows(&live, "PRAGMA integrity_check"), ["ok"]);
    for sql in [
        "SELECT * FROM cj ORDER BY _id",
        "SELECT * FROM related ORDER BY _id",
        "SELECT * FROM keyboard ORDER BY _id",
        "SELECT code,title,desc,keyboard FROM im ORDER BY code,title",
        "SELECT name,seq FROM sqlite_sequence ORDER BY name",
        "SELECT type||name||coalesce(sql,'') FROM sqlite_master WHERE name NOT IN ('ngram','metadata','imported') ORDER BY 1",
    ] {
        assert!(rows(&live, sql) == rows(&seed, sql), "{sql}");
    }
    let learned = "SELECT word,userscore,customorder FROM ngram WHERE userscore>0 ORDER BY word";
    assert_eq!(rows(&live, learned), ["天|7|~", "添|2|~", "自己的詞|3|1"]);
    assert_eq!(rows(&live, "SELECT key FROM metadata WHERE key LIKE 'unfin%'"), [""; 0]);
}

#[test]
fn other_programs_use_the_database_between_two_parts() {
    for version in 1..=3 {
        let files = Files::new(version);
        let (live, seed) = (files.live.clone(), files.seed.clone());
        let mut old = Model::open(&live, "", false, false).unwrap();
        let parts = Rc::new(Cell::new(0));
        let seen = parts.clone();
        let hook = move |name: &str| {
            if name != "part" {
                return;
            }
            seen.set(seen.get() + 1);
            // A client that is open already, and a client that starts now
            let mut new = Model::open(&live, &seed, false, true).unwrap();
            for model in [&mut old, &mut new] {
                model.begin().unwrap();
                assert_eq!(model.lookup(&[], &wide("天")).unwrap().uses, 7);
                assert_eq!(model.lookup(&wide("~天"), &wide("氣")).unwrap().base, -4.0);
                model.end().unwrap();
                model.learn(&[(&[], &wide("新詞"))], 1, ANY_GENERATION).unwrap();
            }
            // The number stays old, so no program takes a part for a complete table.
            let db = open(&live);
            assert_eq!((is_common(&db), db.number(c"PRAGMA user_version")), (Ok(false), Ok(3)));
            assert!(!unfinished(&db).unwrap().is_empty());
            // The start of the upgrade in another application
            assert_eq!(upgrade(&live, &seed), Err(5));
        };
        let folder = Path::new(&files.live).parent().unwrap();
        let held = maintenance::lock(folder, Duration::ZERO).unwrap();
        assert_eq!(with_hook(hook, || upgrade_tables(&files.live, &files.seed, 1, Duration::ZERO)), Ok(true));
        drop(held);
        assert_eq!(parts.get(), 7);
        let db = open(&files.live);
        assert_eq!(rows(&db, "SELECT userscore FROM ngram WHERE word='新詞'"), ["14"]);
        run(&db, "DELETE FROM ngram WHERE word='新詞'").unwrap();
        check_rows(&files.live, "0");
    }
}

#[test]
fn a_stop_continues_after_the_last_row() {
    let files = Files::new(3);
    stop_in_a_table(&files.live, &files.seed);
    let parts = Rc::new(Cell::new(0));
    let seen = parts.clone();
    let hook = move |name: &str| seen.set(seen.get() + i32::from(name == "part"));
    assert_eq!(with_hook(hook, || upgrade_tables(&files.live, &files.seed, 1, Duration::ZERO)), Ok(true));
    assert_eq!(parts.get(), 5);
    check_rows(&files.live, "0");
}

/// The rows are from an earlier seed, or a later version of DIME has fewer rows.
#[test]
fn different_rows_start_again() {
    for change in [
        "UPDATE cj SET word='暗' WHERE word='明'",
        "UPDATE cj SET basescore=NULL WHERE word='日'",
        "DELETE FROM cj WHERE word='日'",
        "INSERT INTO cj(code,word) VALUES('x','一'),('y','二')",
    ] {
        let files = Files::new(3);
        stop_in_a_table(&files.live, &files.seed);
        run(&open(&files.live), change).unwrap();
        assert_eq!(files.upgrade(), Ok(true), "{change}");
        check(&files.live);
        assert_eq!(rows(&open(&files.live), "SELECT _id FROM cj"), ["1", "2", "3"], "{change}");
    }
    // The new seed has no rows for this table.
    let files = Files::new(3);
    stop_in_a_table(&files.live, &files.seed);
    run(&open(&files.seed), "DELETE FROM cj").unwrap();
    assert_eq!(files.upgrade(), Ok(true));
    assert_eq!(count(&open(&files.live), "SELECT count(*) FROM cj"), Ok(0));
}

/// Another process finishes the table while this one removes old rows, before it drops the empty table, and while it adds
/// rows. Then the rows belong to the user, and this process must not change them.
#[test]
fn a_table_that_another_process_finished_stays() {
    // With one row in each part, the third call finds no old row.
    for (name, call) in [("clear", 1), ("clear", 3), ("part", 1)] {
        let files = Files::new(3);
        stop_in_a_table(&files.live, &files.seed);
        if name == "clear" {
            run(&open(&files.live), "UPDATE cj SET word='暗' WHERE word='明'").unwrap();
        } else {
            run(&open(&files.live), "DELETE FROM cj").unwrap();
        }
        let (live, seed) = (files.live.clone(), files.seed.clone());
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let hook = move |step: &str| {
            seen.set(seen.get() + i32::from(step == name));
            if step != name || seen.get() != call {
                return;
            }
            // The hook belongs to this thread, so the other upgrade runs without it.
            let (live, seed) = (live.clone(), seed.clone());
            std::thread::spawn(move || {
                assert_eq!(upgrade_tables(&live, &seed, 100, Duration::ZERO), Ok(true));
                // Now the table has as many rows as the stopped process knows.
                run(&open(&live), "DELETE FROM cj WHERE _id>(SELECT min(_id) FROM cj)").unwrap();
                run(&open(&live), "UPDATE cj SET score=9").unwrap();
            })
            .join()
            .unwrap();
        };
        assert_eq!(with_hook(hook, || upgrade_tables(&files.live, &files.seed, 1, Duration::ZERO)), Ok(false), "{name} {call}");
        assert_eq!(calls.get(), call, "{name}");
        assert_eq!(rows(&open(&files.live), "SELECT word,score FROM cj"), ["日|9"], "{name} {call}");
        assert_eq!(is_common(&open(&files.live)), Ok(true));
    }
}

/// Only a table with the mark of the upgrade can get new rows.
#[test]
fn a_table_of_the_user_stays() {
    for stopped in [false, true] {
        let files = Files::new(3);
        let db = open(&files.live);
        create_for(&db, "related", false).unwrap();
        run(&db, "INSERT INTO related(pword,cword,score) VALUES('自','己',4)").unwrap();
        if stopped {
            stop_in_a_table(&files.live, &files.seed);
        } else {
            create_for(&db, "cj", false).unwrap();
            run(&db, "INSERT INTO cj(code,word,score) VALUES('q','手',9)").unwrap();
        }
        let before = (rows(&db, "related"), rows(&db, "cj"));
        // The next step can give new supplied pairs to the user, so call only the first step.
        assert_eq!(upgrade_private(&files.live, &files.seed), Ok(true));
        assert_eq!(rows(&db, "related"), before.0);
        assert_eq!(rows(&db, "cj") == before.1, !stopped);
        assert_eq!(count(&db, "SELECT count(*) FROM keyboard"), Ok(2));
    }
}

/// A full disk stops the upgrade at different places.
#[test]
fn a_full_disk_keeps_the_database_usable() {
    let files = Files::new(3);
    large(&files, 9000);
    let start = count(&open(&files.live), "PRAGMA page_count").unwrap();
    let (mut failures, mut pages) = (0, start);
    loop {
        PAGES.set(pages);
        let result = upgrade_tables(&files.live, &files.seed, 1000, Duration::ZERO);
        PAGES.set(0);
        if result == Ok(true) {
            break;
        }
        assert_eq!(result.map_err(|e| e & 255), Err(13));
        failures += 1;
        pages += 23;
        let db = open(&files.live);
        assert_eq!(rows(&db, "PRAGMA quick_check"), ["ok"]);
        assert_eq!((is_common(&db), db.number(c"PRAGMA user_version")), (Ok(false), Ok(3)));
        let mut model = Model::open(&files.live, "", false, false).unwrap();
        model.begin().unwrap();
        assert_eq!(model.lookup(&[], &wide("天")).unwrap().uses, 7);
        model.end().unwrap();
    }
    assert!(failures > 8, "{failures}");
    check_large(&files);
}

/// Processes stop at random times. Two processes can work at the same time.
#[test]
fn stops_at_random_times_and_two_processes() {
    if let (Ok(live), Ok(seed)) = (std::env::var("LIME_PARTS_LIVE"), std::env::var("LIME_PARTS_SEED")) {
        for _ in 0..4000 {
            match upgrade(&live, &seed) {
                Err(e) if matches!(e & 255, 5 | 6) => std::thread::sleep(Duration::from_millis(5)),
                result => {
                    result.unwrap();
                    return;
                }
            }
        }
        panic!("the other process did not end");
    }
    let start = |files: &Files| {
        Command::new(std::env::current_exe().unwrap())
            .args(["common::tests::parts::stops_at_random_times_and_two_processes", "--exact"])
            .envs([("LIME_PARTS_LIVE", &files.live), ("LIME_PARTS_SEED", &files.seed)])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    // The time of one complete upgrade
    let files = Files::new(3);
    large(&files, 30000);
    let begin = Instant::now();
    assert!(start(&files).wait().unwrap().success());
    let time = begin.elapsed().as_millis() as u64;
    check_large(&files);
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64;
    let (mut stops, mut partial) = (0, 0);
    for _ in 0..4 {
        let files = Files::new(3);
        large(&files, 30000);
        for round in 0..5 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let mut children = [start(&files), start(&files)];
            if round == 0 {
                // On a busy computer, no random time can be in the short step of the tables. So this stop waits for it.
                let part = |db: Connection| unfinished(&db).is_ok_and(|names| !names.is_empty());
                while !part(open(&files.live)) && children[0].try_wait().unwrap().is_none() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            } else {
                std::thread::sleep(Duration::from_millis((seed >> 33) % time));
            }
            for child in &mut children {
                stops += i32::from(child.try_wait().unwrap().is_none());
                let _ = child.kill();
                child.wait().unwrap();
            }
            let db = open(&files.live);
            assert_eq!(rows(&db, "PRAGMA quick_check"), ["ok"]);
            assert_eq!(rows(&db, "SELECT userscore FROM ngram WHERE word='天'"), ["7", "0"]);
            partial += i32::from(!is_common(&db).unwrap() && !unfinished(&db).unwrap().is_empty());
        }
        for mut child in [start(&files), start(&files)] {
            assert!(child.wait().unwrap().success());
        }
        check_large(&files);
    }
    println!("{stops} stops, {partial} with a part of the tables, {time} ms for one upgrade");
    assert!(partial > 0);
}
