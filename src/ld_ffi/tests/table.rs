//! The sessions that read the table of `lime.db` themselves
use super::*;
use crate::common;
use crate::ld::table::Tables;

pub(crate) struct Setup {
    pub keyboard: i32,
    pub quick: i32,
    pub sort: i32,
    pub near: i32,
}

pub(crate) const SETUP: Setup = Setup { keyboard: 0, quick: 0, sort: 1, near: 1 };

pub(crate) fn open(database: &str, table: &str, setup: Setup) -> std::result::Result<Handle, FileResult> {
    let Setup { keyboard, quick, sort, near } = setup;
    let options = TableOptions { database: Utf8::view(database), table: Utf8::view(table), keyboard, build: 1, quick, sort, near };
    let mut ld = std::ptr::dangling_mut();
    let result = unsafe { lime_ld_open_table(&options, &mut ld) };
    assert_eq!(result == OK, !ld.is_null());
    if result == OK { Ok(Handle(ld)) } else { Err(result) }
}

/// A database with a model and the tables of LIME. `phonetic` has the rows of `ROWS`.
pub(crate) fn common_file() -> (Fixture, String) {
    let (folder, database) = files();
    let db = open_file(&database);
    common::create(&db, |_| Ok(())).unwrap();
    sql(&db, "INSERT OR REPLACE INTO metadata(key,value) VALUES('ngram_data','1')").unwrap();
    for (code, word) in ROWS {
        add(&db, "phonetic", code, word, 0, 0);
    }
    (folder, database)
}

/// Add a row to a table. The user selected it `uses` times.
pub(crate) fn add(db: &crate::sqlite::Connection, table: &str, code: &str, word: &str, uses: i32, base: i32) {
    let bare = code.replace(['3', '4', '6', '7', ' '], "");
    sql(db, &format!("INSERT INTO {table}(code,code3r,word,score,basescore) VALUES('{code}','{bare}','{word}',0,{base})")).unwrap();
    if uses > 0 {
        select(db, table, code, word, uses);
    }
}

pub(crate) fn select(db: &crate::sqlite::Connection, table: &str, code: &str, word: &str, uses: i32) {
    sql(db, &format!("INSERT INTO ngram(context,word,userscore) VALUES('@#{table}/{code}','{word}',{uses})")).unwrap();
}

#[test]
fn both_calls_give_the_same_lists() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    let code = ROWS.iter().find(|row| row.1 == "天").unwrap().0;
    select(&db, "phonetic", code, "天", 2);
    for (code, word) in [("ab", "明"), ("ab", "你好"), ("a", "日"), ("b", "月")] {
        add(&db, "cj", code, word, 0, 0);
    }
    for (name, phonetic, inputs) in [
        ("phonetic", true, &["s", "su", "su3", "su3cl3", "su3cl", "56j4", "5j", "wu0fu4", "SU3", "su3 cl3", "zzz", ""][..]),
        ("cj", false, &["a", "ab", "aba", "abab", "x"]),
    ] {
        let mut desk = Desk::new(if phonetic { ROWS } else { &[("ab", "明"), ("ab", "你好"), ("a", "日"), ("b", "月")] });
        if phonetic {
            desk.rows[5].3 = 2;
        }
        let old = desk.open(&database, phonetic);
        let new = open(&database, name, SETUP).unwrap();
        for keys in inputs {
            assert_eq!(new.search(keys), old.search(keys), "{name} {keys}");
        }
        assert!(!new.search(inputs[1]).unwrap().is_empty());
        old.close();
        new.close();
    }
}

#[test]
fn the_order_follows_the_setting_and_empty_rows_have_no_effect() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (word, score, base) in [("甲", 0, 5), ("乙", 0, 9), ("丙", 3, 1)] {
        add(&db, "array", "ab", word, score, base);
    }
    sql(&db, "INSERT INTO array(code,word,score,basescore) VALUES('ab',NULL,9,9),('ab','',9,9),('ab',' ',9,9)").unwrap();
    for (sort, expected) in [(1, ["丙", "乙", "甲"]), (0, ["甲", "乙", "丙"])] {
        let ld = open(&database, "array", Setup { sort, ..SETUP }).unwrap();
        assert_eq!(ld.texts("ab"), expected);
        ld.close();
    }
}

