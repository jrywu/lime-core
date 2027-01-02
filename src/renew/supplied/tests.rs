use super::*;
use crate::common::PLACED;
use crate::fixture::{Fixture, make_common, open as open_file, prepare, rows};
use crate::model::Model;
use crate::reader::{self, Order, Search, Source, State};
use crate::renew::tests::with_hook;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::{cell::Cell, fs, rc::Rc};

const TABLES: [&str; 10] = [
    "array", "array40", "phonetic", "array_ext_b", "array_ext_cd", "array_ext_ej", "array_shortcode", "array_special", "array_phrase",
    "phonetic_symbol",
];

struct Files {
    folder: Fixture,
    live: String,
    seed: String,
}

impl Files {
    /// A common database of a user without these tables, and a seed with three rows in each of them.
    fn new() -> Self {
        let folder = Fixture::new();
        let (live, seed) = (folder.database("lime.db"), folder.database("seed.db"));
        make_common(&live);
        make_common(&seed);
        let files = Self { folder, live, seed };
        let db = open_file(&files.seed);
        prepare(&db, || {
            common::create_desktop(&db).unwrap();
            for table in TABLES {
                Self::supply_to(&db, table, "1", &["一", "二", "三"]);
            }
        });
        files
    }

    /// Give the seed another version of a table.
    fn supply(&self, table: &str, version: &str, words: &[&str]) {
        let db = open_file(&self.seed);
        prepare(&db, || Self::supply_to(&db, table, version, words));
    }

    fn supply_to(db: &Connection, table: &str, version: &str, words: &[&str]) {
        let sql = |sql: &str| run(db, sql).unwrap();
        sql(&format!("DELETE FROM [{table}]"));
        sql(&format!("DELETE FROM sqlite_sequence WHERE name='{table}'"));
        for (i, word) in words.iter().enumerate() {
            sql(&if PLACED.contains(&table) {
                format!("INSERT INTO [{table}](code,position,word) VALUES('a',{},'{word}')", i + 1)
            } else {
                format!("INSERT INTO [{table}](code,word,score,basescore) VALUES('a','{word}',0,{})", 100 - i)
            });
        }
        sql(&format!("DELETE FROM im WHERE code='{table}'"));
        let start = common::supplier(table).unwrap();
        sql(&format!("INSERT INTO im(code,title,desc) VALUES('{table}','version','{start}{version}'),('{table}','selkey','123')"));
    }

    fn renew(&self) -> Result<bool> {
        renew_parts(&self.live, &self.seed, 2, Duration::ZERO)
    }

    /// The tables are equal to the seed, and the other data did not change.
    fn check(&self) {
        let (live, seed) = (open_file(&self.live), open_file(&self.seed));
        assert_eq!(rows(&live, "PRAGMA integrity_check"), ["ok"]);
        let all = format!("'{}'", TABLES.join("','"));
        for sql in TABLES.map(|table| format!("SELECT * FROM [{table}] ORDER BY _id")).into_iter().chain([
            format!("SELECT code,title,desc FROM im WHERE code IN ({all}) ORDER BY code,title"),
            format!("SELECT name,sql FROM sqlite_master WHERE tbl_name IN ({all}) ORDER BY name"),
            "SELECT * FROM cj".to_string(),
            "SELECT * FROM related".to_string(),
        ]) {
            assert_eq!(rows(&live, &sql), rows(&seed, &sql), "{sql}");
        }
        assert_eq!(rows(&live, "SELECT key FROM metadata WHERE key='unfinished_tables'"), [""; 0]);
        assert_eq!(needed(&self.live, &self.seed), Ok(false));
    }
}

fn words(model: &mut Model, table: &str) -> Option<String> {
    let mut found = String::new();
    let source = Source::new(table, Order::Table, true).unwrap();
    let state = reader::rows(&mut model.db, &[source], Search::Exact, &[&[b'a' as u16]], |row| {
        found += &String::from_utf16_lossy(row.word);
        true
    });
    (state.unwrap() == State::Complete).then_some(found)
}

#[test]
fn a_personal_database_gets_the_tables() {
    let files = Files::new();
    assert_eq!(needed(&files.live, &files.seed), Ok(true));
    assert_eq!(files.renew(), Ok(true));
    files.check();
    let before = fs::read(&files.live).unwrap();
    assert_eq!(files.renew(), Ok(false));
    assert!(fs::read(&files.live).unwrap() == before);
    // A seed without the tables changes nothing.
    let old = files.folder.database("old.db");
    make_common(&old);
    assert_eq!(renew(&files.live, &old), Ok(false));
}

