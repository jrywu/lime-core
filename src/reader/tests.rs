use super::*;
use crate::fixture::{Fixture, make_common, open};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn run(db: &Connection, sql: &str) {
    common::run(db, sql).unwrap();
}

/// The codes of a word that a program can show
#[test]
fn a_code_with_a_key_without_a_name() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    run(&db, "INSERT INTO array(code,word,basescore) VALUES('w0','ㄅ',0),('w','ㄅ',0),('=<','ㄅ',9),('=<','〈',0),('<','〈',0),('q','一',0),('W=','一',0)");
    run(&db, "INSERT INTO cj5(code,word,basescore) VALUES('!','難',9),('x','難',0),('a1','難',0)");
    run(&db, "INSERT INTO wb(code,word) VALUES('/','難'),('x','難')");
    let mut codes = |table: &str, word: &str| find(&mut db, &[source(table, Order::Table)], Search::Word, &[word]).replace(word, "");
    // Without names, each code counts.
    assert_eq!(codes("array", "ㄅ"), "00:=< 00:w0 00:w");
    assert_eq!(codes("wb", "難"), "00:/ 00:x");
    // The keys of 倉頡 are the letters. A digit shows itself.
    assert_eq!(codes("cj5", "難"), "00:x 00:a1");
    let names = |db: &Connection, keys: &str, names: &str| {
        run(db, "DELETE FROM im WHERE code='array'");
        run(db, &format!("INSERT INTO im(code,title,desc) VALUES('array','imkeys','{keys}'),('array','imkeynames','{names}')"));
    };
    names(&db, "QW=", "1⇡|2⇡|");
    let mut codes = |word: &str| find(&mut db, &[source("array", Order::Table)], Search::Word, &[word]).replace(word, "");
    assert_eq!(codes("ㄅ"), "00:w0 00:w");
    assert_eq!(codes("一"), "00:q");
    // A word without a better code keeps all codes.
    assert_eq!(codes("〈"), "00:=< 00:<");
    // The numbers of the keys and of the names are different.
    names(&db, "QW=", "1⇡|2⇡");
    assert_eq!(find(&mut db, &[source("array", Order::Table)], Search::Word, &["一"]), "00:q一 00:W=一");
    run(&db, "DROP TABLE im");
    assert_eq!(find(&mut db, &[source("cj5", Order::Table)], Search::Word, &["難"]), "00:x難 00:a1難");
}

/// Small tables. The rows are not in the order of their scores or places.
fn tables(folder: &Fixture) -> Connection {
    let path = folder.database("lime.db");
    make_common(&path);
    let db = open(&path);
    common::create_desktop(&db).unwrap();
    for sql in [
        "INSERT INTO phonetic(_id,code,code3r,word,score,basescore) VALUES(1,'5j/','5j/','中',0,9),(2,'5j/4','5j/','種',7,8),
            (3,'5j/4','5j/','重',0,8),(4,'5j/4','5j/','中心',9,1),(5,'5','5','知',0,20),(6,'5k4','5k','這',NULL,NULL),
            (7,'5k4','5k',NULL,0,9),(8,'5k4','5k','',0,9),(9,'5k4','5k',' ',0,9),(10,'5k4',NULL,'　',0,0),(11,NULL,NULL,'無碼',0,0),
            (12,'5*','5*','星',0,0),(13,'5j[','5j[','括',0,0)",
        "INSERT INTO array_ext_b(_id,code,position,word) VALUES(1,'ab',2,'𠀁'),(2,'ab',1,'𠀀'),(3,'b',1,'𠀀'),(4,'a',1,'𠀂')",
        "INSERT INTO array_ext_cd(_id,code,position,word) VALUES(1,'ab',1,'𪜀')",
        "INSERT INTO array_shortcode(code,position,word) VALUES('a',1,'⎔'),('a',2,'一')",
        "INSERT INTO ngram(context,word,userscore) VALUES('@#phonetic/5j/4','種',7),('@#phonetic/5j/4','中心',9),('@#cj/5j/4','重',99),
            ('@#phonetic/5j/','重',99),('','重',99)",
    ] {
        run(&db, sql);
    }
    db
}