/// The rows of the full code, then the longer codes, and then the shorter ones with at most five keys, as in LIME 6.
#[test]
fn the_rows_of_longer_and_shorter_codes_follow() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word, score, base) in [
        ("abc", "明", 0, 1), ("abc", "日月", 0, 5), ("abcd", "林", 0, 3), ("abcde", "森", 1, 0), ("ab", "木", 0, 9),
        ("a", "一", 0, 9), ("a", "人", 4, 0), ("b", "水", 9, 9), ("abd", "火", 9, 9),
    ] {
        add(&db, "custom", code, word, score, base);
    }
    let texts = |setup: Setup, keys: &str| {
        let ld = open(&database, "custom", Setup { keyboard: 3, ..setup }).unwrap();
        let found = ld.texts(keys);
        ld.close();
        found
    };
    // As in LIME 6, the character comes before the phrase only in the list of exactly the typed code.
    assert_eq!(texts(SETUP, "abc"), ["明", "日月", "森", "林", "人", "木", "一"]);
    assert_eq!(texts(Setup { sort: 0, ..SETUP }, "abc"), ["明", "日月", "林", "森", "木", "一", "人"]);
    let without = texts(Setup { near: 0, ..SETUP }, "abc");
    assert!(without.starts_with(&["明".into(), "日月".into()]) && !without.contains(&"森".into()), "{without:?}");
    // LIME 6 has no shorter code with more than five keys.
    add(&db, "custom", "abcdef", "六", 0, 0);
    let long = texts(SETUP, "abcdefg");
    assert!(long.contains(&"森".into()), "{long:?}");
}

/// The keys of 跌到谷底 and of 之後又來到, with tones
const VALLEY: &str = "2u,62l4ej32u3";
const AGAIN: &str = "5 c.4u.4x962l4";

/// The lists that show the order of the table: the first character of each one is usual there.
const ORDER: [(&str, &str); 9] = [
    ("2u4", "地第的"), ("m,4", "月說"), ("cji4", "或和"), ("w94", "太大"), ("u4", "意一"), ("294", "代大"), ("cl4", "號好"), ("193", "百把"),
    ("2j/", "東和"),
];

/// A file with the scores of the real model for two texts: 倒 has the readings ㄉㄠˇ and ㄉㄠˋ, and 有 has ㄧㄡˇ and ㄧㄡˋ. The table has
/// the order of DIME, but not the lists of `ORDER`. Without the shares of the readings, 倒 and 有 win.
fn readings_file() -> (Fixture, String) {
    let (folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    let lists: [(&str, &str); 11] = [
        ("2u,6", "跌"), ("2l3", "倒"), ("2l4", "到道倒"), ("ej3", "谷"), ("2u3", "底"), ("5", "之"), ("c.4", "後"), ("u.3", "有"),
        ("u.4", "又右幼佑誘柚釉侑有"), ("x96", "來"), ("x9", "萊"),
    ];
    let mut base = 100;
    for (code, words) in lists {
        for word in words.chars() {
            add(&db, "phonetic", code, &word.to_string(), 0, base);
            base -= 1;
        }
    }
    for (context, word, score) in [
        ("", "跌", -4.84), ("", "到", -2.58), ("", "倒", -3.95), ("", "谷", -5.04), ("", "底", -3.69), ("", "跌到", -5.38),
        ("", "跌倒", -4.65), ("", "谷底", -5.14), ("", "之", -2.72), ("", "後", -2.74), ("", "又", -2.8), ("", "有", -1.99),
        ("", "來", -2.44), ("", "來到", -3.77), ("", "之後", -3.14), ("之後", "又", -2.19), ("之後", "有", -1.97), ("又", "來到", -3.34),
        // A text from parts needs a pair. Each text that wins here has one.
        ("跌到", "谷底", -4.0), ("跌倒", "谷底", -4.0),
        ("有", "來到", -3.34),
    ] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore) VALUES('{context}','{word}',{score},0)")).unwrap();
    }
    (folder, database)
}

fn add_order(db: &crate::sqlite::Connection) {
    for (code, words) in ORDER {
        for word in words.chars() {
            add(db, "phonetic", code, &word.to_string(), 0, 1);
        }
    }
}

/// The first results for the two texts
fn first(ld: Handle) -> (String, String) {
    (ld.texts(VALLEY)[0].clone(), ld.texts(AGAIN)[0].clone())
}
fn both(valley: &str, again: &str) -> (String, String) {
    (valley.into(), again.into())
}

/// All results of the table and of the model for some keys, without their order. A phrase from parts is not among them, because its
/// number has a limit.
fn known(ld: Handle) -> Vec<Vec<String>> {
    let list = |keys: &str| {
        let list = ld.search(keys).unwrap().into_iter().filter(|one| one.source & crate::ld::BUILT == 0);
        let mut texts: Vec<_> = list.map(|one| one.text).collect();
        texts.sort();
        texts
    };
    [VALLEY, AGAIN, "2l4", "2l", "u.4", "u.", "2u4", "2u,62l4", "ej32u3", "5c.", "cl4"].into_iter().map(list).collect()
}

