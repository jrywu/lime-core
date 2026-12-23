use super::*;
use crate::common::tests::{make_common, open, rows};
use crate::model::tests::Fixture;
use std::cell::Cell;

thread_local! {
    static STOP: Cell<bool> = const { Cell::new(false) };
}

/// Stop between the two files of LIME.
pub fn step(_name: &str) {
    if STOP.get() {
        panic!("stop");
    }
}

/// An empty LIME database.
pub(crate) fn lime(folder: &Fixture, name: &str) -> String {
    let path = folder.path(name);
    std::fs::File::create_new(&path).unwrap();
    let db = open(&path);
    common::create_tables(&db).unwrap();
    run(&db, "PRAGMA user_version=105").unwrap();
    path
}

fn dime(folder: &Fixture, name: &str) -> String {
    let path = folder.database(name);
    make_common(&path);
    path
}

fn sql(path: &str, text: &str) {
    run(&open(path), text).unwrap();
}

fn all(path: &str, text: &str) -> Vec<String> {
    rows(&open(path), text)
}

/// All data that a merge can change
fn state(path: &str) -> Vec<Vec<String>> {
    let db = open(path);
    let tables = rows(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite%' AND name NOT LIKE 'emoji_fts%' ORDER BY 1");
    tables.iter().map(|t| rows(&db, t)).collect()
}

fn into_dime(target: &str, pack: &str, scj: Option<&str>) -> Lines {
    let mut db = open(target);
    let learned = Learned::read(&open(pack), None).unwrap();
    attach(&db, "pack", pack).unwrap();
    if let Some(path) = scj {
        attach(&db, "supplied", path).unwrap();
    }
    let mut lines = Vec::new();
    db.write(|db| {
        learned.rows.as_ref().unwrap().write(db)?;
        lines = merge_tables(db, Target::Dime, scj.is_some())?;
        Ok(())
    })
    .unwrap();
    lines
}

fn into_lime(target: &str, model: &str, pack: &str) -> Lines {
    merge_into_lime(&mut open(target), &mut open(model), pack, None).unwrap()
}

fn line(lines: &Lines, table: &str) -> Option<(Outcome, String)> {
    lines.iter().find(|l| l.0 == table).map(|l| (l.1, l.2.clone()))
}

#[test]
fn a_lime_table_goes_through_dime_to_a_new_phone() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    sql(&phone, "INSERT INTO ez(code,code3r,word,score,basescore) VALUES('ab','a','字',7,90),('ac',NULL,'詞語',2,NULL)");
    sql(&phone, "INSERT INTO im(code,title,desc,keyboard) VALUES('ez','name','輕鬆',NULL),('ez','keyboard','鍵盤','ezkb'),('ez','selkey','123',NULL)");
    sql(&phone, "INSERT INTO dayi(code,word,score,basescore) VALUES('1f','詩',5,3),('zz','我的',4,NULL)");
    sql(&phone, "INSERT INTO im(code,title,desc,keyboard) VALUES('dayi','source','x.cin',NULL),('dayi','keyboard','大易','dayisym')");
    sql(&phone, "CREATE TABLE ez_user AS SELECT * FROM ez");
    sql(&phone, "INSERT INTO dictionary VALUES('hello',5,3),('unused',5,0)");
    sql(&phone, "INSERT INTO emoji_user VALUES('😀',99,4)");
    let lines = into_dime(&computer, &phone, None);
    assert_eq!(line(&lines, "ez"), Some((Outcome::Added, "unused".into())));
    assert_eq!(line(&lines, "lime_dayi"), Some((Outcome::Added, "unused".into())));
    assert_eq!(line(&lines, "cj"), Some((Outcome::Kept, String::new())));
    // DIME can still build its own Dayi table.
    assert_eq!(all(&computer, "dayi").len(), 0);
    assert_eq!(all(&computer, "SELECT word FROM dictionary"), ["hello"]);

    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    sql(&new, "INSERT INTO emoji_data(value,cp,group_name,subgroup,sort_order,version) VALUES('😀','1','g','s',1,1)");
    let lines = into_lime(&new, &model, &computer);
    assert_eq!(line(&lines, "dayi"), Some((Outcome::Added, String::new())));
    let columns = "code,code3r,word,related,score,basescore";
    for table in ["ez", "dayi", "ez_user"] {
        let query = format!("SELECT {columns} FROM {table} ORDER BY _id");
        assert_eq!(all(&new, &query), all(&phone, &query), "{table}");
    }
    for table in ["ez", "dayi"] {
        let query = format!("SELECT title,desc,keyboard FROM im WHERE code='{table}' ORDER BY _id");
        assert_eq!(all(&new, &query), all(&phone, &query), "{table}");
    }
    assert_eq!(all(&new, "SELECT score FROM dictionary WHERE word='hello'"), ["3"]);
    assert_eq!(all(&new, "SELECT * FROM emoji_user"), ["😀|99|4"]);
    assert_eq!(all(&model, "SELECT word,userscore FROM ngram WHERE userscore>0 ORDER BY word"), ["我的|4", "詞語|2"]);
    assert!(!exists(&open(&new), "main", LIME_DAYI).unwrap());

    // A second merge changes nothing in both directions.
    let before = (state(&computer), state(&new), state(&model));
    into_dime(&computer, &phone, None);
    into_lime(&new, &model, &computer);
    assert_eq!((state(&computer), state(&new), state(&model)), before);
}

