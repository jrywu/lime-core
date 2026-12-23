use super::*;
use crate::fixture::{make_common, open, rows};
use crate::fixture::Fixture;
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

fn into_dime(target: &str, pack: &str) -> Lines {
    let mut db = open(target);
    let learned = Learned::read(&open(pack), None).unwrap();
    attach(&db, "pack", pack).unwrap();
    let mut lines = Vec::new();
    db.write(|db| {
        learned.rows.as_ref().unwrap().write(db)?;
        lines = merge_tables(db, Target::Dime)?;
        Ok(())
    })
    .unwrap();
    lines
}

fn into_lime(target: &str, model: &str, pack: &str) -> Lines {
    merge_into_lime(&mut open(target), &mut open(model), pack).unwrap()
}

fn line(lines: &Lines, table: &str) -> Option<(Outcome, bool)> {
    assert!(lines.iter().filter(|l| l.table == table).count() < 2, "{lines:?}");
    lines.iter().find(|l| l.table == table).map(|l| (l.outcome, l.unused))
}

/// The rows that stayed out
fn left(lines: &Lines, table: &str) -> Vec<(i32, &'static str)> {
    lines.iter().find(|l| l.table == table).unwrap_or_else(|| panic!("{table} {lines:?}")).left.clone()
}

/// The numbers that are only information
fn notes(lines: &Lines, table: &str) -> Vec<(i32, &'static str)> {
    lines.iter().find(|l| l.table == table).unwrap_or_else(|| panic!("{table} {lines:?}")).notes.clone()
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
    let lines = into_dime(&computer, &phone);
    assert_eq!(line(&lines, "ez"), Some((Outcome::Added, true)));
    assert_eq!(line(&lines, "lime_dayi"), Some((Outcome::Added, true)));
    assert_eq!(line(&lines, "cj"), Some((Outcome::Kept, false)));
    // DIME can still build its own Dayi table.
    assert_eq!(all(&computer, "dayi").len(), 0);
    assert_eq!(all(&computer, "SELECT word FROM dictionary"), ["hello"]);

    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    sql(&new, "INSERT INTO emoji_data(value,cp,group_name,subgroup,sort_order,version) VALUES('😀','1','g','s',1,1)");
    let lines = into_lime(&new, &model, &computer);
    assert_eq!(line(&lines, "dayi"), Some((Outcome::Added, false)));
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
    assert!(!exists(&open(&new), "main", "lime_dayi").unwrap());

    // A second merge changes nothing in both directions.
    let before = (state(&computer), state(&new), state(&model));
    into_dime(&computer, &phone);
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
    assert_eq!(line(&lines, "dayi"), Some((Outcome::Missing, false)));
    assert_eq!(all(&first, "dayi").len() + all(&first, "SELECT * FROM im WHERE code='dayi'").len(), 0);

    // LIME has its own table. It gets the larger scores and no other row.
    let second = lime(&folder, "second.db");
    sql(&second, "INSERT INTO dayi(code,word,score) VALUES('1f','詩',9),('1g','訪',1)");
    let lines = into_lime(&second, &model, &computer);
    assert_eq!(all(&second, "SELECT code,word,score FROM dayi"), ["1f|詩|9", "1g|訪|6"]);
    // The learned row that LIME does not have is a loss.
    assert_eq!((left(&lines, "dayi"), notes(&lines, "dayi")), (vec![(1, "other-table")], vec![]));
    sql(&second, "INSERT INTO dayi(code,word,score) VALUES('own','自訂',0)");
    sql(&computer, "INSERT INTO dayi(code,word,score) VALUES('only','只有',0)");
    let lines = into_lime(&second, &model, &computer);
    assert_eq!((left(&lines, "dayi"), notes(&lines, "dayi")), (vec![], vec![(1, "windows-table")]));
    sql(&second, "DELETE FROM dayi WHERE code='own'");
    sql(&computer, "DELETE FROM dayi WHERE code='only'");

    // LIME to DIME: both Dayi tables get the score. A code that Windows does not have stays in lime_dayi.
    sql(&second, "INSERT INTO dayi(code,word,score) VALUES('zz','特',8)");
    into_dime(&computer, &second);
    assert_eq!(all(&computer, "SELECT code,word,score FROM dayi"), ["1f|詩|9", "1g|訪|6", "own|自訂|2"]);
    assert_eq!(all(&computer, "SELECT code,word,score FROM lime_dayi"), ["1f|詩|9", "1g|訪|6", "zz|特|8"]);
    assert_eq!(all(&computer, "SELECT desc FROM im WHERE code='dayi'"), ["dime-dayi-2-x"]);

    // A LIME database with the Windows version under the name `dayi` does not get into lime_dayi.
    let (wrong, clean) = (lime(&folder, "wrong.db"), dime(&folder, "clean.db"));
    sql(&wrong, "INSERT INTO dayi(code,word,score) VALUES('1f','詩',9)");
    sql(&wrong, "INSERT INTO im(code,title,desc) VALUES('dayi','version','dime-dayi-2-x')");
    into_dime(&clean, &wrong);
    assert!(!exists(&open(&clean), "main", "lime_dayi").unwrap());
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
    let lines = into_dime(&computer, &phone);
    assert_eq!((line(&lines, "cj"), left(&lines, "cj")), (Some((Outcome::Merged, false)), vec![]));
    // DIME has the score 5 for 日, and the package has 3.
    assert_eq!(notes(&lines, "cj"), [(1, "larger-score"), (2, "only-in-lime-table")]);
    let cj = lines.iter().find(|l| l.table == "cj").unwrap();
    assert_eq!(cj.words(), ("merged", "larger-score=1 only-in-lime-table=2".to_string()));
    assert_eq!((line(&lines, "lime_cj"), left(&lines, "lime_cj")), (Some((Outcome::Added, true)), vec![]));
    let query = "SELECT code,word,score,basescore FROM cj ORDER BY _id";
    let wanted = ["a|日|5|900", "ab|明|4|700", "ab|冐|0|0", "xx|日|6|1", "zz|我的詞|2|~"];
    assert_eq!(all(&computer, query), wanted);
    assert_eq!(all(&computer, "SELECT desc FROM im WHERE code='cj' AND title='version'"), ["cj-1"]);
    let columns = "code,code3r,word,related,score,basescore";
    for (from, to) in [("cj", "lime_cj"), ("cj_user", "lime_cj_user")] {
        assert_eq!(all(&computer, &format!("SELECT {columns} FROM {to} ORDER BY _id")), all(&phone, &format!("SELECT {columns} FROM {from} ORDER BY _id")));
    }
    assert_eq!(all(&computer, "SELECT desc FROM im WHERE code='lime_cj'"), ["old"]);
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, query), wanted);
}

