use super::*;
use crate::common::PRETENDED_TIME as TIME;
use crate::fixture::{Fixture, open, rows};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn decide_now(db: &mut Connection, first: &str, second: &str, removed: bool, always: bool) -> bool {
    let mut changed = false;
    db.write(|db| {
        changed = decide(db, &wide(first), &wide(second), removed, always)?;
        Ok(())
    })
    .unwrap();
    changed
}

const ALL: &str = "SELECT first,second,removed,time FROM pair_decision ORDER BY first,second";

#[test]
fn a_file_without_the_table_has_no_decisions() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    assert_eq!(after(&mut db, &wide("中華")), Ok(vec![]));
    assert_eq!(is_removed(&mut db, &wide("中華"), &wide("電信")), Ok(false));
    create(&db).unwrap();
    run(&db, "INSERT INTO pair_decision VALUES('中華','電信',1,5),('中華','隊',0,5),('中華','後來',7,5)").unwrap();
    let mut found = after(&mut db, &wide("中華")).unwrap();
    found.sort();
    assert_eq!(found, [(wide("隊"), false), (wide("電信"), true)]);
    assert_eq!(["電信", "隊", "後來", "民國"].map(|word| is_removed(&mut db, &wide("中華"), &wide(word)).unwrap()), [true, false, false, false]);
}

/// Only a missing table means that there is no decision. Another error could hide a deletion of the user.
#[test]
fn a_table_that_is_not_readable_is_an_error() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut db = open(&path);
    run(&db, "CREATE TABLE pair_decision(first TEXT, second TEXT)").unwrap();
    assert_eq!(after(&mut db, &wide("中華")), Err(1));
    run(&db, "DROP TABLE pair_decision").unwrap();
    assert_eq!(after(&mut db, &wide("中華")), Ok(vec![]));
}

#[test]
fn a_decision_has_its_time_and_an_allowed_pair_needs_a_row() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    TIME.set(Some(100));
    // Nothing to allow. The file gets no table.
    assert!(!decide_now(&mut db, "中華", "電信", false, false));
    assert!(!exists(&db, "main", TABLE).unwrap());
    assert_eq!(after(&mut db, &wide("中華")), Ok(vec![]));
    assert!(decide_now(&mut db, "中華", "電信", true, true));
    assert_eq!(after(&mut db, &wide("中華")), Ok(vec![(wide("電信"), true)]));
    TIME.set(Some(101));
    assert!(decide_now(&mut db, "中華", "電信", false, false));
    assert!(!decide_now(&mut db, "中華", "電信", false, false));
    assert!(decide_now(&mut db, "你", "好", false, true));
    assert_eq!(rows(&db, ALL), ["中華|電信|0|101", "你|好|0|102"]);
    // With equal times the deletion wins in a merge, so the second decision in one second gets the next one.
    for (removed, wanted) in [(true, "你|好|1|103"), (false, "你|好|0|104")] {
        TIME.set(Some(102));
        assert!(decide_now(&mut db, "你", "好", removed, true));
        assert_eq!(rows(&db, ALL)[1], wanted);
    }
    // The last time is in the future.
    run(&db, "UPDATE pair_decision SET time=500 WHERE first='你'").unwrap();
    assert!(decide_now(&mut db, "你", "好", true, true));
    assert_eq!(rows(&db, ALL)[1], "你|好|1|501");
    TIME.set(None);
}

/// The user deletes a pair and adds it again in one second. The other file has the deletion already, and it takes the addition.
#[test]
fn two_decisions_in_one_second_reach_the_other_file() {
    let folder = Fixture::new();
    let mut app = open(&folder.database("app.db"));
    let mut listed = open(&folder.database("list.db"));
    let mut merged = open(&folder.database("merge.db"));
    common::attach(&merged, "pack", &folder.path("app.db")).unwrap();
    for (removed, time) in [(true, 100), (false, 101), (true, 102)] {
        TIME.set(Some(100));
        assert!(decide_now(&mut app, "咖", "啡館", removed, true));
        TIME.set(None);
        let list = all(&mut app).unwrap();
        listed.write(|db| take(db, &list).map(|changes| assert_eq!(changes, 1))).unwrap();
        merged.write(|db| merge(db, "pack").map(drop)).unwrap();
        for db in [&app, &listed, &merged] {
            assert_eq!(rows(db, ALL), [format!("咖|啡館|{}|{time}", i32::from(removed))]);
        }
    }
}

#[test]
fn the_later_decision_wins_in_a_merge() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    let other = open(&folder.database("other.db"));
    assert_eq!(merge(&db, "main"), Ok(None));
    for (db, list) in [
        (&db, "('a','own',1,5),('a','older',1,5),('a','newer',1,5),('a','equal',0,5),('a','same',1,5),('a','unknown',1,0),('a','both',0,0)"),
        (&other, "('a','new',1,7),('a','older',0,4),('a','newer',0,6),('a','equal',1,5),('a','same',0,5),('a','unknown',0,1),('a','both',1,0),('a','text',1,'x'),('a','far',1,2000000000),
            ('a','later',2,9),('a','invalid',7,9),('','empty',1,9)"),
    ] {
        create(db).unwrap();
        run(db, &format!("INSERT INTO pair_decision VALUES{list}")).unwrap();
    }
    drop(other);
    common::attach(&db, "pack", &folder.path("other.db")).unwrap();
    db.write(|db| {
        assert_eq!(merge(db, "pack"), Ok(Some(Merged { added: 4, changed: 4, left: 2 })));
        // The second merge changes nothing.
        assert_eq!(merge(db, "pack"), Ok(Some(Merged { added: 0, changed: 0, left: 2 })));
        Ok(())
    })
    .unwrap();
    let expected = [
        "a|both|1|0", "a|equal|1|5", "a|far|1|1073741824", "a|later|2|9", "a|new|1|7", "a|newer|0|6", "a|older|1|5", "a|own|1|5", "a|same|1|5", "a|text|1|0",
        "a|unknown|0|1",
    ];
    assert_eq!(rows(&db, ALL), expected);
    // The same rule for a list
    let one = |time| Decision { first: wide("a"), second: wide("own"), removed: false, restored: false, time };
    db.write(|db| {
        assert_eq!(take(db, &[one(5)]), Ok(0));
        assert_eq!(take(db, &[one(6)]), Ok(1));
        assert_eq!(take(db, &[Decision { removed: true, ..one(6) }]), Ok(1));
        assert_eq!(take(db, &[one(6)]), Ok(0));
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_pair_has_chinese_characters_or_another_commit_and_a_text() {
    for (first, second, good) in [
        ("中華", "電信", true),
        ("一二三四五六七八", "OK", true),
        ("一二三四五六七八九", "好", false),
        ("", "好", false),
        ("A", "好", true),
        ("3C", "產品", true),
        ("買3C", "產品", true),
        ("3C店", "好", false),
        ("@A", "好", true),
        ("^^", "好", true),
        ("A\n", "好", true),
        ("中", "", false),
        ("中", "@好", true),
        ("中", "a\nb", true),
        ("中", "a\0b", false),
        ("a\0", "好", false),
        ("中", "\u{feff}好", false),
        ("\u{fffe}a", "好", false),
    ] {
        assert_eq!(valid(&wide(first), &wide(second)), good, "{first} {second}");
    }
    assert!(valid(&wide("中"), &wide(&"字".repeat(5_000))) && valid(&wide(&"A".repeat(5_000)), &wide("好")));
    assert!(!valid(&[0xd800], &wide("好")) && !valid(&wide("好"), &[0x5929, 0xdc00]));
}