#[test]
fn the_windows_dayi_table_never_goes_to_lime() {
    let folder = Fixture::new();
    let computer = dime(&folder, "computer.db");
    sql(&computer, "INSERT INTO dayi(code,word,score) VALUES('1f','詩',0),('1g','訪',6),('own','自訂',2)");
    sql(&computer, "INSERT INTO im(code,title,desc) VALUES('dayi','version','dime-dayi-2-x')");
    let (first, model) = (lime(&folder, "first.db"), folder.database("model.db"));
    let lines = into_lime(&first, &model, &computer);
    assert_eq!(line(&lines, "dayi"), Some((Outcome::Missing, String::new())));
    assert_eq!(all(&first, "dayi").len() + all(&first, "SELECT * FROM im WHERE code='dayi'").len(), 0);

    // LIME has its own table. It gets the larger scores and no other row.
    let second = lime(&folder, "second.db");
    sql(&second, "INSERT INTO dayi(code,word,score) VALUES('1f','詩',9),('1g','訪',1)");
    into_lime(&second, &model, &computer);
    assert_eq!(all(&second, "SELECT code,word,score FROM dayi"), ["1f|詩|9", "1g|訪|6"]);

    // LIME to DIME: both Dayi tables get the score. A code that Windows does not have stays in lime_dayi.
    sql(&second, "INSERT INTO dayi(code,word,score) VALUES('zz','特',8)");
    into_dime(&computer, &second, None);
    assert_eq!(all(&computer, "SELECT code,word,score FROM dayi"), ["1f|詩|9", "1g|訪|6", "own|自訂|2"]);
    assert_eq!(all(&computer, "SELECT code,word,score FROM lime_dayi"), ["1f|詩|9", "1g|訪|6", "zz|特|8"]);
    assert_eq!(all(&computer, "SELECT desc FROM im WHERE code='dayi'"), ["dime-dayi-2-x"]);

    // A LIME database with the Windows version under the name `dayi` does not get into lime_dayi.
    let (wrong, clean) = (lime(&folder, "wrong.db"), dime(&folder, "clean.db"));
    sql(&wrong, "INSERT INTO dayi(code,word,score) VALUES('1f','詩',9)");
    sql(&wrong, "INSERT INTO im(code,title,desc) VALUES('dayi','version','dime-dayi-2-x')");
    into_dime(&clean, &wrong, None);
    assert!(!exists(&open(&clean), "main", LIME_DAYI).unwrap());
}