fn source(name: &str, order: Order) -> Source {
    Source::new(name, order, false).unwrap()
}

fn find(db: &mut Connection, sources: &[Source], search: Search, texts: &[&str]) -> String {
    let texts: Vec<_> = texts.iter().map(|text| wide(text)).collect();
    let texts: Vec<_> = texts.iter().map(Vec::as_slice).collect();
    let mut found = Vec::new();
    let state = rows(db, sources, search, &texts, |row| {
        let place = if row.place == 0 { String::new() } else { format!("#{}", row.place) };
        found.push(format!("{}{}:{}{}{place}", row.table, row.text, String::from_utf16_lossy(row.code), String::from_utf16_lossy(row.word)));
        true
    });
    assert_eq!(state, Ok(State::Complete));
    found.join(" ")
}

#[test]
fn each_search_and_order() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    for (order, search, text, expected) in [
        (Order::Table, Search::Exact, "5j/4", "00:5j/4種 00:5j/4重 00:5j/4中心"),
        (Order::Selected, Search::Exact, "5j/4", "00:5j/4中心 00:5j/4種 00:5j/4重"),
        (Order::Lime, Search::Exact, "5j/4", "00:5j/4種 00:5j/4重 00:5j/4中心"),
        (Order::Entered, Search::Toneless, "5j/", "00:5j/中 00:5j/4種 00:5j/4重 00:5j/4中心"),
        (Order::Table, Search::Toneless, "5j/", "00:5j/中 00:5j/4種 00:5j/4重 00:5j/4中心"),
        // A row can have a space, for example for a key of the space sign. A row without a word has no effect.
        (Order::Table, Search::Exact, "5k4", "00:5k4  00:5k4這 00:5k4　"),
        (Order::Table, Search::Exact, "5*", "00:5*星"),
        (Order::Table, Search::Exact, "", ""),
        (Order::Table, Search::Pattern, "5j*", "00:5j/中 00:5j/4種 00:5j/4重 00:5j/4中心 00:5j[括"),
        (Order::Table, Search::Pattern, "5j[*", "00:5j[括"),
        (Order::Table, Search::Pattern, "5?", "00:5*星"),
        (Order::Table, Search::Pattern, "?j/", "00:5j/中"),
        (Order::Selected, Search::Pattern, "*4", "00:5j/4中心 00:5j/4種 00:5k4  00:5j/4重 00:5k4這 00:5k4　"),
        (Order::Table, Search::Codes, "5*", "00:5知 00:5*星 00:5j/中 00:5j/4種 00:5j/4重 00:5j/4中心 00:5j[括 00:5k4  00:5k4這 00:5k4　"),
        // The start has no wildcard, and its own code is not a result.
        (Order::Table, Search::Beginning, "5j", "00:5j/中 00:5j/4種 00:5j/4重 00:5j/4中心 00:5j[括"),
        (Order::Selected, Search::Beginning, "5j/", "00:5j/4中心 00:5j/4種 00:5j/4重"),
        (Order::Table, Search::Beginning, "5*", ""),
        (Order::Table, Search::Word, "重", "00:5j/4重"),
        (Order::Table, Search::Word, "無碼", ""),
        (Order::Table, Search::Word, "無", ""),
    ] {
        assert_eq!(find(&mut db, &[source("phonetic", order)], search, &[text]), expected, "{order:?} {search:?} {text}");
    }
}