/// The complete upgrade of a database that has only the model
#[test]
fn an_old_database_gets_the_tables() {
    let files = Files::new();
    let path = files.folder.database("version3.db");
    assert_eq!(common::upgrade(&path, &files.seed), Ok(true));
    let files = Files { live: path, ..files };
    files.check();
    assert_eq!(common::upgrade(&files.live, &files.seed), Ok(false));
}

#[test]
fn another_version_replaces_all_rows() {
    let files = Files::new();
    files.renew().unwrap();
    for words in [&["二", "一", "四", "五"][..], &["二"], &["二", "三"], &["二", "三", "四"]] {
        for table in ["array", "array_special", "array_shortcode"] {
            files.supply(table, &words.concat(), words);
        }
        assert_eq!(files.renew(), Ok(true));
        files.check();
    }
    // A new version with the same rows
    files.supply("phonetic", "9", &["一", "二", "三"]);
    assert_eq!(files.renew(), Ok(true));
    files.check();
}

#[test]
fn a_program_never_reads_a_part_of_a_table() {
    let files = Files::new();
    files.renew().unwrap();
    files.supply("array", "2", &["四", "五", "六", "七", "八"]);
    let mut model = Model::open(&files.live, "", false, false).unwrap();
    let seen = Rc::new(Cell::new((0, 0)));
    let count = seen.clone();
    let hook = move |_: &str| {
        let (mut missing, mut complete) = count.get();
        match words(&mut model, "array") {
            None => missing += 1,
            Some(words) => {
                assert!(["一二三", "四五六七八"].contains(&words.as_str()), "{words}");
                complete += 1;
            }
        }
        assert_eq!(words(&mut model, "phonetic").as_deref(), Some("一二三"));
        count.set((missing, complete));
    };
    assert_eq!(with_hook(hook, || files.renew()), Ok(true));
    let (missing, complete) = seen.get();
    // One read before the first commit
    assert!(missing > 2 && complete >= 1, "{missing} {complete}");
    files.check();
}

/// The four tests below stop at each step together. They run at the same time, because each stop waits for the disk.
fn stop_at_each_fourth_step(first: usize) {
    for stop in (first..).step_by(4) {
        let files = Files::new();
        files.supply("array", "2", &["四", "五", "六"]);
        let left = Cell::new(stop);
        let hook = move |_: &str| {
            assert!(left.get() != 0, "stop");
            left.set(left.get() - 1);
        };
        let result = catch_unwind(AssertUnwindSafe(|| with_hook(hook, || files.renew())));
        if let Ok(result) = result {
            assert_eq!(result, Ok(true));
            assert!(stop > 40, "{stop}");
            break;
        }
        // The next version of the program can have other rows.
        if stop % 2 == 1 {
            files.supply("phonetic_symbol", "3", &["七"]);
        }
        assert_eq!(files.renew(), Ok(true), "{stop}");
        files.check();
    }
}

#[test]
fn a_stop_at_each_step_continues_later_from_0() {
    stop_at_each_fourth_step(0);
}

#[test]
fn a_stop_at_each_step_continues_later_from_1() {
    stop_at_each_fourth_step(1);
}

#[test]
fn a_stop_at_each_step_continues_later_from_2() {
    stop_at_each_fourth_step(2);
}

#[test]
fn a_stop_at_each_step_continues_later_from_3() {
    stop_at_each_fourth_step(3);
}

