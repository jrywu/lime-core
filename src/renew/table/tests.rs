use super::*;
use crate::fixture::{Fixture, make_common, open as open_file, rows};
use crate::renew::tests::with_hook;
use std::fs;

struct Files {
    folder: Fixture,
    old: String,
    new: String,
}

impl Files {
    /// A database with a used, an added, and an imported row, and a seed with other values and other pairs.
    fn new() -> Self {
        let folder = Fixture::new();
        let (old, new) = (folder.database("lime.db"), folder.database("seed.db"));
        make_common(&old);
        make_common(&new);
        for sql in [
            "INSERT INTO cj(code,word,score,basescore) VALUES('a','曰',5,300),('b','月',0,10),('c','舊',0,9),('d','用',2,8),('e','自',1,0)",
            "UPDATE im SET keyboard='own' WHERE title='keyboard'",
        ] {
            run(&open_file(&old), sql).unwrap();
        }
        for sql in [
            "UPDATE cj SET basescore=15718 WHERE word='日'",
            // The new row comes before the others, so the numbers of the rows are different.
            "INSERT INTO cj(_id,code,word,score,basescore) VALUES(10,'b','新',0,20),(11,'a','曰',0,400),(12,'b','月',0,10)",
            "UPDATE im SET desc='cj-2' WHERE title='version'",
        ] {
            run(&open_file(&new), sql).unwrap();
        }
        Self { folder, old, new }
    }

    fn check(&self) {
        let db = open_file(&self.old);
        assert_eq!(rows(&db, "PRAGMA integrity_check"), ["ok"]);
        assert_eq!(
            rows(&db, "SELECT code,word,score,basescore FROM cj ORDER BY code,score DESC,basescore DESC,_id"),
            ["a|曰|5|400", "a|日|0|15718", "ab|明|0|700", "ab|冐|0|0", "b|新|0|20", "b|月|0|10", "d|用|2|8", "e|自|1|0"]
        );
        assert_eq!(rows(&db, "SELECT title,desc,keyboard FROM im WHERE code='cj'"), ["version|cj-2|~", "keyboard|倉頡|own"]);
    }
}

#[test]
fn a_new_version_gives_its_base_scores_and_the_learned_scores_stay() {
    for part in [1, 2, 3, 100] {
        let files = Files::new();
        assert_eq!(needed(&files.old, &files.new), Ok(true));
        assert_eq!(renew_parts(&files.old, &files.new, part, Duration::ZERO), Ok(true));
        files.check();
        let before = fs::read(&files.old).unwrap();
        assert_eq!(needed(&files.old, &files.new), Ok(false));
        assert_eq!(renew(&files.old, &files.new), Ok(false));
        assert!(fs::read(&files.old).unwrap() == before);
    }
}

#[test]
fn a_selection_between_two_parts_stays_and_a_reader_can_continue() {
    let files = Files::new();
    let (reader, path) = (open_file(&files.old), files.old.clone());
    let mut first = true;
    let done = with_hook(
        move |name| {
            assert!(count(&reader, "SELECT count(*) FROM cj WHERE code='a'").unwrap() == 2);
            if name == "table" && std::mem::take(&mut first) {
                run(&open_file(&path), "UPDATE cj SET score=score+1 WHERE word='日'").unwrap();
            }
        },
        || renew_parts(&files.old, &files.new, 1, Duration::ZERO),
    );
    assert_eq!(done, Ok(true));
    assert_eq!(rows(&open_file(&files.old), "SELECT score,basescore FROM cj WHERE word='日'"), ["1|15718"]);
}

#[test]
fn a_stop_leaves_a_usable_table_and_the_next_call_continues() {
    for stop in ["table", "version"] {
        let files = Files::new();
        let result = with_hook(
            move |name| assert!(name != stop, "stop"),
            || std::panic::catch_unwind(|| renew_parts(&files.old, &files.new, 1, Duration::ZERO)),
        );
        assert!(result.is_err());
        let db = open_file(&files.old);
        assert_eq!(rows(&db, "SELECT desc FROM im WHERE title='version'"), ["cj-1"]);
        assert_eq!(rows(&db, "SELECT sum(score) FROM cj"), ["8"]);
        drop(db);
        assert_eq!(renew_parts(&files.old, &files.new, 1, Duration::ZERO), Ok(true));
        files.check();
    }
}

#[test]
fn a_database_or_a_seed_without_the_table_does_not_change() {
    let files = Files::new();
    let before = fs::read(&files.old).unwrap();
    let plain = files.folder.database("plain.db");
    assert_eq!(renew(&files.old, &plain), Ok(false));
    assert_eq!(renew(&plain, &files.new), Ok(false));
    assert_eq!(renew(&files.old, &files.folder.path("missing.db")), Err(14));
    // An empty seed must not remove the rows.
    run(&open_file(&files.new), "DELETE FROM cj").unwrap();
    assert_eq!(renew(&files.old, &files.new), Ok(false));
    assert!(fs::read(&files.old).unwrap() == before);
}