#[test]
fn filled_tables_take_the_larger_score_and_rows_of_the_user() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    // DIME has 日 a 900, 明 ab 700, and 冐 ab 0.
    sql(&computer, "UPDATE cj SET score=5 WHERE word='日'");
    sql(&phone, "INSERT INTO cj(code,word,score,basescore) VALUES('a','日',3,1),('ab','明',4,1),('ab','明',2,1),('xx','日',6,1),
        ('yy','月',0,1),('zz','我的詞',2,NULL),(NULL,'空',5,1)");
    sql(&phone, "INSERT INTO im(code,title,desc) VALUES('cj','version','old')");
    sql(&phone, "CREATE TABLE cj_user AS SELECT * FROM cj");
    sql(&computer, "CREATE TABLE cj_user(code,word,score)");
    let lines = into_dime(&computer, &phone, None);
    assert_eq!(line(&lines, "cj"), Some((Outcome::Merged, String::new())));
    let query = "SELECT code,word,score,basescore FROM cj ORDER BY _id";
    let wanted = ["a|日|5|900", "ab|明|4|700", "ab|冐|0|0", "xx|日|6|1", "zz|我的詞|2|~"];
    assert_eq!(all(&computer, query), wanted);
    assert_eq!(all(&computer, "SELECT desc FROM im WHERE code='cj' AND title='version'"), ["cj-1"]);
    // The target has an old copy, so it stays.
    assert_eq!(all(&computer, "cj_user").len(), 0);
    into_dime(&computer, &phone, None);
    assert_eq!(all(&computer, query), wanted);
}

#[test]
fn related_pairs() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    // DIME has 你好 90 and 我們 80 without a score. The supplied rows of LIME end at 64326.
    sql(&phone, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'你','好',4,70),(2,'舊','列',0,60),(3,'學','習',2,50),
        (4,'學','習',9,51),(5,'空',NULL,9,1),(64327,'我','家',0,33),(64328,'我','們',0,44),(64329,'他','們',1,0)");
    let lines = into_dime(&computer, &phone, None);
    let query = "SELECT pword,cword,score,basescore FROM related ORDER BY pword,cword";
    let wanted = ["他|們|1|0", "你|好|4|90", "學|習|9|51", "我|們|0|80", "我|家|0|33"];
    assert_eq!(all(&computer, query), wanted);
    assert_eq!(line(&lines, "related"), Some((Outcome::Merged, String::new())));
    assert_eq!(all(&computer, "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY word"),
        ["他|們|1", "你|好|4", "學|習|9"]);

    // Back to LIME: the DIME seed has two supplied rows, so the pair of the user is known.
    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    into_lime(&new, &model, &computer);
    assert_eq!(all(&new, query), ["他|們|1|0", "你|好|4|90", "學|習|9|51", "我|家|0|33"]);
    into_dime(&computer, &phone, None);
    assert_eq!(all(&computer, query), wanted);
}

#[test]
fn scj_compares_with_the_supplied_file() {
    let folder = Fixture::new();
    let supplied = lime(&folder, "supplied.db");
    let fill = |path: &str, table: &str, version: &str, scores: [i32; 5]| {
        for (i, score) in scores.iter().enumerate() {
            sql(path, &format!("INSERT INTO {table}(code,word,score) VALUES('c{i}','{}',{score})", char::from_u32(0x4e00 + i as u32).unwrap()));
        }
        sql(path, &format!("INSERT INTO im(code,title,desc) VALUES('scj','version','{version}')"));
    };
    // The table in a download has the name `custom`.
    fill(&supplied, "custom", "v6", [500, 500, 500, 500, 500]);
    let query = "SELECT score FROM scj ORDER BY code";
    // No change, package lower, target higher, both different, and both lower
    for (version, scj, wanted) in [
        ("v6", Some(supplied.as_str()), ["500", "390", "501", "503", "420"]),
        ("v5", Some(supplied.as_str()), ["500", "500", "501", "502", "410"]),
        ("v6", None, ["500", "500", "501", "502", "410"]),
    ] {
        let folder = Fixture::new();
        let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
        fill(&phone, "scj", version, [500, 390, 500, 503, 420]);
        fill(&computer, "scj", "v6", [500, 500, 501, 502, 410]);
        sql(&phone, "INSERT INTO scj(code,word,score) VALUES('new','新',3)");
        let lines = into_dime(&computer, &phone, scj);
        let merged = version == "v6" && scj.is_some();
        assert_eq!(line(&lines, "scj").unwrap().0, if merged { Outcome::Merged } else { Outcome::Kept });
        let mut wanted: Vec<_> = wanted.into_iter().collect();
        if merged {
            wanted.push("3");
        }
        assert_eq!(all(&computer, query), wanted);
        into_dime(&computer, &phone, scj);
        assert_eq!(all(&computer, query), wanted);
    }
}