#[test]
fn a_list_of_tables_and_texts() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    let list = [source("array_ext_b", Order::Table), source("array_ext_cd", Order::Selected)];
    for (search, texts, expected) in [
        (Search::Exact, &["ab"][..], "00:ab𠀀#1 00:ab𠀁#2 10:ab𪜀#1"),
        (Search::Exact, &["b", "ab", "x"], "00:b𠀀#1 01:ab𠀀#1 01:ab𠀁#2 11:ab𪜀#1"),
        // The order of the file
        (Search::Pattern, &["*"], "00:ab𠀁#2 00:ab𠀀#1 00:b𠀀#1 00:a𠀂#1 10:ab𪜀#1"),
        (Search::Codes, &["*"], "00:a𠀂#1 00:ab𠀀#1 00:ab𠀁#2 00:b𠀀#1 10:ab𪜀#1"),
        (Search::Word, &["𠀀"], "00:ab𠀀#1 00:b𠀀#1"),
        (Search::Toneless, &["ab"], ""),
        (Search::Exact, &[], ""),
    ] {
        assert_eq!(find(&mut db, &list, search, texts), expected, "{search:?} {texts:?}");
    }
    assert_eq!(find(&mut db, &[source("array_shortcode", Order::Table)], Search::Exact, &["a"]), "00:a⎔#1 00:a一#2");
}

#[test]
fn a_stop_and_the_scores() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    let mut found = Vec::new();
    let texts = [wide("5j/4"), wide("5")];
    let texts = texts.each_ref().map(Vec::as_slice);
    rows(&mut db, &[source("phonetic", Order::Selected)], Search::Exact, &texts, |row| {
        found.push((row.id, row.score, row.base));
        found.len() < 2
    })
    .unwrap();
    assert_eq!(found, [(4, 9, 1), (2, 7, 8)]);
    // The next call starts at the first row again.
    assert_eq!(find(&mut db, &[source("phonetic", Order::Table)], Search::Exact, &["5"]), "00:5知");
    // NULL counts as 0.
    rows(&mut db, &[source("phonetic", Order::Table)], Search::Word, &[&wide("這")], |row| {
        assert_eq!((row.id, row.score, row.base), (6, 0, 0));
        true
    })
    .unwrap();
    assert_eq!(longest(&mut db, &source("phonetic", Order::Table)), Ok([4, 3]));
    assert_eq!(longest(&mut db, &source("array_shortcode", Order::Table)), Ok([1, 0]));
}

/// The selections are in `ngram`. Only a file of LIME 6 without this table has them in the column `score`.
#[test]
fn the_place_of_the_selections() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    let list = |db: &mut Connection, order| find(db, &[source("phonetic", order)], Search::Exact, &["5j/4"]).replace("00:5j/4", "");
    run(&db, "UPDATE phonetic SET score=100 WHERE word='重'");
    assert_eq!(list(&mut db, Order::Selected), "中心 種 重");
    run(&db, "DELETE FROM ngram WHERE context='@#phonetic/5j/4' AND word='中心'");
    assert_eq!((list(&mut db, Order::Selected), list(&mut db, Order::Lime)), ("種 重 中心".into(), "種 重 中心".into()));
    run(&db, "DROP TABLE ngram");
    assert_eq!((list(&mut db, Order::Selected), list(&mut db, Order::Lime)), ("重 中心 種".into(), "重 種 中心".into()));
}

#[test]
fn the_information_and_the_longest_code() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    run(&db, "DELETE FROM im WHERE code='phonetic' AND title LIKE 'imkey%'");
    run(&db, "INSERT INTO im(code,title,desc) VALUES('phonetic','imkeys','1q'),('phonetic','imkeynames','ㄅ|ㄆ'),('phonetic','selkey',NULL)");
    let phonetic = source("phonetic", Order::Table);
    for (title, value) in [("imkeys", Some("1q")), ("imkeynames", Some("ㄅ|ㄆ")), ("selkey", Some("")), ("other", None), ("' OR 1=1 --", None)] {
        assert_eq!(info(&mut db, &phonetic, title), Ok(value.map(wide)), "{title}");
    }
    assert_eq!(info(&mut db, &source("array_shortcode", Order::Table), "imkeys"), Ok(None));
    assert_eq!(longest(&mut db, &phonetic), Ok([4, 3]));
    assert_eq!(longest(&mut db, &source("array_ext_cd", Order::Table)), Ok([2, 0]));
}

