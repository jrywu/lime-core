use super::*;
use crate::common::{self, run};
use crate::fixture::{Fixture, rows};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn database(folder: &Fixture) -> Connection {
    let mut db = Connection::create(&folder.path("lime.db")).unwrap();
    db.write(common::create_learning).unwrap();
    run(&db, "INSERT INTO ngram VALUES('','天氣',-4,0,NULL),('天','氣',-1,0,NULL),('@a b','封鎖',NULL,0,-2),('@a b','自加',NULL,0,-1)").unwrap();
    db
}

const LEARNED: &str = "SELECT context,word,userscore FROM ngram WHERE userscore>0 ORDER BY context,word";

#[test]
fn each_switch_stops_only_its_own_kind() {
    let uses = [("", "天氣"), ("", "自加"), ("", "封鎖"), ("", "新詞"), ("天", "氣"), ("天", "空"), ("@#cj/ab", "明")];
    let on = Switches::ON;
    for (switches, wanted) in [
        (on, vec!["|天氣|1", "|新詞|1", "|自加|1", "@#cj/ab|明|1", "天|氣|1", "天|空|1"]),
        (Switches { phrases: false, ..on }, vec!["|天氣|1", "|自加|1", "@#cj/ab|明|1", "天|氣|1", "天|空|1"]),
        (Switches { pairs: false, ..on }, vec!["|天氣|1", "|新詞|1", "|自加|1", "@#cj/ab|明|1"]),
        (Switches { order: false, ..on }, vec!["|天氣|1", "|新詞|1", "|自加|1", "天|氣|1", "天|空|1"]),
    ] {
        let folder = Fixture::new();
        let mut db = database(&folder);
        for (context, word) in uses {
            count(&mut db, &wide(context), &wide(word), false, switches).unwrap();
        }
        assert_eq!(rows(&db, LEARNED), wanted, "{switches:?}");
        // No switch removes a learned row.
        let off = Switches { order: false, phrases: false, pairs: false };
        for (context, word) in [("天", "空"), ("@#cj/ab", "明")] {
            assert_eq!(count(&mut db, &wide(context), &wide(word), true, off), Ok(Done::Nothing));
        }
        assert_eq!(rows(&db, LEARNED), wanted, "{switches:?}");
    }
}

#[test]
fn a_rejected_phrase_keeps_half_of_its_uses() {
    let folder = Fixture::new();
    let mut db = database(&folder);
    add(&mut db, &[], &wide("天氣"), 300).unwrap();
    for wanted in [150, 75, 37, 18, 9, 4, 2, 1, 0, 0] {
        reject(&mut db, &wide("天氣")).unwrap();
        assert_eq!(rows(&db, "SELECT userscore FROM ngram WHERE word='天氣'"), [wanted.to_string()]);
    }
    reject(&mut db, &wide("沒有")).unwrap();
    assert_eq!(rows(&db, "SELECT count(*) FROM ngram WHERE word='沒有'"), ["0"]);
}

#[test]
fn a_typed_pair_has_only_chinese_characters() {
    let folder = Fixture::new();
    let mut db = database(&folder);
    let mut one = |first: &str, second: &str| count(&mut db, &wide(first), &wide(second), true, Switches::ON).unwrap();
    for text in ["1234", "OK", "，", "密碼1", "a", "😀"] {
        assert_eq!(one("我的", text), Done::Nothing, "{text}");
    }
    assert_eq!([one("我的", "密碼"), one("我的", "密碼"), one("天", "氣")], [Done::NewPair, Done::Counted, Done::Counted]);
    // The user added one pair in the settings and deleted another one.
    for (second, removed) in [("OK", false), ("密碼", true)] {
        pairs::decide(&mut db, &wide("我的"), &wide(second), removed, true).unwrap();
        let wanted = if removed { Done::Nothing } else { Done::NewPair };
        assert_eq!(count(&mut db, &wide("我的"), &wide(second), true, Switches::ON), Ok(wanted), "{second}");
    }
    assert_eq!(rows(&db, LEARNED), ["天|氣|1", "我的|OK|1", "我的|密碼|2"]);
}

