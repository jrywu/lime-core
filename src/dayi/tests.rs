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

fn store_native(
    model: &mut Model,
    version: &str,
    rows: &[(Vec<u16>, Vec<u16>)],
    native: usize,
) -> Result<()> {
    let metadata = pairs(&[("source", "source.txt"), ("name", "大易")]);
    model.dayi_store(&Import {
        version: &wide(version),
        metadata: &views(&metadata),
        rows: &views(rows),
        native,
    })
}

fn store(model: &mut Model, version: &str, rows: &[(Vec<u16>, Vec<u16>)]) -> Result<()> {
    store_native(model, version, rows, rows.len())
}

fn find(model: &mut Model, version: &str, search: Search, text: &str) -> Option<Words> {
    let mut found = Words::new();
    let current = model
        .dayi_rows(&wide(version), search, &wide(text), |id, code, word| {
            let [code, word] = [code, word].map(|s| String::from_utf16(s).unwrap());
            found.push(format!("{id}{code}{word}"));
        })
        .ok()?;
    if !current {
        assert!(found.is_empty());
    }
    current.then_some(found)
}

fn words(model: &mut Model, version: &str, code: &str) -> Option<Words> {
    let mut found = Words::new();
    model
        .dayi_rows(&wide(version), Search::Exact, &wide(code), |_, _, word| {
            found.push(String::from_utf16(word).unwrap());
        })
        .ok()?
        .then_some(found)
}

fn text(model: &mut Model, sql: &'static std::ffi::CStr) -> String {
    let mut stmt = model.db.query(sql, &[]).unwrap();
    assert!(stmt.next().unwrap());
    String::from_utf16(&stmt.text(0).unwrap()).unwrap()
}

// The state that commit 504430a left in a profile.
fn shortcut_table(model: &mut Model) {
    for sql in [TABLE, INDEX, METADATA] {
        model.db.execute(sql, &[]).unwrap();
    }
    for sql in [
        c"INSERT INTO dayi(code,word,score,basescore) VALUES('abd','詩',7,0),('abd','文',0,0)",
        c"INSERT INTO im(code,title,desc) VALUES('dayi','source','source.txt'),('dayi','name','大易三碼簡碼'),
            ('dayi','amount','2'),('dayi','version','dime-shortcut-1-9-00'),('dayi','import','2026-12-22')",
    ] {
        model.db.execute(sql, &[]).unwrap();
    }
}

const V1: &str = "dime-dayi-1";
const V2: &str = "dime-dayi-2";

#[test]
fn schema_order_and_metadata() {
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    assert_eq!(model.dayi_state(&wide(V1)), State::Outdated);
    assert_eq!(words(&mut model, V1, "1f."), None);
    let data = pairs(&[("abc", "中"), ("1fg.", "詩"), ("abc", "一"), ("ab", "二"), ("1f.", "詩"), ("abc", "三")]);
    store_native(&mut model, V1, &data, 4).unwrap();
    assert_eq!(model.dayi_state(&wide(V1)), State::Ready);
    assert_eq!(model.dayi_state(&wide(V2)), State::Outdated);
    assert_eq!(words(&mut model, V2, "abc"), None);
    // The text comes from Database/lime.db in LIME v105, and version 106 adds userversion.
    assert_eq!(
        text(&mut model, c"SELECT sql FROM sqlite_master WHERE type='table' AND name='dayi'"),
        "CREATE TABLE dayi (_id INTEGER primary key autoincrement,  code text, code3r text, word text, related text, score integer, 'basescore' type integer, userversion INTEGER)"
    );
    assert_eq!(
        text(&mut model, c"SELECT sql FROM sqlite_master WHERE name='dayi_idx_code'"),
        "CREATE INDEX [dayi_idx_code] ON [dayi] ([code])"
    );
    assert_eq!(
        text(&mut model, c"SELECT group_concat(title||'='||desc,';') FROM (SELECT * FROM im WHERE code='dayi' AND title<>'import' ORDER BY _id)"),
        "source=source.txt;name=大易;native=4;amount=6;version=dime-dayi-1"
    );
    assert_eq!(model.db.number(c"PRAGMA user_version"), Ok(3));
    assert_eq!(model.db.number(c"SELECT count(*) FROM dayi WHERE related IS NULL AND score=0 AND basescore=0"), Ok(6));
    assert_eq!(
        text(&mut model, c"SELECT sql FROM sqlite_master WHERE name='dayi_idx_code3r'"),
        "CREATE INDEX [dayi_idx_code3r] ON [dayi] ([code3r])"
    );
}

