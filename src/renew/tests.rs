use super::*;
use crate::fixture::{Fixture, make_common, open, rows};
use std::cell::RefCell;
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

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
fn with_hook<T>(hook: impl FnMut(&str) + 'static, work: impl FnOnce() -> T) -> T {
    HOOK.replace(Some(Box::new(hook)));
    let result = work();
    HOOK.take();
    result
}

const LEARN: &str = "INSERT INTO ngram(context,word,userscore) VALUES('','丙',1),('','晚',1) ON CONFLICT DO UPDATE SET userscore=userscore+1";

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
            "INSERT INTO ngram VALUES('','甲',-1,0,NULL),('','乙',-2,0,NULL),('','丙',-3,4,NULL),('','丁',-3.5,0,6)",
            // The new model does not have these rows: without use, used, imported, added, and with a later mark.
            "INSERT INTO ngram VALUES('','戊',-4,0,NULL),('','己',-4,5,NULL),('','庚',-4,0,2),('@#d/ab','辛',-4,0,-1),('~甲','乙',-4,0,-3)",
            // Rows of the user only. The new model has the last one.
            "INSERT INTO ngram VALUES('','自己',NULL,3,NULL),('','匯入',NULL,0,1),('@wu0','添',NULL,0,-1),('@wu0','停',NULL,0,-2),('','新詞',NULL,2,NULL)",
            "INSERT INTO metadata VALUES('generation','4')",
            // Learned, only learned, and changed by the user
            "UPDATE related SET score=3 WHERE cword='好'",
            "INSERT INTO related(pword,cword,score) VALUES('自','己',2)",
            "UPDATE metadata SET value='0' WHERE key='ngram_data'",
        ] {
            run(&open(&old), sql).unwrap();
        }
        for sql in [
            "INSERT INTO ngram VALUES('','甲',-1,0,NULL),('','乙',-2.5,0,NULL),('','丙',-1.5,0,NULL),('','丁',-0.5,0,NULL)",
            "INSERT INTO ngram VALUES('','新詞',-5,0,NULL),('','更新',-6,0,NULL),('~甲','新詞',-7,0,NULL),('龘','末',-8,0,NULL)",
            "DELETE FROM related",
            "INSERT INTO related(pword,cword,basescore) VALUES('他','們',900),('你','好',800),('大','家',700)",
            "UPDATE metadata SET value='3' WHERE key='related_rows'",
        ] {
            run(&open(&new), sql).unwrap();
        }
        Self { folder, old, new }
    }

    fn renew(&self, part: usize) -> Result<Option<Renewal>> {
        renew_parts(&self.old, &self.new, part, Duration::ZERO)
    }

    fn check(&self) {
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
        // 我們 was supplied and not used.
        assert_eq!(
            rows(&db, "SELECT _id,pword,cword,score,basescore FROM related ORDER BY _id"),
            ["1|他|們|0|900", "2|你|好|3|800", "3|大|家|0|700", "4|自|己|2|0"]
        );
        assert_eq!(rows(&db, "SELECT value FROM metadata ORDER BY key"), ["4", "3", "2", "3", "3"]);
        assert_eq!(db.number(c"PRAGMA user_version"), Ok(105));
    }
}

#[test]
fn new_model_rows_replace_the_old_ones_and_the_data_of_the_user_stays() {
    for part in [1, 2, 3, 100] {
        let files = Files::new();
        let renewal = files.renew(part).unwrap().unwrap();
        files.check();
        let words: Vec<_> = renewal.lines.iter().map(|l| (l.table.as_str(), l.changed, l.words())).collect();
        // Seven rows are new or changed. 戊 goes away. Four other rows of the old model have data of the user.
        assert_eq!(words[0], ("ngram", 7, ("replaced", "removed=1 kept-for-user=4".to_string())), "part {part}");
        assert_eq!(words[1].0, "related");
        let before = fs::read(&files.old).unwrap();
        assert!(files.renew(part).unwrap().is_none());
        assert!(fs::read(&files.old).unwrap() == before);
    }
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
    assert_eq!(files.renew(3).unwrap().unwrap().lines.len(), 1);
    let db = open(&files.old);
    assert_eq!(rows(&db, "related"), pairs);
    assert_eq!(rows(&db, "SELECT value FROM metadata WHERE key IN ('ngram_data','related_rows') ORDER BY key"), ["2", "2"]);
}

/// Learning between the read of a part and its write, and during the merge of the pairs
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
        let _ = with_hook(hook, || renew_parts(&old, &std::env::var("LIME_RENEW_NEW").unwrap(), 2, Duration::ZERO));
        return;
    }
    std::thread::scope(|scope| {
        for stop in ["read 1", "read 2", "part 1", "part 3", "ngram 1", "pairs 1", "related 1", "number 1"] {
            scope.spawn(move || {
                let files = Files::new();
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
                drop(db);
                assert!(files.renew(2).unwrap().is_some());
                files.check();
            });
        }
    });
}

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
        run(&db, "UPDATE related SET score=2 WHERE _id%1000=5").unwrap();
        run(&db, "CREATE TEMP TABLE learned AS SELECT pword,cword FROM related WHERE score>0").unwrap();
    }
    let part = std::env::var("LIME_TEST_PART").map_or(PART, |n| n.parse().unwrap());
    let stop = AtomicBool::new(false);
    // One task reads as a key does, but without a wait. One task writes as the learning does.
    let (reads, writes, total, renewal) = std::thread::scope(|scope| {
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
                            db.write(|db| run(db, &format!("INSERT INTO ngram(context,word,userscore) VALUES('test','{n}',1)")))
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
        let renewal = renew_parts(&old, &new, part, PAUSE);
        let total = begin.elapsed();
        stop.store(true, Ordering::Relaxed);
        (reads.join().unwrap(), writes.join().unwrap(), total, renewal.unwrap().unwrap())
    });
    println!("part {part}: total {:.2} s, longest write {:.1} ms", total.as_secs_f64(), renewal.longest.as_secs_f64() * 1000.0);
    for line in &renewal.lines {
        println!("{} +{} ~{} {:?}", line.table, line.added, line.changed, line.words());
    }
    for (name, waits) in [("read", &reads), ("learning", &writes)] {
        let at = |share: f64| waits[((waits.len() - 1) as f64 * share) as usize];
        println!("{name}: {} times, median {:.1} ms, 99% {:.1} ms, longest {:.1} ms", waits.len(), at(0.5), at(0.99), at(1.0));
        println!("  above 30 ms: {}", waits.iter().filter(|w| **w > 30.0).count());
    }
    run(&db, &format!("ATTACH DATABASE '{new}' AS new")).unwrap();
    let none = |sql: &str| assert_eq!(count(&db, &format!("SELECT count(*) FROM ({sql})")), Ok(0), "{sql}");
    none("SELECT context,word,basescore FROM main.ngram WHERE basescore IS NOT NULL EXCEPT SELECT context,word,basescore FROM new.ngram");
    none("SELECT context,word,basescore FROM new.ngram EXCEPT SELECT context,word,basescore FROM main.ngram");
    none("SELECT * FROM temp.user EXCEPT SELECT context,word,userscore,customorder FROM main.ngram");
    none("SELECT 1 FROM main.ngram WHERE basescore IS NULL AND userscore=0 AND customorder IS NULL");
    assert_eq!(count(&db, "SELECT count(*) FROM ngram WHERE context='test'"), Ok(writes.len() as i32));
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