fn set_version(db: &crate::sqlite::Connection, version: &str) {
    sql(db, "DELETE FROM im WHERE code='phonetic' AND title='version'").unwrap();
    sql(db, &format!("INSERT INTO im(code,title,desc) VALUES('phonetic','version','{version}')")).unwrap();
}

#[test]
fn a_rare_reading_comes_later_if_the_table_has_the_order_of_dime() {
    let (_folder, database) = readings_file();
    let db = open_file(&database);
    let ld = open(&database, "phonetic", SETUP).unwrap();
    // Nothing shows the order of this table.
    assert_eq!(first(ld), both("跌倒谷底", "之後有來到"));
    // An upgrade gives the table of DIME. The open session sees it, but only if the table is complete.
    common::mark_unfinished(&db, "phonetic", true).unwrap();
    add_order(&db);
    let host_rows = crate::fixture::rows(&db, "SELECT code,word FROM phonetic ORDER BY _id");
    let mut desk = Desk::new(&host_rows.iter().map(|row| row.split_once('|').unwrap()).collect::<Vec<_>>());
    let host = desk.open(&database, true);
    assert_eq!(first(host), both("跌倒谷底", "之後有來到"));
    common::mark_unfinished(&db, "phonetic", false).unwrap();
    assert_eq!(first(ld), both("跌到谷底", "之後又來到"));
    // Without tones, 倒 has all its readings, so its share is 1.
    assert_eq!(ld.texts("2u,2lej2u")[0], "跌倒谷底");
    // The rows of a host get the same shares.
    assert_eq!(host.search(VALLEY), ld.search(VALLEY));
    assert_eq!(first(host), both("跌到谷底", "之後又來到"));
    host.close();
    ld.close();
    // 許氏 has other keys for the same reading.
    let hsu = open(&database, "phonetic", Setup { keyboard: 4, ..SETUP }).unwrap();
    assert_eq!(hsu.texts("deeddwj")[0], "跌到");
    hsu.close();
}

/// The spoken tone of 一 has no deduction, see spoken.rs. 智慧選字 has the same test.
#[test]
fn a_spoken_tone_is_as_good_as_the_usual_one() {
    use crate::spoken::tests::{LISTS, ROWS, TEXTS};
    let (_folder, database) = common_file();
    let db = open_file(&database);
    sql(&db, "DELETE FROM phonetic").unwrap();
    for (code, words) in LISTS.into_iter().chain(ORDER) {
        for word in words.chars() {
            add(&db, "phonetic", code, &word.to_string(), 0, 1);
        }
    }
    for (context, word, score) in ROWS {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore) VALUES('{context}','{word}',{score},0)")).unwrap();
    }
    let ld = open(&database, "phonetic", SETUP).unwrap();
    for (keys, expected) in TEXTS {
        // The first tone is a Space.
        let keys: String = keys.split(' ').map(|key| if key.ends_with(['3', '4', '6', '7']) { key.into() } else { format!("{key} ") }).collect();
        assert_eq!(ld.texts(&keys)[0], expected, "{keys}");
    }
    // 許氏 has other keys for the same reading.
    let hsu = open(&database, "phonetic", Setup { keyboard: 4, ..SETUP }).unwrap();
    assert_eq!(hsu.texts("dgsejnemd")[0], "的一年");
    hsu.close();
    ld.close();
}

/// The version and the scores of the table do not decide. A wrong mark or a damaged score changes no first result here, and no result
/// goes away.
#[test]
fn only_the_order_of_the_table_gives_the_shares() {
    let (_folder, database) = readings_file();
    let db = open_file(&database);
    let ld = open(&database, "phonetic", SETUP).unwrap();
    let versions = ["lime-core-phonetic-8def8e1914d63d71", "lime-core-phonetic-3-8def8e1914d63d71-lime", "2015", ""];
    // An own table with a mark of the supplier: 的 comes before 地 and 說 before 月, as in the order of the frequency.
    add_order(&db);
    sql(&db, "UPDATE phonetic SET _id=-1 WHERE code='2u4' AND word='的'").unwrap();
    sql(&db, "UPDATE phonetic SET _id=-2 WHERE code='m,4' AND word='說'").unwrap();
    let all = known(ld);
    assert!(all.iter().all(|list| !list.is_empty()));
    for version in versions {
        set_version(&db, version);
        assert_eq!(first(ld), both("跌倒谷底", "之後有來到"), "{version}");
        assert_eq!(known(ld), all, "{version}");
    }
    // The table of the update of LIME 6 has the order of DIME in `_id`, and the scores of the model in `basescore`.
    for number in [-1, -2] {
        sql(&db, &format!("UPDATE phonetic SET _id=(SELECT max(_id)+1 FROM phonetic) WHERE _id={number}")).unwrap();
    }
    for version in versions {
        set_version(&db, version);
        for score in ["(SELECT 1000+100*basescore FROM ngram WHERE context='' AND ngram.word=phonetic.word)", "NULL", "''", "'x'", "0", "-7", "1e300"] {
            sql(&db, &format!("UPDATE phonetic SET basescore={score}")).unwrap();
            assert_eq!(first(ld), both("跌到谷底", "之後又來到"), "{version} {score}");
            assert_eq!(known(ld), all, "{version} {score}");
        }
    }
    // Rows without a code or a word, and a code that is too long
    sql(&db, "INSERT INTO phonetic(code,word) VALUES(NULL,'到'),('2l4',NULL),(NULL,NULL),('','有'),('2l42l42l4','倒'),('2l4',''),(X'ff','有')").unwrap();
    assert_eq!(first(ld), both("跌到谷底", "之後又來到"));
    assert_eq!(known(ld), all);
    // An error during the read of the shares takes no result away.
    sql(&db, "ALTER TABLE phonetic RENAME COLUMN _id TO number").unwrap();
    let mut desk = Desk::new(&[("2u,6", "跌"), ("2l4", "到"), ("2l4", "倒"), ("ej3", "谷"), ("2u3", "底")]);
    let host = desk.open(&database, true);
    assert_eq!(host.texts(VALLEY)[0], "跌倒谷底");
    host.close();
    ld.close();
}

