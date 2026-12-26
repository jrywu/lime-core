use super::*;
use crate::model::tests::Fixture;
use crate::model::{ANY_GENERATION, Model};
use std::fs;
use std::process::Command;

#[cfg(feature = "backup")]
pub(crate) mod form;
pub(crate) mod parts;

/// A child process stops at the step that the parent selects.
pub fn step(name: &str) {
    if std::env::var("LIME_COMMON_STOP").is_ok_and(|at| at == name) {
        std::process::abort();
    }
    crate::renew::tests::step(name);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub(crate) use crate::fixture::{make_common, open, rows};

struct Files {
    folder: Fixture,
    seed: String,
    live: String,
}

impl Files {
    /// A common seed and a personal database with learning.
    fn new(version: i32) -> Self {
        let folder = Fixture::new();
        let (seed, live) = (folder.database("seed.db"), folder.database("lime.db"));
        make_common(&seed);
        let db = open(&live);
        for sql in [
            "INSERT INTO ngram VALUES('','天',-3,7,NULL),('','自己的詞',NULL,3,1),('@wu0','添',NULL,2,NULL)",
            "INSERT INTO metadata VALUES('generation','4')",
        ] {
            run(&db, sql).unwrap();
        }
        if version < 3 {
            run(&db, "DELETE FROM ngram WHERE context LIKE '~%'").unwrap();
            run(&db, &format!("UPDATE metadata SET value='{version}' WHERE key='model'")).unwrap();
        }
        run(&db, &format!("PRAGMA user_version={version}")).unwrap();
        Self { folder, seed, live }
    }

    fn upgrade(&self) -> Result<bool> {
        upgrade(&self.live, &self.seed)
    }
}

fn check(live: &str) {
    check_rows(live, "2");
}

fn check_rows(live: &str, ngram_data: &str) {
    let db = open(live);
    assert!(is_common(&db).unwrap());
    assert_eq!(rows(&db, "PRAGMA integrity_check"), ["ok"]);
    assert_eq!(rows(&db, "SELECT pword,cword,score,basescore FROM related"), ["你|好|0|90", "我|們|0|80"]);
    assert_eq!(rows(&db, "SELECT _id,code,name FROM keyboard"), ["8|dayisym|大易字根", "10|cj|倉頡"]);
    assert_eq!(rows(&db, "SELECT word FROM cj WHERE code='ab' ORDER BY _id"), ["明", "冐"]);
    let info = "SELECT title,desc,keyboard FROM im WHERE code='cj'";
    assert_eq!(rows(&db, info), ["version|cj-1|~", "keyboard|倉頡|cj"]);
    let learned = "SELECT context,word,userscore,customorder FROM ngram WHERE userscore>0 ORDER BY word";
    assert_eq!(rows(&db, learned), ["|天|7|~", "@wu0|添|2|~", "|自己的詞|3|1"]);
    assert_eq!(rows(&db, "SELECT basescore FROM ngram WHERE context='~天'"), ["-4.0"]);
    assert_eq!(rows(&db, "SELECT value FROM metadata WHERE key<>'ngram_schema' ORDER BY key"), ["2", "4", "3", ngram_data, "2"]);
    assert_eq!(rows(&db, "SELECT value FROM metadata WHERE key='common_schema'"), ["2"]);
}

#[test]
fn each_model_version_gets_the_tables() {
    for version in 1..=3 {
        let files = Files::new(version);
        assert_eq!(files.upgrade(), Ok(true));
        check(&files.live);
        let db = open(&files.live);
        assert_eq!(count(&db, "SELECT count(*) FROM dayi"), Ok(0));
        let before = fs::read(&files.live).unwrap();
        assert_eq!(files.upgrade(), Ok(false));
        assert_eq!(fs::read(&files.live).unwrap(), before);
        // The schema is equal to the schema of the seed.
        let names = "SELECT type||name||coalesce(sql,'') FROM sqlite_master WHERE name NOT IN ('ngram','metadata') ORDER BY 1";
        assert_eq!(rows(&db, names), rows(&open(&files.seed), names));
    }
}

#[test]
fn another_version_of_the_table_cj_comes_without_a_new_model() {
    let files = Files::new(3);
    run(&open(&files.seed), "UPDATE im SET desc='lime-core-cj-5-a' WHERE title='version'").unwrap();
    assert_eq!(files.upgrade(), Ok(true));
    run(&open(&files.live), "UPDATE cj SET score=3 WHERE word='冐'").unwrap();
    for sql in ["UPDATE cj SET basescore=5 WHERE word='日'", "UPDATE im SET desc='lime-core-cj-5-a-b' WHERE title='version'"] {
        run(&open(&files.seed), sql).unwrap();
    }
    assert_eq!(files.upgrade(), Ok(true));
    let values = rows(&open(&files.live), "SELECT word,score,basescore FROM cj ORDER BY _id");
    assert_eq!(values, ["日|0|5", "明|0|700", "冐|3|0"]);
    assert_eq!(files.upgrade(), Ok(false));
}

#[test]
fn the_dayi_table_of_the_user_stays() {
    let files = Files::new(3);
    let mut model = Model::open(&files.live, "", false, false).unwrap();
    let (version, code, word) = (wide("dime-dayi-2-x"), wide("1fg"), wide("詩"));
    let import = crate::dayi::Import { version: &version, metadata: &[], rows: &[(&code, &word)], native: 1 };
    model.dayi_store(&import).unwrap();
    drop(model);
    let db = open(&files.live);
    run(&db, "UPDATE metadata SET value='4' WHERE key='generation'").unwrap();
    // The seed must never fill this table.
    run(&open(&files.seed), "INSERT INTO dayi(code,word) VALUES('x','錯')").unwrap();
    let before = (rows(&db, "dayi"), rows(&db, "SELECT * FROM im WHERE code='dayi'"));
    assert_eq!(files.upgrade(), Ok(true));
    check(&files.live);
    assert_eq!(before, (rows(&db, "dayi"), rows(&db, "SELECT * FROM im WHERE code='dayi'")));

    let empty = Files::new(3);
    run(&open(&empty.seed), "INSERT INTO dayi(code,word) VALUES('x','錯')").unwrap();
    assert_eq!(empty.upgrade(), Ok(true));
    assert_eq!(count(&open(&empty.live), "SELECT count(*) FROM dayi"), Ok(0));
}

#[test]
fn a_failure_keeps_the_old_database() {
    for version in 1..=3 {
        let files = Files::new(version);
        let before = fs::read(&files.live).unwrap();
        // No seed, a seed without the common tables, and a LIME database as the seed
        assert_eq!(upgrade(&files.live, &files.folder.path("missing.db")), Err(14));
        assert!(!Path::new(&files.folder.path("missing.db")).exists());
        let old = files.folder.database("old.db");
        assert_eq!(upgrade(&files.live, &old), if version == 3 { Ok(false) } else { Err(14) });
        run(&open(&old), "PRAGMA user_version=105").unwrap();
        assert_eq!(upgrade(&files.live, &old), Err(14));
        // The seed has no table `cj`, so the copy of its rows fails after other changes.
        run(&open(&files.seed), "DROP TABLE cj").unwrap();
        assert!(files.upgrade().is_err());
        assert_eq!(fs::read(&files.live).unwrap(), before);
    }
    // The model upgrade fails. The number 105 must not hide the old model.
    let files = Files::new(2);
    run(&open(&files.live), "CREATE TRIGGER stop BEFORE UPDATE ON metadata BEGIN SELECT raise(ABORT,'x'); END").unwrap();
    assert!(files.upgrade().is_err());
    assert_eq!(open(&files.live).number(c"PRAGMA user_version"), Ok(2));
    // A LIME database without a model and a newer database
    for version in [0, 4, 105, 106] {
        let files = Files::new(3);
        run(&open(&files.live), &format!("PRAGMA user_version={version}")).unwrap();
        let before = fs::read(&files.live).unwrap();
        assert!(files.upgrade().is_err());
        assert_eq!(fs::read(&files.live).unwrap(), before);
    }
}

#[test]
fn the_upgrade_waits_for_other_tasks() {
    let files = Files::new(3);
    let folder = Path::new(&files.live).parent().unwrap();
    let lock = maintenance::lock(folder, Duration::ZERO).unwrap();
    assert_eq!(files.upgrade(), Err(5));
    drop(lock);
    // A reader keeps its transaction for a short time.
    std::thread::scope(|scope| {
        let mut model = Model::open(&files.live, "", false, false).unwrap();
        model.begin().unwrap();
        assert_eq!(model.lookup(&[], &wide("天")).unwrap().uses, 7);
        let task = scope.spawn(|| files.upgrade());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(model.lookup(&[], &wide("天氣")).unwrap().uses, 0);
        model.end().unwrap();
        assert_eq!(task.join().unwrap(), Ok(true));
        // The open model continues to learn.
        model.learn(&[(&[], &wide("新詞"))], 1, ANY_GENERATION).unwrap();
        model.begin().unwrap();
        assert_eq!(model.lookup(&[], &wide("新詞")).unwrap().uses, 1);
        model.end().unwrap();
    });
    assert!(is_common(&open(&files.live)).unwrap());
}

#[test]
fn simultaneous_upgrades_make_one_change() {
    let files = Files::new(2);
    let results: Vec<_> = std::thread::scope(|scope| {
        let tasks: Vec<_> = (0..6).map(|_| scope.spawn(|| upgrade_private(&files.live, &files.seed))).collect();
        tasks.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|r| **r == Ok(true)).count(), 1, "{results:?}");
    check_rows(&files.live, "0");
}

/// The second program gets error 5 or finds nothing to do. Both try again until the end.
#[test]
fn each_version_gets_the_new_model_rows() {
    for version in [1, 2, 3, 105] {
        let files = Files::new(version.min(3));
        if version == 105 {
            assert_eq!(upgrade_private(&files.live, &files.seed), Ok(true));
        }
        run(&open(&files.live), "INSERT INTO ngram VALUES('','舊',-9,0,NULL)").unwrap();
        run(&open(&files.seed), "INSERT INTO ngram VALUES('','新',-5,0,NULL)").unwrap();
        run(&open(&files.seed), "UPDATE ngram SET basescore=-2 WHERE word='天氣'").unwrap();
        let changes: usize = std::thread::scope(|scope| {
            let task = || {
                (0..500).find_map(|_| match files.upgrade() {
                    Err(5) => {
                        std::thread::sleep(Duration::from_millis(20));
                        None
                    }
                    result => Some(usize::from(result.unwrap())),
                })
            };
            let tasks: Vec<_> = (0..4).map(|_| scope.spawn(task)).collect();
            tasks.into_iter().map(|t| t.join().unwrap().unwrap()).sum()
        });
        assert_eq!(changes, 1, "version {version}");
        let supplied = "SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL ORDER BY 1,2";
        assert_eq!(rows(&open(&files.live), supplied), rows(&open(&files.seed), supplied), "version {version}");
        assert_eq!(rows(&open(&files.live), "SELECT basescore,userscore FROM ngram WHERE word='天'"), ["~|7", "-1.0|0"]);
        assert!(!exists(&open(&files.live), "main", "lime_related_base").unwrap());
    }
}

/// DIME calls the function in each application. Only one of them does the work, and the others do not wait.
#[test]
fn other_processes_skip_the_work_at_once() {
    let files = Files::new(3);
    let folder = Path::new(&files.live).parent().unwrap();
    let held = maintenance::lock(folder, Duration::ZERO).unwrap().unwrap();
    let before = fs::read(&files.live).unwrap();
    let call = |_| {
        let begin = std::time::Instant::now();
        assert_eq!(files.upgrade(), Err(5));
        begin.elapsed()
    };
    // With a wait of 30 ms, no call can be faster. A slow PC has at least one fast call.
    let fastest = (0..20).map(call).min().unwrap();
    assert!(fastest < Duration::from_millis(30), "{fastest:?}");
    assert!(fs::read(&files.live).unwrap() == before);
    drop(held);
    assert_eq!(files.upgrade(), Ok(true));
    // Without work, a call does not need the lock. So it cannot stop another task.
    let _held = maintenance::lock(folder, Duration::ZERO).unwrap().unwrap();
    assert_eq!(files.upgrade(), Ok(false));
    fs::remove_file(&files.seed).unwrap();
    assert_eq!(files.upgrade(), Ok(false));
}

#[cfg(feature = "backup")]
#[test]
fn other_tasks_can_see_the_update() {
    let files = Files::new(3);
    let folder = Path::new(&files.live).parent().unwrap().to_path_buf();
    run(&open(&files.seed), "UPDATE ngram SET basescore=-2.5 WHERE word='天氣'").unwrap();
    let seen = std::rc::Rc::new(std::cell::Cell::new(0));
    let (count, place) = (seen.clone(), folder.clone());
    let hook = move |_: &str| count.set(count.get() + i32::from(maintenance::updating(&place)));
    assert!(!maintenance::updating(&folder));
    crate::renew::tests::with_hook(hook, || files.upgrade()).unwrap();
    assert!(seen.get() > 0);
    assert!(!maintenance::updating(&folder));
}

/// A model without the LIME tables cannot upgrade the database. After its rows are there, nothing is left to do.
#[test]
fn a_supplied_model_without_the_lime_tables_is_ready_after_one_call() {
    let files = Files::new(3);
    for sql in ["DROP TABLE related", "DELETE FROM metadata WHERE key IN ('ngram_schema','related_rows')", "PRAGMA user_version=3"] {
        run(&open(&files.seed), sql).unwrap();
    }
    assert_eq!(files.upgrade(), Ok(true));
    assert_eq!(files.upgrade(), Ok(false));
    assert_eq!(rows(&open(&files.live), "PRAGMA user_version"), ["3"]);
}

/// A process that can only read the database, as in an app container
#[test]
fn a_process_without_write_access_changes_nothing() {
    let files = Files::new(3);
    let set = |readonly| {
        let mut mode = fs::metadata(&files.live).unwrap().permissions();
        mode.set_readonly(readonly);
        fs::set_permissions(&files.live, mode).unwrap();
    };
    for common in [false, true] {
        if common {
            assert_eq!(files.upgrade(), Ok(true));
            run(&open(&files.seed), "UPDATE metadata SET value='3' WHERE key='ngram_data'").unwrap();
            run(&open(&files.seed), "UPDATE ngram SET basescore=-2.5 WHERE word='天氣'").unwrap();
        }
        let before = fs::read(&files.live).unwrap();
        set(true);
        let result = files.upgrade();
        set(false);
        assert_eq!(result.map_err(|e| e & 255), Err(8));
        assert!(fs::read(&files.live).unwrap() == before);
    }
    assert_eq!(files.upgrade(), Ok(true));
    check_rows(&files.live, "3");
    // The upgrade noted the number of the supplied pairs, so no pair stays for another build.
    assert_eq!(rows(&open(&files.live), "SELECT key FROM metadata WHERE key LIKE 'related%'"), ["related_rows"]);
}

#[test]
fn a_missing_search_module_does_not_stop_the_upgrade() {
    let files = Files::new(3);
    // This table gives the same SQLite error as a missing module.
    run(&open(&files.live), "CREATE TABLE emoji_fts_segments(x)").unwrap();
    assert_eq!(files.upgrade(), Ok(true));
    check(&files.live);
    assert_eq!(exists(&open(&files.live), "main", "emoji_fts"), Ok(false));
}

#[test]
fn a_read_only_common_seed_starts_and_upgrades_a_model() {
    let files = Files::new(1);
    let mut mode = fs::metadata(&files.seed).unwrap().permissions();
    mode.set_readonly(true);
    fs::set_permissions(&files.seed, mode.clone()).unwrap();
    drop(Model::open(&files.live, &files.seed, false, true).unwrap());
    let new = files.folder.path("new.db");
    drop(Model::open(&new, &files.seed, false, true).unwrap());
    let result = files.upgrade();
    #[allow(clippy::permissions_set_readonly_false)]
    mode.set_readonly(false);
    fs::set_permissions(&files.seed, mode.clone()).unwrap();
    fs::set_permissions(&new, mode).unwrap();
    assert_eq!(result, Ok(true));
    check(&files.live);
    assert!(is_common(&open(&new)).unwrap());
}

#[test]
fn a_stop_at_each_step_keeps_the_old_database() {
    if let (Ok(live), Ok(seed)) = (std::env::var("LIME_COMMON_LIVE"), std::env::var("LIME_COMMON_SEED")) {
        let _ = upgrade(&live, &seed);
        return;
    }
    let content = |path: &str| {
        let db = open(path);
        (rows(&db, "SELECT type||name FROM sqlite_master"), rows(&db, "ngram"), rows(&db, "metadata"), db.number(c"PRAGMA user_version"))
    };
    // The model gets its upgrade in the first transaction. Each later stop leaves a usable model of version 3.
    let next = Files::new(2);
    drop(Model::open(&next.live, &next.seed, false, false).unwrap());
    for name in ["model", "tables", "rows", "part", "index", "schema", "version"] {
        let files = Files::new(2);
        let before = content(if name == "model" { &files.live } else { &next.live });
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["common::tests::a_stop_at_each_step_keeps_the_old_database", "--exact", "--nocapture"])
            .envs([("LIME_COMMON_LIVE", &files.live), ("LIME_COMMON_SEED", &files.seed)])
            .env("LIME_COMMON_STOP", name)
            .output()
            .unwrap()
            .status;
        assert!(!status.success(), "{name}");
        let mut after = content(&files.live);
        assert!(!is_common(&open(&files.live)).unwrap(), "{name}");
        // The tables with their mark are the only difference.
        after.0.retain(|object| before.0.contains(object));
        after.2.retain(|row| !row.starts_with(UNFINISHED));
        assert_eq!(after, before, "{name}");
        assert_eq!(files.upgrade(), Ok(true), "{name}");
        check(&files.live);
    }
}

