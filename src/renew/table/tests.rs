use super::*;
use crate::fixture::{Fixture, make_common, open as open_file, prepare, rows};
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
        Self::run_all(&old, [
            "INSERT INTO cj(code,word,score,basescore) VALUES('a','曰',5,300),('b','月',0,10),('c','舊',0,9),('d','用',2,8),('e','自',1,0)",
            "UPDATE im SET keyboard='own' WHERE title='keyboard'",
            "UPDATE im SET desc='lime-core-cj-5-41ff4f3dcd' WHERE title='version'",
        ]);
        Self::run_all(&new, [
            "UPDATE cj SET basescore=15718 WHERE word='日'",
            // The new row comes before the others, so the numbers of the rows are different.
            "INSERT INTO cj(_id,code,word,score,basescore) VALUES(10,'b','新',0,20),(11,'a','曰',0,400),(12,'b','月',0,10)",
            "UPDATE im SET desc='lime-core-cj-5-41ff4f3dcd-98cd283f' WHERE title='version'",
        ]);
        Self { folder, old, new }
    }

    fn run_all(path: &str, statements: [&str; 3]) {
        let db = open_file(path);
        prepare(&db, || statements.iter().for_each(|sql| run(&db, sql).unwrap()));
    }

    fn check(&self) {
        let db = open_file(&self.old);
        assert_eq!(rows(&db, "PRAGMA integrity_check"), ["ok"]);
        assert_eq!(
            rows(&db, "SELECT code,word,score,basescore FROM cj ORDER BY code,score DESC,basescore DESC,_id"),
            ["a|曰|5|400", "a|日|0|15718", "ab|明|0|700", "ab|冐|0|0", "b|新|0|20", "b|月|0|10", "d|用|2|8", "e|自|1|0"]
        );
        assert_eq!(rows(&db, "SELECT title,desc,keyboard FROM im WHERE code='cj'"), ["version|lime-core-cj-5-41ff4f3dcd-98cd283f|~", "keyboard|倉頡|own"]);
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

/// The new version does not have these two old rows. The user selected one of them, and `ngram` has the selection.
#[test]
fn an_old_row_with_a_selection_stays() {
    let files = Files::new();
    let old = open_file(&files.old);
    run(&old, "INSERT INTO cj(_id,code,word,score,basescore) VALUES(30,'zz','舊',0,0),(31,'zz','無',0,0)").unwrap();
    run(&old, "INSERT INTO ngram(context,word,userscore) VALUES('@#cj/zz','舊',2),('@#cj5/zz','無',2)").unwrap();
    assert_eq!(renew(&files.old, &files.new), Ok(true));
    assert_eq!(rows(&old, "SELECT word FROM cj WHERE code='zz'"), ["舊"]);
}

/// The sign of an added row is a `basescore` below 0. It also comes to a row that the user already has.
#[test]
fn the_added_rows_get_their_sign() {
    let files = Files::new();
    run(&open_file(&files.new), "INSERT INTO cj(_id,code,word,score,basescore) VALUES(20,'e','自',0,-1),(21,'f','車',0,-1)").unwrap();
    assert_eq!(renew(&files.old, &files.new), Ok(true));
    let old = open_file(&files.old);
    assert_eq!(rows(&old, "SELECT _id,code,word,score,basescore FROM cj WHERE basescore<0 ORDER BY _id"), ["20|e|自|1|-1", "21|f|車|0|-1"]);
}

/// The rows of one code with equal base scores follow the seed. The test compares all rows with `_id`, so the order of a
/// wildcard search is equal too. The four tests below use another number of rows for each part, and they run at the same time.
fn equal_base_scores_keep_the_order_of_the_seed(part: usize) {
    // The old rows, and the number and the word of each row that stays after the rows of the seed
    let cases = [
        // Rows are missing at the start, in the middle, and at the end.
        ("INSERT INTO cj(_id,code,word,score,basescore) VALUES(1,'b','二',3,0),(2,'b','四',0,0)", ""),
        ("INSERT INTO cj(_id,code,word,score,basescore) VALUES(1,'b','四',0,0),(2,'b','三',4,0),(3,'b','二',0,0),(4,'b','一',1,0)", ""),
        // The user has a row between them, and an old supplied row goes away.
        ("INSERT INTO cj(_id,code,word,score,basescore) VALUES(1,'b','舊',0,0),(2,'b','自',6,0),(3,'b','五',2,0),(5,'b','己',7,0),(9,'c','末',8,0)", "末自己"),
        // The numbers have gaps, and all rows have another place.
        ("INSERT INTO cj(_id,code,word,score,basescore) VALUES(40,'b','一',0,0),(41,'b','二',5,0),(50,'c','六',0,3),(60,'b','五',0,0)", ""),
    ];
    for (sql, own) in cases {
        for stop in [0, 1, 2, 3] {
            let files = Files::new();
            let (old, new) = (open_file(&files.old), open_file(&files.new));
            run(&old, "DELETE FROM cj").unwrap();
            run(&new, "DELETE FROM cj").unwrap();
            run(&old, sql).unwrap();
            run(&new, "INSERT INTO cj(_id,code,word,score,basescore) VALUES(1,'b','一',0,0),(2,'b','二',0,0),(3,'b','三',0,0),(4,'b','四',0,0),
                (5,'c','六',0,3),(6,'b','五',0,0)").unwrap();
            let learned = "SELECT code,word,score FROM cj WHERE score>0 ORDER BY code,word";
            let before = rows(&old, learned);
            if stop > 0 {
                let mut left = stop;
                let _ = with_hook(
                    move |_| {
                        left -= 1;
                        assert!(left > 0, "stop");
                    },
                    || std::panic::catch_unwind(|| renew_parts(&files.old, &files.new, part, Duration::ZERO)),
                );
                assert_eq!(rows(&old, learned), before, "{sql} {part} {stop}");
            }
            renew_parts(&files.old, &files.new, part, Duration::ZERO).unwrap();
            let all = "SELECT _id,code,word,basescore FROM cj WHERE _id<=6 ORDER BY _id";
            assert_eq!(rows(&old, all), rows(&new, all), "{sql} {part} {stop}");
            assert_eq!(rows(&old, "SELECT word FROM cj WHERE _id>6 ORDER BY _id").concat(), own, "{sql} {part} {stop}");
            assert_eq!(rows(&old, learned), before, "{sql} {part} {stop}");
            assert_eq!(rows(&old, "PRAGMA integrity_check"), ["ok"]);
        }
    }
}

#[test]
fn equal_base_scores_with_parts_of_1() {
    equal_base_scores_keep_the_order_of_the_seed(1);
}

#[test]
fn equal_base_scores_with_parts_of_2() {
    equal_base_scores_keep_the_order_of_the_seed(2);
}

#[test]
fn equal_base_scores_with_parts_of_3() {
    equal_base_scores_keep_the_order_of_the_seed(3);
}

#[test]
fn equal_base_scores_with_parts_of_100() {
    equal_base_scores_keep_the_order_of_the_seed(100);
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

/// The step already found the old rows, and then the user selects one of them. A learned row must not go away.
#[test]
fn a_selection_of_an_old_row_before_the_deletion_stays() {
    let files = Files::new();
    let path = files.old.clone();
    let done = with_hook(
        move |name| {
            if name == "old rows" {
                run(&open_file(&path), "UPDATE cj SET score=score+1 WHERE word='舊'").unwrap();
            }
        },
        || renew_parts(&files.old, &files.new, 100, Duration::ZERO),
    );
    assert_eq!(done, Ok(true));
    let db = open_file(&files.old);
    assert_eq!(rows(&db, "SELECT word,score FROM cj WHERE code='c'"), ["舊|1"]);
    run(&db, "DELETE FROM cj WHERE word='舊'").unwrap();
    files.check();
}

/// The file with the new rows is a download file of LIME, or the database has two versions of DIME.
#[test]
fn only_one_version_of_dime_on_both_sides_starts_the_step() {
    for (seed, sql) in [
        (true, "UPDATE im SET desc=desc||'-lime' WHERE title='version'"),
        (false, "INSERT INTO im(code,title,desc) VALUES('cj','version','lime-core-cj-4-41ff4f3dcd')"),
        (true, "INSERT INTO im(code,title,desc) VALUES('cj','version','lime-core-cj-7-41ff4f3dcd')"),
    ] {
        let files = Files::new();
        run(&open_file(if seed { &files.new } else { &files.old }), sql).unwrap();
        let before = fs::read(&files.old).unwrap();
        assert_eq!(needed(&files.old, &files.new), Ok(false), "{sql}");
        assert_eq!(renew(&files.old, &files.new), Ok(false), "{sql}");
        assert!(fs::read(&files.old).unwrap() == before, "{sql}");
    }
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
        assert_eq!(rows(&db, "SELECT desc FROM im WHERE title='version'"), ["lime-core-cj-5-41ff4f3dcd"]);
        assert_eq!(rows(&db, "SELECT sum(score) FROM cj"), ["8"]);
        drop(db);
        assert_eq!(renew_parts(&files.old, &files.new, 1, Duration::ZERO), Ok(true));
        files.check();
    }
}

/// The tables `cj` of LIME users: cj.zip, cjhk.zip, a new download file, a file of the user, and a table without a version.
#[test]
fn a_table_that_dime_did_not_supply_does_not_change() {
    let versions = [
        "UPDATE im SET desc='cj.cin' WHERE title='version'",
        "UPDATE im SET desc='倉頡(香港字集)' WHERE title='version'",
        "UPDATE im SET desc='lime-core-cj-6-41ff4f3dcd-small-model-36a4ebf5-lime' WHERE title='version'",
        "UPDATE im SET desc=NULL WHERE title='version'",
        "DELETE FROM im WHERE title='version'",
        "DELETE FROM im",
        "INSERT INTO im(code,title,desc) VALUES('cj','version','my table')",
    ];
    for sql in versions {
        let files = Files::new();
        run(&open_file(&files.old), sql).unwrap();
        let before = fs::read(&files.old).unwrap();
        assert_eq!(needed(&files.old, &files.new), Ok(false), "{sql}");
        assert_eq!(renew(&files.old, &files.new), Ok(false), "{sql}");
        assert!(fs::read(&files.old).unwrap() == before, "{sql}");
    }
}

/// DIME keeps the tables of a LIME user with other names, and `cj5` is only for LIME.
#[test]
fn the_other_tables_of_a_lime_user_stay() {
    let files = Files::new();
    let old = open_file(&files.old);
    for sql in [
        "CREATE TABLE lime_cj AS SELECT * FROM cj",
        "CREATE TABLE lime_cj5 AS SELECT * FROM cj",
        "INSERT INTO cj5(code,word,score,basescore) VALUES('a','曰',0,1),('a','日',4,0)",
        "INSERT INTO im(code,title,desc) VALUES('lime_cj','version','cj.cin'),('cj5','version','lime-core-cj5-1'),('lime_cj5','version','x')",
    ] {
        run(&old, sql).unwrap();
    }
    run(&open_file(&files.new), "INSERT INTO cj5(code,word,basescore) VALUES('a','新',9)").unwrap();
    let state = |db| ["lime_cj", "lime_cj5", "cj5"].map(|table| rows(db, &format!("SELECT * FROM {table} ORDER BY _id")));
    let before = state(&old);
    assert_eq!(renew(&files.old, &files.new), Ok(true));
    assert_eq!(state(&old), before);
    assert_eq!(rows(&old, "SELECT desc FROM im WHERE code<>'cj' ORDER BY code"), ["lime-core-cj5-1", "cj.cin", "x"]);
    files.check();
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

/// A changed row and a removed row of the user survive, with and without the row in the new version.
#[test]
fn marked_rows_survive_a_new_version() {
    for part in [1, 100] {
        let files = Files::new();
        let old = open_file(&files.old);
        // 月 is in the seed and is removed. 舊 and 刪 are not in the seed. 改 is a row of the user.
        run(&old, "UPDATE cj SET userversion=-1 WHERE word IN('月','舊')").unwrap();
        run(&old, "INSERT INTO cj(_id,code,word,score,basescore,userversion) VALUES(30,'zz','刪',0,0,-2),(31,'zz','改',0,0,3)").unwrap();
        assert_eq!(renew_parts(&files.old, &files.new, part, Duration::ZERO), Ok(true));
        assert_eq!(
            rows(&old, "SELECT word,userversion FROM cj WHERE userversion IS NOT NULL ORDER BY userversion,word"),
            ["刪|-2", "月|-1", "舊|-1", "改|3"]
        );
        assert_eq!(rows(&old, "SELECT count(*) FROM cj WHERE word IN('月','舊','刪') AND coalesce(userversion,0)>=0"), ["0"]);
    }
}