/// An open session and a new one see each change of the table that has an effect on a share. Some of these changes keep the number of
/// the rows and the last `_id`, and no program calls lime_ld_table_changed.
#[test]
fn a_session_sees_each_change_of_the_readings() {
    let changes = [
        // 倒 loses its other reading, so it has no deduction.
        ("DELETE FROM phonetic WHERE code='2l3'", "跌倒谷底"),
        ("UPDATE phonetic SET word='島' WHERE code='2l3'", "跌倒谷底"),
        ("UPDATE phonetic SET code='2l6' WHERE code='2l3'", "跌到谷底"),
        ("UPDATE phonetic SET word=CASE word WHEN '到' THEN '倒' WHEN '倒' THEN '到' ELSE word END WHERE code='2l4'", "跌倒谷底"),
        // The row gets the first number.
        ("UPDATE phonetic SET _id=-5 WHERE code='2l4' AND word='倒'", "跌倒谷底"),
    ];
    for (change, valley) in changes {
        let (_folder, database) = readings_file();
        let db = open_file(&database);
        add_order(&db);
        let ld = open(&database, "phonetic", SETUP).unwrap();
        assert_eq!(first(ld).0, "跌到谷底");
        sql(&db, change).unwrap();
        assert_eq!(first(ld).0, valley, "{change}");
        let new = open(&database, "phonetic", SETUP).unwrap();
        assert_eq!(new.search(VALLEY), ld.search(VALLEY), "{change}");
        new.close();
        ld.close();
    }
}

/// The learning is in the same file. It does not change the shares, so a session keeps them.
#[test]
fn one_edit_of_the_user_keeps_the_shares() {
    let (_folder, database) = readings_file();
    let db = open_file(&database);
    add_order(&db);
    let ld = open(&database, "phonetic", SETUP).unwrap();
    let right = both("跌到谷底", "之後又來到");
    assert_eq!(first(ld), right);
    // The user deletes 地 and adds it again, so it is after 的. This is one wrong pair of the ten in this table.
    let again = |code: &str, word: &str| {
        sql(&db, &format!("DELETE FROM phonetic WHERE code='{code}' AND word='{word}'")).unwrap();
        add(&db, "phonetic", code, word, 0, 1);
    };
    again("2u4", "地");
    assert_eq!(first(ld), right);
    // With a second wrong pair, the order can have another meaning.
    again("m,4", "月");
    assert_eq!(first(ld), both("跌倒谷底", "之後有來到"));
    ld.close();
}

#[test]
fn an_equal_row_counts_one_time() {
    let (_folder, database) = readings_file();
    let db = open_file(&database);
    add_order(&db);
    let inputs = [VALLEY, AGAIN, "2u,2lej2u", "2u,62l4", "2u,2l", "5c.u.", "2l4", "2l", "u.4"];
    for keyboard in [0, 4] {
        let ld = open(&database, "phonetic", Setup { keyboard, ..SETUP }).unwrap();
        let lists: Vec<_> = inputs.iter().map(|keys| ld.search(keys).unwrap()).collect();
        ld.close();
        sql(&db, "INSERT INTO phonetic(code,code3r,word,score,basescore) SELECT code,code3r,word,score,basescore FROM phonetic ORDER BY _id").unwrap();
        let ld = open(&database, "phonetic", Setup { keyboard, ..SETUP }).unwrap();
        for (keys, list) in inputs.iter().zip(&lists) {
            assert_eq!(ld.search(keys).unwrap(), *list, "{keyboard} {keys}");
        }
        ld.close();
        sql(&db, "DELETE FROM phonetic WHERE _id>(SELECT max(_id)/2 FROM phonetic)").unwrap();
    }
}

