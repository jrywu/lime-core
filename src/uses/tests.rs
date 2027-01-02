use super::*;
use crate::common::{self, run};
use crate::fixture::{Fixture, rows};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn database(folder: &Fixture) -> Connection {
    let mut db = Connection::create(&folder.path("lime.db")).unwrap();
    db.write(common::create_learning).unwrap();
    run(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','天氣',-4,0,NULL),('天','氣',-1,0,NULL),('@a b','封鎖',NULL,0,-2),('@a b','自加',NULL,0,-1)").unwrap();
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
            assert_eq!(count(&mut db, &wide(context), &wide(word), true, off), Ok(false));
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
fn a_new_pair_needs_a_word_on_both_sides() {
    let folder = Fixture::new();
    let mut db = database(&folder);
    let mut one = |first: &str, second: &str| count(&mut db, &wide(first), &wide(second), true, Switches::ON).unwrap();
    for text in ["，", "……", "!?", " ", "\u{3000}"] {
        assert!(!one("我的", text) && !one(text, "店"), "{text}");
    }
    assert!(one("我的", "密碼") && one("我的", "密碼") && one("天", "氣") && one("去", "3C店"));
    for text in ["1234", "OK", "a", "😀", "ㄅ", "%", "＋", "=", "$", "°", "※", "→"] {
        assert!(one("我的", text) && one(text, "店") && one(text, "3C"), "{text}");
    }
    // The user added one pair in the settings and deleted another one.
    for (second, removed) in [("，", false), ("密碼", true), ("OK", true)] {
        pairs::decide(&mut db, &wide("我的"), &wide(second), removed, true).unwrap();
        assert_eq!(count(&mut db, &wide("我的"), &wide(second), true, Switches::ON), Ok(!removed), "{second}");
    }
    let mut found = rows(&db, "SELECT context,word,userscore FROM ngram WHERE context IN ('去','天','我的','OK','😀') ORDER BY context,word");
    found.retain(|row| !["%", "＋", "=", "$", "°", "※", "→"].iter().any(|sign| row.contains(sign)));
    found.sort();
    assert_eq!(found, ["OK|3C|1", "OK|店|1", "去|3C店|1", "天|氣|1", "我的|1234|1", "我的|OK|1", "我的|a|1", "我的|ㄅ|1", "我的|密碼|2", "我的|，|1", "我的|😀|1", "😀|3C|1", "😀|店|1"]);
}

/// The correction of one character in a table with its full name is no place. The SQL of `lime_learn.h` for a deletion leaves it out too.
#[test]
fn a_correction_is_no_place() {
    let folder = Fixture::new();
    let db = database(&folder);
    let form = |keys: &str| String::from_utf16(&correction(wide(keys))).unwrap();
    for (keys, wanted) in [("@#cj5/ab", "@#cj5/ab #cj5/"), ("@#array40/zz", "@#array40/zz #array40/"), ("@#cj5/", "@#cj5/ #cj5/")] {
        assert_eq!(form(keys), wanted);
        assert!(place(&wide(keys)).is_some() && place(&wide(wanted)).is_none(), "{keys}");
        assert_eq!(form(wanted), wanted, "the second call changes nothing");
        for (context, is) in [(keys, "1"), (wanted, "0")] {
            assert_eq!(rows(&db, &format!("SELECT {IS_PLACE} FROM (SELECT '{context}' AS context)")), [is], "{context}");
        }
    }
    for keys in ["@#c/ab", "@#g/ab", "@#e/ab", "@su3", "@#cj5/ab #cj5/cd"] {
        assert_eq!(form(keys), keys);
    }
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
