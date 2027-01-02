use super::*;
use crate::fixture::{Fixture, make_common, open, rows};
use std::cell::RefCell;
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

type Hook = Box<dyn FnMut(&str)>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

pub fn step(name: &str) {
    if let Some(mut hook) = HOOK.take() {
        hook(name);
        HOOK.replace(Some(hook));
    }
}

/// Run `hook` at each step of this thread.
pub(crate) fn with_hook<T>(hook: impl FnMut(&str) + 'static, work: impl FnOnce() -> T) -> T {
    HOOK.replace(Some(Box::new(hook)));
    let result = work();
    HOOK.take();
    result
}

#[cfg(feature = "backup")]
const LEARN: &str = "INSERT INTO ngram(context,word,userscore) VALUES('','丙',1),('','晚',1) ON CONFLICT(context,word) DO UPDATE SET userscore=userscore+1";

struct Files {
    folder: Fixture,
    old: String,
    new: String,
}

impl Files {
    /// A common database of a user, and a newer supplied database.
    fn new() -> Self {
        let folder = Fixture::new();
        let (old, new) = (folder.database("lime.db"), folder.database("seed.db"));
        for path in [&old, &new] {
            run(&open(path), "DELETE FROM ngram").unwrap();
            make_common(path);
        }
        for sql in [
            // Unchanged, changed, changed and used, and with an import order
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','甲',-1,0,NULL),('','乙',-2,0,NULL),('','丙',-3,4,NULL),('','丁',-3.5,0,6)",
            // The new model does not have these rows: without use, used, imported, added, and with a later mark.
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','戊',-4,0,NULL),('','己',-4,5,NULL),('','庚',-4,0,2),('@#d/ab','辛',-4,0,-1),('~甲','乙',-4,0,-3)",
            // Rows of the user only. The new model has the last one.
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','自己',NULL,3,NULL),('','匯入',NULL,0,1),('@wu0','添',NULL,0,-1),('@wu0','停',NULL,0,-2),('','新詞',NULL,2,NULL)",
            "INSERT INTO metadata VALUES('generation','4')",
            // Learned, only learned, and changed by the user
            "UPDATE related SET score=3 WHERE cword='好'",
            "INSERT INTO related(pword,cword,score) VALUES('自','己',2)",
            "UPDATE metadata SET value='0' WHERE key='ngram_data'",
        ] {
            run(&open(&old), sql).unwrap();
        }
        for sql in [
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','甲',-1,0,NULL),('','乙',-2.5,0,NULL),('','丙',-1.5,0,NULL),('','丁',-0.5,0,NULL)",
            "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','新詞',-5,0,NULL),('','更新',-6,0,NULL),('~甲','新詞',-7,0,NULL),('龘','末',-8,0,NULL)",
            "DELETE FROM related",
            "INSERT INTO related(_id,pword,cword,basescore) VALUES(1,'他','們',900),(2,'你','好',800),(3,'大','家',700)",
            "UPDATE metadata SET value='3' WHERE key='related_rows'",
        ] {
            run(&open(&new), sql).unwrap();
        }
        Self { folder, old, new }
    }

    fn renew(&self, part: usize) -> Result<Option<Renewal>> {
        renew_parts(&self.old, &self.new, part, Duration::ZERO, false, false)
    }

    fn check(&self) {
        self.check_ngram();
        self.check_pairs();
    }

    fn check_ngram(&self) {
        let db = open(&self.old);
        assert_eq!(rows(&db, "PRAGMA integrity_check"), ["ok"]);
        let supplied = "SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL ORDER BY 1,2";
        assert_eq!(rows(&db, supplied), rows(&open(&self.new), supplied));
        assert_eq!(
            rows(&db, "SELECT context,word,userscore,customorder FROM ngram WHERE basescore IS NULL ORDER BY context,word"),
            ["|匯入|0|1", "|己|5|~", "|庚|0|2", "|自己|3|~", "@#d/ab|辛|0|-1", "@wu0|停|0|-2", "@wu0|添|0|-1", "~甲|乙|0|-3"]
        );
        assert_eq!(
            rows(&db, "SELECT word,userscore,customorder FROM ngram WHERE basescore IS NOT NULL AND (userscore<>0 OR customorder IS NOT NULL) ORDER BY word"),
            ["丁|0|6", "丙|4|~", "新詞|2|~"]
        );
        assert_eq!(rows(&db, "SELECT value FROM metadata WHERE key IN ('generation','model','ngram_data','ngram_schema') ORDER BY key"), ["4", "3", "2", "3"]);
        assert_eq!(db.number(c"PRAGMA user_version"), Ok(105));
    }