#[test]
fn a_selection_of_the_user_has_no_deduction_for_the_reading() {
    let (_folder, database) = readings_file();
    let db = open_file(&database);
    add_order(&db);
    let ld = open(&database, "phonetic", SETUP).unwrap();
    assert_eq!((&ld.texts(VALLEY)[0][..], &ld.texts(AGAIN)[0][..]), ("跌到谷底", "之後又來到"));
    sql(&db, "UPDATE ngram SET userscore=1 WHERE context='' AND word='跌倒' OR context='之後' AND word='有'").unwrap();
    assert_eq!((&ld.texts(VALLEY)[0][..], &ld.texts(AGAIN)[0][..]), ("跌倒谷底", "之後有來到"));
    ld.close();
}

/// 許氏 and 倚天 26 keys: the rows of all readings are one list in the order of the table.
#[test]
fn a_keyboard_with_two_meanings_reads_the_table_itself() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (keyboard, keys, one_key) in [(4, "nefhwf", "nef"), (5, "nejhzj", "nej")] {
        let mut desk = Desk::new(ROWS);
        let mut options = desk.options(&database, true);
        options.keyboard = keyboard;
        let old = open_session(&options).unwrap();
        let new = open(&database, "phonetic", Setup { keyboard, quick: 1, sort: 0, near: 0 }).unwrap();
        for keys in [keys, one_key, "n", "ne", "zzz"] {
            assert_eq!(new.search(keys), old.search(keys), "{keyboard} {keys}");
        }
        assert_eq!((&new.texts(keys)[0][..], &new.code(keys, "你好")[..]), ("你好", "su3cl3"));
        let mut state = 9;
        assert_eq!((unsafe { lime_ld_quick(new.0, &mut state) }, state), (OK, 0), "no 快拼");
        old.close();
        new.close();
        // The word that the user selected comes first.
        select(&db, "phonetic", "su3", "妳", 5);
        let ld = open(&database, "phonetic", Setup { keyboard, ..SETUP }).unwrap();
        assert_eq!(ld.texts(one_key)[0], "妳");
        ld.close();
        sql(&db, "DELETE FROM ngram WHERE context='@#phonetic/su3'").unwrap();
    }
    assert!(open(&database, "cj", Setup { keyboard: 4, ..SETUP }).is_err());
}

#[test]
fn a_short_list_is_the_start_of_the_complete_one() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("ab", "明"), ("ab", "朋"), ("abc", "日"), ("abd", "月"), ("a", "木")] {
        add(&db, "cj", code, word, 0, 0);
    }
    for (name, keys, quick) in [("phonetic", "su3cl3", 0), ("phonetic", "su", 1), ("cj", "ab", 0)] {
        let ld = open(&database, name, Setup { quick, ..SETUP }).unwrap();
        let limit = |most| unsafe { lime_ld_limit(ld.0, most) };
        let all = ld.search(keys).unwrap();
        assert!(all.len() > 2, "{name} {keys}");
        // A larger number for the same keys gives the rest.
        for most in [1, 2, all.len(), all.len() + 1] {
            assert_eq!(limit(most as i32), OK);
            assert_eq!(ld.search(keys).unwrap(), all[..most.min(all.len())], "{name} {keys} {most}");
        }
        assert_eq!(limit(-1).code, Code::Argument as i32);
        assert_eq!((limit(0), ld.search(keys).unwrap()), (OK, all));
        ld.close();
    }
}

/// The user updates from LIME 6 and types at once. The same session has the phrases as soon as the model is complete.
#[test]
fn the_rows_are_there_before_the_model() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for step in ["ALTER TABLE ngram RENAME TO later", "DROP TABLE metadata"] {
        sql(&db, step).unwrap();
    }
    let ld = open(&database, "phonetic", Setup { quick: 1, ..SETUP }).unwrap();
    let from_model = |ld: Handle| ld.search("su3cl3").unwrap().iter().filter(|one| one.source & 2 != 0).count();
    assert_eq!((&ld.texts("su3")[0][..], from_model(ld)), ("你", 0));
    // No joined phrase, because nothing tells which characters fit together.
    let built = |keys: &str| ld.search(keys).unwrap().iter().filter(|one| one.source & 8 != 0).count();
    assert_eq!((&ld.texts("su3cl3")[0][..], built("su3cl3"), built("56j4"), &ld.texts("56j4")[0][..]), ("你", 0, 0, "植物"));
    sql(&db, "ALTER TABLE later RENAME TO ngram").unwrap();
    sql(&db, "CREATE TABLE metadata(key TEXT PRIMARY KEY,value TEXT)").unwrap();
    sql(&db, "INSERT INTO metadata VALUES('ngram_schema','3'),('ngram_data','0')").unwrap();
    assert_eq!((&ld.texts("su3")[0][..], from_model(ld)), ("你", 0), "the first start still works");
    sql(&db, "UPDATE metadata SET value='1' WHERE key='ngram_data'").unwrap();
    assert!(from_model(ld) > 0);
    sql(&db, "INSERT INTO ngram(context,word,basescore) VALUES('你','天',-4)").unwrap();
    assert_eq!(ld.texts("su3cl3")[0], "你好");
    assert!(built("su3wu0") > 0);
    ld.close();
}