#[test]
fn related_pairs() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    // DIME has 你好 90 and 我們 80 without a score. The user wrote the pairs 我家 33 and 我們 44.
    sql(&phone, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'你','好',4,70),(2,'舊','列',0,60),(3,'學','習',2,50),
        (4,'學','習',9,51),(5,'空',NULL,9,1),(64327,'我','家',0,33),(64328,'我','們',0,44),(64329,'他','們',1,0)");
    pairs::carry(&phone, &[("你", "好", 70), ("舊", "列", 60), ("學", "習", 50), ("學", "習", 51)]);
    let lines = into_dime(&computer, &phone);
    let query = "SELECT pword,cword,score,basescore FROM related ORDER BY pword,cword";
    let wanted = ["他|們|1|0", "你|好|4|90", "學|習|9|51", "我|們|0|44", "我|家|0|33"];
    assert_eq!(all(&computer, query), wanted);
    assert_eq!((line(&lines, "related"), left(&lines, "related")),
        (Some((Outcome::Merged, false)), vec![(1, "wrong-type")]));
    assert_eq!(notes(&lines, "related"), [(1, "supplied-pairs")]);
    assert_eq!(all(&computer, "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY word"),
        ["他|們|1", "你|好|4", "學|習|9"]);

    // Back to LIME: DIME carries the list of its two supplied rows, so the pair and the value of the user are known.
    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    into_lime(&new, &model, &computer);
    assert_eq!(all(&new, query), wanted);
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, query), wanted);
}

/// The edit page of Android writes `basescore`. A comparison with the supplied rows finds this change.
#[test]
fn an_edited_supplied_pair_keeps_the_value_of_the_user() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    // Edited; edited to 0; edited and used; used; unchanged; learned, and DIME has it; the same words, but new
    sql(&phone, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'甲','一',0,99),(2,'甲','二',0,0),(3,'甲','三',2,88),
        (4,'甲','四',3,40),(5,'甲','五',0,50),(90001,'你','好',1,0),(90002,'甲','六',0,7)");
    pairs::carry(&phone, &[("甲", "一", 10), ("甲", "二", 20), ("甲", "三", 30), ("甲", "四", 40), ("甲", "五", 50)]);
    let query = "SELECT pword,cword,score,basescore FROM related ORDER BY pword,basescore DESC,score";
    let wanted = ["你|好|1|90", "我|們|0|80", "甲|一|0|99", "甲|三|2|88", "甲|四|3|40", "甲|六|0|7", "甲|二|0|0"];
    for _ in 0..2 {
        let lines = into_dime(&computer, &phone);
        assert_eq!(all(&computer, query), wanted);
        assert_eq!((left(&lines, "related"), notes(&lines, "related")), (vec![], vec![(1, "supplied-pairs")]));
    }
    // A database with the same supplied pairs takes the edits too, and the value goes through DIME to it.
    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    sql(&new, "INSERT INTO related(pword,cword,basescore) VALUES('甲','一',10),('甲','二',20),('甲','三',30),('甲','四',45)");
    pairs::carry(&new, &[("甲", "一", 10), ("甲", "二", 20), ("甲", "三", 30), ("甲", "四", 45)]);
    for _ in 0..2 {
        into_lime(&new, &model, &computer);
        // DIME has no list for 甲四, so its value looks like a value of the user. DIME knows the released table of LIME.
        // A pair of the user with the value 0 says nothing about a supplied value. It gets a score, so it stays later.
        assert_eq!(all(&new, query), ["你|好|1|90", "甲|一|0|99", "甲|三|2|88", "甲|四|3|40", "甲|二|1|20", "甲|六|0|7"]);
    }
}