    /// A build without `backup` leaves the pairs of a user for a later build, with their old number.
    fn check_pairs(&self) {
        let db = open(&self.old);
        if cfg!(not(feature = "backup")) {
            assert_eq!(rows(&db, "SELECT cword,score FROM related ORDER BY _id"), ["好|3", "們|0", "己|2"]);
            assert_eq!(rows(&db, "SELECT value FROM metadata WHERE key IN ('related_data','related_rows') ORDER BY key"), ["0", "2"]);
            return;
        }
        // 我們 was supplied and not used.
        assert_eq!(
            rows(&db, "SELECT _id,pword,cword,score,basescore FROM related ORDER BY _id"),
            ["1|他|們|0|900", "2|你|好|3|800", "3|大|家|0|700", "4|自|己|2|0"]
        );
        assert_eq!(rows(&db, "SELECT value FROM metadata ORDER BY key"), ["4", "3", "2", "3", "3"]);
    }
}

#[test]
fn new_model_rows_replace_the_old_ones_and_the_data_of_the_user_stays() {
    for part in [1, 2, 3, 100] {
        let files = Files::new();
        let renewal = files.renew(part).unwrap().unwrap();
        files.check();
        // Seven rows are new or changed. 戊 goes away. Four other rows of the old model have data of the user.
        assert_eq!((renewal.changed, renewal.removed, renewal.kept, renewal.pairs), (7, 1, 4, None), "part {part}");
        #[cfg(feature = "backup")]
        {
            let lines = renewal.lines();
            assert_eq!(lines[0].words(), ("replaced", "removed=1 kept-for-user=4".to_string()));
            assert_eq!(lines[1].table, "related");
        }
        let before = fs::read(&files.old).unwrap();
        assert!(files.renew(part).unwrap().is_none());
        assert!(fs::read(&files.old).unwrap() == before);
    }
}

/// The user has no learned pairs.
fn only_supplied_pairs(files: &Files) {
    run(&open(&files.old), "DELETE FROM related WHERE _id>2").unwrap();
    run(&open(&files.old), "UPDATE related SET score=0").unwrap();
}

/// Each build can replace such pairs.
#[test]
fn supplied_pairs_without_data_of_the_user_need_no_list() {
    for part in [1, 100] {
        let files = Files::new();
        only_supplied_pairs(&files);
        assert_eq!(files.renew(part).unwrap().unwrap().pairs, Some(3));
        let db = open(&files.old);
        assert_eq!(rows(&db, "related"), rows(&open(&files.new), "related"));
        assert_eq!(rows(&db, "SELECT key,value FROM metadata WHERE key LIKE 'related%'"), ["related_rows|3"]);
        assert!(!common::exists(&db, "main", "lime_related_base").unwrap());
        drop(db);
        assert!(files.renew(part).unwrap().is_none());
        // The next model has equal pairs. Then this table does not change.
        run(&open(&files.new), "UPDATE metadata SET value='9' WHERE key='ngram_data'").unwrap();
        assert_eq!(files.renew(part).unwrap().unwrap().pairs, None);
        assert_eq!(number(&open(&files.old), "main", "ngram_data"), Ok(9));
        // Only the score of the last pair is different.
        run(&open(&files.new), "UPDATE metadata SET value='10' WHERE key='ngram_data'").unwrap();
        run(&open(&files.new), "UPDATE related SET basescore=701 WHERE _id=3").unwrap();
        assert_eq!(files.renew(part).unwrap().unwrap().pairs, Some(3));
        assert_eq!(rows(&open(&files.old), "related"), rows(&open(&files.new), "related"));
        // The new model has fewer pairs.
        run(&open(&files.new), "UPDATE metadata SET value='11' WHERE key='ngram_data'").unwrap();
        run(&open(&files.new), "UPDATE metadata SET value='2' WHERE key='related_rows'").unwrap();
        run(&open(&files.new), "DELETE FROM related WHERE _id=3").unwrap();
        assert_eq!(files.renew(part).unwrap().unwrap().pairs, Some(2));
        assert_eq!(rows(&open(&files.old), "related"), rows(&open(&files.new), "related"));
    }
}

/// An import replaced the first rows with pairs of the user, and the number of the supplied rows stayed.
#[test]
fn imported_pairs_do_not_look_like_supplied_pairs() {
    for sql in ["UPDATE related SET basescore=0", "UPDATE related SET basescore=NULL WHERE _id=1", "DELETE FROM related WHERE _id=1"] {
        let files = Files::new();
        only_supplied_pairs(&files);
        run(&open(&files.old), "UPDATE related SET pword='自' || pword").unwrap();
        run(&open(&files.old), sql).unwrap();
        let pairs = || rows(&open(&files.old), "SELECT pword||cword FROM related WHERE pword LIKE '自%' ORDER BY 1");
        let before = pairs();
        files.renew(2).unwrap().unwrap();
        assert_eq!(pairs(), before, "{sql}");
    }
}

