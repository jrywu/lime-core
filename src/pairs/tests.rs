use super::*;
use crate::fixture::{Fixture, open, rows};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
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

#[test]
fn the_later_decision_wins_in_a_merge() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    let other = open(&folder.database("other.db"));
    assert_eq!(merge(&db, "main"), Ok(None));
    for (db, list) in [
        (&db, "('a','own',1,5),('a','older',1,5),('a','newer',1,5),('a','equal',0,5),('a','same',1,5),('a','unknown',1,0),('a','both',0,0)"),
        (&other, "('a','new',1,7),('a','older',0,4),('a','newer',0,6),('a','equal',1,5),('a','same',0,5),('a','unknown',0,1),('a','both',1,0),('a','text',1,'x'),('a','far',1,2000000000),
            ('a','later',2,9),('','empty',1,9)"),
    ] {
        create(db).unwrap();
        run(db, &format!("INSERT INTO pair_decision VALUES{list}")).unwrap();
    }
    drop(other);
    common::attach(&db, "pack", &folder.path("other.db")).unwrap();
    db.write(|db| {
        assert_eq!(merge(db, "pack"), Ok(Some(Merged { added: 3, changed: 4, left: 2 })));
        // The second merge changes nothing.
        assert_eq!(merge(db, "pack"), Ok(Some(Merged { added: 0, changed: 0, left: 2 })));
        Ok(())
    })
    .unwrap();
    let expected = [
        "a|both|1|0", "a|equal|1|5", "a|far|1|1073741824", "a|new|1|7", "a|newer|0|6", "a|older|1|5", "a|own|1|5", "a|same|1|5", "a|text|1|0",
        "a|unknown|0|1",
    ];
    assert_eq!(rows(&db, ALL), expected);
}
