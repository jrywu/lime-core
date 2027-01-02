//! The upgrade of `lime.db` to `user_version` 106.
use super::*;
use crate::common::{self, columns, is_common};
use crate::fixture::rows;

const LEARNED: &str = "SELECT context,word,userscore FROM ngram WHERE userscore>0 AND context NOT LIKE '@#%' ORDER BY 1,2";

impl Fixture {
    fn version(&self) -> i32 {
        self.count("lime.db", "PRAGMA user_version")
    }

    fn incoming(&self) -> FileResult {
        self.call(&mut Seen::default(), |p, c| unsafe { lime_learning_update(p("lime.db"), None, None, c) })
    }

    fn up(&self) {
        assert_eq!(self.convert(&mut Seen::default()), OK);
    }

    fn sql(&self, text: &str) {
        sql_run(&self.open("lime.db"), text).unwrap();
    }

    fn learned(&self) -> Vec<String> {
        rows(&self.open("lime.db"), LEARNED)
    }

    /// A file of version 105 as LIME 6 or an older build has it: no column `userversion`.
    fn old_form(&self) {
        let db = self.open("lime.db");
        for table in ["ez", "related"] {
            sql_run(&db, &format!("ALTER TABLE {table} DROP COLUMN userversion")).unwrap();
        }
    }

    /// The common tables with a model, as DIME has them.
    fn dime(&self) -> String {
        self.old_form();
        let db = self.open("lime.db");
        common::add_ngram(&db).unwrap();
        self.path("lime.db")
    }
}

#[test]
fn upgrade_converts_once_and_marks_106() {
    let f = Fixture::new();
    f.old_form();
    f.up();
    assert_eq!(f.version(), 106);
    let first = f.learned();
    assert!(!first.is_empty());
    f.sql("UPDATE ez SET score=50");
    f.up();
    assert_eq!(f.learned(), first);
}

#[test]
fn upgrade_of_converted_nightly_does_not_merge_twice() {
    let f = Fixture::new();
    f.up();
    // The form of a nightly: version 105 with the two equal values.
    f.sql("INSERT OR REPLACE INTO metadata VALUES('lime_learning','x')");
    f.sql("INSERT OR REPLACE INTO lime_core VALUES('lime_learning','x')");
    // A reset removed one count, and a correction changed another.
    f.sql("DELETE FROM ngram WHERE word='詞語'");
    f.sql("UPDATE ngram SET userscore=1 WHERE word='習'");
    f.sql("PRAGMA user_version=105");
    let before = f.learned();
    f.up();
    assert_eq!(f.version(), 106);
    assert_eq!(f.learned(), before);
}

#[test]
fn upgrade_below_105_waits() {
    let f = Fixture::new();
    f.sql("PRAGMA user_version=104");
    f.up();
    assert_eq!(f.version(), 104);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM sqlite_master WHERE name='ngram'"), 0);
}

#[test]
fn upgrade_stop_or_disk_full_leaves_old_file() {
    let f = Fixture::new();
    f.old_form();
    let mut seen = Seen { stop_after: Some(0), ..Seen::default() };
    assert_ne!(f.convert(&mut seen), OK);
    assert_eq!(f.version(), 105);
    // A full disk: the file cannot grow.
    let mut db = f.open("lime.db");
    let pages = count(&db, "PRAGMA page_count").unwrap();
    sql_run(&db, &format!("PRAGMA max_page_count={pages}")).unwrap();
    assert!(crate::converter::convert(&mut db).is_err());
    assert_eq!(count(&db, "PRAGMA user_version"), Ok(105));
    assert!(columns(&db, "main", "ez", &["userversion"]).unwrap().is_empty());
    drop(db);
    f.up();
    assert_eq!(f.version(), 106);
}

#[test]
fn only_the_upgrade_writes_106() {
    let f = Fixture::new();
    let db = f.open("lime.db");
    common::complete_file(&f.path("lime.db")).unwrap();
    common::add_ngram(&db).unwrap();
    assert_eq!(count(&db, "PRAGMA user_version"), Ok(105));
}

#[test]
fn table_import_takes_scores_at_106() {
    let f = Fixture::new();
    f.up();
    f.sql("INSERT INTO ez(code,word,score) VALUES('q','新詞',4)");
    assert_eq!(f.incoming(), OK);
    assert_eq!(f.count("lime.db", "SELECT userscore FROM ngram WHERE context='' AND word='新詞'"), 4);
}

#[test]
fn reset_and_deleted_stay_after_incoming_data() {
    let f = Fixture::new();
    f.up();
    f.sql("DELETE FROM ngram WHERE word='詞語'");
    assert_eq!(f.incoming(), OK);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE context='' AND word='詞語'"), 0);
    let mut db = f.open("lime.db");
    db.write(|db| {
        sql_run(db, "DELETE FROM ngram")?;
        crate::converter::forget(db)
    })
    .unwrap();
    drop(db);
    assert_eq!(f.incoming(), OK);
    assert!(f.learned().is_empty());
}

#[test]
fn files_of_105_are_accepted_everywhere() {
    let f = Fixture::new();
    f.package();
    f.up();
    assert_eq!(f.merge(&mut Seen::default()), OK);
    f.sql("PRAGMA user_version=105");
    let mut db = f.open("lime.db");
    assert_eq!(check::inspect(&mut db), Ok(105));
    assert!(is_common(&db).unwrap());
}