/// In each case, a row can belong to the user.
#[cfg(not(feature = "backup"))]
#[test]
fn uncertain_pairs_stay_without_the_list() {
    for sql in [
        "CREATE TABLE lime_related_base(x)",
        "DELETE FROM metadata WHERE key='related_rows'",
        "INSERT INTO related(pword,cword,score) VALUES('自','己',0)",
        "UPDATE related SET score=-1 WHERE _id=2",
    ] {
        let files = Files::new();
        only_supplied_pairs(&files);
        run(&open(&files.old), sql).unwrap();
        let pairs = rows(&open(&files.old), "related");
        files.renew(2).unwrap().unwrap();
        files.check_ngram();
        let db = open(&files.old);
        assert_eq!(rows(&db, "related"), pairs, "{sql}");
        assert_eq!(rows(&db, "SELECT value FROM metadata WHERE key='related_data'"), ["0"], "{sql}");
    }
}

/// A build without `backup` was first. Then a build with it finds the pairs that stayed.
#[test]
fn a_later_build_replaces_the_pairs_that_stayed() {
    let files = Files::new();
    run(&open(&files.old), "UPDATE metadata SET value='2' WHERE key='ngram_data'").unwrap();
    run(&open(&files.old), "INSERT INTO metadata VALUES('related_data','0')").unwrap();
    let ngram = rows(&open(&files.old), "ngram");
    assert_eq!(needed(&files.old, &files.new), Ok(cfg!(feature = "backup")));
    assert_eq!(files.renew(2).unwrap().is_some(), cfg!(feature = "backup"));
    files.check_pairs();
    assert_eq!(rows(&open(&files.old), "ngram"), ngram);
    assert_eq!(needed(&files.old, &files.new), Ok(false));
    // The number of the pairs stays if they stay again.
    run(&open(&files.new), "UPDATE metadata SET value='5' WHERE key='ngram_data'").unwrap();
    files.renew(2).unwrap().unwrap();
    let left = rows(&open(&files.old), "SELECT value FROM metadata WHERE key='related_data'");
    assert_eq!(left, if cfg!(feature = "backup") { vec![] } else { vec!["0".to_string()] });
}

/// A later version wrote the list of the pairs. DIME renews the model and leaves the pairs, and it does not try again at
/// each start.
#[cfg(feature = "backup")]
#[test]
fn pairs_with_a_list_of_a_later_version_stay() {
    let files = Files::new();
    let list: String = merge::pairs::seal(2, b"later").iter().map(|byte| format!("{byte:02x}")).collect();
    run(&open(&files.old), "CREATE TABLE lime_related_base(part INTEGER PRIMARY KEY, data BLOB NOT NULL)").unwrap();
    run(&open(&files.old), &format!("INSERT INTO lime_related_base VALUES(0,x'{list}')")).unwrap();
    let pairs = || (rows(&open(&files.old), "related"), rows(&open(&files.old), "lime_related_base"));
    let before = pairs();
    let renewal = files.renew(2).unwrap().unwrap();
    assert!(renewal.pairs.is_none() && renewal.merged.is_none());
    files.check_ngram();
    assert_eq!(pairs(), before);
    assert_eq!(needed(&files.old, &files.new), Ok(false));
}

#[test]
fn the_pause_follows_the_last_write() {
    let ms = Duration::from_millis;
    assert_eq!(pause_after(ms(2), PAUSE), ms(15));
    assert_eq!(pause_after(ms(30), PAUSE), ms(60));
    assert_eq!(pause_after(ms(400), PAUSE), ms(800));
    assert_eq!(pause_after(ms(3000), PAUSE), ms(1000));
}

/// The number of these texts in the bytes of a file
/// The first model of LIME: the size of the parts follows the time of the last write.
#[test]
fn the_parts_of_the_first_model_follow_the_disk() {
    let ms = Duration::from_millis;
    // The sizes for a disk with this time for each commit and for 1,000 rows
    let sizes = |commit: u64, rows: u64, follows: bool| {
        let mut pace = Pace::new(PART, PAUSE, follows);
        (0..8).map(|_| {
            let (part, write) = (pace.part, ms(commit + rows * pace.part as u64 / 1000));
            let pause = pace.next(write);
            assert_eq!(pause, if follows { write.max(ms(5)) } else { pause_after(write, PAUSE) });
            part
        }).collect::<Vec<_>>()
    };
    assert_eq!(sizes(3, 0, true), [4000, 8000, 16000, 20000, 20000, 20000, 20000, 20000], "fast");
    assert_eq!(sizes(5, 6, true)[..4], [4000, 4000, 4000, 4000], "between the two limits");
    assert_eq!(sizes(5, 40, true), [4000, 2000, 1000, 1000, 1000, 1000, 1000, 1000], "slow rows");
    // The time is in the commit. Small parts would need more time and would not help.
    assert_eq!(sizes(90, 2, true), [4000, 2000, 4000, 4000, 4000, 4000, 4000, 4000], "slow commits");
    // An update and DIME keep the size and the pauses.
    for (commit, rows) in [(3, 0), (5, 40), (90, 2)] {
        assert_eq!(sizes(commit, rows, false), [PART; 8]);
    }
    assert_eq!((PART, PAUSE), (4000, ms(15)));
}

