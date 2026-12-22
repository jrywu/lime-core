use super::*;
use crate::model::tests::Fixture;
use std::process::Command;

type Words = Vec<String>;

fn rows(count: usize) -> Vec<(Vec<u16>, Vec<u16>)> {
    (0..count)
        .map(|i| {
            let word = char::from_u32(0x4e00 + i as u32).unwrap().to_string();
            (wide(&format!("{:03}", i / 2)), wide(&word))
        })
        .collect()
}

fn views(rows: &[(Vec<u16>, Vec<u16>)]) -> Vec<(&[u16], &[u16])> {
    rows.iter().map(|(a, b)| (&a[..], &b[..])).collect()
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(Vec<u16>, Vec<u16>)> {
    rows.iter().map(|(a, b)| (wide(a), wide(b))).collect()
}

fn store(model: &mut Model, version: &str, rows: &[(Vec<u16>, Vec<u16>)]) -> Result<()> {
    model.dayi_store(&wide(version), &wide("source.txt"), &views(rows))
}

fn words(model: &mut Model, version: &str, code: &str) -> Option<Words> {
    let found = model.dayi_lookup(&wide(version), &wide(code)).ok()??;
    Some(
        found
            .iter()
            .map(|(word, _)| String::from_utf16(word).unwrap())
            .collect(),
    )
}

fn text(model: &mut Model, sql: &'static std::ffi::CStr) -> String {
    let mut stmt = model.db.query(sql, &[]).unwrap();
    assert!(stmt.next().unwrap());
    String::from_utf16(&stmt.text(0).unwrap()).unwrap()
}

const V1: &str = "dime-shortcut-1";
const V2: &str = "dime-shortcut-2";

#[test]
fn schema_order_and_metadata() {
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    assert!(!model.dayi_ready(&wide(V1)));
    assert_eq!(words(&mut model, V1, "1f."), None);
    let data = pairs(&[("abc", "中"), ("1f.", "詩"), ("abc", "一"), ("abc", "中")]);
    store(&mut model, V1, &data).unwrap();
    assert!(model.dayi_ready(&wide(V1)));
    assert_eq!(words(&mut model, V1, "abc").unwrap(), ["中", "一", "中"]);
    assert_eq!(words(&mut model, V1, "1f.").unwrap(), ["詩"]);
    assert_eq!(words(&mut model, V1, "zzz").unwrap(), Words::new());
    assert_eq!(words(&mut model, V2, "abc"), None);
    // The text comes from Database/lime.db in LIME v105.
    assert_eq!(
        text(&mut model, c"SELECT sql FROM sqlite_master WHERE type='table' AND name='dayi'"),
        "CREATE TABLE dayi (_id INTEGER primary key autoincrement,  code text, code3r text, word text, related text, score integer, 'basescore' type integer)"
    );
    assert_eq!(
        text(&mut model, c"SELECT sql FROM sqlite_master WHERE name='dayi_idx_code'"),
        "CREATE INDEX [dayi_idx_code] ON [dayi] ([code])"
    );
    assert_eq!(
        text(&mut model, c"SELECT group_concat(title||'='||desc,';') FROM (SELECT * FROM im WHERE code='dayi' AND title<>'import' ORDER BY _id)"),
        "source=source.txt;name=大易三碼簡碼;amount=4;version=dime-shortcut-1"
    );
    assert_eq!(model.db.number(c"PRAGMA user_version"), Ok(3));
    assert_eq!(model.db.number(c"SELECT count(*) FROM dayi WHERE code3r IS NULL AND related IS NULL AND score=0 AND basescore=0"), Ok(4));
    let mut plan = model
        .db
        .query(c"EXPLAIN QUERY PLAN SELECT coalesce(d.word,'') FROM im LEFT JOIN dayi d ON d.code=?2 WHERE im.code='dayi' AND im.title='version' AND im.desc=?1 ORDER BY d._id", &[])
        .unwrap();
    let mut details = String::new();
    while plan.next().unwrap() {
        details += &String::from_utf16(&plan.text(3).unwrap()).unwrap();
    }
    assert!(details.contains("dayi_idx_code"), "{details}");
}

#[test]
fn stored_once_and_replaced_after_a_source_change() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    let phrase = wide("天氣");
    model.learn(&[(&[], &phrase)], 1).unwrap();
    model.sync(&wide("天"), &[&wide("晴")]).unwrap();
    store(&mut model, V1, &pairs(&[("abc", "中"), ("abd", "文")])).unwrap();
    // A second generation with the same version keeps the first rows.
    store(&mut model, V1, &pairs(&[("abc", "錯")])).unwrap();
    assert_eq!(words(&mut model, V1, "abc").unwrap(), ["中"]);
    model.db.execute(c"UPDATE dayi SET score=7", &[]).unwrap();
    store(&mut model, V2, &pairs(&[("abx", "新"), ("abc", "中")])).unwrap();
    assert_eq!(words(&mut model, V1, "abc"), None);
    assert_eq!(words(&mut model, V2, "abd").unwrap(), Words::new());
    assert_eq!(
        text(&mut model, c"SELECT group_concat(_id||code||word||score) FROM (SELECT * FROM dayi ORDER BY _id)"),
        "1abx新0,2abc中7"
    );
    assert_eq!(model.db.number(c"SELECT count(*) FROM im"), Ok(5));
    assert_eq!(model.lookup(&[], &phrase).unwrap().uses, 1);
    assert_eq!(model.lookup(&[], &wide("天晴")).unwrap().order, 1);
}