const SHORT: &std::ffi::CStr = c"SELECT group_concat(_id||code||word||score||'='||coalesce(code3r,'null'))
    FROM (SELECT * FROM dayi ORDER BY _id)";

#[test]
fn the_two_key_code() {
    for (code, word, expected) in [
        ("a", "中", "a"),
        ("ab", "中", "ab"),
        ("abc", "中", "ac"),
        ("1fg.", "詩", "1."),
        ("aaaa", "中", "aa"),
        ("abcde", "中", "ae"),
        ("abc", "\u{20000}", "ac"),
        ("abc", "中文", ""),
        ("a", "中文", ""),
        ("", "中", ""),
        ("abc", "", ""),
    ] {
        assert_eq!(short_code(&wide(code), &wide(word)), wide(expected), "{code} {word}");
    }
}

#[test]
fn the_rule_number_decides_without_the_source() {
    for (version, expected) in [
        ("dime-dayi-2-490111-0d", Some(2)),
        ("dime-dayi-12-1-2", Some(12)),
        ("dime-dayi-2", Some(2)),
        ("dime-dayi-", Some(0)),
        ("dime-shortcut-1-9-00", Some(0)),
        ("2015", None),
        ("", None),
    ] {
        assert_eq!(rule(&wide(version)), expected, "{version}");
    }
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    assert_eq!(model.dayi_rule(2), State::Outdated);
    store(&mut model, "dime-dayi-2-1-0a", &pairs(&[("abc", "中")])).unwrap();
    for (wanted, expected) in [(1, State::Ready), (2, State::Ready), (3, State::Outdated)] {
        assert_eq!(model.dayi_rule(wanted), expected);
    }
    // An empty table needs an import, although its version is current.
    model.db.execute(c"DELETE FROM dayi", &[]).unwrap();
    assert_eq!(model.dayi_rule(2), State::Outdated);
    assert_eq!(model.dayi_state(&wide("dime-dayi-2-1-0a")), State::Outdated);
    store(&mut model, "dime-dayi-2-1-0a", &pairs(&[("abc", "中")])).unwrap();
    assert_eq!(words(&mut model, "dime-dayi-2-1-0a", "abc").unwrap(), ["中"]);
    model.db.execute(c"UPDATE im SET desc='2015' WHERE title='version'", &[]).unwrap();
    assert_eq!(model.dayi_rule(2), State::Reserved);
    model.db.execute(c"DELETE FROM im", &[]).unwrap();
    assert_eq!(model.dayi_rule(2), State::Reserved);
}

// Two source rows of one character can have the same two-key code. Each row keeps the value.
#[test]
fn duplicate_two_key_codes_stay() {
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    store(&mut model, V1, &pairs(&[("ant", "你"), ("at", "你")])).unwrap();
    assert_eq!(text(&mut model, SHORT), "1ant你0=at,2at你0=at");
}

#[test]
fn an_upgrade_fills_the_two_key_code() {
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    let phrase = wide("天氣");
    model.learn(&[(&[], &phrase)], 1, model::ANY_GENERATION).unwrap();
    let data = pairs(&[("a", "一"), ("ab", "二"), ("abc", "三"), ("1fg.", "詩"), ("abcd", "中文"), ("1f.", "詩")]);
    store_native(&mut model, V1, &data, 5).unwrap();
    // The former version had no two-key code and no index for it.
    for sql in [
        c"UPDATE dayi SET code3r=NULL",
        c"DROP INDEX dayi_idx_code3r",
        c"UPDATE dayi SET score=5 WHERE word='三'",
        c"UPDATE dayi SET score=7 WHERE code='1f.'",
        c"INSERT INTO dayi(code,word,score) VALUES('x','我',2),('xy','你',0),('xyz','他',0),('wxyz','她',4),('wxyz','我們',1)",
    ] {
        model.db.execute(sql, &[]).unwrap();
    }
    assert_eq!(model.dayi_state(&wide(V2)), State::Outdated);
    store_native(&mut model, V2, &data, 5).unwrap();
    let mut rows: Vec<_> = text(&mut model, SHORT).split(',').map(String::from).collect();
    let added = rows.split_off(6);
    assert_eq!(rows, ["1a一0=a", "2ab二0=ab", "3abc三5=ac", "41fg.詩0=1.", "5abcd中文0=null", "61f.詩7=null"]);
    // The numbers of the user rows do not matter.
    let mut added: Vec<_> = added.iter().map(|row| row.trim_start_matches(|c: char| c.is_ascii_digit())).collect();
    added.sort_unstable();
    assert_eq!(added, ["wxyz她4=wz", "wxyz我們1=null", "xyz他0=xz", "xy你0=xy", "x我2=x"]);
    assert_eq!(model.db.number(c"SELECT count(*) FROM sqlite_master WHERE name IN ('dayi_idx_code','dayi_idx_code3r')"), Ok(2));
    assert_eq!(find(&mut model, V2, Search::Exact, "1.").unwrap(), Words::new());
    assert_eq!(find(&mut model, V2, Search::Shortcut, "1f.").unwrap(), ["61f.詩"]);
    assert_eq!(model.lookup(&[], &phrase).unwrap().uses, 1);
}