#[test]
fn upgrade_keeps_ngram_schema_3() {
    let f = Fixture::new();
    f.up();
    assert_eq!(common::ngram_schema(&f.open("lime.db")), Ok(3));
}

#[test]
fn upgrade_adds_userversion_and_leaves_basescore() {
    let f = Fixture::new();
    f.old_form();
    f.sql("UPDATE ez SET basescore=7 WHERE word='字'");
    let order = "SELECT code,word,score,basescore FROM ez ORDER BY _id";
    let before = rows(&f.open("lime.db"), order);
    f.up();
    let db = f.open("lime.db");
    for table in ["ez", "cj", "array40", "related", "ngram"] {
        assert_eq!(columns(&db, "main", table, &["userversion"]).unwrap().len(), 1, "{table}");
    }
    assert_eq!(rows(&db, order), before);
    assert_eq!(count(&db, "SELECT count(*) FROM ez WHERE userversion IS NOT NULL"), Ok(0));
}

#[test]
fn removed_rows_absent_from_each_reader() {
    use crate::reader::{self, Order, Search, Source};
    let f = Fixture::new();
    f.up();
    f.sql("INSERT INTO ez(code,word,score,userversion) VALUES('a','刪',9,-1),('a','改',0,2)");
    let mut db = f.open("lime.db");
    let source = Source::new("ez", Order::Table, false).unwrap();
    let mut found = Vec::new();
    for (search, text) in [(Search::Exact, "a"), (Search::Codes, "a*"), (Search::Word, "刪"), (Search::Beginning, "")] {
        let text: Vec<u16> = text.encode_utf16().collect();
        reader::one(&mut db, &source, search, &text, &mut |row| {
            found.push(String::from_utf16_lossy(row.word));
            true
        })
        .unwrap();
    }
    assert!(found.contains(&"改".to_string()) && !found.contains(&"刪".to_string()), "{found:?}");
    let tables = reader::tables(&mut db).unwrap();
    assert_eq!(tables.iter().find(|t| t.table == "ez").unwrap().rows, 3);
    let described = check::describe_tables(Path::new(&f.path("lime.db"))).unwrap();
    assert_eq!(described.iter().find(|t| t.name == "ez").unwrap().rows, 3);
    drop(db);
    assert_eq!(f.incoming(), OK);
    assert_eq!(f.count("lime.db", "SELECT count(*) FROM ngram WHERE word='刪'"), 0);
}

#[test]
fn safety_backup_of_old_nightly_is_accepted() {
    let manifest = Manifest {
        product: "DIME".into(), platform: "windows".into(), version: "2".into(), created: check::now(),
        database: "databases/dime.sqlite".into(), schema: check::MODEL_SCHEMA.into(), schema_version: 106, ngram_schema: 106,
        ngram_data: 1, model: true, converter: String::new(), tables: Vec::new(), files: Vec::new(),
    };
    assert!(check::check_version(&manifest).is_ok());
    assert!(check::check_version(&Manifest { ngram_schema: 4, ..manifest }).is_err());
}

#[test]
fn dime_upgrade_keeps_larger_cj_counts() {
    let f = Fixture::new();
    let path = f.dime();
    f.sql("INSERT INTO cj(code,word,score) VALUES('a','日',5),('b','月',2)");
    f.sql("INSERT INTO ngram(context,word,userscore) VALUES('@#cj/a','日',3),('@#cj/b','月',8)");
    assert_eq!(common::upgrade(&path, &f.path("missing.db")), Ok(true));
    assert_eq!(f.version(), 106);
    assert_eq!(rows(&f.open("lime.db"), "SELECT word,userscore FROM ngram WHERE context>='@#cj/' AND context<'@#cj0' ORDER BY context"), ["日|5", "月|8"]);
}

#[test]
fn upgrade_of_dime_file_does_not_restore_deleted_learning() {
    let f = Fixture::new();
    let path = f.dime();
    assert_eq!(common::upgrade(&path, &f.path("missing.db")), Ok(true));
    assert!(f.learned().is_empty());
    assert_eq!(f.incoming(), OK);
    assert!(f.learned().is_empty());
    // Only a new score counts.
    f.sql("INSERT INTO ez(code,word,score) VALUES('q','新詞',4)");
    assert_eq!(f.incoming(), OK);
    assert_eq!(f.learned(), ["|新詞|4"]);
}

#[test]
fn upgrade_of_105_runs_without_new_seed_rows() {
    let f = Fixture::new();
    let path = f.dime();
    // The file is its own supplied file, so the seed has no news.
    let seed = f.path("seed.db");
    fs::copy(&path, &seed).unwrap();
    assert_eq!(common::upgrade(&path, &seed), Ok(true));
    assert_eq!(f.version(), 106);
    assert_eq!(common::upgrade(&path, &seed), Ok(false));
}

#[test]
fn restore_and_import_lime6_files() {
    let f = Fixture::new();
    f.old_form();
    f.package();
    f.up();
    assert_eq!(f.merge(&mut Seen::default()), OK);
    assert_eq!(f.version(), 106);
    assert_eq!(f.count("lime.db", "SELECT score FROM ez WHERE word='字'"), 9);
}

#[test]
fn removed_rows_stay_removed_in_a_merge() {
    let f = Fixture::new();
    f.package();
    f.up();
    f.sql("UPDATE ez SET userversion=-3 WHERE word='字'");
    assert_eq!(f.merge(&mut Seen::default()), OK);
    assert_eq!(rows(&f.open("lime.db"), "SELECT userversion FROM ez WHERE word='字'"), ["-3"]);
}
