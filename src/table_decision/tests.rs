//! The removal of an input method keeps the changed and removed rows.
use super::*;
use crate::fixture::{Fixture, make_common, open, rows};

/// `copy`: LIME removed this table before, so `ez_user` has rows.
#[test]
fn marked_rows_stay_in_the_copy_of_a_removed_table() {
    for copy in [false, true] {
        let folder = Fixture::new();
        let path = folder.database("lime.db");
        make_common(&path);
        let mut db = open(&path);
        run(&db, "INSERT INTO ez(code,word,score,userversion) VALUES('a','甲',3,NULL),('a','乙',0,-1),('a','丙',0,2),('a','丁',5,-3)").unwrap();
        if copy {
            run(&db, "CREATE TABLE ez_user(_id INTEGER, code TEXT, word TEXT, score INTEGER)").unwrap();
            run(&db, "INSERT INTO ez_user(code,word,score) VALUES('a','乙',4),('a','丁',1)").unwrap();
        }
        db.write(|db| remove(db, "ez", "ez").map(|_| ())).unwrap();
        assert_eq!(rows(&db, "SELECT count(*) FROM ez"), ["0"]);
        let marks = "SELECT word,userversion FROM ez_user WHERE userversion IS NOT NULL ORDER BY userversion";
        assert_eq!(rows(&db, marks), ["丁|-3", "乙|-1", "丙|2"], "{copy}");
        let live = "SELECT word FROM ez_user WHERE coalesce(userversion,0)>=0 ORDER BY word";
        assert_eq!(rows(&db, live), ["丙", "甲"], "{copy}");
    }
}
