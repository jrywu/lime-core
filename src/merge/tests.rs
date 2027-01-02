use super::*;
use crate::fixture::{make_common, open, rows};
use crate::fixture::Fixture;
use std::cell::Cell;

thread_local! {
    static STOP: Cell<bool> = const { Cell::new(false) };
}

/// Stop before the end of the merge.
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

/// A LIME database with a small model
fn live(folder: &Fixture, name: &str) -> String {
    let path = lime(folder, name);
    let db = open(&path);
    common::add_ngram(&db).unwrap();
    run(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天氣',-2.75,0,NULL),('@wu0','天',-1.0,0,NULL),('~天','氣',-4.0,0,NULL)").unwrap();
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
/// All rows. `lime_core` has a new state after each merge, also after one that brings nothing.
fn state(path: &str) -> Vec<Vec<String>> {
    let db = open(path);
    let tables = rows(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite%' AND name NOT LIKE 'emoji_fts%' ORDER BY 1");
    let no_state = |mut rows: Vec<String>| {
        rows.retain(|row| !row.starts_with("learning_state|") && !row.starts_with("sync_state|"));
        rows
    };
    tables.iter().map(|t| no_state(rows(&db, t))).collect()
}

fn into_dime(target: &str, pack: &str) -> Lines {
    let mut db = open(target);
    let learned = Learned::read(&mut open(pack), None).unwrap();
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

fn into_lime(target: &str, pack: &str) -> Lines {
    merge_into_lime(&mut open(target), pack).unwrap()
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

    let new = live(&folder, "new.db");
    let lines = into_lime(&new, &computer);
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
    assert_eq!(all(&new, "SELECT word,userscore FROM ngram WHERE userscore>0 AND context NOT LIKE '@#%' ORDER BY word"), ["我的|4", "詞語|2"]);
    assert!(!exists(&open(&new), "main", "lime_dayi").unwrap());

    // A second merge changes nothing in both directions.
    let before = (state(&computer), state(&new));
    into_dime(&computer, &phone);
    into_lime(&new, &computer);
    assert_eq!((state(&computer), state(&new)), before);
}

/// A LIME 7 database after the release that deletes the emoji tables of LIME 6.
const WITHOUT_EMOJI_DATA: &str = "DROP TABLE emoji_fts; DROP TABLE emoji_data";

#[test]
fn the_use_of_each_emoji_stays() {
    let folder = Fixture::new();
    let [six, seven, empty] = ["six.db", "seven.db", "empty.db"].map(|name| live(&folder, name));
    let computer = dime(&folder, "computer.db");
    // LIME 6 knows two emoji. ❤️ is one of the emoji that its data does not have.
    sql(&six, "INSERT INTO emoji_data(value,cp,group_name,subgroup,sort_order,version) VALUES('😀','1','g','s',1,1),('🐱','2','g','s',2,1)");
    sql(&six, "INSERT INTO emoji_user VALUES('😀',90,4),('🐱',50,1)");
    sql(&computer, "INSERT INTO emoji_user VALUES('😀',80,6),('❤️',70,2),('🫪',NULL,3)");
    for path in [&seven, &empty] {
        WITHOUT_EMOJI_DATA.split(';').for_each(|text| sql(path, text));
    }
    sql(&seven, "INSERT INTO emoji_user VALUES('😀',99,5),('🐱',50,1),('✈️',60,8)");
    // A LIME 7 database in which nobody used an emoji
    sql(&empty, "DROP TABLE emoji_user");
    let used = |path: &str| all(path, "SELECT value,last_used,use_count FROM emoji_user ORDER BY value");

    // LIME 6 to DIME: the later time and the larger count, and never a sum
    let lines = into_dime(&computer, &six);
    assert_eq!((line(&lines, "emoji_user"), left(&lines, "emoji_user")), (Some((Outcome::Merged, false)), vec![]));
    assert_eq!(used(&computer), ["❤️|70|2", "🐱|50|1", "😀|90|6", "🫪|~|3"]);
    // DIME to LIME 6, to LIME 7, and to LIME 7 without the table
    let everything = ["✈️|60|8", "❤️|70|2", "🐱|50|1", "😀|99|6", "🫪|~|3"];
    for (path, wanted) in [(&six, &used(&computer)[..]), (&empty, &used(&computer)), (&seven, &everything.map(String::from))] {
        let lines = into_lime(path, &computer);
        assert_eq!((line(&lines, "emoji_user"), left(&lines, "emoji_user")), (Some((Outcome::Merged, false)), vec![]), "{path}");
        assert_eq!(used(path), wanted, "{path}");
    }
    assert!(!exists(&open(&seven), "main", "emoji_data").unwrap());
    // LIME 7 to DIME
    into_dime(&computer, &seven);
    assert_eq!(used(&computer), everything);
    // Each merge again. The second time changes nothing.
    for _ in 0..2 {
        for path in [&six, &empty, &seven] {
            into_lime(path, &computer);
            into_dime(&computer, path);
            assert_eq!((used(path), used(&computer)), (everything.map(String::from).to_vec(), everything.map(String::from).to_vec()));
        }
    }
    // A backup without a use changes nothing.
    sql(&computer, "DELETE FROM emoji_user");
    assert!(line(&into_lime(&seven, &computer), "emoji_user").is_none());
    assert_eq!(used(&seven), everything);
}

/// SQLite ignores the case of the name of a table.
#[test]
fn the_name_of_the_emoji_table_can_have_capital_letters() {
    let folder = Fixture::new();
    let (seven, computer) = (live(&folder, "seven.db"), dime(&folder, "computer.db"));
    sql(&seven, "ALTER TABLE emoji_user RENAME TO emoji_old");
    sql(&seven, "ALTER TABLE emoji_old RENAME TO Emoji_User");
    sql(&seven, "INSERT INTO emoji_user VALUES('😀',90,4)");
    sql(&computer, "INSERT INTO emoji_user VALUES('😀',99,3),('🐱',50,1)");
    let lines = into_lime(&seven, &computer);
    assert_eq!(line(&lines, "emoji_user"), Some((Outcome::Merged, false)));
    assert_eq!(all(&seven, "SELECT * FROM emoji_user ORDER BY value"), ["🐱|50|1", "😀|99|4"]);
}

#[test]
fn the_windows_dayi_table_never_goes_to_lime() {
    let folder = Fixture::new();
    let computer = dime(&folder, "computer.db");
    sql(&computer, "INSERT INTO dayi(code,word,score) VALUES('1f','詩',0),('1g','訪',6),('own','自訂',2)");
    sql(&computer, "INSERT INTO im(code,title,desc) VALUES('dayi','version','dime-dayi-2-x')");
    let first = live(&folder, "first.db");
    let lines = into_lime(&first, &computer);
    assert_eq!(line(&lines, "dayi"), Some((Outcome::Missing, false)));
    assert_eq!(all(&first, "dayi").len() + all(&first, "SELECT * FROM im WHERE code='dayi'").len(), 0);

    // LIME has its own table. It gets the larger scores and no other row.
    let second = live(&folder, "second.db");
    sql(&second, "INSERT INTO dayi(code,word,score) VALUES('1f','詩',9),('1g','訪',1)");
    let lines = into_lime(&second, &computer);
    assert_eq!(all(&second, "SELECT code,word,score FROM dayi"), ["1f|詩|9", "1g|訪|6"]);
    // The learned row that LIME does not have is a loss.
    assert_eq!((left(&lines, "dayi"), notes(&lines, "dayi")), (vec![(1, "other-table")], vec![]));
    sql(&second, "INSERT INTO dayi(code,word,score) VALUES('own','自訂',0)");
    sql(&computer, "INSERT INTO dayi(code,word,score) VALUES('only','只有',0)");
    let lines = into_lime(&second, &computer);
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
    let new = live(&folder, "new.db");
    into_lime(&new, &computer);
    assert_eq!(all(&new, query), wanted);
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, query), wanted);
}

/// A backup of LIME 6 has the new table without a list. DIME can have the same table, or a later one with other numbers.
#[test]
fn a_backup_with_a_known_table_and_no_list_brings_only_the_data_of_the_user() {
    let table = |numbers: &dyn Fn(i64) -> i64, words: std::ops::Range<i64>| -> Vec<(String, String, i64)> {
        words.map(|n| (format!("前{}", n / 4), format!("後{n}"), numbers(n))).collect()
    };
    let (known, later) = (table(&|n| 9000 - n, 0..1200), table(&|n| 300 + n * 7, 100..1400));
    pairs::know(&[&known]);
    let folder = Fixture::new();
    let fill = |path: &str, rows: &[(String, String, i64)]| {
        let values: Vec<_> = rows.iter().map(|(first, second, base)| format!("('{first}','{second}',0,{base})")).collect();
        sql(path, &format!("INSERT INTO related(pword,cword,score,basescore) VALUES {}", values.join(",")));
    };
    let phone = lime(&folder, "phone.db");
    fill(&phone, &known);
    sql(&phone, "UPDATE related SET score=5 WHERE cword='後300'");
    sql(&phone, "UPDATE related SET basescore=9999 WHERE cword='後301'");
    sql(&phone, "DELETE FROM related WHERE cword='後302'");
    sql(&phone, "INSERT INTO related(pword,cword,score) VALUES('前','自訂',2)");
    for (name, seed) in [("same.db", &known), ("later.db", &later)] {
        let computer = dime(&folder, name);
        sql(&computer, "DELETE FROM related");
        fill(&computer, seed);
        sql(&computer, "UPDATE related SET _id=_id-(SELECT min(_id)-1 FROM related)");
        sql(&computer, &format!("INSERT OR REPLACE INTO metadata(key,value) VALUES('related_rows','{}')", seed.len()));
        let mut wanted: Vec<_> = seed.iter().map(|(first, second, base)| match &second[..] {
            "後300" => format!("{first}|{second}|5|{base}"),
            // The edit was the first pair of 後300 to 後303.
            "後301" => format!("{first}|{second}|0|{}", if name == "same.db" { 9999 } else { 300 + 303 * 7 + 1 }),
            _ => format!("{first}|{second}|0|{base}"),
        }).chain(["前|自訂|2|0".to_string()]).collect();
        wanted.sort_unstable();
        for _ in 0..2 {
            into_dime(&computer, &phone);
            let mut found = all(&computer, "SELECT pword,cword,score,basescore FROM related");
            found.sort_unstable();
            assert!(found == wanted, "{name}");
        }
    }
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
    let new = live(&folder, "new.db");
    sql(&new, "INSERT INTO related(pword,cword,basescore) VALUES('甲','一',10),('甲','二',20),('甲','三',30),('甲','四',45)");
    pairs::carry(&new, &[("甲", "一", 10), ("甲", "二", 20), ("甲", "三", 30), ("甲", "四", 45)]);
    for _ in 0..2 {
        into_lime(&new, &computer);
        // The numbers have the scale of the new table, and the pairs have the same order. DIME has no list for 甲四, so its
        // value looks like a value of the user. A mark in DIME shows that the user gave 甲二 the value 0.
        assert_eq!(all(&new, query), ["你|好|1|90", "甲|一|0|48", "甲|三|2|47", "甲|四|3|45", "甲|六|0|21", "甲|二|0|0"]);
    }
}

type Table = Vec<(String, String, i64)>;

/// 300 first words with the same second words and numbers
fn table(words: &[(&str, i64)]) -> Table {
    (0..300).flat_map(|first| words.iter().map(move |(second, base)| (format!("前{first}"), second.to_string(), *base))).collect()
}

fn fill(path: &str, rows: &Table) {
    let values: Vec<_> = rows.iter().enumerate().map(|(i, (first, second, base))| format!("({},'{first}','{second}',0,{base})", i + 1)).collect();
    sql(path, &format!("INSERT INTO related(_id,pword,cword,score,basescore) VALUES {}", values.join(",")));
}

/// The pairs of one first word in the order of LIME
fn group(path: &str, first: usize) -> String {
    all(path, &format!("SELECT cword||basescore FROM related WHERE pword='前{first}' ORDER BY basescore DESC,_id")).join(" ")
}

/// A target for a merge: DIME, LIME with a list, and LIME with a known table and no list
#[derive(Clone, Copy, Debug, PartialEq)]
enum Taker {
    Dime,
    Listed,
    Known,
}

impl Taker {
    fn make(self, folder: &Fixture, name: &str, rows: &Table) -> String {
        let path = if self == Self::Dime { dime(folder, name) } else { lime(folder, name) };
        sql(&path, "DELETE FROM related");
        fill(&path, rows);
        match self {
            Self::Dime => sql(&path, &format!("INSERT OR REPLACE INTO metadata(key,value) VALUES('related_rows','{}')", rows.len())),
            Self::Listed => pairs::publish(&path),
            Self::Known => {}
        }
        path
    }

    fn take(self, path: &str, pack: &str) -> Vec<(i32, &'static str)> {
        let work = |db: &mut Connection| merge_tables(db, if self == Self::Dime { Target::Dime } else { Target::Lime });
        left(&with_package(&mut open(path), pack, None, work).unwrap(), "related")
    }
}

/// The table of LIME 6.1.38 and a later one have different scales. An edited pair keeps its place in both directions, and a
/// mark keeps the direction of the edit for the next table.
#[test]
fn an_edited_pair_keeps_its_place_in_a_database_with_another_table() {
    let old = table(&[("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)]);
    let new = table(&[("乙", 9000), ("甲", 7000), ("丙", 5000), ("丁", 3000), ("己", 2000)]);
    let next = table(&[("乙", 700), ("甲", 600), ("丙", 500), ("丁", 400), ("戊", 300), ("己", 200)]);
    pairs::know(&[&old, &new]);
    let folder = Fixture::new();
    let supplied = lime(&folder, "next.db");
    fill(&supplied, &next);
    // To the first place, to the second one, to the last one, and to the first place with the largest number of the page. A
    // learned pair that the target does not have. A pair of the user, and a pair that LIME learned.
    let cases = [
        (&old, &new, ["丙'41", "丙'35", "甲'1", "戊'5", "新'25"], [
            "丙9001 乙9000 甲7000 丁3000 己2000",
            "乙9000 丙7001 甲7000 丁3000 己2000",
            "乙9000 丙5000 丁3000 己2000 甲1999",
            "乙9000 甲7000 丙5000 丁3000 戊2001 己2000",
            "乙9000 甲7000 新5001 丙5000 丁3000 己2000 空0",
            "丁9001 乙9000 甲7000 丙5000 己2000",
        ]),
        (&new, &old, ["丙'9001", "丙'8000", "甲'1", "己'2000", "新'6000"], [
            "丙41 甲40 乙30 丁10 戊5",
            "甲40 丙31 乙30 丁10 戊5",
            "乙30 丙20 丁10 戊5 甲4",
            "甲40 乙30 丙20 丁10 己6 戊5",
            "甲40 乙30 新21 丙20 丁10 戊5 空0",
            "丁41 甲40 乙30 丙20 戊5",
        ]),
    ];
    for (n, (from, to, edits, wanted)) in cases.into_iter().enumerate() {
        let phone = Taker::Known.make(&folder, &format!("phone{n}.db"), from);
        for (kind, edit) in edits.iter().chain(["丁'9999"].iter()).enumerate() {
            let (second, base) = edit.split_once('\'').unwrap();
            // Ten first words for each kind, from 0, 10, 20 ...
            let what = format!("CAST(substr(pword,2) AS INTEGER)/10={kind}");
            match kind {
                3 => sql(&phone, &format!("UPDATE related SET score=6 WHERE cword='{second}' AND {what}")),
                4 => sql(&phone, &format!("INSERT INTO related(pword,cword,score,basescore) SELECT DISTINCT pword,'新',0,{base} FROM related WHERE {what}
                    UNION ALL SELECT DISTINCT pword,'空',3,0 FROM related WHERE {what}")),
                _ => sql(&phone, &format!("UPDATE related SET basescore={base} WHERE cword='{second}' AND {what}")),
            }
        }
        for taker in [Taker::Dime, Taker::Listed, Taker::Known] {
            let text = format!("{n} {taker:?}");
            let path = taker.make(&folder, &format!("{text}.db"), to);
            assert_eq!(taker.take(&path, &phone), [], "{text}");
            let check = || {
                for first in 0..70 {
                    let plain = to.iter().filter(|row| row.0 == "前99").map(|row| format!("{}{}", row.1, row.2)).collect::<Vec<_>>().join(" ");
                    assert_eq!(group(&path, first), *wanted.get(first / 10).unwrap_or(&plain.as_str()), "{text} {first}");
                }
            };
            check();
            // A second restore changes nothing.
            let before = state(&path);
            taker.take(&path, &phone);
            check();
            assert!(state(&path) == before, "{text}");

            // The next table has a third scale. Without a mark, a raised pair looks like a lowered one or the other way round.
            update_related(&path, &supplied, taker != Taker::Dime).unwrap().unwrap();
            let wanted = [
                "丙701 乙700 甲600 丁400 戊300 己200",
                "乙700 丙601 甲600 丁400 戊300 己200",
                "乙700 丙500 丁400 戊300 己200 甲199",
                "乙700 甲600 丙500 丁400 戊300 己200",
                "乙700 甲600 新501 丙500 丁400 戊300 己200 空0",
                "丁701 乙700 甲600 丙500 戊300 己200",
                "乙700 甲600 丙500 丁400 戊300 己200",
            ];
            for first in (0..70).step_by(5) {
                assert_eq!(group(&path, first), wanted[first / 10], "{text} {first}");
            }
        }
    }
}

/// With a good list, an edit is an edit also if its number is by chance the number of the pair in the other table.
#[test]
fn the_list_of_lime_finds_an_edit_with_the_number_of_the_other_table() {
    let old = table(&[("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)]);
    let new = table(&[("乙", 9000), ("甲", 7000), ("丙", 5000), ("丁", 3000), ("己", 2000)]);
    let folder = Fixture::new();
    let phone = Taker::Listed.make(&folder, "phone.db", &old);
    sql(&phone, "UPDATE related SET basescore=5000 WHERE pword='前7' AND cword='丙'");
    let computer = Taker::Dime.make(&folder, "computer.db", &new);
    for _ in 0..2 {
        Taker::Dime.take(&computer, &phone);
        assert_eq!(group(&computer, 7), "丙9001 乙9000 甲7000 丁3000 己2000");
    }
}

/// A table that the library does not know, without a list: the numbers of our table are better than thousands of edits that
/// the user did not make. No pair and no score goes away.
#[test]
fn an_unknown_table_takes_the_supplied_numbers() {
    let old = table(&[("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)]);
    let new = table(&[("乙", 9000), ("甲", 7000), ("丙", 5000), ("丁", 3000), ("己", 2000)]);
    let unknown = table(&[("丁", 777), ("甲", 666), ("乙", 555), ("戊", 444), ("庚", 333)]);
    pairs::know(&[&old]);
    let folder = Fixture::new();
    let phone = Taker::Known.make(&folder, "phone.db", &unknown);
    sql(&phone, "UPDATE related SET score=6 WHERE pword='前7' AND cword IN ('丁','戊','庚')");
    sql(&phone, "INSERT INTO related(pword,cword,score,basescore) VALUES('前7','新',0,700)");
    // 甲, 乙, and 丁 are in the new table too.
    for taker in [Taker::Dime, Taker::Listed] {
        let path = taker.make(&folder, &format!("{taker:?}.db"), &new);
        assert_eq!(taker.take(&path, &phone), [(900, "unknown-table")]);
        assert_eq!(all(&path, "SELECT count(*) FROM related AS r WHERE cword IN ('甲','乙','丙','丁','己') AND basescore IN (9000,7000,5000,3000,2000)"), ["1500"]);
        assert_eq!(all(&path, "SELECT cword||score FROM related WHERE pword='前7' AND score>0 ORDER BY 1"), ["丁6", "庚6", "戊6"]);
        assert_eq!(all(&path, "SELECT count(*) FROM related WHERE cword='新'"), ["1"]);
    }
    let supplied = Taker::Listed.make(&folder, "supplied.db", &new);
    let line = update_related(&phone, &supplied, true).unwrap().unwrap();
    assert_eq!(line.left, [(900, "unknown-table")]);
    assert_eq!(all(&phone, "SELECT count(*) FROM related WHERE cword IN ('甲','乙','丙','丁','己') AND basescore IN (9000,7000,5000,3000,2000)"), ["1500"]);
    assert_eq!(all(&phone, "SELECT cword||score FROM related WHERE pword='前7' AND score>0 ORDER BY 1"), ["丁6", "庚6", "戊6"]);
    // The database has the list now.
    let line = update_related(&phone, &supplied, true).unwrap().unwrap();
    assert_eq!((line.outcome, line.left), (Outcome::Merged, vec![]));
}

/// LIME before June 2015 and many text files have supplied pairs without a number. There, a number is always from the user, and
/// the smallest one moves a pair to the first place too. The missing numbers do not make the table an unknown one.
#[test]
fn a_raised_pair_stays_first_in_a_table_without_numbers() {
    let old = table(&[("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)]);
    let new = table(&[("乙", 9000), ("甲", 7000), ("丙", 5000), ("丁", 3000), ("己", 2000)]);
    let next = table(&[("乙", 700), ("甲", 600), ("丙", 500), ("丁", 400), ("戊", 300), ("己", 200)]);
    pairs::know(&[&old, &new]);
    let folder = Fixture::new();
    let phone = lime(&folder, "phone.db");
    fill(&phone, &old.iter().map(|row| (row.0.clone(), row.1.clone(), 0)).collect());
    sql(&phone, "UPDATE related SET basescore=9999 WHERE pword='前7' AND cword='丙'");
    sql(&phone, "UPDATE related SET basescore=1 WHERE pword='前17' AND cword='丙'");
    sql(&phone, "UPDATE related SET basescore=2-(cword='丁') WHERE pword='前27' AND cword IN ('丙','丁')");
    // A supplied number in the same group shows the scale, so the number 1 is below it.
    sql(&phone, "UPDATE related SET basescore=CASE cword WHEN '甲' THEN 40 WHEN '乙' THEN 30 ELSE 1 END WHERE pword='前37' AND cword IN ('甲','乙','丙')");
    let supplied = Taker::Listed.make(&folder, "supplied.db", &new);
    let later = Taker::Listed.make(&folder, "later.db", &next);
    for taker in [Taker::Dime, Taker::Listed, Taker::Known] {
        let path = taker.make(&folder, &format!("{taker:?}.db"), &new);
        assert_eq!(taker.take(&path, &phone), [], "{taker:?}");
        let groups = || [7, 17, 27, 37].map(|first| group(&path, first));
        let wanted = [
            "丙9001 乙9000 甲7000 丁3000 己2000 戊0",
            "丙9001 乙9000 甲7000 丁3000 己2000 戊0",
            "丙9002 丁9001 乙9000 甲7000 己2000 戊0",
            "乙9000 甲7000 丁3000 己2000 丙1999 戊0",
        ];
        assert_eq!(groups(), wanted, "{taker:?}");
        update_related(&path, &later, taker != Taker::Dime).unwrap().unwrap();
        let wanted = [
            "丙701 乙700 甲600 丁400 戊300 己200",
            "丙701 乙700 甲600 丁400 戊300 己200",
            "丙702 丁701 乙700 甲600 戊300 己200",
            "乙700 甲600 丁400 戊300 己200 丙199",
        ];
        assert_eq!(groups(), wanted, "{taker:?}");
    }
    let line = update_related(&phone, &supplied, true).unwrap().unwrap();
    assert_eq!(line.left, []);
    assert_eq!(group(&phone, 17), "丙9001 乙9000 甲7000 丁3000 己2000 戊0");
}

/// The user imports 5,000 own pairs from a text file. Some are also in our tables, and some have by chance the same number.
/// No update and no merge can know that they are supplied pairs, so all of them stay, also if a later table does not have
/// them. LIME before 2015 has supplied pairs without a number. They stay too, because nothing shows who made them.
#[test]
fn all_pairs_of_a_text_file_stay() {
    let words = |names: [&'static str; 5], bases: [i64; 5]| table(&names.into_iter().zip(bases).collect::<Vec<_>>());
    let old = words(["甲", "乙", "丙", "丁", "戊"], [40, 30, 20, 1, 5]);
    let new = words(["乙", "甲", "丙", "丁", "己"], [9000, 7000, 5000, 1, 2000]);
    let next = words(["乙", "庚", "辛", "壬", "癸"], [700, 600, 500, 400, 300]);
    let pairs_of = |path: &str| all(path, "SELECT DISTINCT pword||'/'||cword FROM related").into_iter().collect::<std::collections::HashSet<_>>();
    // The number of each pair, how many of them are in our tables, and what the import left in the database
    let cases = [(0, 0, "none"), (0, 1200, "none"), (0, 1200, "empty"), (0, 1200, "number"), (0, 300, "empty"), (1, 1200, "none"), (1, 1200, "empty"), (1, 1200, "stale")];
    let run = |n: usize| {
        let (number, common, start) = cases[n];
        pairs::know(&[&old, &new]);
        let folder = Fixture::new();
        let text = format!("{number} {common} {start}");
        let supplied = Taker::Listed.make(&folder, "new.db", &new);
        let later = Taker::Listed.make(&folder, "next.db", &next);
        let phone = lime(&folder, "phone.db");
        sql(&phone, "DELETE FROM related");
        // 300 first words with 甲, 乙, 丁, and 戊
        let shared = old.iter().filter(|row| row.1 != "丙").take(common).map(|row| (row.0.clone(), row.1.clone(), number));
        let rows: Table = shared.chain((common..5000).map(|n| (format!("自{n}"), "己".to_string(), number))).collect();
        fill(&phone, &rows);
        match start {
            "empty" => sql(&phone, "CREATE TABLE lime_related_base(part INTEGER PRIMARY KEY, data BLOB NOT NULL)"),
            "number" => sql(&phone, "CREATE TABLE IF NOT EXISTS metadata(key TEXT PRIMARY KEY, value); INSERT OR REPLACE INTO metadata(key,value) VALUES('related_rows','4000')"),
            "stale" => pairs::carry(&phone, &old.iter().map(|row| (row.0.as_str(), row.1.as_str(), row.2)).collect::<Vec<_>>()),
            _ => {}
        }
        let own = pairs_of(&phone);
        assert_eq!(own.len(), 5000);
        let check = |path: &str, step: &str| assert_eq!(own.difference(&pairs_of(path)).count(), 0, "{text}: {step}");
        // A restore into each kind of database, and then two later tables
        for taker in if n % 2 == 0 { [Taker::Dime, Taker::Listed] } else { [Taker::Dime, Taker::Known] } {
            let path = taker.make(&folder, &format!("{taker:?}.db"), &new);
            taker.take(&path, &phone);
            check(&path, "merge");
            update_related(&path, &later, taker != Taker::Dime).unwrap().unwrap();
            check(&path, "table after the merge");
        }
        for (step, table) in [("update", &supplied), ("next table", &later), ("first table again", &supplied)] {
            update_related(&phone, table, true).unwrap().unwrap();
            check(&phone, step);
            let before = state(&phone);
            update_related(&phone, table, true).unwrap().unwrap();
            assert!(state(&phone) == before, "{text}: {step}");
            // The number 0 or 1 of the file does not replace a supplied number.
            if number == 0 {
                let wanted = if step == "next table" { ["乙700", "庚600", "辛500", "壬400", "癸300"] } else { ["乙9000", "甲7000", "丙5000", "己2000", "丁1"] };
                let present = group(&phone, 0);
                assert!(wanted.iter().all(|pair| present.split(' ').any(|other| other == *pair)), "{text} {step}: {present}");
            }
        }
        // A backup of the updated phone
        let path = Taker::Dime.make(&folder, "backup.db", &next);
        Taker::Dime.take(&path, &phone);
        check(&path, "merge after the updates");
    };
    std::thread::scope(|scope| (0..cases.len()).for_each(|n| _ = scope.spawn(move || run(n))));
}

/// The pairs of a text file are in the table of the database that takes them, and it is the only known table. The merge
/// changes no row, but the next table must not remove a pair of the user.
#[test]
fn a_merge_marks_imported_pairs_that_are_present_already() {
    let new = table(&[("甲", 50), ("乙", 40), ("丙", 30), ("丁", 20), ("戊", 10)]);
    pairs::know(&[&new]);
    let folder = Fixture::new();
    let phone = lime(&folder, "phone.db");
    fill(&phone, &new.iter().filter(|row| row.1 == "甲").map(|row| (row.0.clone(), row.1.clone(), 0)).collect());
    let later = Taker::Listed.make(&folder, "later.db", &table(&[("乙", 400), ("丙", 300)]));
    for taker in [Taker::Dime, Taker::Listed, Taker::Known] {
        let path = taker.make(&folder, &format!("{taker:?}.db"), &new);
        taker.take(&path, &phone);
        assert_eq!(group(&path, 7), "甲50 乙40 丙30 丁20 戊10", "{taker:?}");
        update_related(&path, &later, taker != Taker::Dime).unwrap().unwrap();
        assert_eq!(group(&path, 7), "甲401 乙400 丙300", "{taker:?}");
    }
}

/// The user added pairs without a number, and the list of the backup does not have them. The database that takes the backup
/// has them as supplied pairs. A later table without them must not remove a pair of the user.
#[test]
fn an_added_pair_without_a_number_stays_after_it_was_a_supplied_one() {
    let known = table(&[("乙", 40), ("丙", 30), ("丁", 20)]);
    let new = table(&[("甲", 50), ("乙", 40), ("丙", 30), ("丁", 20)]);
    let next = table(&[("乙", 400), ("丙", 300)]);
    pairs::know(&[]);
    let folder = Fixture::new();
    let phone = Taker::Listed.make(&folder, "phone.db", &known);
    let own: Vec<_> = (0..300).map(|first| format!("('前{first}','甲',0,0)")).collect();
    sql(&phone, &format!("INSERT INTO related(pword,cword,score,basescore) VALUES {}", own.join(",")));
    let later = Taker::Listed.make(&folder, "later.db", &next);
    for taker in [Taker::Dime, Taker::Listed] {
        let path = taker.make(&folder, &format!("{taker:?}.db"), &new);
        taker.take(&path, &phone);
        assert_eq!(group(&path, 7), "甲50 乙40 丙30 丁20", "{taker:?}");
        update_related(&path, &later, taker != Taker::Dime).unwrap().unwrap();
        assert_eq!(all(&path, "SELECT count(*) FROM related WHERE cword='甲'"), ["300"], "{taker:?}");
    }
}

/// An import added all pairs of a second table and did not look for the present ones. Both tables are certain, so the old
/// supplied pairs go away with the next table.
#[test]
fn a_second_table_with_duplicate_pairs_is_certain() {
    let old = table(&[("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)]);
    let new = table(&[("乙", 9000), ("甲", 7000), ("丙", 5000), ("丁", 3000), ("己", 2000)]);
    pairs::know(&[&old, &new]);
    let folder = Fixture::new();
    let phone = lime(&folder, "phone.db");
    fill(&phone, &old.iter().chain(&new).cloned().collect());
    let later = Taker::Listed.make(&folder, "later.db", &table(&[("乙", 700), ("庚", 600)]));
    update_related(&phone, &later, true).unwrap().unwrap();
    assert_eq!(group(&phone, 7), "乙700 庚600");
}

/// An import of LIME 6 can add the pairs of the new table beside the old numbers. The largest number of the edit page is then
/// the first one, and the update must keep it there.
#[test]
fn the_largest_number_of_the_edit_page_is_the_first_place() {
    let old = table(&[("甲", 40), ("乙", 30), ("丙", 20), ("丁", 10), ("戊", 5)]);
    let new = table(&[("甲", 60000), ("乙", 50000), ("己", 900), ("庚", 800), ("辛", 700)]);
    pairs::know(&[&old, &new]);
    let folder = Fixture::new();
    let supplied = Taker::Listed.make(&folder, "supplied.db", &new);
    let phone = lime(&folder, "phone.db");
    let more = new.iter().filter(|row| row.2 < 1000).cloned();
    fill(&phone, &old.iter().cloned().chain(more).collect());
    // The rows near this one are only in the new table.
    sql(&phone, "UPDATE related SET basescore=9999 WHERE pword='前207' AND cword='庚'");
    for _ in 0..2 {
        update_related(&phone, &supplied, true).unwrap().unwrap();
        assert_eq!([group(&phone, 207), group(&phone, 208)], ["庚60001 甲60000 乙50000 己900 辛700", "甲60000 乙50000 己900 庚800 辛700"]);
    }
    // With the numbers of the new table, 9,999 is behind the larger ones. The user sees this on the edit page.
    sql(&phone, "UPDATE related SET basescore=9999 WHERE pword='前208' AND cword='庚'");
    update_related(&phone, &supplied, true).unwrap().unwrap();
    assert_eq!(group(&phone, 208), "甲60000 乙50000 庚9999 己900 辛700");
}

/// The two-key mode writes the number of shared uses of a replaced phrase into a row with `!`. This row is learning.
#[test]
fn a_replaced_phrase_of_the_two_key_mode_goes_with_the_learning() {
    let folder = Fixture::new();
    let (computer, second) = (dime(&folder, "computer.db"), dime(&folder, "second.db"));
    let new = live(&folder, "new.db");
    sql(&computer, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','甲丙',NULL,5,NULL),('!#e/k1 #e/k2','甲丙',NULL,5,NULL),('@#e/k1 #e/k2','甲丙',NULL,0,-3),('@#e/k1 #e/k2','乙丙',NULL,1,NULL)");
    sql(&second, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','甲丙',NULL,2,NULL),('!#e/k1 #e/k2','甲丙',NULL,1,NULL)");
    let query = "SELECT context,word,userscore,customorder FROM ngram WHERE context LIKE '%#e/%' OR word='甲丙' ORDER BY context,word";
    let wanted = ["|甲丙|5|~", "!#e/k1 #e/k2|甲丙|5|~", "@#e/k1 #e/k2|乙丙|1|~", "@#e/k1 #e/k2|甲丙|0|-3"];
    for _ in 0..2 {
        let lines = into_lime(&new, &computer);
        assert_eq!((all(&new, query), left(&lines, "ngram")), (wanted.map(String::from).to_vec(), vec![]));
        let db = open(&second);
        run(&db, &format!("ATTACH DATABASE '{new}' AS pack")).unwrap();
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
    let (computer, new) = (dime(&folder, "computer.db"), live(&folder, "new.db"));
    sql(&computer, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','甲',-1,5,NULL),('@wu0','添',NULL,2,NULL),('','句一',NULL,0,1),('','句二',NULL,3,2),('','同',NULL,0,3),('','供應',-1,0,NULL)");
    sql(&new, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','甲',-9,2,NULL),('','乙',-9,7,NULL),('','舊句',NULL,0,4),('','同',NULL,0,2)");
    for _ in 0..2 {
        into_lime(&new, &computer);
        let query = "SELECT context,word,basescore,userscore,customorder FROM ngram WHERE userscore>0 OR customorder>0 ORDER BY context,customorder,word";
        let wanted = ["|乙|-9.0|7|~", "|甲|-9.0|5|~", "|同|~|0|2", "|舊句|~|0|4", "|句一|~|0|5", "|句二|~|3|6", "@wu0|添|~|2|~"];
        assert_eq!(all(&new, query), wanted);
    }
    // The supplied rows of the package stay out.
    assert_eq!(all(&new, "SELECT count(*) FROM ngram"), ["10"]);
    assert_eq!(all(&new, "SELECT * FROM ngram WHERE word='供應'").len(), 0);
}

#[test]
fn a_phrase_added_on_one_side_is_an_added_phrase_in_the_result() {
    let folder = Fixture::new();
    let (computer, new) = (dime(&folder, "computer.db"), live(&folder, "new.db"));
    sql(&computer, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@a b','新的',NULL,0,-1),('@c d','試用',NULL,3,1),('@e f','兩邊',NULL,0,-1),
        ('@g h','有分',-3,0,-1),('@i j','封鎖',NULL,0,-2),('@o p','以後',NULL,0,-9),('','匯入',NULL,0,7),
        ('@m n','更正',NULL,0,-3)");
    sql(&new, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@e f','兩邊',NULL,2,1),('@g h','有分',-2,4,NULL),('@k l','目標',NULL,0,-1),('','先有',NULL,0,3)");
    let query = "SELECT context,word,basescore,userscore,customorder FROM ngram WHERE customorder IS NOT NULL ORDER BY context,word";
    for _ in 0..2 {
        let lines = into_lime(&new, &computer);
        // The import order has its own numbers. A state of a later version stays out.
        assert_eq!(left(&lines, "ngram"), [(1, "unknown-mark")]);
        assert_eq!(all(&new, query), ["|先有|~|0|3", "|匯入|~|0|4", "@a b|新的|~|0|-1", "@c d|試用|~|3|-1",
            "@e f|兩邊|~|2|1", "@g h|有分|-2.0|4|-1", "@i j|封鎖|~|0|-2", "@k l|目標|~|0|-1", "@m n|更正|~|0|-3"]);
    }
    // The way back
    let mut db = open(&computer);
    attach(&db, "pack", &new).unwrap();
    db.write(|db| merge_model(db, "pack").map(drop)).unwrap();
    assert_eq!(crate::phrases::list(&mut db).unwrap().len(), 6);
}

/// The user can add a phrase on one side and remove it on the other side. The time of the decision decides, in both directions.
#[test]
fn the_newer_decision_of_the_user_wins() {
    const NONE: Option<(&str, i64)> = None;
    let (add, block) = (|time| Some(("-1", time)), |time| Some(("-2", time)));
    let far = i64::from(i32::MAX) * 4;
    for (target, pack, wanted) in [
        (NONE, block(5), "@b|0|-2"),
        (NONE, block(0), "@b|0|-2"),
        (NONE, add(5), "@b|0|-1"),
        (add(5), block(6), "@b|0|-2"),
        (add(6), block(5), "@a|3|-1"),
        (block(5), add(6), "@b|0|-1"),
        (block(6), add(5), "@a|3|-2"),
        // A decision of an earlier version has no time.
        (add(0), block(5), "@b|0|-2"),
        (block(5), add(0), "@a|3|-2"),
        // With equal times, the removal wins on both sides.
        (add(0), block(0), "@b|0|-2"),
        (block(0), add(0), "@a|3|-2"),
        (add(5), block(5), "@b|0|-2"),
        (block(5), add(5), "@a|3|-2"),
        // A clock can be wrong.
        (add(far), block(far), "@b|0|-2"),
        (add(5), block(-7), "@a|3|-1"),
        (block(5), NONE, "@a|3|-2"),
        (add(5), NONE, "@a|3|-1"),
    ] {
        let folder = Fixture::new();
        let (here, there) = (folder.database("here.db"), folder.database("there.db"));
        for (path, context, uses, decision) in [(&here, "@a", 3, target), (&there, "@b", 0, pack)] {
            sql(path, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','他',-1,0,NULL),('','別的',NULL,1,NULL)"));
            let Some((mark, time)) = decision else { continue };
            sql(path, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','天氣',NULL,{uses},{mark})"));
            if time != 0 {
                sql(path, "CREATE TABLE phrase_time(word TEXT PRIMARY KEY, time INTEGER NOT NULL)");
                sql(path, &format!("INSERT INTO phrase_time VALUES('天氣',{time})"));
            }
        }
        let query = "SELECT context,userscore,customorder FROM ngram WHERE word='天氣' AND customorder IS NOT NULL";
        let mut first = None;
        for _ in 0..2 {
            let mut db = open(&here);
            attach(&db, "pack", &there).unwrap();
            let mut line = None;
            db.write(|db| {
                line = Some(merge_model(db, "pack")?);
                Ok(())
            })
            .unwrap();
            let line = line.unwrap();
            assert!(line.added >= 0 && line.changed >= 0 && line.left.is_empty(), "{line:?}");
            assert_eq!(all(&here, query), [wanted], "{target:?} {pack:?}");
            if exists(&db, "main", TIMES).unwrap() {
                let time: i64 = all(&here, "SELECT time FROM phrase_time")[0].parse().unwrap();
                let newest = [target, pack].iter().flatten().map(|d| d.1).max().unwrap();
                assert!(time == newest || newest == far && time == i64::from(common::LAST_TIME), "{time}");
            }
            let after = state(&here);
            assert_eq!(*first.get_or_insert_with(|| after.clone()), after);
        }
        // The other text and the uses stay.
        assert_eq!(all(&here, "SELECT count(*) FROM ngram WHERE word IN ('他','別的') OR userscore=3")[0], if target.is_some() { "3" } else { "2" });
    }
}

#[test]
fn a_stop_between_the_two_files_of_lime() {
    let folder = Fixture::new();
    let (computer, new) = (dime(&folder, "computer.db"), live(&folder, "new.db"));
    sql(&computer, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','甲',-1,5,NULL)");
    sql(&computer, "UPDATE cj SET score=2 WHERE word='日'");
    let before = state(&new);
    STOP.set(true);
    let stopped = std::panic::catch_unwind(|| into_lime(&new, &computer));
    STOP.set(false);
    assert!(stopped.is_err());
    assert_eq!(state(&new), before);
    into_lime(&new, &computer);
    assert_eq!(all(&new, "SELECT score FROM cj WHERE word='日'"), ["2"]);
    assert_eq!(all(&new, "SELECT userscore FROM ngram WHERE word='甲'"), ["5"]);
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
    assert_eq!(all(&computer, "SELECT code,code3r,word,related,score,basescore FROM lime_phonetic"), ["su3|su|你|~|4|90"]);
    assert_eq!(all(&computer, "SELECT code,score,basescore FROM cj WHERE word='日' ORDER BY _id"), ["a|0|900", "new|4|~"]);
    assert_eq!(all(&computer, "SELECT score,basescore FROM related WHERE pword='學'"), ["2|50"]);
    // Without `im`, the table has no `im` rows.
    assert_eq!(all(&computer, "SELECT * FROM im WHERE code LIKE '%phonetic'").len(), 0);
}

/// The score of a LIME user goes to an added row of DIME, and the row keeps its sign: a `basescore` below 0.
#[test]
fn an_added_row_takes_the_score_and_keeps_its_sign() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    sql(&computer, "INSERT INTO cj(code,word,score,basescore) VALUES('jq','车',0,-1),('xe','氵',0,-1)");
    sql(&phone, "INSERT INTO cj(code,word,score,basescore) VALUES('jq','车',6,5),('xe','氵',0,5)");
    into_dime(&computer, &phone);
    assert_eq!(all(&computer, "SELECT code,score,basescore FROM cj WHERE word IN ('车','氵') ORDER BY _id"), ["jq|6|-1", "xe|0|-1"]);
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
    let new = live(&folder, "new.db");
    let lines = into_lime(&new, &computer);
    let query = "SELECT code,word,score,basescore FROM cj ORDER BY _id";
    assert_eq!(all(&new, query), ["a|日|8|1", "other|明|0|2", "own|我加的|0|~", "ab|冐|8|0"]);
    assert_eq!(all(&new, "SELECT desc FROM im WHERE code='cj' AND title='source'"), ["cj.zip"]);
    // 明 of the DIME table stays out, and the report says so.
    assert_eq!(left(&lines, "cj"), [(1, "other-table")]);
    let before = state(&new);
    into_lime(&new, &computer);
    assert_eq!(state(&new), before);
    // Without a table of a LIME user, a new phone gets the table of DIME.
    let (empty, clean) = (live(&folder, "empty.db"), dime(&folder, "clean.db"));
    let lines = into_lime(&empty, &clean);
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
    let new = live(&folder, "new.db");
    into_lime(&new, &computer);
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
    let (one, two, computer) = (live(&folder, "one.db"), lime(&folder, "two.db"), dime(&folder, "computer.db"));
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
    let lines = into_lime(&one, &computer);
    assert_eq!((line(&lines, "custom"), left(&lines, "custom")), (Some((Outcome::Merged, false)), vec![(2, "other-table")]));
    assert_eq!(all(&one, "custom").len(), 3);
}

/// DIME did not fill 行列 and 注音 before, so its older package has the tables of a LIME user under the first names.
#[test]
fn lime_takes_its_tables_from_an_older_package() {
    let folder = Fixture::new();
    let (phone, computer) = (live(&folder, "phone.db"), dime(&folder, "computer.db"));
    let add = |table: &str| {
        sql(&computer, &format!("INSERT INTO {table}(code,word,score) VALUES('a','甲',5),('b','乙',0)"));
        source_of(&computer, table, "own.cin");
    };
    add("phonetic");
    add("array");
    sql(&computer, "CREATE TABLE phonetic_user AS SELECT * FROM phonetic");
    into_lime(&phone, &computer);
    for table in ["phonetic", "array", "phonetic_user"] {
        assert_eq!(all(&phone, &format!("SELECT code,word,score FROM {table} ORDER BY _id")), ["a|甲|5", "b|乙|0"], "{table}");
    }
    assert_eq!(all(&phone, "SELECT desc FROM im WHERE code='array' AND title='source'"), ["own.cin"]);

    // The tables that DIME itself supplies come too, because a phone can lack them. The usual backup of DIME does not have them.
    let (phone, computer) = (live(&folder, "second.db"), dime(&folder, "newer.db"));
    sql(&computer, "INSERT INTO phonetic(code,word,score) VALUES('a','甲',5)");
    sql(&computer, "INSERT INTO im(code,title,desc) VALUES('phonetic','version','lime-core-phonetic-1')");
    into_lime(&phone, &computer);
    assert_eq!(all(&phone, "SELECT code,word FROM phonetic"), ["a|甲"]);
    assert_eq!(all(&phone, "SELECT desc FROM im WHERE code='phonetic' AND title='version'"), ["lime-core-phonetic-1"]);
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
    assert_eq!(line(&lines, "lime_phonetic_user"), Some((Outcome::Added, true)));
    assert_eq!(all(&computer, "SELECT score FROM cj WHERE word='日'"), ["90"]);
    // The next backup has more learning.
    sql(&phone, "UPDATE phonetic_user SET score=95 WHERE _id=1");
    sql(&phone, "INSERT INTO phonetic_user(_id,code,word,score) VALUES(3,'cl3','好',1)");
    let lines = into_dime(&computer, &phone);
    assert_eq!((line(&lines, "lime_phonetic_user"), left(&lines, "lime_phonetic_user")), (Some((Outcome::Merged, true)), vec![]));
    let new = live(&folder, "new.db");
    into_lime(&new, &computer);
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
            let new = live(&folder, "new.db");
            into_lime(&new, &computer);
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
    let into = |target: &str, pack: &str| with_package(&mut open(target), pack, None, |db| merge_tables(db, Target::Lime)).unwrap();
    // Two supplied rows without learning, two supplied rows with learning, and two rows of the user.
    sql(&old, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'電','池',0,4),(2,'電','話',0,3),(3,'電','視',2,2),
        (4,'電','扇',5,1),(64327,'電','路',1,0),(64328,'我','家',3,0)");
    pairs::carry(&old, &[("電", "池", 4), ("電", "話", 3), ("電", "視", 2), ("電", "扇", 1)]);
    sql(&new, "INSERT INTO related(_id,pword,cword,score,basescore) VALUES(1,'電','影',0,900),(2,'電','話',0,800),(3,'電','視',0,700),(4,'我','們',0,600)");
    pairs::carry(&new, &[("電", "影", 900), ("電", "話", 800), ("電", "視", 700), ("我", "們", 600)]);
    let query = "SELECT pword,cword,score,basescore FROM related ORDER BY pword,score DESC,basescore DESC";
    let wanted = ["我|家|3|0", "我|們|0|600", "電|扇|5|699", "電|視|2|700", "電|路|1|0", "電|影|0|900", "電|話|0|800"];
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
    let (computer, new) = (dime(&folder, "computer.db"), live(&folder, "new.db"));
    sql(&computer, "INSERT INTO ez(code,word,score) VALUES('a','字',1)");
    sql(&new, "CREATE TRIGGER refuse BEFORE INSERT ON ez BEGIN SELECT RAISE(ABORT,'no'); END");
    let mut lime = open(&new);
    assert!(merge_into_lime(&mut lime, &computer).is_err());
    assert_eq!(count(&lime, "SELECT count(*) FROM pragma_database_list WHERE name='pack'"), Ok(0));
    run(&lime, "DROP TRIGGER refuse").unwrap();
    merge_into_lime(&mut lime, &computer).unwrap();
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
        "CREATE TABLE \"new ] table\"(x)", "INSERT INTO \"new ] table\" VALUES(1)", "CREATE TABLE \"no \"\" rows\"(x)",
        "CREATE TABLE \"a \"\" b\"(x)", "INSERT INTO \"a \"\" b\" VALUES(NULL)",
        "INSERT INTO ez(code,word,score) VALUES('a','字',1)",
    ] {
        sql(&phone, text);
    }
    let lines = into_dime(&computer, &phone);
    for table in ["emoji_user", "wb", "hs", "im"] {
        assert_eq!(line(&lines, table).unwrap().0, Outcome::Failed, "{table}");
    }
    // A table without rows has no data of the user.
    // The name of a table can have a text of the user, so the report has only the number.
    let ignored: Vec<_> = lines.iter().filter(|l| l.outcome == Outcome::Ignored).map(|l| (l.table.as_str(), l.words())).collect();
    assert_eq!(ignored, [("other-tables", ("unknown-table", "tables=2".to_string()))]);
    assert_eq!(line(&lines, "ez"), Some((Outcome::Added, true)));
    assert_eq!(left(&lines, "dictionary"), [(1, "not-usable")]);
    assert_eq!(all(&computer, "dictionary"), ["hello|0|3"]);
}

#[test]
fn a_column_name_with_a_wrong_encoding() {
    let folder = Fixture::new();
    let (phone, computer) = (lime(&folder, "phone.db"), dime(&folder, "computer.db"));
    let db = open(&phone);
    for text in [&b"ALTER TABLE ez ADD COLUMN \"\xff\""[..], b"INSERT INTO ez(code,word,score) VALUES('a','\xe5\xad\x97',1)"] {
        let mut stmt = db.once(&std::ffi::CString::new(text).unwrap()).unwrap();
        while stmt.next().unwrap() {}
    }
    drop(db);
    let lines = into_dime(&computer, &phone);
    assert_eq!(left(&lines, "ez"), [(1, "unknown-column")]);
    assert_eq!(all(&computer, "SELECT word FROM ez"), ["字"]);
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
    let (computer, new) = (dime(&folder, "computer.db"), live(&folder, "new.db"));
    sql(&computer, "INSERT INTO ngram(context,word,userscore) VALUES('','壞','abc'),('','小數',2.5),('','好',3)");
    let before = all(&new, "ngram").len();
    let lines = into_lime(&new, &computer);
    assert_eq!(left(&lines, "ngram"), [(2, "wrong-type")]);
    assert_eq!((lines[0].added, all(&new, "ngram").len()), (1, before + 1));
}

#[test]
fn later_tables_of_array_stay_complete() {
    let folder = Fixture::new();
    let (computer, new) = (dime(&folder, "computer.db"), live(&folder, "new.db"));
    sql(&computer, "INSERT INTO array_shortcode(code,position,word) VALUES('a',1,'一'),('a',2,NULL),('a',3,''),('a',0,'二')");
    // The old form without places
    sql(&computer, "DROP TABLE array_special");
    sql(&computer, "CREATE TABLE array_special(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, word text)");
    sql(&computer, "INSERT INTO array_special(code,word) VALUES('x','三'),('y','五'),('x','四')");
    let lines = into_lime(&new, &computer);
    let back = dime(&folder, "back.db");
    into_dime(&back, &new);
    // DIME fills these tables, so the table of the user gets a second name there. LIME takes it back under its own name.
    let again = live(&folder, "again.db");
    into_lime(&again, &back);
    for (table, kept) in [("array_shortcode", "lime_array_shortcode"), ("array_special", "lime_array_special")] {
        assert_eq!(line(&lines, table), Some((Outcome::Added, true)));
        assert_eq!(all(&back, table), Vec::<String>::new());
        let expected = if table == "array_special" { ["1|x|1|三", "2|y|1|五", "3|x|2|四"].map(String::from).to_vec() } else { all(&computer, table) };
        for (path, name) in [(&new, table), (&back, kept), (&again, table)] {
            assert_eq!(all(path, name), expected, "{name}");
        }
    }
    let lines = into_dime(&back, &new);
    assert_eq!((line(&lines, "lime_array_special"), left(&lines, "lime_array_special")), (Some((Outcome::Merged, true)), vec![]));
    // The old form again
    assert_eq!(left(&into_dime(&back, &computer), "lime_array_special"), []);
    // Two rows with one place: DIME keeps both, and LIME reports the second one.
    sql(&back, "DELETE FROM lime_array_shortcode");
    sql(&computer, "DROP INDEX array_shortcode_idx_code");
    sql(&computer, "INSERT INTO array_shortcode(code,position,word) VALUES('a',1,'六')");
    assert_eq!(left(&into_dime(&back, &computer), "lime_array_shortcode"), []);
    let last = live(&folder, "last.db");
    assert_eq!(left(&into_lime(&last, &back), "array_shortcode"), [(1, "not-usable")]);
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

/// A row with the prefix of a table that the product does not have, or of a later version
#[test]
fn rows_with_unknown_prefixes_go_with_the_learning() {
    let folder = Fixture::new();
    let (computer, second) = (dime(&folder, "computer.db"), dime(&folder, "second.db"));
    let new = live(&folder, "new.db");
    sql(&computer, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#cj5/a','明',NULL,2,NULL),('@#later9/a #later9/b','明日',NULL,3,-1),('@#scj/a','名',NULL,4,NULL)");
    sql(&new, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#cj5/a','鳴',NULL,6,NULL),('@#other/a','鳴',NULL,7,-1)");
    let query = "SELECT context,word,userscore,customorder FROM ngram WHERE context LIKE '@#%' ORDER BY context,word";
    let wanted = ["@#cj5/a|明|2|~", "@#cj5/a|鳴|6|~", "@#later9/a #later9/b|明日|3|-1", "@#other/a|鳴|7|-1", "@#scj/a|名|4|~"];
    for _ in 0..2 {
        // From DIME into LIME, and then into another DIME
        let lines = into_lime(&new, &computer);
        assert_eq!((all(&new, query), left(&lines, "ngram")), (wanted.map(String::from).to_vec(), vec![]));
        let db = open(&second);
        run(&db, &format!("ATTACH DATABASE '{new}' AS pack")).unwrap();
        assert_eq!(merge_model(&db, "pack").unwrap().left, []);
        assert_eq!(all(&second, query), wanted);
    }
}