fn found(path: &str, texts: impl Iterator<Item = String>) -> usize {
    let data = fs::read(path).unwrap();
    // Each text has 25 bytes or more, so a set of the parts is faster than a search for each text.
    let parts: std::collections::HashSet<_> = data.windows(24).filter(|part| part.starts_with(b"old-")).collect();
    texts.filter(|text| parts.contains(&text.as_bytes()[..24])).count()
}

/// Fill the database with supplied rows that the new model does not have. Rows of an earlier version are in its free
/// pages.
fn with_old_text(files: &Files) {
    let db = open(&files.old);
    let numbers = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<6000)";
    for sql in [
        "CREATE TABLE earlier(x)".to_string(),
        format!("INSERT INTO earlier {numbers} SELECT printf('old-free-%06d-----------', i) FROM n"),
        format!("INSERT INTO ngram {numbers} SELECT '',printf('old-word-%06d-----------', i),-9,0,NULL FROM n"),
        format!("INSERT INTO related(_id,pword,cword,score,basescore) {numbers} SELECT i+2,'x',printf('old-pair-%06d-----------', i),0,5 FROM n"),
        "UPDATE metadata SET value='6002' WHERE key='related_rows'".to_string(),
        "UPDATE ngram SET userscore=1 WHERE word LIKE 'old-word-000007%'".to_string(),
        "DROP TABLE earlier".to_string(),
    ] {
        run(&db, &sql).unwrap();
    }
}

fn old_texts(kind: &'static str) -> impl Iterator<Item = String> {
    (1..=6000).map(move |i| format!("old-{kind}-{i:06}-----------"))
}

/// A stopped call left a value for the free pages. The next call removes it.
#[test]
fn a_stop_during_the_work_on_free_pages() {
    let files = Files::new();
    only_supplied_pairs(&files);
    let db = open(&files.old);
    run(&db, "CREATE TABLE earlier AS SELECT zeroblob(3000000) AS x").unwrap();
    run(&db, "DROP TABLE earlier").unwrap();
    drop(db);
    let hook = |name: &str| if name == "erase" { panic!("stop") };
    assert!(std::panic::catch_unwind(|| with_hook(hook, || files.renew(1000))).is_err());
    HOOK.take();
    let state = || rows(&open(&files.old), "SELECT (SELECT count(*) FROM metadata WHERE key GLOB 'erase*'),(SELECT value FROM metadata WHERE key='ngram_data')");
    assert_eq!(state().len(), 1);
    assert!(state()[0].starts_with("1|"), "{:?}", state());
    let steps = std::sync::Arc::new(AtomicUsize::new(0));
    let count = steps.clone();
    let hook = move |name: &str| if name == "erase" { count.fetch_add(1, Ordering::Relaxed); };
    with_hook(hook, || files.renew(1000)).unwrap().unwrap();
    assert!(state()[0].starts_with("0|"), "{:?}", state());
    // More than one short transaction
    assert!(steps.load(Ordering::Relaxed) >= 2);
    assert!(files.renew(1000).unwrap().is_none());
}

#[test]
fn the_text_of_old_supplied_rows_does_not_stay_in_the_file() {
    // With a used pair, only a build with `backup` can replace the pairs.
    for (log, used) in [(false, false), (true, false), (false, cfg!(feature = "backup"))] {
        let files = Files::new();
        only_supplied_pairs(&files);
        with_old_text(&files);
        run(&open(&files.old), &format!("UPDATE related SET score={} WHERE _id=11", i32::from(used))).unwrap();
        for kind in ["free", "word", "pair"] {
            assert!(found(&files.old, old_texts(kind)) > 5900, "{kind}");
        }
        if log {
            assert_eq!(rows(&open(&files.old), "PRAGMA journal_mode=WAL"), ["wal"]);
        }
        // This connection keeps the write-ahead log.
        let reader = open(&files.old);
        count(&reader, "SELECT count(*) FROM ngram").unwrap();
        files.renew(1000).unwrap().unwrap();
        for file in [files.old.clone(), format!("{}-wal", files.old), format!("{}-journal", files.old)] {
            if Path::new(&file).exists() {
                assert_eq!(found(&file, old_texts("free")), 0, "{file}");
                assert!(found(&file, old_texts("pair")) < 10, "{file}");
                // The row with a use belongs to the user. SQLite can also leave a copy of a few keys in the unused part
                // of a page that is in use.
                assert!(found(&file, old_texts("word")) < 10, "{file}");
            }
        }
        let db = open(&files.old);
        assert_eq!(rows(&db, "SELECT userscore,basescore FROM ngram WHERE word LIKE 'old%'"), ["1|~"]);
        assert_eq!(rows(&db, "SELECT count(*) FROM metadata WHERE key GLOB 'erase*'"), ["0"]);
        assert_eq!(rows(&db, "PRAGMA integrity_check"), ["ok"]);
    }
}