/// LIME up to 6.1.38 has the numbers 1 to 725, and the new table of DIME has numbers up to 625,018. An edited pair keeps its
/// place, and not its number.
#[test]
fn an_edited_pair_keeps_its_place_in_a_database_with_another_table() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    let old = [("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)];
    let first = ["一", "二", "三", "四", "五"];
    for (word, base) in first.iter().flat_map(|first| old.map(|(second, base)| ((first, second), base))) {
        sql(&phone, &format!("INSERT INTO related(pword,cword,score,basescore) VALUES('{}','{}',0,{base})", word.0, word.1));
    }
    let supplied: Vec<_> = first.iter().flat_map(|first| old.map(|(second, base)| (*first, second, base))).collect();
    pairs::carry(&phone, &supplied);
    // To the first place, to the second one, and to the last one. A learned pair that DIME does not have. A pair of the user.
    sql(&phone, "UPDATE related SET basescore=41 WHERE pword='一' AND cword='丙'");
    sql(&phone, "UPDATE related SET basescore=35 WHERE pword='二' AND cword='丙'");
    sql(&phone, "UPDATE related SET basescore=1 WHERE pword='三' AND cword='甲'");
    sql(&phone, "UPDATE related SET score=6 WHERE pword='四' AND cword='戊'");
    sql(&phone, "INSERT INTO related(pword,cword,score,basescore) VALUES('五','新',0,25),('五','空',3,0)");
    sql(&computer, "DELETE FROM related");
    for (i, first) in first.iter().enumerate() {
        for (j, (second, base)) in [("乙", 9000), ("甲", 7000), ("丙", 5000), ("丁", 3000)].iter().enumerate() {
            sql(&computer, &format!("INSERT INTO related(_id,pword,cword,score,basescore) VALUES({},'{first}','{second}',0,{base})", i * 4 + j + 1));
        }
    }
    sql(&computer, "INSERT OR REPLACE INTO metadata(key,value) VALUES('related_rows','20')");
    let wanted = [
        "一 丙9001 乙9000 甲7000 丁3000",
        "二 乙9000 丙7001 甲7000 丁3000",
        "三 乙9000 丙5000 丁3000 甲2999",
        "四 乙9000 甲7000 丙5000 丁3000 戊2999",
        "五 乙9000 甲7000 新5001 丙5000 丁3000 空0",
    ];
    // A second restore changes nothing.
    for _ in 0..2 {
        into_dime(&computer, &phone);
        let found = first.map(|first| {
            let rows = all(&computer, &format!("SELECT cword||basescore FROM related WHERE pword='{first}' ORDER BY basescore DESC,_id"));
            format!("{first} {}", rows.join(" "))
        });
        assert_eq!(found, wanted);
    }

    // This backup has the table of DIME already, and no list. Its numbers have the correct scale.
    let same = lime(&folder, "same.db");
    for (second, base) in [("乙", 9000), ("甲", 7000), ("丙", 6123), ("丁", 3000)] {
        sql(&same, &format!("INSERT INTO related(pword,cword,score,basescore) VALUES('五','{second}',0,{base})"));
    }
    into_dime(&computer, &same);
    assert_eq!(all(&computer, "SELECT basescore FROM related WHERE pword='五' AND cword='丙'"), ["6123"]);
}

/// The user imported 5,000 own pairs into LIME 6 from a text file. Nothing shows who made them, so a restore in DIME keeps all
/// of them, and each later model does the same. Some pairs are also in a model, and some have by chance its number.
#[test]
fn all_pairs_of_a_text_file_stay_in_dime() {
    for (number, size) in [(0, 5000), (1, 5000), (0, 200), (1, 200)] {
        let folder = Fixture::new();
        let numbers = |from: i32, to: i32| format!("WITH RECURSIVE n(i) AS (SELECT {from} UNION ALL SELECT i+1 FROM n WHERE i<{to})");
        // Each model has the common pairs 前1 to 前9000 and 1,000 own pairs of the user with the number 1 or a larger one.
        let model = |name: &str, version: i32, own: i32| {
            let path = dime(&folder, name);
            sql(&path, "DELETE FROM related");
            sql(&path, &format!("INSERT INTO related(pword,cword,score,basescore) {} SELECT '前'||i,'字',0,i FROM n", numbers(1, 9000)));
            sql(&path, &format!("INSERT INTO related(pword,cword,score,basescore) {} SELECT '自'||i,'己',0,1+i%2*500 FROM n", numbers(own + 1, own + 1000)));
            sql(&path, &format!("INSERT OR REPLACE INTO metadata(key,value) VALUES('related_rows','10000'),('ngram_data','{version}')"));
            path
        };
        let phone = lime(&folder, "phone.db");
        sql(&phone, &format!("INSERT INTO related(pword,cword,score,basescore) {} SELECT '自'||i,'己',0,{number} FROM n", numbers(1, size)));
        let own = "SELECT count(*) FROM related WHERE pword LIKE '自%' AND CAST(substr(pword,2) AS INTEGER)<=";
        let computer = model("computer.db", 1, 0);
        for _ in 0..2 {
            into_dime(&computer, &phone);
            assert_eq!(all(&computer, &format!("{own}{size}")), [size.to_string()], "{number} {size}");
        }
        for (version, from) in [(2, 1000), (3, 6000), (4, 0), (5, 6000)] {
            let seed = model(&format!("seed{version}.db"), version, from);
            crate::renew::renew(&computer, &seed).unwrap().unwrap();
            assert_eq!(all(&computer, &format!("{own}{size}")), [size.to_string()], "{number} {size} {version}");
            assert_eq!(all(&computer, "SELECT count(*) FROM related WHERE pword LIKE '前%'"), ["9000"]);
        }
    }
}

/// LIME 7 writes a start before the list, and marks after it. The list tells which pairs are supplied.
#[test]
fn the_list_of_lime_7_is_known() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    sql(&phone, "INSERT INTO related(pword,cword,score,basescore) VALUES('舊','列',0,60),('學','習',0,50),('我','家',0,0)");
    pairs::carry(&phone, &[("舊", "列", 60), ("學", "習", 50)]);
    let data = all(&phone, "SELECT hex(data) FROM lime_related_base").remove(0);
    sql(&phone, &format!("UPDATE lime_related_base SET data=x'4C524201{}{data}'", "00".repeat(32)));
    sql(&phone, "INSERT INTO lime_related_base VALUES(1000000,x'4C524201')");
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, "SELECT pword||cword FROM related WHERE pword IN ('舊','學','我') ORDER BY 1"), ["我們", "我家"]);
}

