use super::*;
use crate::fixture::{Fixture, make_common, rows};
use crate::model::ANY_GENERATION;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn run(model: &Model, sql: &str) {
    crate::common::run(&model.db, sql).unwrap();
}

/// A common database with a small table. The rows are not in the order of their scores.
fn table(folder: &Fixture) -> Model {
    let path = folder.database("lime.db");
    make_common(&path);
    let model = Model::open(&path, "", false, false).unwrap();
    run(&model, "DELETE FROM cj");
    run(&model, "INSERT INTO cj(_id,code,word,score,basescore) VALUES(1,'a','曰',0,10),(2,'a','日',0,900),(3,'ab','冐',0,0),
        (4,'ab','明',0,700),(5,'abc','暝',0,3),(6,'b','月',0,800),(7,'ab','𠀀',0,0),(8,'cb','明',0,0),(9,'a[b','鎖',0,1)");
    model
}

fn find(model: &mut Model, search: Search, text: &str) -> String {
    let mut found = Vec::new();
    model.cj_rows(search, &wide(text), |id, code, word| {
        found.push(format!("{id}{}{}", String::from_utf16(code).unwrap(), String::from_utf16(word).unwrap()));
    })
    .unwrap();
    found.join(" ")
}

/// The selections in `ngram`
const PLACES: &str = "SELECT context,word,userscore FROM ngram WHERE context GLOB '@#cj/*' ORDER BY context,word";

fn pick(model: &mut Model, code: &str, word: &str) -> Result<()> {
    model.learn(&[(&wide(&format!("^#c/{code}")), &wide(word))], 0, ANY_GENERATION)
}

#[test]
fn each_search_has_its_order() {
    let folder = Fixture::new();
    let mut model = table(&folder);
    assert!(model.cj_ready());
    for (search, text, expected) in [
        (Search::Supplied, "ab", "4ab明 3ab冐 7ab𠀀"),
        (Search::Exact, "ab", "4ab明 3ab冐 7ab𠀀"),
        (Search::Exact, "a", "2a日 1a曰"),
        (Search::Exact, "", ""),
        (Search::Exact, "a*", ""),
        (Search::Codes, "a*", "2a日 1a曰 9a[b鎖 4ab明 3ab冐 7ab𠀀 5abc暝"),
        (Search::Codes, "*b", "9a[b鎖 4ab明 3ab冐 7ab𠀀 6b月 8cb明"),
        (Search::Pattern, "a*", "2a日 4ab明 1a曰 5abc暝 9a[b鎖 3ab冐 7ab𠀀"),
        (Search::Pattern, "a?", "4ab明 3ab冐 7ab𠀀"),
        (Search::Pattern, "?b", "4ab明 3ab冐 7ab𠀀 8cb明"),
        (Search::Pattern, "*b", "6b月 4ab明 9a[b鎖 3ab冐 7ab𠀀 8cb明"),
        (Search::Pattern, "a[*", "9a[b鎖"),
        (Search::Pattern, "x*", ""),
        (Search::Word, "明", "4ab明 8cb明"),
        (Search::Word, "𠀀", "7ab𠀀"),
        (Search::Word, "無", ""),
    ] {
        assert_eq!(find(&mut model, search, text), expected, "{search:?} {text}");
        assert_eq!(Search::from_number(search as i32), Some(search));
    }
    assert_eq!((Search::from_number(-1), Search::from_number(5)), (None, None));
}

/// The added rows are the rows with a negative `basescore`.
#[test]
fn an_added_row_never_takes_the_place_of_another_row() {
    let folder = Fixture::new();
    let mut model = table(&folder);
    run(&model, "INSERT INTO cj(_id,code,word,score,basescore) VALUES(20,'aa','車',0,-1),(21,'ab','丶',0,-1),(22,'ab','门',0,-1),
        (23,'zx','丶',0,-1),(24,'!','明',0,-1),(25,'!','！',0,-1)");
    run(&model, "INSERT INTO ngram(context,word,basescore) VALUES('','丶',-7)");
    // The live list has the old rows in their old order.
    assert_eq!(find(&mut model, Search::Codes, "a*"), "2a日 1a曰 9a[b鎖 4ab明 3ab冐 7ab𠀀 5abc暝 20aa車 21ab丶 22ab门");
    assert_eq!(find(&mut model, Search::Codes, "z*"), "23zx丶");
    assert_eq!(find(&mut model, Search::Pattern, "a*"), "2a日 4ab明 1a曰 5abc暝 9a[b鎖 3ab冐 7ab𠀀 20aa車 21ab丶 22ab门");
    assert_eq!(find(&mut model, Search::Exact, "ab"), "4ab明 3ab冐 7ab𠀀 21ab丶 22ab门");
    // The language model knows 丶, so 智慧選字 could prefer it.
    assert_eq!(find(&mut model, Search::Supplied, "ab"), "4ab明 3ab冐 7ab𠀀 22ab门");
    assert_eq!(find(&mut model, Search::Supplied, "zx"), "23zx丶");
    assert_eq!(find(&mut model, Search::Word, "明"), "4ab明 8cb明");
    assert_eq!(find(&mut model, Search::Word, "！"), "25!！");
    // A phrase ends at a mark. A Chinese character in the same list would change this, but another mark does not.
    run(&model, "INSERT INTO cj(_id,code,word,score,basescore) VALUES(26,'xi','、',0,0),(27,'xi','广',0,-1),(28,'xi','‧',0,-1)");
    assert_eq!(find(&mut model, Search::Supplied, "xi"), "26xi、 28xi‧");
    assert_eq!(find(&mut model, Search::Exact, "xi"), "26xi、 27xi广 28xi‧");
    // A selection of the user changes nothing. The count can also come from a phone.
    pick(&mut model, "ab", "丶").unwrap();
    assert_eq!(find(&mut model, Search::Codes, "a*"), "2a日 1a曰 9a[b鎖 4ab明 3ab冐 7ab𠀀 5abc暝 20aa車 21ab丶 22ab门");
    assert_eq!(find(&mut model, Search::Exact, "ab"), "4ab明 3ab冐 7ab𠀀 21ab丶 22ab门");
    assert_eq!(find(&mut model, Search::Supplied, "ab"), "4ab明 3ab冐 7ab𠀀 22ab门");
    pick(&mut model, "xi", "广").unwrap();
    assert_eq!(find(&mut model, Search::Supplied, "xi"), "26xi、 28xi‧");
}

#[test]
fn a_selection_counts_and_moves_no_row() {
    let folder = Fixture::new();
    let mut model = table(&folder);
    let others = "SELECT * FROM ngram WHERE context NOT GLOB '@#cj/*' ORDER BY context,word";
    let before = rows(&model.db, others);
    pick(&mut model, "ab", "冐").unwrap();
    assert_eq!(rows(&model.db, PLACES), ["@#cj/ab|冐|1"]);
    assert_eq!(find(&mut model, Search::Exact, "ab"), "4ab明 3ab冐 7ab𠀀");
    assert_eq!(find(&mut model, Search::Codes, "a*"), "2a日 1a曰 9a[b鎖 4ab明 3ab冐 7ab𠀀 5abc暝");
    assert_eq!(find(&mut model, Search::Pattern, "ab*"), "4ab明 5abc暝 3ab冐 7ab𠀀");
    assert_eq!(find(&mut model, Search::Supplied, "ab"), "4ab明 3ab冐 7ab𠀀");
    pick(&mut model, "cb", "明").unwrap();
    assert_eq!(find(&mut model, Search::Word, "明"), "4ab明 8cb明");
    for _ in 0..2 {
        pick(&mut model, "ab", "明").unwrap();
    }
    assert_eq!(find(&mut model, Search::Exact, "ab"), "4ab明 3ab冐 7ab𠀀");
    // No other row of `ngram` changes, and the table does not change.
    assert_eq!(rows(&model.db, others), before);
    assert_eq!(rows(&model.db, "SELECT count(*),total(score) FROM cj"), ["9|0.0"]);
    // A row of LIME can have no score, and a count can be at the limit.
    run(&model, "UPDATE cj SET score=NULL,basescore=NULL WHERE _id=7");
    run(&model, "UPDATE ngram SET userscore=1000000 WHERE context='@#cj/ab' AND word='明'");
    pick(&mut model, "ab", "𠀀").unwrap();
    pick(&mut model, "ab", "明").unwrap();
    // A word that is not in the table, for example from the file of the user
    pick(&mut model, "ab", "日").unwrap();
    assert_eq!(rows(&model.db, PLACES), ["@#cj/ab|冐|1", "@#cj/ab|明|1000000", "@#cj/ab|𠀀|1", "@#cj/cb|明|1"]);
}

/// DIME 2.0 counted in the column `score`. The user can go back to it and come again.
#[test]
fn an_upgrade_takes_the_selections_of_dime_2() {
    let folder = Fixture::new();
    let mut model = table(&folder);
    let path = folder.path("lime.db");
    let upgrade = || crate::common::upgrade(&path, &folder.path("missing.db"));
    // The fixture has version 105, so the first upgrade takes the step to 106. The second one has nothing to do.
    assert_eq!((upgrade(), upgrade()), (Ok(true), Ok(false)));
    assert_eq!(rows(&model.db, PLACES), [""; 0]);
    run(&model, "UPDATE cj SET score=4 WHERE _id=3");
    run(&model, "UPDATE cj SET score=2147483647 WHERE _id=1");
    assert_eq!(find(&mut model, Search::Exact, "ab"), "4ab明 3ab冐 7ab𠀀");
    assert_eq!((upgrade(), upgrade()), (Ok(true), Ok(false)));
    assert_eq!(rows(&model.db, PLACES), ["@#cj/a|曰|1000000", "@#cj/ab|冐|4"]);
    assert_eq!(find(&mut model, Search::Exact, "ab"), "4ab明 3ab冐 7ab𠀀");
    pick(&mut model, "ab", "冐").unwrap();
    // DIME 2.0 raises the column again. The larger number counts.
    run(&model, "UPDATE cj SET score=5 WHERE _id=3");
    assert_eq!(upgrade(), Ok(false));
    run(&model, "UPDATE cj SET score=9 WHERE _id IN (3,4)");
    assert_eq!(upgrade(), Ok(true));
    assert_eq!(rows(&model.db, PLACES), ["@#cj/a|曰|1000000", "@#cj/ab|冐|9", "@#cj/ab|明|9"]);
}

#[test]
fn a_selection_is_in_the_transaction_of_the_learning() {
    let folder = Fixture::new();
    let mut model = table(&folder);
    let (context, word, row) = (wide("@#c/ab"), wide("明"), wide("^#c/ab"));
    model.learn(&[(&[], &word), (&context, &word), (&row, &word)], 1, ANY_GENERATION).unwrap();
    assert_eq!(rows(&model.db, PLACES), ["@#cj/ab|明|1"]);
    assert_eq!(model.lookup(&context, &word).unwrap().uses, 1);
    // An error takes back the selection too.
    assert!(model.learn(&[(&row, &word), (&context, &[])], 0, ANY_GENERATION).is_err());
    assert_eq!(model.learn(&[(&row, &word)], 0, 7), Err(crate::common::OUTDATED));
    assert_eq!(rows(&model.db, PLACES), ["@#cj/ab|明|1"]);
}

#[test]
fn a_database_without_the_table_and_a_read_only_file() {
    let folder = Fixture::new();
    let old = folder.database("old.db");
    let mut model = Model::open(&old, "", false, false).unwrap();
    assert!(!model.cj_ready());
    assert_eq!(model.cj_rows(Search::Exact, &wide("a"), |_, _, _| panic!()), Err(1));
    pick(&mut model, "a", "日").unwrap();
    let mut full = table(&folder);
    run(&full, "DELETE FROM cj");
    assert!(!full.cj_ready());
    drop(full);
    let path = folder.path("lime.db");
    let mut reader = Model::open(&path, "", true, false).unwrap();
    assert_eq!(pick(&mut reader, "a", "日"), Err(1));
}

/// The next upgrade writes the rows of an unfinished table again, so a selection there would be lost.
#[test]
fn an_unfinished_table_is_not_ready_and_gets_no_selection() {
    let folder = Fixture::new();
    let mut model = table(&folder);
    run(&model, "INSERT OR REPLACE INTO metadata(key,value) VALUES('unfinished_tables','cj5,cj,related')");
    assert!(!model.cj_ready());
    pick(&mut model, "ab", "冐").unwrap();
    assert!(rows(&model.db, PLACES).is_empty());
    // Another unfinished table has no effect.
    run(&model, "UPDATE metadata SET value='cj5,related' WHERE key='unfinished_tables'");
    assert!(model.cj_ready());
    pick(&mut model, "ab", "冐").unwrap();
    assert_eq!(rows(&model.db, PLACES), ["@#cj/ab|冐|1"]);
}