#[test]
fn a_damaged_supplied_file_changes_nothing() {
    let files = Files::new();
    run(&open(&files.new), "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<900)
        INSERT INTO ngram SELECT '','詞'||i,-9,0,NULL FROM n").unwrap();
    let root = count(&open(&files.new), "SELECT rootpage FROM sqlite_schema WHERE name='ngram'").unwrap();
    let mut data = fs::read(&files.new).unwrap();
    // A wrong character that changes the order of the keys. A read of the rows does not find it.
    let mut wrong = data.clone();
    let text = "詞505".as_bytes();
    let places: Vec<_> = (0..data.len() - text.len()).filter(|&i| data[i..].starts_with(text)).collect();
    places.iter().for_each(|i| wrong[i + 3] = b'8');
    fs::write(&files.new, wrong).unwrap();
    let before = fs::read(&files.old).unwrap();
    // The integrity check of an old SQLite, for example 3.39 in iOS 16, does not find it.
    assert_eq!(check_order(&open(&files.new), "main"), Err(11));
    assert_eq!(check_order(&open(&files.old), "main"), Ok(()));
    assert_eq!(files.renew(2).map(|_| ()).map_err(|e| e & 255), Err(11));
    assert!(fs::read(&files.old).unwrap() == before);
    // The row pointers of the root page of `ngram`
    let start = (root as usize - 1) * 4096 + 12;
    data[start..start + 8].fill(0);
    fs::write(&files.new, data).unwrap();
    assert_eq!(files.renew(2).map(|_| ()).map_err(|e| e & 255), Err(11));
    assert!(fs::read(&files.old).unwrap() == before);
}

/// A write transaction must not lock the supplied file, and no second journal can stay. The SQLite library of Apple gives
/// error 10 to a second connection of the same process here, so this test is for Windows.
#[cfg(windows)]
#[test]
fn the_supplied_file_is_only_open_for_reads() {
    let files = Files::new();
    let new = files.new.clone();
    let hook = move |name: &str| {
        if name == "number" {
            let db = open(&new);
            run(&db, "BEGIN IMMEDIATE").unwrap();
            run(&db, "ROLLBACK").unwrap();
        }
    };
    with_hook(hook, || files.renew(2)).unwrap().unwrap();
    files.check();
}

/// These characters have a meaning in the name of an attached file.
#[test]
fn a_supplied_file_can_have_each_name() {
    let files = Files::new();
    let folder = Path::new(&files.new).parent().unwrap().join("a#b%20c 詞&mode=rw");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("50%#seed.db").to_str().unwrap().to_string();
    fs::rename(&files.new, &path).unwrap();
    #[cfg(windows)]
    assert_eq!(needed(&files.old, &format!(r"\\?\{path}")), Ok(true));
    assert!(renew(&files.old, &path).unwrap().is_some());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn only_a_newer_supplied_database_has_an_effect() {
    let files = Files::new();
    let before = fs::read(&files.old).unwrap();
    let same = |result: Result<Option<Renewal>>, wanted: Result<()>| {
        assert_eq!(result.map(|renewal| assert!(renewal.is_none())), wanted);
        assert!(fs::read(&files.old).unwrap() == before);
    };
    for number in ["0", "-1", "x"] {
        run(&open(&files.new), &format!("UPDATE metadata SET value='{number}' WHERE key='ngram_data'")).unwrap();
        same(files.renew(2), Ok(()));
    }
    same(renew(&files.old, &files.folder.path("missing.db")), Err(14));
    assert!(!Path::new(&files.folder.path("missing.db")).exists());
    run(&open(&files.new), "UPDATE metadata SET value='9' WHERE key='ngram_data'").unwrap();
    // A supplied database without rows must not empty the model.
    run(&open(&files.new), "UPDATE metadata SET value='2' WHERE key='ngram_schema'").unwrap();
    same(files.renew(2), Err(1));
    run(&open(&files.new), "UPDATE metadata SET value='3' WHERE key='ngram_schema'").unwrap();
    run(&open(&files.new), "DELETE FROM ngram").unwrap();
    same(files.renew(2), Err(1));
}

#[test]
fn a_supplied_model_without_the_lime_tables() {
    let files = Files::new();
    for sql in ["DROP TABLE related", "DELETE FROM metadata WHERE key IN ('ngram_schema','related_rows')", "PRAGMA user_version=3"] {
        run(&open(&files.new), sql).unwrap();
    }
    let pairs = rows(&open(&files.old), "related");
    files.renew(3).unwrap().unwrap();
    let db = open(&files.old);
    assert_eq!(rows(&db, "related"), pairs);
    assert_eq!(rows(&db, "SELECT value FROM metadata WHERE key IN ('ngram_data','related_rows') ORDER BY key"), ["2", "2"]);
}

/// Learning between the read of a part and its write, and during the merge of the pairs
#[cfg(feature = "backup")]
#[test]
fn learning_during_the_step_stays() {
    let files = Files::new();
    let old = files.old.clone();
    let (mut reads, mut merges) = (0, 0);
    let hook = move |name: &str| {
        if name == "read" {
            reads += 1;
            // 戊 leaves the model, but the user selects it now. 辰 is new.
            run(&open(&old), "UPDATE ngram SET userscore=userscore+1 WHERE word='戊'").unwrap();
            run(&open(&old), LEARN).unwrap();
        } else if name == "pairs" {
            merges += 1;
            assert!(merges <= 3);
            run(&open(&old), "INSERT INTO related(pword,cword,score) SELECT '後','來',5 WHERE NOT EXISTS(SELECT 1 FROM related WHERE pword='後')").unwrap();
            if merges < 3 {
                run(&open(&old), "UPDATE related SET score=score+1 WHERE cword='來'").unwrap();
            }
        } else if name == "number" {
            assert!(reads == 4 && merges == 3, "{reads} {merges}");
        }
    };
    with_hook(hook, || files.renew(2)).unwrap().unwrap();
    let db = open(&files.old);
    let used = rows(&db, "SELECT word,userscore,basescore FROM ngram WHERE word IN ('丙','戊','晚') ORDER BY word");
    assert_eq!(used, ["丙|8|-1.5", "戊|4|~", "晚|4|~"]);
    assert_eq!(rows(&db, "SELECT score FROM related WHERE cword='來'"), ["7"]);

    // Learning in `ngram` does not start the merge of the pairs again.
    let files = Files::new();
    let (old, mut merges) = (files.old.clone(), 0);
    let hook = move |name: &str| {
        if name == "pairs" {
            merges += 1;
            assert_eq!(merges, 1);
            run(&open(&old), LEARN).unwrap();
        }
    };
    with_hook(hook, || files.renew(2)).unwrap().unwrap();
}

#[test]
fn a_stop_at_each_place_leaves_a_usable_database() {
    if let (Ok(old), Ok(stop)) = (std::env::var("LIME_RENEW_OLD"), std::env::var("LIME_RENEW_STOP")) {
        let (name, number) = stop.split_once(' ').unwrap();
        let (name, mut left) = (name.to_string(), number.parse::<i32>().unwrap());
        let hook = move |at: &str| {
            if at == name {
                left -= 1;
                if left == 0 {
                    std::process::abort();
                }
            }
        };
        let _ = with_hook(hook, || renew_parts(&old, &std::env::var("LIME_RENEW_NEW").unwrap(), 2, Duration::ZERO, false, false));
        return;
    }
    std::thread::scope(|scope| {
        for stop in ["read 1", "read 2", "part 1", "part 3", "ngram 1", if cfg!(feature = "backup") { "pairs 1" } else { "part 2" }, "related 1", "number 1", "replace 1", "free 1"] {
            scope.spawn(move || {
                let files = Files::new();
                if stop == "replace 1" {
                    only_supplied_pairs(&files);
                }
                if stop == "free 1" {
                    run(&open(&files.old), "CREATE TABLE x(y)").unwrap();
                    run(&open(&files.old), "INSERT INTO x VALUES(zeroblob(400000))").unwrap();
                    run(&open(&files.old), "DROP TABLE x").unwrap();
                }
                let pairs = rows(&open(&files.old), "related");
                let status = Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "renew::tests::a_stop_at_each_place_leaves_a_usable_database"])
                    .envs([("LIME_RENEW_OLD", files.old.as_str()), ("LIME_RENEW_NEW", &files.new), ("LIME_RENEW_STOP", stop)])
                    .output()
                    .unwrap()
                    .status;
                assert!(!status.success(), "{stop}");
                let db = open(&files.old);
                assert_eq!(rows(&db, "PRAGMA integrity_check"), ["ok"], "{stop}");
                assert_eq!(number(&db, "main", "ngram_data"), Ok(0), "{stop}");
                // Each supplied row has an old or a new score.
                run(&db, &format!("ATTACH DATABASE '{}' AS new", files.new)).unwrap();
                let wrong = "SELECT count(*) FROM ngram AS m WHERE basescore IS NOT NULL AND basescore NOT IN (-1,-2,-3,-3.5,-4)
                    AND NOT EXISTS(SELECT 1 FROM new.ngram AS n WHERE n.context=m.context AND n.word=m.word AND n.basescore=m.basescore)";
                assert_eq!(count(&db, wrong), Ok(0), "{stop}");
                assert_eq!(rows(&db, "SELECT userscore FROM ngram WHERE userscore>0 ORDER BY 1"), ["2", "3", "4", "5"], "{stop}");
                if stop == "replace 1" {
                    assert_eq!(rows(&db, "related"), pairs);
                    assert_eq!(number(&db, "main", "related_rows"), Ok(2));
                }
                drop(db);
                assert!(files.renew(2).unwrap().is_some());
                if stop == "replace 1" {
                    files.check_ngram();
                    assert_eq!(rows(&open(&files.old), "related"), rows(&open(&files.new), "related"));
                } else {
                    files.check();
                }
            });
        }
    });
}