/// 12345 must not become 七山十戶 (issue 235 of LIME). LIME gives the typed keys if the phrase from parts is weak.
#[test]
fn a_phrase_with_an_unknown_step_is_not_made() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    // A phrase from parts uses only the rows with one character.
    for (code, word) in ["a七", "b山", "c使", "i用", "j者", "d都", "e很", "k好", "f天", "l氣", "g，", "h𠀀"].map(|row| row.split_at(1)) {
        add(&db, "custom", code, word, 0, 0);
    }
    for word in ["七", "山", "都", "𠀀", "，", "使用者", "很好", "天氣"] {
        sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,basescore) VALUES('','{word}',-4)")).unwrap();
    }
    // Only the pair of the words makes a step. A pair of characters and a word at the boundary do not (issue 41).
    sql(&db, "INSERT INTO ngram(context,word,basescore) VALUES('者','都',-2),('~氣','很',-3),('','都七',-6)").unwrap();
    let ld = open(&database, "custom", Setup { keyboard: 3, near: 0, ..SETUP }).unwrap();
    let flag = |keys: &str, text: &str| {
        let list = ld.search(keys).unwrap();
        list.iter().find(|one| one.text == text).map(|one| (one.source & 8 != 0, one.flags & 16 != 0))
    };
    for (keys, text) in [("cijd", "使用者都"), ("flek", "天氣很好"), ("cijda", "使用者都七")] {
        assert_eq!(flag(keys, text), None, "{text}");
    }
    sql(&db, "INSERT INTO ngram(context,word,basescore) VALUES('使用者','都',-2),('天氣','很好',-3),('都','七',-6)").unwrap();
    for (keys, text, loose) in [
        ("ab", "七山", true), ("cijd", "使用者都", false), ("flek", "天氣很好", false), ("cijda", "使用者都七", false),
        ("cijdab", "使用者都七山", true),
        ("dg", "都，", false), ("abg", "七山，", true), ("ha", "𠀀七", true),
    ] {
        assert_eq!(flag(keys, text), (!loose).then_some((true, false)), "{text}");
    }
    assert!(ld.search("c").unwrap().iter().all(|one| one.flags & 16 == 0));
    // The user knows a step too.
    sql(&db, "INSERT INTO ngram(context,word,userscore) VALUES('七','山',1)").unwrap();
    assert_eq!(flag("ab", "七山"), Some((true, false)));
    ld.close();
}

/// 行列10 must not join 乙○風: ○ is a sign and no punctuation, so each step to and from it must be known (issue 21).
#[test]
fn only_punctuation_needs_no_known_step() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in ["a乙", "b○", "c風", "d，", "eA"].map(|row| row.split_at(1)) {
        add(&db, "custom", code, word, 0, 0);
    }
    for word in ["乙", "○", "風", "，", "A"] {
        sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,basescore) VALUES('','{word}',-4)")).unwrap();
    }
    let ld = open(&database, "custom", Setup { keyboard: 3, near: 0, ..SETUP }).unwrap();
    // The flags "built" and "loose" of a text, or none if the list does not have it
    let flag = |keys: &str, text: &str| {
        let list = ld.search(keys).unwrap();
        list.iter().find(|one| one.text == text).map(|one| (one.source & 8 != 0, one.flags & 16 != 0))
    };
    for (keys, text) in [("abc", "乙○風"), ("ab", "乙○"), ("bc", "○風"), ("ae", "乙A"), ("ec", "A風")] {
        assert_eq!(flag(keys, text), None, "{text}");
    }
    assert_eq!(flag("adc", "乙，風"), Some((true, false)));
    // One known step is not enough.
    sql(&db, "INSERT INTO ngram(context,word,basescore) VALUES('乙','○',-2)").unwrap();
    assert_eq!((flag("ab", "乙○"), flag("abc", "乙○風")), (Some((true, false)), None));
    // A learned text stays. It is a phrase then, and no text from parts.
    sql(&db, "INSERT INTO ngram(context,word,userscore) VALUES('','乙○風',1)").unwrap();
    assert_eq!(flag("abc", "乙○風"), Some((false, false)));
    ld.close();
}