#[test]
fn the_tables_of_a_lime_user_stay_under_another_name() {
    let files = Files::new();
    let db = open_file(&files.live);
    for sql in [
        "INSERT INTO array(code,word,score,basescore) VALUES('x','他',5,1)",
        "INSERT INTO phonetic(code,word,score,basescore) VALUES('y','她',6,2)",
        "INSERT INTO im(code,title,desc) VALUES('array','version','2020'),('array','source','array.lime'),('phonetic','version','lime-core-phonetic-1-lime')",
    ] {
        run(&db, sql).unwrap();
    }
    let mut model = Model::open(&files.live, "", false, false).unwrap();
    assert_eq!(words(&mut model, "array"), None);
    assert_eq!(files.renew(), Ok(true));
    files.check();
    assert_eq!(rows(&db, "SELECT code,word,score,basescore FROM lime_array"), ["x|他|5|1"]);
    assert_eq!(rows(&db, "SELECT code,word,score,basescore FROM lime_phonetic"), ["y|她|6|2"]);
    let info = "SELECT code,title,desc FROM im WHERE code LIKE 'lime%' ORDER BY code,title";
    assert_eq!(rows(&db, info), ["lime_array|source|array.lime", "lime_array|version|2020", "lime_phonetic|version|lime-core-phonetic-1-lime"]);
    let indexes = "SELECT name FROM sqlite_master WHERE tbl_name LIKE 'lime%' AND type='index' AND sql IS NOT NULL ORDER BY name";
    assert_eq!(rows(&db, indexes), ["lime_array_idx_code", "lime_phonetic_idx_code"]);
    // A second table of the user has no free name. Nothing changes, and the program uses its own copy.
    for sql in ["DELETE FROM im WHERE code='array'", "DELETE FROM array WHERE word<>'一'"] {
        run(&db, sql).unwrap();
    }
    assert_eq!(files.renew(), Ok(false));
    assert_eq!(rows(&db, "SELECT word FROM array"), ["一"]);
}

/// The tables of the desktop programs have the same names, and a package can have rows of its user there.
#[test]
fn the_special_codes_of_a_package_stay_under_another_name() {
    let files = Files::new();
    let db = open_file(&files.live);
    for (table, index) in [("array_shortcode", false), ("array_special", false), ("array_shortcode", true), ("array_special", true)] {
        common::create_for(&db, table, index).unwrap();
    }
    for sql in [
        "INSERT INTO array_shortcode(code,position,word) VALUES('x',2,'他'),('x',5,'她')",
        "INSERT INTO array_special(code,position,word) VALUES('y',1,'它')",
        "INSERT INTO im(code,title,desc) VALUES('array_shortcode','version','2020')",
    ] {
        run(&db, sql).unwrap();
    }
    assert_eq!(files.renew(), Ok(true));
    files.check();
    assert_eq!(rows(&db, "SELECT code,position,word FROM lime_array_shortcode"), ["x|2|他", "x|5|她"]);
    assert_eq!(rows(&db, "SELECT code,position,word FROM lime_array_special"), ["y|1|它"]);
    assert_eq!(rows(&db, "SELECT desc FROM im WHERE code='lime_array_shortcode'"), ["2020"]);
    // The new tables have all their indexes.
    let indexes = "SELECT name FROM sqlite_master WHERE tbl_name='array_special' AND type='index' ORDER BY name";
    assert_eq!(rows(&db, indexes), ["array_special_idx_code", "array_special_idx_word"]);
    assert_eq!(needed(&files.live, &files.seed), Ok(false));
}

#[test]
fn a_removed_table_and_an_old_form() {
    let files = Files::new();
    let db = open_file(&files.live);
    for sql in [
        "INSERT INTO metadata VALUES('removed_tables','array_phrase,array40')",
        // The form of lime-core 0.6, from a package
        "DROP TABLE array_special",
        "CREATE TABLE array_special(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, word text)",
        "INSERT INTO array_special(code,word) VALUES('a','一')",
    ] {
        run(&db, sql).unwrap();
    }
    assert_eq!(files.renew(), Ok(true));
    assert_eq!(common::filled(&db, "main", "array_phrase"), Ok(false));
    assert_eq!(common::filled(&db, "main", "array40"), Ok(false));
    assert_eq!(rows(&db, "SELECT code,position,word FROM array_special"), ["a|1|一", "a|2|二", "a|3|三"]);
    assert_eq!(rows(&db, "SELECT code,word FROM lime_array_special"), ["a|一"]);
    assert_eq!(needed(&files.live, &files.seed), Ok(false));
    run(&db, "DELETE FROM metadata WHERE key='removed_tables'").unwrap();
    assert_eq!(files.renew(), Ok(true));
    files.check();
}

