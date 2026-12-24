use super::*;
use crate::common::run;
use crate::fixture::{Fixture, open};

#[path = "user.rs"]
mod user;

fn wide(text: &str) -> Word {
    text.encode_utf16().collect()
}

/// One file with all data, as in DIME, gives the same rows as the model and the learning file of LIME.
#[test]
fn two_files_are_one_dictionary() {
    let folder = Fixture::new();
    let paths = ["one.db", "model.db", "learning.db"].map(|name| folder.database(name));
    let [one, model, learning] = paths.each_ref().map(|path| {
        let db = open(path);
        run(&db, "DELETE FROM ngram").unwrap();
        db
    });
    let characters: Vec<char> = "天地人你我他好號氣器".chars().collect();
    let mut state = 1u32;
    let mut next = |limit: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as usize % limit
    };
    let mut contexts = vec![String::new()];
    for _ in 0..600 {
        let context = if next(2) == 0 { String::new() } else { characters[next(10)].to_string() };
        let word: String = (0..1 + next(3)).map(|_| characters[next(10)]).collect();
        let (base, uses) = (format!("-{}.5", 1 + next(6)), next(4));
        let (in_model, in_learning) = (next(3) > 0, next(3) == 0);
        let add = |db: &Connection, base: &str, uses: usize| {
            run(db, &format!("INSERT OR IGNORE INTO ngram VALUES('{context}','{word}',{base},{uses},NULL)")).unwrap();
        };
        let new = crate::common::count(&one, &format!("SELECT count(*) FROM ngram WHERE context='{context}' AND word='{word}'")) == Ok(0);
        if new && (in_model || in_learning) {
            add(&one, if in_model { &base } else { "NULL" }, if in_learning { uses } else { 0 });
            if in_model {
                add(&model, &base, 0);
            }
            if in_learning {
                add(&learning, "NULL", uses);
            }
        }
        contexts.push(context);
    }
    drop((one, model, learning));
    let mut one = Files::open(&paths[0], None, false).unwrap();
    let mut two = Files::open(&paths[1], Some(&paths[2]), false).unwrap();
    two.begin().unwrap();
    let sorted = |files: &mut Files, context: &str, head: &str| {
        let mut rows = files.scan(&wide(context), &wide(head)).unwrap();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    };
    let mut rows = 0;
    for character in &characters {
        let text = character.to_string();
        assert_eq!(one.lookup(&wide(&text)), two.lookup(&wide(&text)));
        for (context, head) in [("", &text), (text.as_str(), &String::new())] {
            let found = sorted(&mut two, context, head);
            assert_eq!(sorted(&mut one, context, head), found);
            rows += found.len();
        }
    }
    assert!(rows > 200);
    two.end();
}

/// The larger number of uses counts, and the score of the model has priority.
#[test]
fn the_two_rows_of_one_text() {
    let entry = |base, uses, order| Entry { base, uses, order };
    for (model, learned, wanted) in [
        (entry(-3.0, 0, 0), entry(-100.0, 2, 0), entry(-3.0, 2, 0)),
        (entry(-3.0, 5, 0), entry(-1.0, 2, -1), entry(-3.0, 5, -1)),
        (Entry::default(), entry(-4.0, 1, 0), entry(-4.0, 1, 0)),
        (entry(-3.0, 0, 0), Entry::default(), entry(-3.0, 0, 0)),
    ] {
        assert_eq!(combined(model, learned), wanted);
    }
}

/// A later version can write other negative marks. As in the model, the search does not see the uses of such a row.
#[test]
fn a_mark_of_a_later_version_hides_the_learned_row() {
    let folder = Fixture::new();
    let (model, learning) = (folder.database("model.db"), folder.database("learning.db"));
    for (mark, wanted) in [("NULL", (4, 0)), ("-1", (4, -1)), ("-3", (4, 0)), ("-2", (0, 0)), ("-9", (0, 0))] {
        let db = open(&learning);
        run(&db, "DELETE FROM ngram").unwrap();
        run(&db, &format!("INSERT INTO ngram VALUES('','天氣',NULL,4,{mark}),('','天器',NULL,4,{mark}),('天','器',NULL,4,{mark})")).unwrap();
        drop(db);
        let mut files = Files::open(&model, Some(&learning), false).unwrap();
        files.begin().unwrap();
        let (uses, order) = wanted;
        // The row of the model stays.
        assert_eq!(files.lookup(&wide("天氣")).unwrap(), Entry { base: -2.75, uses, order }, "{mark}");
        assert_eq!(files.lookup(&wide("天器")).unwrap(), Entry { uses, order, ..Entry::default() }, "{mark}");
        let mut words = |context: &str, head: &str| files.scan(&wide(context), &wide(head)).unwrap().len();
        assert_eq!((words("", "天"), words("天", "")), if uses > 0 { (2, 1) } else { (1, 0) }, "{mark}");
        files.end();
    }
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