/// The apps write the typed keys for a built text with the flag "loose". A text of single characters that only signs join must have
/// it if the keys are digits, so that it does not replace a number (issue 21).
#[test]
fn signs_alone_do_not_replace_typed_digits() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in ["2乙", "0，", "6風", "7景", "a乙", "b，", "c風"].map(|row| row.split_at(1)) {
        add(&db, "custom", code, word, 0, 0);
    }
    for word in ["乙", "，", "風", "景"] {
        sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,basescore) VALUES('','{word}',-4)")).unwrap();
    }
    sql(&db, "INSERT INTO ngram(context,word,basescore) VALUES('風','景',-2)").unwrap();
    let ld = open(&database, "custom", Setup { keyboard: 3, near: 0, ..SETUP }).unwrap();
    let flag = |keys: &str, text: &str| {
        let list = ld.search(keys).unwrap();
        list.iter().find(|one| one.text == text).map(|one| (one.source & 8 != 0, one.flags & 16 != 0))
    };
    for (keys, text, loose) in
        [("206", "乙，風", true), ("20", "乙，", true), ("06", "，風", true), ("2067", "乙，風景", false), ("abc", "乙，風", false)]
    {
        assert_eq!(flag(keys, text), Some((true, loose)), "{keys} {text}");
    }
    ld.close();
}

#[test]
fn a_wrong_name_is_an_error_and_a_table_without_rows_is_none() {
    let (_folder, database) = common_file();
    let argument = Err(FileResult { code: Code::Argument as i32, sqlite: 0 });
    for name in ["", "ngram", "related", "keyboard", "Phonetic", "cj]", "cj;", "imtable11"] {
        assert_eq!(open(&database, name, SETUP).map(|_| ()), argument, "{name}");
    }
    assert_eq!(open(&database, "cj", Setup { keyboard: 9, ..SETUP }).map(|_| ()), argument);
    // LIME has no table array40. The table wb has no rows.
    for name in ["array40", "wb"] {
        let ld = open(&database, name, SETUP).unwrap();
        assert_eq!(ld.search("ab"), Ok(vec![]));
        ld.close();
    }
    let result = open(&format!("{database}.none"), "cj", SETUP).map(|_| ());
    assert_eq!(result, Err(FileResult { code: Code::Sqlite as i32, sqlite: 14 }));
}

#[test]
fn a_change_of_the_table_needs_no_call() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    let ld = open(&database, "cj", SETUP).unwrap();
    assert_eq!(ld.search("abcdef"), Ok(vec![]));
    // The first rows arrive, and their code is longer than each code before.
    add(&db, "cj", "abcdef", "甲", 0, 2);
    add(&db, "cj", "abcdef", "乙", 0, 1);
    assert_eq!(ld.texts("abcdef"), ["甲", "乙"]);
    // The user selects a row.
    select(&db, "cj", "abcdef", "乙", 1);
    let found = ld.search("abcdef").unwrap();
    assert_eq!((&found[0].text[..], found[0].flags), ("乙", 1));
    // A row in place of another one has the same number of rows and the same last `_id`.
    sql(&db, "UPDATE cj SET code='abcdefgh' WHERE word='乙'").unwrap();
    select(&db, "cj", "abcdefgh", "乙", 1);
    assert_eq!(ld.changed(), OK);
    assert_eq!(ld.texts("abcdefgh"), ["乙", "甲"]);
    sql(&db, "DROP TABLE cj").unwrap();
    assert_eq!(ld.search("abcdef"), Ok(vec![]));
    ld.close();
}

/// A pick that was not the first result: the next list of the open session has it first. The code is the one of the row. A user who
/// types no tone gets a result with the typed keys as its code, and a place for these keys has no effect.
#[test]
fn a_pick_moves_its_row_up_in_the_next_list() {
    use crate::learn_ffi::tests::learn_place;
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for word in ["明", "盟"] {
        add(&db, "cj", "ab", word, 0, 0);
    }
    let first = |ld: &Handle, keys: &str| ld.search(keys).unwrap()[0].text.clone();
    let ld = open(&database, "cj", SETUP).unwrap();
    assert_eq!(first(&ld, "ab"), "明");
    learn_place(&database, "cj", "ab", "盟");
    assert_eq!(first(&ld, "ab"), "盟");
    ld.close();
    let ld = open(&database, "phonetic", SETUP).unwrap();
    assert_eq!((first(&ld, "su"), first(&ld, "su3")), ("你".into(), "你".into()));
    learn_place(&database, "phonetic", "su", "妳");
    assert_eq!((first(&ld, "su"), first(&ld, "su3")), ("你".into(), "你".into()));
    learn_place(&database, "phonetic", "su3", "妳");
    assert_eq!((first(&ld, "su"), first(&ld, "su3")), ("妳".into(), "妳".into()));
    ld.close();
}