#[test]
fn a_table_that_is_not_ready() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    let sources = [source("phonetic", Order::Table), source("array_phrase", Order::Table)];
    let missing = |db: &mut Connection, sources: &[Source]| {
        rows(db, sources, Search::Exact, &[&wide("5")], |_| panic!()).unwrap() == State::Missing
    };
    // One table without rows is enough.
    assert!(missing(&mut db, &sources));
    assert_eq!(state(&mut db, &sources[..1]), Ok(State::Complete));
    run(&db, "INSERT INTO metadata(key,value) VALUES('unfinished_tables','cj,phonetic')");
    assert!(missing(&mut db, &sources[..1]));
    run(&db, "UPDATE metadata SET value='array_ext_b' WHERE key='unfinished_tables'");
    assert_eq!(state(&mut db, &sources[..1]), Ok(State::Complete));
    assert!(missing(&mut db, &[source("array_ext_b", Order::Table)]));
    run(&db, "DROP TABLE metadata");
    assert_eq!(state(&mut db, &sources[..1]), Ok(State::Complete));
    run(&db, "DROP TABLE array_phrase");
    assert!(missing(&mut db, &sources));
    assert!(Source::new("ngram", Order::Table, false).is_none() && Source::new("array]", Order::Table, false).is_none());
}

#[test]
fn a_table_of_another_supplier() {
    let folder = Fixture::new();
    let mut db = tables(&folder);
    let supplied = [Source::new("phonetic", Order::Table, true).unwrap()];
    assert!(Source::new("ez", Order::Table, true).is_none());
    assert_eq!(state(&mut db, &supplied), Ok(State::Missing));
    for (version, expected) in [
        ("lime-core-phonetic-1a", State::Complete),
        ("lime-core-phonetic-1a-lime", State::Missing),
        ("lime-core-array-1a", State::Missing),
        ("20260101", State::Missing),
    ] {
        run(&db, "DELETE FROM im WHERE code='phonetic'");
        run(&db, &format!("INSERT INTO im(code,title,desc) VALUES('phonetic','version','{version}')"));
        assert_eq!(state(&mut db, &supplied), Ok(expected), "{version}");
    }
    assert_eq!(state(&mut db, &[source("phonetic", Order::Table)]), Ok(State::Complete));
}

#[test]
fn a_connection_that_cannot_write_and_a_busy_database() {
    let folder = Fixture::new();
    let db = tables(&folder);
    run(&db, "PRAGMA query_only=ON");
    let mut db = db;
    assert_eq!(find(&mut db, &[source("phonetic", Order::Table)], Search::Pattern, &["?"]), "00:5知");
    let mut reader = Connection::open(&folder.path("lime.db"), true).unwrap();
    assert_eq!(find(&mut reader, &[source("phonetic", Order::Table)], Search::Pattern, &["?"]), "00:5知");
    let other = open(&folder.path("lime.db"));
    run(&other, "BEGIN EXCLUSIVE");
    let result = rows(&mut reader, &[source("phonetic", Order::Table)], Search::Exact, &[&wide("5")], |_| true);
    assert_eq!(result.map_err(|error| error & 255), Err(5));
}

#[test]
fn a_code_uses_the_index() {
    let folder = Fixture::new();
    let db = tables(&folder);
    for (name, order, search) in [
        ("phonetic", Order::Table, Search::Exact),
        ("phonetic", Order::Table, Search::Beginning),
        ("phonetic", Order::Table, Search::Codes),
        ("phonetic", Order::Table, Search::Pattern),
        ("cj", Order::Selected, Search::Exact),
        ("cj", Order::Selected, Search::Codes),
        ("cj", Order::Selected, Search::Pattern),
        ("dayi", Order::Entered, Search::Exact),
        ("dayi", Order::Entered, Search::Pattern),
        ("array40", Order::Table, Search::Exact),
        ("array_phrase", Order::Table, Search::Exact),
        ("array_phrase", Order::Table, Search::Pattern),
        ("array_special", Order::Table, Search::Word),
    ] {
        let sql = CString::new(format!("EXPLAIN QUERY PLAN {}", statement(&source(name, order), search, false, &[]))).unwrap();
        let mut stmt = db.once(&sql).unwrap();
        assert!(stmt.next().unwrap());
        let plan = String::from_utf16(&stmt.text(3).unwrap()).unwrap();
        assert!(plan.contains(&format!("{name}_idx_")), "{plan}");
    }
}