#[cfg(all(windows, feature = "backup"))]
#[test]
fn a_package_has_only_the_tables_of_the_user() {
    let files = Files::new();
    files.renew().unwrap();
    let mut db = open_file(&files.live);
    run(&db, "UPDATE im SET desc='own' WHERE code='array' AND title='version'").unwrap();
    // A new personal database is a copy of the installed one, so it can have the emoji.
    run(&db, "INSERT INTO emoji_data(value,cp,group_name,subgroup,sort_order,name_en,version) VALUES('😀','1F600','x','',1,'face',1)").unwrap();
    run(&db, "INSERT INTO emoji_fts(emoji_fts) VALUES('rebuild')").unwrap();
    run(&db, "INSERT INTO emoji_user VALUES('😀',5,2)").unwrap();
    assert_eq!(rows(&db, "SELECT count(*) FROM emoji_fts WHERE emoji_fts MATCH 'face'"), ["1"]);
    common::remove_supplied(&mut db, false).unwrap();
    assert_eq!(rows(&db, "SELECT count(*) FROM emoji_data"), ["0"]);
    assert_eq!(rows(&db, "SELECT count(*) FROM emoji_fts WHERE emoji_fts MATCH 'face'"), ["0"]);
    assert_eq!(rows(&db, "SELECT value,last_used,use_count FROM emoji_user"), ["😀|5|2"]);
    assert_eq!(rows(&db, "SELECT count(*) FROM array"), ["3"]);
    assert_eq!(rows(&db, "SELECT count(*) FROM phonetic"), ["0"]);
    assert_eq!(rows(&db, "SELECT DISTINCT code FROM im ORDER BY code"), ["array", "cj"]);
    for table in PLACED.into_iter().chain([common::ARRAY40]) {
        assert_eq!((common::exists(&db, "main", table), common::filled(&db, "main", table)), (Ok(true), Ok(false)));
    }
}

const MARKED: [&str; 3] = ["array", "array40", "phonetic"];

/// 二 is removed, and the user added 添. The new version of the table has 二 again.
fn mark(files: &Files) {
    let db = open_file(&files.live);
    for table in MARKED {
        run(&db, &format!("UPDATE [{table}] SET userversion=-1 WHERE word='二'")).unwrap();
        run(&db, &format!("INSERT INTO [{table}](code,word,score,basescore,userversion) VALUES('a','添',0,0,2),('b','刪',0,0,-3)")).unwrap();
    }
}

fn check_marks(files: &Files) {
    let db = open_file(&files.live);
    for table in MARKED {
        let marked = format!("SELECT word,userversion FROM [{table}] WHERE userversion IS NOT NULL ORDER BY userversion");
        assert_eq!(rows(&db, &marked), ["刪|-3", "二|-1", "添|2"], "{table}");
        assert_eq!(rows(&db, &format!("SELECT count(*) FROM [{table}] WHERE word='二'")), ["1"], "{table}");
        let mut model = Model::open(&files.live, "", false, false).unwrap();
        let found = words(&mut model, table).unwrap();
        assert!(!found.contains('二') && found.contains('添') && found.contains('四'), "{table} {found}");
    }
    assert_eq!(rows(&db, "SELECT name FROM sqlite_master WHERE name GLOB 'marks_*'"), [""; 0]);
}

fn new_versions(files: &Files) {
    for table in MARKED {
        files.supply(table, "2", &["一", "二", "四"]);
    }
}

#[test]
fn marked_rows_survive_a_new_version() {
    let files = Files::new();
    files.renew().unwrap();
    mark(&files);
    new_versions(&files);
    assert_eq!(files.renew(), Ok(true));
    check_marks(&files);
}

#[test]
fn marked_rows_survive_a_stop_of_the_renewal() {
    for place in ["supplied", "clear", "part", "index", "supplied-version"] {
        let files = Files::new();
        files.renew().unwrap();
        mark(&files);
        new_versions(&files);
        let stop = move |name: &str| if name == place { panic!("the work stops here") };
        let _ = catch_unwind(AssertUnwindSafe(|| with_hook(stop, || files.renew())));
        files.renew().unwrap();
        check_marks(&files);
    }
}

#[cfg(all(windows, feature = "backup"))]
#[test]
fn marked_rows_survive_a_package_and_the_refill() {
    let files = Files::new();
    files.renew().unwrap();
    mark(&files);
    new_versions(&files);
    files.renew().unwrap();
    let mut db = open_file(&files.live);
    common::remove_supplied(&mut db, false).unwrap();
    assert_eq!(rows(&db, "SELECT count(*) FROM phonetic WHERE userversion IS NULL"), ["0"]);
    assert_eq!(rows(&db, "SELECT count(*) FROM phonetic"), ["3"]);
    assert_eq!(files.renew(), Ok(true));
    check_marks(&files);
    assert_eq!(rows(&db, "SELECT count(*) FROM sqlite_master WHERE name='lime_phonetic' OR name='lime_array'"), ["0"]);
}
