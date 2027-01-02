use super::*;
use crate::common::run;
use crate::fixture::{Fixture, open};

#[path = "user.rs"]
mod user;

fn wide(text: &str) -> Word {
    text.encode_utf16().collect()
}

/// A later version can write other negative marks. As in the model of DIME, the search does not see such a row.
#[test]
fn a_mark_of_a_later_version_hides_the_row() {
    let folder = Fixture::new();
    let database = folder.database("lime.db");
    for (mark, wanted) in [("NULL", (4, 0)), ("-1", (4, -1)), ("-3", (4, 0)), ("-2", (0, 0)), ("-9", (0, 0))] {
        let db = open(&database);
        run(&db, "DELETE FROM ngram").unwrap();
        run(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天氣',-2.75,4,{mark}),('','天器',NULL,4,{mark}),('天','器',NULL,4,{mark})")).unwrap();
        drop(db);
        let mut files = Files::open(&database, false).unwrap();
        files.begin().unwrap();
        let (uses, order) = wanted;
        let base = if uses > 0 { -2.75 } else { Entry::default().base };
        assert_eq!(files.lookup(&wide("天氣")).unwrap(), Entry { base, uses, order }, "{mark}");
        assert_eq!(files.lookup(&wide("天器")).unwrap(), Entry { uses, order, ..Entry::default() }, "{mark}");
        let mut words = |context: &str, head: &str| files.scan(&wide(context), &wide(head)).unwrap().len();
        assert_eq!((words("", "天"), words("天", "")), if uses > 0 { (2, 1) } else { (0, 0) }, "{mark}");
        files.end();
    }
}

/// After an update from LIME 6, the user types before the model is complete: without `ngram`, with an empty one, and with a half of the
/// model. One session sees each of these states, and none has a phrase that the half model would give.
#[test]
fn a_session_works_before_the_model_is_complete() {
    let folder = Fixture::new();
    let database = folder.database("lime.db");
    let write = |sql: &str| run(&open(&database), sql).unwrap();
    write("DROP TABLE ngram");
    write("DROP TABLE IF EXISTS metadata");
    let mut files = Files::open(&database, true).unwrap();
    let mut look = || {
        files.begin().unwrap();
        let mut one = |word: &str| {
            let found = files.lookup(&wide(word)).unwrap();
            (found.base == Entry::default().base, found.uses)
        };
        let words = (one("天氣"), one("你好"));
        let count = files.scan(&[], &wide("天")).unwrap().len();
        files.end();
        (words, count)
    };
    let (none, learned) = ((true, 0), (true, 3));
    assert_eq!(look(), ((none, none), 0), "no table");
    common::add_ngram(&open(&database)).unwrap();
    assert_eq!(look(), ((none, none), 0), "an empty table");
    write("INSERT INTO ngram(context,word,basescore,userscore) VALUES('','天氣',-2.75,0),('','你好',-3.5,3),('','天天',NULL,1)");
    assert_eq!(look(), ((none, learned), 1), "a half of the model");
    write("INSERT OR REPLACE INTO metadata VALUES('ngram_data','1')");
    assert_eq!(look(), (((false, 0), (false, 3)), 2), "the complete model");
    // A backup has no model. After its restore, the same is true.
    write("DELETE FROM metadata WHERE key='ngram_data'");
    assert_eq!(look(), ((none, learned), 1), "a restored backup");
}

/// The list of codes has each code that the search reads for keys without a second tone.
#[test]
fn the_wanted_codes_are_complete() {
    struct Record(Vec<Word>);
    impl Table for &mut Record {
        fn longest(&self, _: Column) -> usize {
            3
        }
        fn rows(&mut self, _: Column, code: &[u16]) -> Result<Vec<Row>> {
            self.0.push(code.to_vec());
            let full: &[&str] = match String::from_utf16(code).unwrap().as_str() {
                "su" => &["su3", "su4"],
                "cl" => &["cl3"],
                "5" => &["5"],
                "j" => &["j", "j3"],
                "wu0" => &["wu0"],
                "u" => &["u"],
                _ => &[],
            };
            Ok(full.iter().map(|code| Row { code: wide(code), word: wide("字") }).collect())
        }
    }
    impl Dictionary for Record {
        fn lookup(&mut self, _: &[u16]) -> Result<Entry> {
            Ok(Entry::default())
        }
        fn scan(&mut self, _: &[u16], _: &[u16]) -> Result<Rows> {
            Ok(Vec::new())
        }
    }
    for (keys, more) in [("su3c", 0), ("sucl3w", 0), ("su3wu", 0), ("su3cl3wu0", 0), ("suclwu0", 0), ("su cl wu0 ", 0), ("5 j wu0", 0), ("sucl  wu0", 0)] {
        for phonetic in [true, false] {
            let mut table = Record(Vec::new());
            let mut search = Search::new(0.0);
            let keys = wide(keys);
            if phonetic {
                search.update(&mut Record(Vec::new()), &mut Phonetic(&mut table), &[], &keys).unwrap();
                search.complete(&mut Record(Vec::new()), &mut Phonetic(&mut table)).unwrap();
            } else {
                search.update(&mut Record(Vec::new()), &mut Plain(&mut table), &[], &keys).unwrap();
            }
            let wanted: HashSet<_> = codes::wanted(phonetic, if phonetic { 4 } else { 3 }, &keys).into_iter().collect();
            let missing: HashSet<_> = table.0.iter().filter(|code| !wanted.contains(*code)).map(|c| String::from_utf16_lossy(c)).collect();
            assert_eq!(missing.len(), more, "{} {missing:?}", String::from_utf16_lossy(&keys));
        }
    }
}