/// A restored file of an old version can lack a column. Its default value counts, and the other columns stay.
#[test]
fn a_missing_column_has_its_default_value() {
    for (column, selected, toneless, scores) in [
        ("code3r", "00:5j/4中心 00:5j/4種 00:5j/4重", "", "9,1 7,8 0,8"),
        ("score", "00:5j/4中心 00:5j/4種 00:5j/4重", "00:5j/中 00:5j/4種 00:5j/4重 00:5j/4中心", "9,1 7,8 0,8"),
        ("basescore", "00:5j/4中心 00:5j/4種 00:5j/4重", "00:5j/4中心 00:5j/4種 00:5j/中 00:5j/4重", "9,0 7,0 0,0"),
    ] {
        let folder = Fixture::new();
        let mut db = tables(&folder);
        let table = source("phonetic", Order::Selected);
        // The first search is before the change, so its statement is a kept one.
        assert!(!find(&mut db, &[table], Search::Exact, &["5j/4"]).is_empty());
        let names = ["_id", "code", "code3r", "word", "score", "basescore"].into_iter().filter(|name| *name != column);
        let names = names.collect::<Vec<_>>().join(",");
        run(&db, &format!("CREATE TABLE short AS SELECT {names} FROM phonetic"));
        run(&db, "DROP TABLE phonetic");
        run(&db, "ALTER TABLE short RENAME TO phonetic");
        for _ in 0..2 {
            assert_eq!(find(&mut db, &[table], Search::Exact, &["5j/4"]), selected, "{column}");
        }
        assert_eq!(find(&mut db, &[source("phonetic", Order::Lime)], Search::Exact, &["5k4"]).len(), "00:5k4  00:5k4這 00:5k4　".len());
        let found = find(&mut db, &[source("phonetic", if column == "score" { Order::Table } else { Order::Selected })], Search::Toneless, &["5j/"]);
        assert_eq!(found, toneless, "{column}");
        for search in [Search::Codes, Search::Pattern, Search::Beginning, Search::Word] {
            assert!(!find(&mut db, &[table], search, &[if search == Search::Word { "種" } else { "5j*" }, "5j"]).is_empty() , "{column} {search:?}");
        }
        assert_eq!(longest(&mut db, &table), Ok([4, if column == "code3r" { 4 } else { 3 }]), "{column}");
        let mut found = Vec::new();
        rows(&mut db, &[table], Search::Exact, &[&wide("5j/4")], |row| {
            found.push(format!("{},{}", row.score, row.base));
            true
        })
        .unwrap();
        assert_eq!(found.join(" "), scores, "{column}");
    }
    // The old form of `array_special` has no places.
    let folder = Fixture::new();
    let mut db = tables(&folder);
    run(&db, "DROP TABLE array_special");
    run(&db, "CREATE TABLE array_special(_id INTEGER PRIMARY KEY, code TEXT, word TEXT)");
    run(&db, "INSERT INTO array_special VALUES(2,'a','乙'),(1,'a','甲')");
    assert_eq!(find(&mut db, &[source("array_special", Order::Table)], Search::Exact, &["a"]), "00:a甲 00:a乙");
    // A table without a code or a word is not usable.
    run(&db, "DROP TABLE array_special");
    run(&db, "CREATE TABLE array_special(_id INTEGER PRIMARY KEY, code TEXT)");
    run(&db, "INSERT INTO array_special VALUES(1,'a')");
    assert_eq!(rows(&mut db, &[source("array_special", Order::Table)], Search::Exact, &[&wide("a")], |_| true), Err(1));
}