/// The two-key mode writes the number of shared uses of a replaced phrase into a row with `!`. This row is learning.
#[test]
fn a_replaced_phrase_of_the_two_key_mode_goes_with_the_learning() {
    let folder = Fixture::new();
    let (computer, second) = (dime(&folder, "computer.db"), dime(&folder, "second.db"));
    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    sql(&computer, "INSERT INTO ngram VALUES('','甲丙',NULL,5,NULL),('!#e/k1 #e/k2','甲丙',NULL,5,NULL),('@#e/k1 #e/k2','甲丙',NULL,0,-3),('@#e/k1 #e/k2','乙丙',NULL,1,NULL)");
    sql(&second, "INSERT INTO ngram VALUES('','甲丙',NULL,2,NULL),('!#e/k1 #e/k2','甲丙',NULL,1,NULL)");
    let query = "SELECT context,word,userscore,customorder FROM ngram WHERE context LIKE '%#e/%' OR word='甲丙' ORDER BY context,word";
    let wanted = ["|甲丙|5|~", "!#e/k1 #e/k2|甲丙|5|~", "@#e/k1 #e/k2|乙丙|1|~", "@#e/k1 #e/k2|甲丙|0|-3"];
    for _ in 0..2 {
        let lines = into_lime(&new, &model, &computer);
        assert_eq!((all(&model, query), left(&lines, "ngram")), (wanted.map(String::from).to_vec(), vec![]));
        let db = open(&second);
        run(&db, &format!("ATTACH DATABASE '{model}' AS pack")).unwrap();
        assert_eq!(merge_model(&db, "pack").unwrap().left, []);
        assert_eq!(all(&second, query), wanted);
    }
    // The list has the added phrase only.
    let listed = phrases::list(&mut open(&second)).unwrap();
    assert_eq!(listed.iter().map(|p| p.units.len()).collect::<Vec<_>>(), [2]);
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
fn a_phrase_added_on_one_side_is_an_added_phrase_in_the_result() {
    let folder = Fixture::new();
    let (computer, new, model) = (dime(&folder, "computer.db"), lime(&folder, "new.db"), folder.database("model.db"));
    sql(&computer, "INSERT INTO ngram VALUES('@a b','新的',NULL,0,-1),('@c d','試用',NULL,3,1),('@e f','兩邊',NULL,0,-1),
        ('@g h','有分',-3,0,-1),('@i j','封鎖',NULL,0,-2),('','匯入',NULL,0,7),
        ('@m n','更正',NULL,0,-3)");
    sql(&model, "INSERT INTO ngram VALUES('@e f','兩邊',NULL,2,1),('@g h','有分',-2,4,NULL),('@k l','目標',NULL,0,-1),('','先有',NULL,0,3)");
    let query = "SELECT * FROM ngram WHERE customorder IS NOT NULL ORDER BY context,word";
    for _ in 0..2 {
        let lines = into_lime(&new, &model, &computer);
        // The import order has its own numbers. A state of a later version stays out.
        assert_eq!(left(&lines, "ngram"), [(1, "unknown-mark")]);
        assert_eq!(all(&model, query), ["|先有|~|0|3", "|匯入|~|0|4", "@a b|新的|~|0|-1", "@c d|試用|~|3|-1",
            "@e f|兩邊|~|2|1", "@g h|有分|-2.0|4|-1", "@k l|目標|~|0|-1", "@m n|更正|~|0|-3"]);
    }
    // The way back
    let mut db = open(&computer);
    attach(&db, "pack", &model).unwrap();
    db.write(|db| merge_model(db, "pack").map(drop)).unwrap();
    assert_eq!(crate::phrases::list(&mut db).unwrap().len(), 6);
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
    into_dime(&computer, &path);
    assert_eq!(all(&computer, "SELECT code,code3r,word,related,score,basescore FROM phonetic"), ["su3|su|你|~|4|90"]);
    assert_eq!(all(&computer, "SELECT code,score,basescore FROM cj WHERE word='日' ORDER BY _id"), ["a|0|900", "new|4|~"]);
    assert_eq!(all(&computer, "SELECT score,basescore FROM related WHERE pword='學'"), ["2|50"]);
    // Without `im`, the table has no `im` rows.
    assert_eq!(all(&computer, "SELECT * FROM im WHERE code='phonetic'").len(), 0);
}

/// Give a table `im` rows, so that a merge knows its source.
fn source_of(path: &str, table: &str, source: &str) {
    sql(path, &format!("INSERT INTO im(code,title,desc) VALUES('{table}','source','{source}'),('{table}','amount','9')"));
}

#[test]
fn the_cj_table_of_a_lime_user_comes_back() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    sql(&phone, "INSERT INTO cj(code,word,score,basescore) VALUES('a','日',3,1),('other','明',0,2),('own','我加的',0,NULL)");
    source_of(&phone, "cj", "cj.zip");
    into_dime(&computer, &phone);
    // DIME learns later. 冐 is only in the table of DIME.
    sql(&computer, "UPDATE cj SET score=8 WHERE word IN ('日','冐')");
    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    let lines = into_lime(&new, &model, &computer);
    let query = "SELECT code,word,score,basescore FROM cj ORDER BY _id";
    assert_eq!(all(&new, query), ["a|日|8|1", "other|明|0|2", "own|我加的|0|~", "ab|冐|8|0"]);
    assert_eq!(all(&new, "SELECT desc FROM im WHERE code='cj' AND title='source'"), ["cj.zip"]);
    // 明 of the DIME table stays out, and the report says so.
    assert_eq!(left(&lines, "cj"), [(1, "other-table")]);
    let before = state(&new);
    into_lime(&new, &model, &computer);
    assert_eq!(state(&new), before);
    // Without a table of a LIME user, a new phone gets the table of DIME.
    let (empty, clean) = (lime(&folder, "empty.db"), dime(&folder, "clean.db"));
    let lines = into_lime(&empty, &model, &clean);
    assert_eq!((line(&lines, "cj"), all(&empty, "cj").len()), (Some((Outcome::Added, false)), 3));
}

#[test]
fn a_second_backup_brings_new_rows_without_a_score() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    for table in ["ez", "dayi", "cj"] {
        sql(&phone, &format!("INSERT INTO {table}(code,word,score) VALUES('a','字',0),(NULL,'空',0)"));
        source_of(&phone, table, "first");
    }
    into_dime(&computer, &phone);
    for table in ["ez", "dayi", "cj"] {
        sql(&phone, &format!("INSERT INTO {table}(code,word,score) VALUES('me','我加的',0),('mf','我選的',2)"));
    }
    let lines = into_dime(&computer, &phone);
    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    into_lime(&new, &model, &computer);
    for (table, kept) in [("ez", "ez"), ("dayi", "lime_dayi"), ("cj", "lime_cj")] {
        assert_eq!((line(&lines, kept), left(&lines, kept)), (Some((Outcome::Merged, true)), vec![]));
        let query = format!("SELECT code,word,score FROM {table} WHERE code IS NULL OR code<>'ab' ORDER BY _id");
        assert_eq!(all(&new, &query), all(&phone, &query), "{table}");
    }
    let before = state(&computer);
    into_dime(&computer, &phone);
    assert_eq!(state(&computer), before);
}