#[test]
fn user_tables_and_read_only_files_stay_unchanged() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    assert_eq!(store(&mut model, "other-1", &rows(2)), Err(1));
    for sql in [TABLE, INDEX, METADATA] {
        model.db.execute(sql, &[]).unwrap();
    }
    model.db.execute(c"INSERT INTO dayi(code,word,score) VALUES('abc','我',9)", &[]).unwrap();
    model.db.execute(c"INSERT INTO im(code,title,desc) VALUES('dayi','version','2015')", &[]).unwrap();
    assert_eq!(store(&mut model, V1, &rows(2)), Err(19));
    assert_eq!(words(&mut model, V1, "abc"), None);
    assert!(model.valid);
    assert_eq!(text(&mut model, c"SELECT group_concat(code||word||score) FROM dayi"), "abc我9");
    drop(model);
    let before = std::fs::read(&file).unwrap();
    let mut model = Model::open(&file, "", true, false).unwrap();
    assert_eq!(store(&mut model, V1, &rows(2)), Err(8));
    drop(model);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn failed_and_busy_generation_keeps_the_previous_rows() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    store(&mut model, V1, &pairs(&[("abc", "中")])).unwrap();
    model.db.execute(c"CREATE TRIGGER reject BEFORE INSERT ON im WHEN NEW.title='version' BEGIN SELECT RAISE(ABORT,'reject'); END", &[]).unwrap();
    assert!(store(&mut model, V2, &rows(100)).is_err());
    assert_eq!(words(&mut model, V1, "abc").unwrap(), ["中"]);
    model.db.execute(c"DROP TRIGGER reject", &[]).unwrap();
    let writer = Connection::open(&file, false).unwrap();
    writer.execute(c"BEGIN IMMEDIATE", &[]).unwrap();
    assert_eq!(store(&mut model, V2, &rows(100)), Err(5));
    assert_eq!(words(&mut model, V1, "abc").unwrap(), ["中"]);
    writer.execute(c"ROLLBACK", &[]).unwrap();
    store(&mut model, V2, &rows(100)).unwrap();
    assert_eq!(words(&mut model, V2, "001").unwrap().len(), 2);
}

// The parent tests start this test in a separate process.
#[test]
fn child_process() {
    let Ok(file) = std::env::var("LIME_DAYI_CHILD") else {
        return;
    };
    let mut model = Model::open(&file, "", false, false).unwrap();
    let data = rows(4000);
    if std::env::var_os("LIME_DAYI_ABORT").is_some() {
        // A small cache writes pages to the database before the commit.
        model.db.query(c"PRAGMA cache_size=5", &[]).unwrap().finish().unwrap();
        model.db.execute(c"BEGIN IMMEDIATE", &[]).unwrap();
        fill(&mut model.db, &wide(V2), &wide("source.txt"), &views(&data)).unwrap();
        std::process::abort();
    }
    for _ in 0..500 {
        if model.dayi_ready(&wide(V1)) || store(&mut model, V1, &data).is_ok() {
            assert_eq!(words(&mut model, V1, "001").unwrap(), ["\u{4e02}", "\u{4e03}"]);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the store stayed busy");
}

fn child(file: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "dayi::tests::child_process"])
        .env("LIME_DAYI_CHILD", file)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

#[test]
fn two_processes_generate_one_table() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    for _ in 0..2 {
        let children: Vec<_> = (0..4).map(|_| child(&file).spawn().unwrap()).collect();
        for mut process in children {
            assert!(process.wait().unwrap().success());
        }
        let model = Model::open(&file, "", false, false).unwrap();
        assert_eq!(model.db.number(c"SELECT count(*) FROM dayi"), Ok(4000));
        assert_eq!(model.db.number(c"SELECT count(*) FROM im"), Ok(5));
        assert_eq!(model.db.number(c"SELECT count(*) FROM ngram"), Ok(3));
    }
}

#[test]
fn an_aborted_process_leaves_the_previous_rows() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    store(&mut model, V1, &pairs(&[("abc", "中")])).unwrap();
    let phrase = wide("天氣");
    model.learn(&[(&[], &phrase)], 1).unwrap();
    drop(model);
    assert!(!child(&file).env("LIME_DAYI_ABORT", "1").status().unwrap().success());
    let journal = std::fs::metadata(format!("{file}-journal")).unwrap();
    assert!(journal.len() > 0);
    let mut model = Model::open(&file, "", false, false).unwrap();
    assert_eq!(words(&mut model, V1, "abc").unwrap(), ["中"]);
    assert_eq!(model.db.number(c"SELECT count(*) FROM dayi"), Ok(1));
    assert_eq!(model.lookup(&[], &phrase).unwrap().uses, 1);
    assert_eq!(text(&mut model, c"PRAGMA integrity_check"), "ok");
    store(&mut model, V2, &rows(4000)).unwrap();
    assert_eq!(model.db.number(c"SELECT count(*) FROM dayi"), Ok(4000));
}