#[test]
fn searches_return_source_order_and_separate_the_shortcuts() {
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    let data = pairs(&[("abc", "中"), ("1fg.", "詩"), ("abc", "一"), ("ab", "二"), ("a[d", "中"), ("1f.", "詩"), ("abc", "三")]);
    store_native(&mut model, V1, &data, 5).unwrap();
    // A row that the user adds later is not part of the source table.
    model.db.execute(c"INSERT INTO dayi(code,word) VALUES('abc','我')", &[]).unwrap();
    for (search, text, expected) in [
        (Search::Exact, "abc", &["1abc中", "3abc一"][..]),
        (Search::Exact, "1f.", &[]),
        (Search::Exact, "ab*", &[]),
        (Search::Exact, "", &[]),
        (Search::Shortcut, "abc", &["7abc三"]),
        (Search::Shortcut, "1f.", &["61f.詩"]),
        (Search::Shortcut, "1fg.", &[]),
        (Search::Pattern, "ab*", &["1abc中", "3abc一", "4ab二"]),
        (Search::Pattern, "ab?", &["1abc中", "3abc一"]),
        (Search::Pattern, "a?*", &["1abc中", "3abc一", "4ab二", "5a[d中"]),
        (Search::Pattern, "a[*", &["5a[d中"]),
        (Search::Pattern, "a]*", &[]),
        (Search::Pattern, "1f*", &["21fg.詩"]),
        (Search::Pattern, "1f?", &[]),
        (Search::Pattern, "?b", &["4ab二"]),
        (Search::Pattern, "*c", &["1abc中", "3abc一"]),
        (Search::Pattern, "*", &["1abc中", "21fg.詩", "3abc一", "4ab二", "5a[d中"]),
        (Search::Pattern, "", &[]),
        (Search::Word, "中", &["1abc中", "5a[d中"]),
        (Search::Word, "三", &[]),
        (Search::Word, "我", &[]),
    ] {
        assert_eq!(find(&mut model, V1, search, text).unwrap(), expected, "{search:?} {text}");
        assert_eq!(find(&mut model, V2, search, text), None);
    }
    // A missing range must not look like an empty result.
    model.db.execute(c"DELETE FROM im WHERE title='native'", &[]).unwrap();
    assert_eq!(find(&mut model, V1, Search::Exact, "abc"), None);
}