#[test]
fn dime_takes_a_changed_table_and_lime_reports_it() {
    let folder = Fixture::new();
    let (one, two, computer) = (lime(&folder, "one.db"), lime(&folder, "two.db"), dime(&folder, "computer.db"));
    sql(&one, "INSERT INTO custom(code,word,score) VALUES('a','甲',5),('x','舊',0),('y','學過',4)");
    source_of(&one, "custom", "first.cin");
    sql(&two, "INSERT INTO custom(code,word,score) VALUES('a','甲',1),('b','乙',0),('c','丙',0)");
    source_of(&two, "custom", "second.cin");
    into_dime(&computer, &one);
    let lines = into_dime(&computer, &two);
    assert_eq!((line(&lines, "custom"), left(&lines, "custom")), (Some((Outcome::Replaced, true)), vec![(1, "old-table")]));
    assert_eq!(all(&computer, "SELECT code,word,score FROM custom ORDER BY _id"), ["a|甲|5", "b|乙|0", "c|丙|0", "y|學過|4"]);
    assert_eq!(all(&computer, "SELECT desc FROM im WHERE code='custom' AND title='source'"), ["second.cin"]);

    // LIME uses its table, so it takes the learning only.
    let model = folder.database("model.db");
    let lines = into_lime(&one, &model, &computer);
    assert_eq!((line(&lines, "custom"), left(&lines, "custom")), (Some((Outcome::Merged, false)), vec![(2, "other-table")]));
    assert_eq!(all(&one, "custom").len(), 3);
}