/// A common file of lime-core 0.7 gets the tables of the desktop programs without rows, and the number of the common schema.
#[test]
fn a_common_file_gets_the_later_tables() {
    let folder = Fixture::new();
    let (path, seed) = (folder.database("lime.db"), folder.database("seed.db"));
    let tables = PLACED.into_iter().chain([ARRAY40]);
    let number = |path: &str| rows(&open(path), "SELECT value FROM metadata WHERE key='common_schema'");
    for path in [&path, &seed] {
        make_common(path);
        assert_eq!(number(path), ["2"]);
        assert!(tables.clone().all(|table| rows(&open(path), &format!("SELECT count(*) FROM {table}")) == ["0"]));
    }
    let old = |path: &str| {
        let db = open(path);
        tables.clone().for_each(|table| run(&db, &format!("DROP TABLE {table}")).unwrap());
        run(&db, "DELETE FROM metadata WHERE key='common_schema'").unwrap();
        // The old form without places, and a row that no program supplied
        run(&db, "CREATE TABLE array_special(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, word text)").unwrap();
        run(&db, "INSERT INTO array_special(code,word) VALUES('a','一')").unwrap();
    };
    old(&path);
    assert_eq!(upgrade(&path, &seed), Ok(true));
    assert_eq!(number(&path), ["2"]);
    let db = open(&path);
    assert!(tables.clone().all(|table| exists(&db, "main", table) == Ok(true)));
    assert_eq!(rows(&db, "SELECT code,word FROM array_special"), ["a|一"]);
    assert!(PLACED.into_iter().all(|table| has_columns(&db, table) == Ok(table != "array_special")));
    assert_eq!((upgrade(&path, &seed), complete_file(&path)), (Ok(false), Ok(false)));
    // A later number stays, and nothing changes.
    run(&db, "UPDATE metadata SET value='7' WHERE key='common_schema'").unwrap();
    run(&db, "DROP TABLE array_phrase").unwrap();
    assert_eq!((upgrade(&path, &seed), complete_file(&path)), (Ok(false), Ok(false)));
    assert_eq!((number(&path), exists(&db, "main", "array_phrase")), (vec!["7".to_string()], Ok(false)));
}