#[test]
fn a_shortcut_table_becomes_the_full_table() {
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    let phrase = wide("天氣");
    model.learn(&[(&[], &phrase)], 1, model::ANY_GENERATION).unwrap();
    shortcut_table(&mut model);
    assert_eq!(model.dayi_state(&wide(V1)), State::Outdated);
    assert_eq!(words(&mut model, V1, "abd"), None);
    let data = pairs(&[("abcd", "詩"), ("abxd", "文"), ("abd", "詩"), ("abd", "文")]);
    model.db.execute(c"CREATE TRIGGER reject BEFORE INSERT ON im WHEN NEW.title='version' BEGIN SELECT RAISE(ABORT,'reject'); END", &[]).unwrap();
    assert!(store_native(&mut model, V1, &data, 2).is_err());
    assert_eq!(text(&mut model, c"SELECT group_concat(code||word||score) FROM dayi"), "abd詩7,abd文0");
    assert_eq!(text(&mut model, c"SELECT desc FROM im WHERE title='version'"), "dime-shortcut-1-9-00");
    assert_eq!(model.db.number(c"SELECT count(*) FROM sqlite_master WHERE name='dayi_idx_code'"), Ok(1));
    model.db.execute(c"DROP TRIGGER reject", &[]).unwrap();
    store_native(&mut model, V1, &data, 2).unwrap();
    assert_eq!(text(&mut model, c"SELECT group_concat(_id||code||word||score) FROM (SELECT * FROM dayi ORDER BY _id)"),
        "1abcd詩0,2abxd文0,3abd詩7,4abd文0");
    assert_eq!(find(&mut model, V1, Search::Pattern, "ab*").unwrap(), ["1abcd詩", "2abxd文"]);
    assert_eq!(find(&mut model, V1, Search::Shortcut, "abd").unwrap(), ["3abd詩", "4abd文"]);
    assert_eq!(model.db.number(c"SELECT count(*) FROM im"), Ok(6));
    assert_eq!(model.lookup(&[], &phrase).unwrap().uses, 1);
}

#[test]
fn stored_once_and_replaced_after_a_source_change() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    let phrase = wide("天氣");
    model.learn(&[(&[], &phrase)], 1, model::ANY_GENERATION).unwrap();
    model.sync(&wide("天"), &[&wide("晴")]).unwrap();
    store(&mut model, V1, &pairs(&[("abc", "中"), ("abd", "文")])).unwrap();
    // A second import with the same version keeps the first rows.
    store(&mut model, V1, &pairs(&[("abc", "錯")])).unwrap();
    assert_eq!(words(&mut model, V1, "abc").unwrap(), ["中"]);
    model.db.execute(c"UPDATE dayi SET score=7", &[]).unwrap();
    model.db.execute(c"INSERT INTO dayi(code,word,score) VALUES('zz','我',0),('abx','新',3)", &[]).unwrap();
    model.db.execute(c"INSERT INTO im(code,title,desc) VALUES('dayi','selkey','123')", &[]).unwrap();
    store(&mut model, V2, &pairs(&[("abx", "新"), ("abc", "中")])).unwrap();
    assert_eq!(words(&mut model, V1, "abc"), None);
    assert_eq!(words(&mut model, V2, "abd").unwrap(), Words::new());
    assert_eq!(
        text(&mut model, c"SELECT group_concat(_id||code||word||score) FROM (SELECT * FROM dayi ORDER BY _id)"),
        "1abx新3,2abc中7,5zz我0"
    );
    assert_eq!(words(&mut model, V2, "zz").unwrap(), Words::new());
    assert_eq!(model.db.number(c"SELECT count(*) FROM im"), Ok(7));
    assert_eq!(model.lookup(&[], &phrase).unwrap().uses, 1);
    assert_eq!(model.lookup(&[], &wide("天晴")).unwrap().order, 1);
}