#[test]
fn the_learning_of_a_cleared_table_goes_to_a_new_phone() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    for table in ["phonetic", "cj"] {
        sql(&phone, &format!("CREATE TABLE {table}_user AS SELECT * FROM {table}"));
        sql(&phone, &format!("INSERT INTO {table}_user(_id,code,word,score) VALUES(1,'a','日',90),(2,'su3cl3','你好',5)"));
    }
    let lines = into_dime(&computer, &phone);
    assert_eq!(line(&lines, "phonetic_user"), Some((Outcome::Added, true)));
    assert_eq!(all(&computer, "SELECT score FROM cj WHERE word='日'"), ["90"]);
    // The next backup has more learning.
    sql(&phone, "UPDATE phonetic_user SET score=95 WHERE _id=1");
    sql(&phone, "INSERT INTO phonetic_user(_id,code,word,score) VALUES(3,'cl3','好',1)");
    let lines = into_dime(&computer, &phone);
    assert_eq!((line(&lines, "phonetic_user"), left(&lines, "phonetic_user")), (Some((Outcome::Merged, true)), vec![]));
    let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
    into_lime(&new, &model, &computer);
    for table in ["phonetic_user", "cj_user"] {
        let query = format!("SELECT code,word,score FROM {table} ORDER BY _id");
        assert_eq!(all(&new, &query)[..2], all(&phone, &query)[..2], "{table}");
    }
    assert_eq!(all(&new, "phonetic_user").len(), 3);
}

/// Fill `scj` with one row for each score.
fn fill_scj(path: &str, scores: &[i32]) {
    for (i, score) in scores.iter().enumerate() {
        let word = char::from_u32(0x4e00 + i as u32).unwrap();
        sql(path, &format!("INSERT INTO scj(code,word,score) VALUES('c{i}','{word}',{score})"));
    }
    source_of(path, "scj", "my.cin");
}

/// The list of changed rows, as LIME writes it. All supplied scores are 500.
fn list(path: &str, changed: &[usize]) {
    let db = open(path);
    scores::write(&db, "scj", None).unwrap();
    sql(path, "CREATE TABLE IF NOT EXISTS lime_score_base(tbl TEXT, code TEXT, word TEXT, score INTEGER, PRIMARY KEY(tbl,code,word))");
    sql(path, "CREATE TABLE IF NOT EXISTS lime_score_mark(tbl TEXT PRIMARY KEY)");
    sql(path, "INSERT INTO lime_score_mark VALUES('scj')");
    for i in changed {
        sql(path, &format!("INSERT INTO lime_score_base SELECT 'scj',code,word,500 FROM scj WHERE code='c{i}'"));
    }
}

#[test]
fn the_list_of_changed_rows_decides_for_scj() {
    // No change, package lower, target higher, both different, and both lower
    let (pack, target) = ([500, 390, 500, 503, 420], [500, 500, 501, 502, 410]);
    for (pack_list, target_list, merged) in [(true, true, true), (true, false, true), (false, true, true), (false, false, false)] {
        let folder = Fixture::new();
        let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
        fill_scj(&phone, &pack);
        fill_scj(&computer, &target);
        if pack_list {
            list(&phone, &[1, 3, 4]);
        }
        if target_list {
            list(&computer, &[2, 3, 4]);
        }
        sql(&phone, "INSERT INTO scj(code,word,score) VALUES('new','新',3)");
        if pack_list {
            sql(&phone, "INSERT INTO lime_score_base VALUES('scj','new','新',NULL)");
        }
        let lines = into_dime(&computer, &phone);
        let wanted: &[&str] = if merged { &["500", "390", "501", "503", "420", "3"] } else { &["500", "500", "501", "502", "410", "3"] };
        assert_eq!(all(&computer, "SELECT score FROM scj ORDER BY _id"), wanted, "{pack_list} {target_list}");
        assert_eq!(left(&lines, "scj"), if merged { vec![] } else { vec![(4, "unknown-scores")] });
        let before = state(&computer);
        into_dime(&computer, &phone);
        assert_eq!(state(&computer), before);
        if merged {
            // The list goes on to the next phone.
            let changed = "SELECT code,score FROM lime_score_base WHERE tbl='scj' ORDER BY code";
            assert_eq!(all(&computer, changed), ["c1|500", "c2|500", "c3|500", "c4|500", "new|~"]);
            let (new, model) = (lime(&folder, "new.db"), folder.database("model.db"));
            into_lime(&new, &model, &computer);
            assert_eq!(all(&new, changed), all(&computer, changed));
            assert_eq!(all(&new, "lime_score_mark"), ["scj"]);
        }
    }
}

/// The phone changes two scores two times, and DIME takes a backup after each time.
#[test]
fn the_report_says_that_larger_scores_stayed() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    fill_scj(&phone, &[500, 500, 500]);
    fill_scj(&computer, &[500, 500, 500]);
    list(&computer, &[]);
    for (scores, wanted, stayed) in [([509, 493], ["509", "493", "500"], 0), ([491, 471], ["509", "493", "500"], 2)] {
        for (i, score) in scores.iter().enumerate() {
            sql(&phone, &format!("UPDATE scj SET score={score} WHERE code='c{i}'"));
        }
        list(&phone, &[0, 1]);
        let lines = into_dime(&computer, &phone);
        assert_eq!(all(&computer, "SELECT score FROM scj ORDER BY _id"), wanted);
        assert_eq!(left(&lines, "scj"), []);
        assert_eq!(notes(&lines, "scj"), if stayed == 0 { vec![] } else { vec![(stayed, "larger-score")] });
    }
}