#[cfg(feature = "backup")]
#[test]
fn a_cancelled_step_continues_later() {
    unsafe extern "C" fn stop(context: *mut std::ffi::c_void, _: i32, done: u64, _: u64) -> i32 {
        let left = unsafe { &mut *context.cast::<i32>() };
        *left -= i32::from(done > 0);
        i32::from(*left < 0)
    }
    let files = Files::new();
    let mut left = 1;
    let active = crate::progress::Active::new(Some(stop), (&raw mut left).cast());
    assert_eq!(files.renew(2).map(|_| ()).map_err(|e| e & 255), Err(9));
    drop(active);
    assert_eq!(number(&open(&files.old), "main", "ngram_data"), Ok(0));
    files.renew(2).unwrap().unwrap();
    files.check();
}

/// $env:LIME_TEST_OLD = '<old supplied or personal database>'; $env:LIME_TEST_NEW = '<new supplied database>'
/// cargo test --release --all-features the_real_models -- --ignored --nocapture
#[test]
#[ignore = "needs LIME_TEST_OLD, LIME_TEST_NEW, and a release build"]
fn the_real_models() {
    let folder = Fixture::new();
    let (old, new) = (folder.path("lime.db"), folder.path("seed.db"));
    fs::copy(std::env::var("LIME_TEST_OLD").expect("LIME_TEST_OLD"), &old).unwrap();
    fs::copy(std::env::var("LIME_TEST_NEW").expect("LIME_TEST_NEW"), &new).unwrap();
    let db = open(&old);
    for sql in [
        "UPDATE ngram SET userscore=length(word)+1 WHERE abs(random())%100=0",
        "UPDATE ngram SET customorder=1 WHERE context='' AND userscore=0 AND abs(random())%500=0",
        "INSERT INTO ngram(context,word,userscore) SELECT context,word||'甲甲',3 FROM ngram WHERE abs(random())%100=0",
        "CREATE TEMP TABLE user AS SELECT context,word,userscore,customorder FROM ngram WHERE userscore<>0 OR customorder IS NOT NULL",
    ] {
        run(&db, sql).unwrap();
    }
    let pairs = common::exists(&db, "main", "related").unwrap();
    if pairs {
        if std::env::var("LIME_TEST_PAIRS").is_ok() {
            run(&db, "UPDATE related SET score=2 WHERE _id%1000=5").unwrap();
        }
        run(&db, "CREATE TEMP TABLE learned AS SELECT pword,cword FROM related WHERE score>0").unwrap();
    }
    let part = std::env::var("LIME_TEST_PART").map_or(PART, |n| n.parse().unwrap());
    let stop = AtomicBool::new(false);
    // One task reads as a key does, but without a wait. One task writes as the learning does.
    let measure = |work: &dyn Fn() -> Option<Renewal>| std::thread::scope(|scope| {
        stop.store(false, Ordering::Relaxed);
        let measure = |write: bool| {
            let (old, stop) = (&old, &stop);
            scope.spawn(move || {
                let mut db = open(old);
                let mut waits = Vec::new();
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    let begin = Instant::now();
                    loop {
                        let result = if write {
                            db.write(|db| run(db, &format!("INSERT INTO ngram(context,word,userscore) VALUES('test','{n}',1) ON CONFLICT(context,word) DO UPDATE SET userscore=userscore+1")))
                        } else {
                            count(&db, "SELECT count(*) FROM (SELECT word FROM ngram WHERE context='' AND word>'一' AND word<'丁')").map(drop)
                        };
                        match result {
                            Ok(()) => break,
                            Err(e) if matches!(e & 255, 5 | 6) => std::thread::sleep(Duration::from_micros(200)),
                            Err(e) => panic!("SQLite error {e}"),
                        }
                    }
                    waits.push(begin.elapsed().as_secs_f64() * 1000.0);
                    n += 1;
                    std::thread::sleep(Duration::from_millis(if write { 50 } else { 1 }));
                }
                waits.sort_by(f64::total_cmp);
                waits
            })
        };
        let (reads, writes) = (measure(false), measure(true));
        let begin = Instant::now();
        let renewal = work();
        let total = begin.elapsed();
        stop.store(true, Ordering::Relaxed);
        (reads.join().unwrap(), writes.join().unwrap(), total, renewal)
    });
    let show = |waits: [&Vec<f64>; 2]| {
        for (name, waits) in ["read", "learning"].iter().zip(waits) {
            let at = |share: f64| waits[((waits.len() - 1) as f64 * share) as usize];
            println!("{name}: {} times, median {:.1} ms, 99% {:.1} ms, longest {:.1} ms", waits.len(), at(0.5), at(0.99), at(1.0));
            println!("  above 30 ms: {}", waits.iter().filter(|w| **w > 30.0).count());
        }
    };
    let (reads, before, _, _) = measure(&|| {
        std::thread::sleep(Duration::from_secs(5));
        None
    });
    println!("without the step:");
    show([&reads, &before]);
    let (reads, writes, total, renewal) = measure(&|| renew_parts(&old, &new, part, PAUSE, false, false).unwrap());
    let renewal = renewal.unwrap();
    println!("part {part}: total {:.2} s, longest write {:.1} ms", total.as_secs_f64(), renewal.longest.as_secs_f64() * 1000.0);
    println!("{renewal:?}");
    show([&reads, &writes]);
    run(&db, &format!("ATTACH DATABASE '{new}' AS new")).unwrap();
    let none = |sql: &str| assert_eq!(count(&db, &format!("SELECT count(*) FROM ({sql})")), Ok(0), "{sql}");
    none("SELECT context,word,basescore FROM main.ngram WHERE basescore IS NOT NULL EXCEPT SELECT context,word,basescore FROM new.ngram");
    none("SELECT context,word,basescore FROM new.ngram EXCEPT SELECT context,word,basescore FROM main.ngram");
    none("SELECT * FROM temp.user EXCEPT SELECT context,word,userscore,customorder FROM main.ngram");
    none("SELECT 1 FROM main.ngram WHERE basescore IS NULL AND userscore=0 AND customorder IS NULL");
    assert_eq!(count(&db, "SELECT sum(userscore) FROM ngram WHERE context='test'"), Ok((before.len() + writes.len()) as i32));
    if pairs {
        none("SELECT * FROM temp.learned EXCEPT SELECT pword,cword FROM main.related WHERE score=2");
        none("SELECT pword,cword,basescore FROM new.related EXCEPT SELECT pword,cword,basescore FROM main.related");
        let rest = "SELECT count(*) FROM main.related AS m WHERE score=0 AND NOT EXISTS(SELECT 1 FROM new.related AS n WHERE n.pword=m.pword AND n.cword=m.cword)";
        assert_eq!(count(&db, rest), Ok(0));
    }
    assert_eq!(rows(&db, "PRAGMA integrity_check"), ["ok"]);
    let size = |path: &str| fs::metadata(path).unwrap().len();
    println!("{} free pages of {}", count(&db, "PRAGMA main.freelist_count").unwrap(), count(&db, "PRAGMA main.page_count").unwrap());
    println!("file {} bytes, supplied file {} bytes", size(&old), size(&new));
    let begin = Instant::now();
    assert!(renew(&old, &new).unwrap().is_none());
    println!("second call {:.2} ms", begin.elapsed().as_secs_f64() * 1000.0);
}

const ORDER_CHILD: &str = "LIME_ORDER_CHILD";

/// The check of a large file needs little memory. The limit of SQLite is for the complete process, so the test uses its own.
#[test]
fn the_check_of_the_order_needs_little_memory() {
    if let Ok(path) = std::env::var(ORDER_CHILD) {
        let db = open(&path);
        run(&db, "PRAGMA temp_store=MEMORY").unwrap();
        db.once(c"PRAGMA hard_heap_limit=4000000").unwrap().finish().unwrap();
        assert_eq!(check_order(&db, "main"), Ok(()));
        return;
    }
    let folder = Fixture::new();
    let path = folder.database("model.db");
    run(&open(&path), "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100000)
        INSERT INTO ngram(context,word) SELECT '前後文','詞語的文字'||i FROM n").unwrap();
    let name = "renew::tests::the_check_of_the_order_needs_little_memory";
    let result = Command::new(std::env::current_exe().unwrap()).args([name, "--exact"]).env(ORDER_CHILD, &path).output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stdout));
}