#[test]
fn a_table_that_an_upgrade_fills_waits() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    add(&db, "cj", "ab", "明", 0, 0);
    sql(&db, "INSERT INTO metadata(key,value) VALUES('unfinished_tables','cj')").unwrap();
    let ld = open(&database, "cj", SETUP).unwrap();
    assert_eq!(ld.search("ab"), Ok(vec![]));
    sql(&db, "DELETE FROM metadata WHERE key='unfinished_tables'").unwrap();
    assert_eq!(ld.texts("ab"), ["明"]);
    ld.close();
}

/// The lists of a phone have the words of LIME 6. A desktop shows such a row, see the tests of `reader`.
#[test]
fn a_word_of_only_spaces_stays_out() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (word, base) in [("  ", 9), (" ", 8), ("　", 7), ("月", 6)] {
        add(&db, "array", "ab", word, 0, base);
    }
    let ld = open(&database, "array", SETUP).unwrap();
    assert_eq!(ld.texts("ab"), ["　", "月"]);
    ld.close();
}

#[test]
fn a_writer_can_work_between_two_searches() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    let ld = open(&database, "phonetic", SETUP).unwrap();
    let before = ld.texts("su3");
    sql(&db, "BEGIN EXCLUSIVE").unwrap();
    assert_eq!(ld.search("su3cl3").unwrap_err().code, Code::DatabaseBusy as i32);
    sql(&db, "COMMIT").unwrap();
    assert_eq!(ld.texts("su3"), before);
    assert_eq!(ld.texts("su3cl3")[0], "你好");
    ld.close();
}

#[test]
fn the_longer_codes_have_each_word_one_time() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word, score, base) in [("a", "一", 0, 9), ("ab", "不", 0, 5), ("abc", "大", 0, 7), ("ac", "不", 2, 0), ("b", "到", 9, 9)] {
        add(&db, "array", code, word, score, base);
    }
    let texts = |sort, limit| {
        let mut table = Tables::open(&database, "array", sort, true).unwrap().unwrap();
        let rows = table.longer(&[u16::from(b'a')], limit).unwrap();
        rows.iter().map(|row| String::from_utf16(&row.row.word).unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(texts(true, 9), ["不", "大"]);
    assert_eq!(texts(false, 9), ["不", "大"]);
    assert_eq!(texts(true, 1), ["不"]);
    assert!(texts(true, 0).is_empty());
}

/// The keyboard can have the key `>`. The pairs with `@>` in the file give no result to an input and change none.
#[test]
fn a_pair_with_a_reserved_sign_changes_no_result() {
    let mut results = Vec::new();
    for pairs in [false, true] {
        let (_folder, database) = common_file();
        let db = open_file(&database);
        for (code, word) in [(">", "。"), (">", "之"), (">3", "知"), ("@", "@"), ("@>", "@>")] {
            add(&db, "phonetic", code, word, 0, 0);
        }
        sql(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','之',-2.0,0,NULL),('','你之',-4.0,0,NULL),('天','氣',-0.5,2,NULL),('@>','之',NULL,2,NULL)").unwrap();
        if pairs {
            sql(&db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('天','@>@',NULL,9,NULL),('天','@>@home',NULL,9,NULL),('天','@>-之',NULL,9,NULL),('@>天','@>@',NULL,9,NULL),
                ('@>^^','你',NULL,9,NULL),('@>@','天',NULL,9,NULL),('@>@>','之',NULL,9,NULL),('@>+你','好',NULL,9,NULL),('你','@>~之',NULL,9,NULL)").unwrap();
        }
        let ld = open(&database, "phonetic", SETUP).unwrap();
        for before in ["", "天", "@", "@>", "^^"] {
            let mut revision = 0;
            assert_eq!(unsafe { lime_ld_before(ld.0, Utf8::view(before), &mut revision) }, OK);
            for keys in [">", "su3>", "su3cl3>3", "wu0fu4", ">wu0", "wu0>", "su3@", "@>su3", ">>", "su"] {
                results.push((pairs, before, keys, ld.search(keys).unwrap()));
            }
        }
        ld.close();
    }
    let (without, with) = results.split_at(results.len() / 2);
    for (one, other) in without.iter().zip(with) {
        assert_eq!((one.1, one.2, &one.3), (other.1, other.2, &other.3));
    }
    assert!(without.iter().any(|one| one.3.iter().any(|one| one.text == "你之")));
}