#[test]
fn a_list_works_for_a_table_with_another_name_in_dime() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    sql(&phone, "INSERT INTO cj(code,word,score) VALUES('a','日',70),('b','月',60)");
    source_of(&phone, "cj", "own.cin");
    list(&phone, &[]);
    sql(&phone, "UPDATE lime_score_mark SET tbl='cj'");
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, "lime_score_mark"), ["lime_cj"]);
    // The supplied scores of the user table are not learning.
    assert_eq!(all(&computer, "SELECT score FROM cj WHERE word='日'"), ["0"]);
    sql(&phone, "UPDATE cj SET score=61 WHERE word='月'");
    sql(&phone, "INSERT INTO lime_score_base VALUES('cj','b','月',60)");
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, "SELECT word,score FROM lime_cj"), ["日|70", "月|61"]);
    assert_eq!(all(&computer, "SELECT tbl,word,score FROM lime_score_base"), ["lime_cj|月|60"]);
}

/// A LIME version with new supplied rows starts with the new table. The merge brings the learning of the old database.
#[test]
fn new_supplied_pairs_keep_the_learning_of_the_old_database() {
    let folder = Fixture::new();
    let (old, new) = (lime(&folder, "old.db"), lime(&folder, "new.db"));
    // Only the tables. The pack is a LIME database, so it has no `ngram`.
    let into = |target: &str, pack: &str| with_package(&mut open(target), pack, |db| merge_tables(db, Target::Lime)).unwrap();
    // Two supplied rows without learning, two supplied rows with learning, and two rows of the user.
    sql(&old, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'電','池',0,4),(2,'電','話',0,3),(3,'電','視',2,2),
        (4,'電','扇',5,1),(64327,'電','路',1,0),(64328,'我','家',3,0)");
    pairs::carry(&old, &[("電", "池", 4), ("電", "話", 3), ("電", "視", 2), ("電", "扇", 1)]);
    sql(&new, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'電','影',0,900),(2,'電','話',0,800),(3,'電','視',0,700),(4,'我','們',0,600)");
    pairs::carry(&new, &[("電", "影", 900), ("電", "話", 800), ("電", "視", 700), ("我", "們", 600)]);
    let query = "SELECT pword,cword,score,basescore FROM related ORDER BY pword,score DESC,basescore DESC";
    let wanted = ["我|家|3|0", "我|們|0|600", "電|扇|5|1", "電|視|2|700", "電|路|1|0", "電|影|0|900", "電|話|0|800"];
    for _ in 0..2 {
        let lines = into(&new, &old);
        assert_eq!(all(&new, query), wanted);
        assert_eq!(notes(&lines, "related"), [(1, "supplied-pairs")]);
    }

    // The other direction keeps the old table, and the new supplied rows stay out.
    let before = all(&old, query);
    let fresh = lime(&folder, "fresh.db");
    sql(&fresh, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'電','影',0,900),(2,'電','話',0,800)");
    pairs::carry(&fresh, &[("電", "影", 900), ("電", "話", 800)]);
    into(&old, &fresh);
    assert_eq!(all(&old, query), before);
}

#[test]
fn duplicate_pairs_take_the_basescore_of_the_best_row() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    sql(&phone, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(70001,'甲','乙',5,10),(70002,'甲','乙',0,20),
        (70003,'丙','丁',0,20),(70004,'丙','丁',5,10),(70005,'戊','己',0,7)");
    into_dime(&computer, &phone);
    let query = "SELECT pword,cword,score,basescore FROM related WHERE _id>2 ORDER BY _id";
    assert_eq!(all(&computer, query), ["甲|乙|5|10", "丙|丁|5|10", "戊|己|0|7"]);
    // LIME raises the basescore of a pair of the user.
    sql(&phone, "UPDATE related SET basescore=9 WHERE pword='戊'");
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, query)[2], "戊|己|0|9");
}

#[test]
fn a_failed_merge_leaves_no_attached_database() {
    let folder = Fixture::new();
    let (computer, new, model) = (dime(&folder, "computer.db"), lime(&folder, "new.db"), folder.database("model.db"));
    sql(&computer, "INSERT INTO ez(code,word,score) VALUES('a','字',1)");
    sql(&new, "CREATE TRIGGER refuse BEFORE INSERT ON ez BEGIN SELECT RAISE(ABORT,'no'); END");
    let (mut lime, mut learning) = (open(&new), open(&model));
    assert!(merge_into_lime(&mut lime, &mut learning, &computer).is_err());
    for db in [&lime, &learning] {
        assert_eq!(count(db, "SELECT count(*) FROM pragma_database_list WHERE name='pack'"), Ok(0));
    }
    run(&lime, "DROP TRIGGER refuse").unwrap();
    merge_into_lime(&mut lime, &mut learning, &computer).unwrap();
    assert_eq!(rows(&lime, "SELECT word FROM ez"), ["字"]);
}