#[test]
fn the_pairs_with_the_fewest_uses_leave_first() {
    let folder = Fixture::new();
    let mut db = database(&folder);
    let other = ["INSERT INTO ngram VALUES('天','天',NULL,3,NULL),('天','空',NULL,1,NULL),('天','使',NULL,2,NULL),('地','方',NULL,1,NULL)",
        // No other kind of row counts for the limit.
        "INSERT INTO ngram VALUES('','新詞',NULL,1,NULL),('@#cj/a','日',NULL,1,NULL),('@a b','甲乙',NULL,1,NULL),('+a b','甲乙',NULL,1,NULL),
            ('^^','我',NULL,1,NULL),('$$','了',NULL,1,NULL),('~a','甲乙',NULL,1,NULL),('!#e/ab','甲乙',NULL,1,NULL),('天','下',NULL,1,5)",
        "UPDATE ngram SET userscore=1 WHERE context='天' AND word='氣'"];
    other.iter().for_each(|sql| run(&db, sql).unwrap());
    let before = rows(&db, "ngram").len();
    limit(&mut db, 4).unwrap();
    assert_eq!(rows(&db, "ngram").len(), before);
    limit(&mut db, 2).unwrap();
    assert_eq!(rows(&db, "ngram").len(), before - 2);
    let left = "SELECT context,word,userscore FROM ngram WHERE context>='一' AND userscore>0 ORDER BY context,word";
    assert_eq!(rows(&db, left), ["天|下|1", "天|使|2", "天|天|3", "天|氣|1"]);
}

#[test]
fn a_pair_after_letters_counts_for_the_limit() {
    let folder = Fixture::new();
    let mut db = database(&folder);
    run(&db, "INSERT INTO ngram VALUES('LINE','群組',NULL,3,NULL),('3C','產品',NULL,1,NULL),('天','空',NULL,2,NULL),('^^','我',NULL,1,NULL)").unwrap();
    limit(&mut db, 2).unwrap();
    assert_eq!(rows(&db, LEARNED), ["LINE|群組|3", "^^|我|1", "天|空|2"]);
}

/// Normal typing: the list of LIME with the counts of the rows. The user takes the first result many times, then another one by
/// accident, and then the usual one again. `old` is a count from LIME 6.
#[test]
fn one_accident_needs_one_correction() {
    let folder = Fixture::new();
    let mut db = database(&folder);
    for table in ["phonetic", "cj", "array"] {
        common::create_tables(&db).unwrap();
        run(&db, &format!("INSERT INTO {table}(code,word,score,basescore) VALUES('ab','一',0,9),('ab','二',0,9),('ab','三',0,1),
            ('cd','甲乙',0,9),('cd','丙丁',0,8),('cd','戊己',0,0)")).unwrap();
        for code in ["ab", "cd"] {
            for old in [0, 1, 300] {
                run(&db, "DELETE FROM ngram WHERE userscore>0 AND basescore IS NULL").unwrap();
                let context = order(table, &wide(code));
                let list = |db: &Connection| {
                    let key = format!("@#{table}/{code}");
                    rows(db, &format!("SELECT word FROM {table} AS t WHERE code='{code}' ORDER BY
                        coalesce((SELECT userscore FROM ngram WHERE context='{key}' AND word=t.word),0) DESC,basescore DESC,_id"))
                };
                let usual = list(&db);
                if old > 0 {
                    add(&mut db, &context, &wide(&usual[0]), old).unwrap();
                }
                // The host does not report the first result.
                let pick = |db: &mut Connection, word: &str| {
                    if list(db)[0] != word {
                        count(db, &context, &wide(word), true, Switches::ON).unwrap();
                    }
                };
                (0..20).for_each(|_| pick(&mut db, &usual[0]));
                for wrong in &usual[1..] {
                    pick(&mut db, wrong);
                    pick(&mut db, &usual[0]);
                    assert_eq!(list(&db)[0], usual[0], "{table} {code} {old} {wrong}");
                }
            }
        }
    }
}

/// DIME 2.0 saves a correction after a word with its keys in the word, for example `@#e/k2:丙`. This is no pair.
#[test]
fn a_correction_after_a_word_is_not_in_the_limit() {
    let folder = Fixture::new();
    let mut db = database(&folder);
    run(&db, "INSERT INTO ngram VALUES('天','@#e/k2:丙',NULL,1,NULL),('天','~a',NULL,1,NULL),('天','!#e/k2:丁',NULL,1,NULL),
        ('天','空',NULL,3,NULL),('天','使',NULL,2,NULL),('地','方',NULL,1,NULL)").unwrap();
    let keys = "SELECT count(*) FROM ngram WHERE context='天' AND (word GLOB '@*' OR word GLOB '~*' OR word GLOB '!*')";
    // The three pairs fit, so nothing leaves.
    limit(&mut db, 3).unwrap();
    assert_eq!((rows(&db, keys), rows(&db, "SELECT word FROM ngram WHERE word='方'")), (vec!["3".to_string()], vec!["方".to_string()]));
    limit(&mut db, 1).unwrap();
    assert_eq!(rows(&db, keys), ["3"]);
    assert_eq!(rows(&db, "SELECT word FROM ngram WHERE word IN ('空','使','方')"), ["空"]);
}