#[test]
fn learned_rows_and_phrases_of_the_model() {
    let folder = Fixture::new();
    let (computer, new, model) = (dime(&folder, "computer.db"), lime(&folder, "new.db"), folder.database("model.db"));
    sql(&computer, "INSERT INTO ngram VALUES('','甲',-1,5,NULL),('@wu0','添',NULL,2,NULL),('','句一',NULL,0,1),('','句二',NULL,3,2),('','同',NULL,0,3),('','供應',-1,0,NULL)");
    sql(&model, "INSERT INTO ngram VALUES('','甲',-9,2,NULL),('','乙',-9,7,NULL),('','舊句',NULL,0,4),('','同',NULL,0,2)");
    for _ in 0..2 {
        into_lime(&new, &model, &computer);
        let query = "SELECT context,word,basescore,userscore,customorder FROM ngram WHERE userscore>0 OR customorder>0 ORDER BY context,customorder,word";
        let wanted = ["|乙|-9.0|7|~", "|甲|-9.0|5|~", "|同|~|0|2", "|舊句|~|0|4", "|句一|~|0|5", "|句二|~|3|6", "@wu0|添|~|2|~"];
        assert_eq!(all(&model, query), wanted);
    }
    // The supplied rows of the package stay out.
    assert_eq!(all(&model, "SELECT count(*) FROM ngram"), ["10"]);
    assert_eq!(all(&model, "SELECT * FROM ngram WHERE word='供應'").len(), 0);
}

#[test]
fn a_stop_between_the_two_files_of_lime() {
    let folder = Fixture::new();
    let (computer, new, model) = (dime(&folder, "computer.db"), lime(&folder, "new.db"), folder.database("model.db"));
    sql(&computer, "INSERT INTO ngram VALUES('','甲',-1,5,NULL)");
    sql(&computer, "UPDATE cj SET score=2 WHERE word='日'");
    let before = state(&new);
    STOP.set(true);
    let stopped = std::panic::catch_unwind(|| into_lime(&new, &model, &computer));
    STOP.set(false);
    assert!(stopped.is_err());
    assert_eq!(state(&new), before);
    into_lime(&new, &model, &computer);
    assert_eq!(all(&new, "SELECT score FROM cj WHERE word='日'"), ["2"]);
    assert_eq!(all(&model, "SELECT userscore FROM ngram WHERE word='甲'"), ["5"]);
}

#[test]
fn the_tables_of_ios_have_other_columns() {
    let folder = Fixture::new();
    let path = folder.path("ios.db");
    std::fs::File::create_new(&path).unwrap();
    let computer = dime(&folder, "computer.db");
    for text in [
        "CREATE TABLE phonetic(_id INTEGER PRIMARY KEY AUTOINCREMENT, code TEXT, word TEXT, score INTEGER DEFAULT 0, basescore 'type integer', code3r TEXT)",
        "CREATE TABLE cj(_id INTEGER PRIMARY KEY AUTOINCREMENT, word TEXT, code TEXT, score INTEGER)",
        "CREATE TABLE related(_id INTEGER PRIMARY KEY AUTOINCREMENT, pword TEXT, cword TEXT, basescore INTEGER DEFAULT 0, score INTEGER DEFAULT 0)",
        "INSERT INTO phonetic(code,word,score,basescore,code3r) VALUES('su3','你',4,90,'su')",
        "INSERT INTO cj(code,word,score) VALUES('new','日',4)",
        "INSERT INTO related(pword,cword,score,basescore) VALUES('學','習',2,50)",
    ] {
        sql(&path, text);
    }
    into_dime(&computer, &path, None);
    assert_eq!(all(&computer, "SELECT code,code3r,word,related,score,basescore FROM phonetic"), ["su3|su|你|~|4|90"]);
    assert_eq!(all(&computer, "SELECT code,score,basescore FROM cj WHERE word='日' ORDER BY _id"), ["a|0|900", "new|4|~"]);
    assert_eq!(all(&computer, "SELECT score,basescore FROM related WHERE pword='學'"), ["2|50"]);
    // Without `im`, the table has no `im` rows.
    assert_eq!(all(&computer, "SELECT * FROM im WHERE code='phonetic'").len(), 0);
}