#[test]
fn unusual_tables_do_not_stop_the_others() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    for text in [
        "DROP TABLE dictionary", "CREATE TABLE dictionary(word TEXT, basescore INTEGER, score INTEGER)",
        "INSERT INTO dictionary VALUES('hello',NULL,3),('bad',1,'x')",
        "DROP TABLE emoji_user", "CREATE TABLE emoji_user(value TEXT)", "INSERT INTO emoji_user VALUES('😀')",
        "DROP TABLE wb", "CREATE TABLE wb(code TEXT, word TEXT, score INTEGER)", "INSERT INTO wb VALUES('a','字',1)",
        "DROP TABLE hs", "CREATE TABLE hs(_id INTEGER PRIMARY KEY, x TEXT)", "INSERT INTO hs VALUES(1,'a')",
        "DROP TABLE im", "CREATE TABLE im(code TEXT)", "INSERT INTO im VALUES('ez')",
        "CREATE TABLE \"new ] table\"(x)",
        "INSERT INTO ez(code,word,score) VALUES('a','字',1)",
    ] {
        sql(&phone, text);
    }
    let lines = into_dime(&computer, &phone);
    for table in ["emoji_user", "wb", "hs", "im"] {
        assert_eq!(line(&lines, table).unwrap().0, Outcome::Failed, "{table}");
    }
    assert_eq!(line(&lines, "new ] table"), Some((Outcome::Ignored, false)));
    assert_eq!(line(&lines, "ez"), Some((Outcome::Added, true)));
    assert_eq!(left(&lines, "dictionary"), [(1, "not-usable")]);
    assert_eq!(all(&computer, "dictionary"), ["hello|0|3"]);
}

#[test]
fn old_names_of_the_scores_of_related() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    sql(&phone, "DROP TABLE related");
    sql(&phone, "CREATE TABLE related(_id INTEGER PRIMARY KEY, pword, cword, base_score INTEGER, user_score INTEGER)");
    sql(&phone, "INSERT INTO related VALUES(1,'你','好',70,4)");
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, "SELECT score FROM related WHERE cword='好'"), ["4"]);
    assert_eq!(all(&computer, "SELECT userscore FROM ngram WHERE context='你' AND word='好'"), ["4"]);
}

#[test]
fn wrong_types_in_a_model_are_not_learning() {
    let folder = Fixture::new();
    let (computer, new, model) = (dime(&folder, "computer.db"), lime(&folder, "new.db"), folder.database("model.db"));
    sql(&computer, "INSERT INTO ngram(context,word,userscore) VALUES('','壞','abc'),('','小數',2.5),('','好',3)");
    let before = all(&model, "ngram").len();
    let lines = into_lime(&new, &model, &computer);
    assert_eq!(left(&lines, "ngram"), [(2, "wrong-type")]);
    assert_eq!((lines[0].added, all(&model, "ngram").len()), (1, before + 1));
}

#[test]
fn later_tables_of_array_stay_complete() {
    let folder = Fixture::new();
    let (computer, new, model) = (dime(&folder, "computer.db"), lime(&folder, "new.db"), folder.database("model.db"));
    sql(&computer, "CREATE TABLE array_shortcode(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text)");
    sql(&computer, "INSERT INTO array_shortcode(code,position,word) VALUES('a',1,'一'),('a',2,NULL),('a',3,''),('a',0,'二')");
    sql(&computer, "CREATE TABLE array_special(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, word text)");
    sql(&computer, "INSERT INTO array_special(code,word) VALUES('x','三'),('x','三')");
    let lines = into_lime(&new, &model, &computer);
    let back = dime(&folder, "back.db");
    into_dime(&back, &new);
    for table in ["array_shortcode", "array_special"] {
        assert_eq!(line(&lines, table), Some((Outcome::Added, true)));
        assert_eq!(all(&back, table), all(&computer, table));
    }
    assert_eq!(left(&into_dime(&back, &new), "array_special"), []);
}

/// Set LIME_TEST_SCJ to the unpacked database of `scj.limedb`.
#[test]
#[ignore = "needs the download scj.limedb of LIME"]
fn the_built_in_scores_of_scj() {
    let source = std::env::var("LIME_TEST_SCJ").expect("LIME_TEST_SCJ");
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    for path in [&phone, &computer] {
        let db = open(path);
        attach(&db, "download", &source).unwrap();
        run(&db, "INSERT INTO scj(code,word,score,basescore) SELECT code,word,score,basescore FROM download.custom ORDER BY _id").unwrap();
        run(&db, "INSERT INTO im(code,title,desc) SELECT code,title,desc FROM download.im").unwrap();
    }
    sql(&phone, "UPDATE scj SET score=400 WHERE word='日'");
    sql(&phone, "INSERT INTO scj(code,word,score) VALUES('zz','我的',0)");
    sql(&computer, "UPDATE scj SET score=600 WHERE word='曰'");
    let lines = into_dime(&computer, &phone);
    assert_eq!((line(&lines, "scj"), left(&lines, "scj")), (Some((Outcome::Merged, true)), vec![]));
    for (word, score) in [("日", "400"), ("曰", "600"), ("我的", "0")] {
        assert_eq!(all(&computer, &format!("SELECT DISTINCT score FROM scj WHERE word='{word}'")), [score]);
    }
    let changed = all(&computer, "SELECT count(*) FROM lime_score_base");
    let differ = all(&computer, "SELECT count(*) FROM scj WHERE word IN ('日','曰','我的')");
    assert_eq!(changed, differ);
    // A supplied row is not there: the source is not known, so the scores stay.
    let other = dime(&folder, "other.db");
    let db = open(&other);
    attach(&db, "download", &source).unwrap();
    run(&db, "INSERT INTO scj(code,word,score) SELECT code,word,score+1 FROM download.custom WHERE word<>'日' ORDER BY _id").unwrap();
    drop(db);
    let lines = into_dime(&other, &phone);
    assert!(matches!(left(&lines, "scj")[..], [(77_000.., "unknown-scores")]), "{lines:?}");
}