#[test]
fn user_tables_and_read_only_files_stay_unchanged() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    assert_eq!(store(&mut model, "other-1", &rows(2)), Err(1));
    assert_eq!(store_native(&mut model, V1, &rows(2), 3), Err(1));
    for sql in [TABLE, INDEX, METADATA] {
        model.db.execute(sql, &[]).unwrap();
    }
    assert_eq!(model.dayi_state(&wide(V1)), State::Outdated); // LIME creates an empty table.
    model.db.execute(c"INSERT INTO dayi(code,word,score) VALUES('abc','我',9)", &[]).unwrap();
    assert_eq!(model.dayi_state(&wide(V1)), State::Reserved);
    model.db.execute(c"INSERT INTO im(code,title,desc) VALUES('dayi','version','2015')", &[]).unwrap();
    assert_eq!(model.dayi_state(&wide(V1)), State::Reserved);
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
        fill(&mut model.db, &Import { version: &wide(V2), metadata: &[], rows: &views(&data), native: data.len() }).unwrap();
        std::process::abort();
    }
    for _ in 0..500 {
        if model.dayi_state(&wide(V1)) == State::Ready || store(&mut model, V1, &data).is_ok() {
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
        assert_eq!(model.db.number(c"SELECT count(*) FROM im"), Ok(6));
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
    model.learn(&[(&[], &phrase)], 1, model::ANY_GENERATION).unwrap();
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

#[test]
fn a_two_key_code_gives_each_character_once() {
    let tmp = Fixture::new();
    let mut model = Model::open(&tmp.database("lime.db"), "", false, false).unwrap();
    let find = |model: &mut Model, rule: u32, code: &str| {
        let mut found = String::new();
        let mut visit = |word: &[u16]| found.push_str(&String::from_utf16(word).unwrap());
        model.dayi_two_keys(rule, &wide(code), &mut visit).ok()?.then_some(found)
    };
    assert_eq!(find(&mut model, 2, "at"), None);
    // The last two rows are generated shortcuts.
    let data = pairs(&[("ant", "你"), ("at", "他"), ("at", "你"), ("a", "人"), ("abcd", "詩"), ("axt", "你們"), ("abd", "詩"), ("acd", "詩")]);
    store_native(&mut model, V2, &data, 6).unwrap();
    assert_eq!(find(&mut model, 2, "at").as_deref(), Some("你他"));
    assert_eq!(find(&mut model, 2, "ad").as_deref(), Some("詩"));
    assert_eq!(find(&mut model, 2, "a").as_deref(), Some("人"));
    assert_eq!(find(&mut model, 2, "zz").as_deref(), Some(""));
    // A newer rule is ready. The version must have the rule that the host needs.
    assert_eq!(find(&mut model, 1, "a").as_deref(), Some("人"));
    assert_eq!(find(&mut model, 3, "a"), None);
}

#[test]
fn an_import_changes_the_generation_and_respects_the_lock() {
    let tmp = Fixture::new();
    let file = tmp.database("lime.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    let phrase = wide("天氣");
    let held = maintenance::lock(&model.folder, std::time::Duration::ZERO).unwrap();
    assert_eq!(store(&mut model, V1, &rows(5)), Err(5));
    drop(held);
    store(&mut model, V1, &rows(5)).unwrap();
    assert_eq!(model.learn(&[(&[], &phrase)], 1, 0), Err(model::OUTDATED));
    // The same version needs no import, so the generation stays.
    store(&mut model, V1, &rows(5)).unwrap();
    model.learn(&[(&[], &phrase)], 1, 1).unwrap();
}

/// Generated rows only. A removed row stays removed in each new table, and a row of the user stays.
/// The exact search gives the source rows only. The two-key search also gives the row of the user.
#[test]
fn marked_rows_survive_a_new_table() {
    let tmp = Fixture::new();
    let file = tmp.database("profile.db");
    let mut model = Model::open(&file, "", false, false).unwrap();
    let first = pairs(&[("ab", "甲"), ("ab", "乙")]);
    store(&mut model, V1, &first).unwrap();
    for sql in [
        c"UPDATE dayi SET userversion=-1 WHERE word='乙'",
        c"INSERT INTO dayi(code,word,score,basescore,userversion) VALUES('ab','丙',0,0,2),('cd','丁',0,0,-3)",
    ] {
        model.db.execute(sql, &[]).unwrap();
    }
    // The second version has the removed row, and the third one does not.
    for (version, table) in [(V2, first.clone()), ("dime-dayi-3", pairs(&[("ab", "甲")])), ("dime-dayi-4", first)] {
        store(&mut model, version, &table).unwrap();
        assert_eq!(words(&mut model, version, "ab").unwrap(), ["甲"], "{version}");
        let mut found = String::new();
        let mut visit = |word: &[u16]| found.push_str(&String::from_utf16(word).unwrap());
        assert!(model.dayi_two_keys(2, &wide("ab"), &mut visit).unwrap());
        assert_eq!(found, "甲丙", "{version}");
        assert_eq!(words(&mut model, version, "cd").unwrap(), [""; 0], "{version}");
        let marks = "SELECT group_concat(word||userversion) FROM (SELECT word,userversion FROM dayi WHERE userversion IS NOT NULL ORDER BY userversion)";
        let marks = std::ffi::CString::new(marks).unwrap();
        let mut stmt = model.db.once(&marks).unwrap();
        assert!(stmt.next().unwrap());
        assert_eq!(String::from_utf16(&stmt.text(0).unwrap()).unwrap(), "丁-3,乙-1,丙2", "{version}");
    }
}
