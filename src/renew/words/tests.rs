use super::*;
use crate::fixture::{Fixture, make_common, open as open_file, rows};
use crate::renew::tests::with_hook;
use std::panic::{AssertUnwindSafe, catch_unwind};

const WORDS: &str = "SELECT word,basescore,score FROM dictionary ORDER BY word";

#[test]
fn the_words_come_and_the_scores_of_the_user_stay() {
    let folder = Fixture::new();
    let (live, seed) = (folder.database("lime.db"), folder.database("seed.db"));
    make_common(&live);
    make_common(&seed);
    let sql = |path: &str, sql: &str| run(&open_file(path), sql).unwrap();
    let all = |sql: &str| rows(&open_file(&live), sql);
    let renew = || renew_parts(&live, &seed, 2, Duration::ZERO);

    // A seed without words changes nothing.
    assert_eq!((needed(&live, &seed), renew()), (Ok(false), Ok(false)));

    sql(
        &seed,
        "INSERT INTO dictionary(word,basescore) VALUES('a',50),('b',40),('c',30),('d',20),('e',10)",
    );
    sql(&seed, "INSERT INTO metadata VALUES('words_data','1')");
    // The user picked `b` and has a word that the list does not have.
    sql(&live, "INSERT INTO dictionary(word,basescore,score) VALUES('b',1,3),('mine',0,2)");

    // A stop after the first part
    let stopped = catch_unwind(AssertUnwindSafe(|| with_hook(|name| assert_ne!(name, "words", "stop"), renew)));
    assert!(stopped.is_err());
    assert_eq!(all(WORDS), ["a|50|0", "b|40|3", "mine|0|2"]);
    assert_eq!(needed(&live, &seed), Ok(true));

    // The next call brings the rest, and no word comes two times.
    assert_eq!(renew(), Ok(true));
    assert_eq!(all(WORDS), ["a|50|0", "b|40|3", "c|30|0", "d|20|0", "e|10|0", "mine|0|2"]);
    assert_eq!(all("SELECT value FROM metadata WHERE key='words_data'"), ["1"]);
    assert_eq!((needed(&live, &seed), renew()), (Ok(false), Ok(false)));

    // Another list
    sql(&seed, "UPDATE dictionary SET basescore=41 WHERE word='b'");
    sql(&seed, "INSERT INTO dictionary(word,basescore) VALUES('f',5)");
    sql(&seed, "UPDATE metadata SET value='2' WHERE key='words_data'");
    sql(&live, "UPDATE dictionary SET score=4 WHERE word='b'");
    assert_eq!(renew(), Ok(true));
    assert_eq!(all(WORDS), ["a|50|0", "b|41|4", "c|30|0", "d|20|0", "e|10|0", "f|5|0", "mine|0|2"]);

    // The search index of LIME up to 6.1.15
    sql(&live, "DROP TABLE dictionary");
    sql(&live, "CREATE VIRTUAL TABLE dictionary USING fts4(word)");
    sql(&live, "INSERT INTO dictionary(word) VALUES('a'),('old')");
    assert_eq!(renew(), Ok(true));
    assert_eq!(all(WORDS), ["a|50|0", "b|41|0", "c|30|0", "d|20|0", "e|10|0", "f|5|0"]);
    assert_eq!(
        all("SELECT name FROM sqlite_master WHERE tbl_name='dictionary' AND type='index' AND sql IS NOT NULL ORDER BY name"),
        ["dictionary_score_basescore_idx", "dictionary_word_idx"]
    );

    // The upgrade of a whole database brings them too.
    sql(&live, "DELETE FROM dictionary");
    assert_eq!(common::upgrade(&live, &seed), Ok(true));
    assert_eq!(all("SELECT count(*) FROM dictionary"), ["6"]);
    assert_eq!(all("PRAGMA integrity_check"), ["ok"]);
}
