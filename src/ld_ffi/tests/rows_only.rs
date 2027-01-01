//! `lime_ld_rows_only`: the list has only rows of the table.
use super::table::{SETUP, Setup, add, common_file, open, select};
use super::*;
use crate::ld_ffi::lime_ld_rows_only;

fn only(ld: Handle, value: i32) -> Handle {
    assert_eq!(unsafe { lime_ld_rows_only(ld.0, value) }, OK);
    ld
}

fn pairs(ld: Handle, keys: &str) -> Vec<(String, i32)> {
    ld.search(keys).unwrap().into_iter().map(|one| (one.text, one.keys)).collect()
}

fn list(rows: &[(&str, i32)]) -> Vec<(String, i32)> {
    rows.iter().map(|&(text, keys)| (text.into(), keys)).collect()
}

const CJ: [(&str, &str); 8] =
    [("amyo", "是"), ("a", "日"), ("a", "曰"), ("am", "旦"), ("o", "人"), ("amyoa", "長"), ("amyob", "更長"), ("b", "月")];

/// A `cj` table, and learned data that would add or move rows: a phrase of the model, a learned phrase, an added one, and a
/// hidden word.
fn cj_file() -> (Fixture, String) {
    let (folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in CJ {
        add(&db, "cj", code, word, 0, 0);
    }
    for (word, base) in [("是", -2.0), ("人", -2.1), ("是人", -2.5), ("日", -3.0), ("月", -3.0)] {
        sql(&db, &format!("INSERT OR REPLACE INTO ngram VALUES('','{word}',{base},0,NULL)")).unwrap();
    }
    sql(&db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('','日月',9,NULL),('是','人',9,NULL),('','是日',0,1)").unwrap();
    sql(&db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('','曰',-1,NULL)").unwrap();
    (folder, database)
}

#[test]
fn the_rows_for_the_first_keys_stay_and_the_other_keys_stay_typed() {
    let (_folder, database) = cj_file();
    let front = list(&[("是", 4), ("旦", 2), ("日", 1), ("曰", 1)]);
    for near in [0, 1] {
        let ld = only(open(&database, "cj", Setup { sort: 0, near, keyboard: 3, ..SETUP }).unwrap(), 1);
        assert_eq!(pairs(ld, "amyoo"), front, "near {near}");
        assert!(ld.search("amyoo").unwrap().iter().all(|one| one.source == crate::ld::TABLE && one.flags == 0));
        let found = ld.search("amyo").unwrap();
        let expected: &[(&str, i32)] = if near == 0 {
            &[("是", 4), ("旦", 2), ("日", 1), ("曰", 1)]
        } else {
            &[("是", 4), ("長", 4), ("更長", 4), ("旦", 2), ("日", 1), ("曰", 1)]
        };
        assert_eq!(found.iter().map(|one| (one.text.clone(), one.keys)).collect::<Vec<_>>(), list(expected));
        assert_eq!(pairs(ld, "zzz"), []);
        assert_eq!(pairs(ld, ""), []);
        ld.close();
    }
}

#[test]
fn the_switch_applies_to_the_next_search_and_0_gives_the_same_list_as_before() {
    let (_folder, database) = cj_file();
    let ld = open(&database, "cj", Setup { keyboard: 3, quick: 1, ..SETUP }).unwrap();
    let inputs = ["a", "am", "amyo", "amyoo", "ab", "amyooam"];
    let before: Vec<_> = inputs.map(|keys| ld.search(keys).unwrap()).into();
    only(ld, 1);
    for keys in inputs {
        assert!(ld.search(keys).unwrap().iter().all(|one| one.source == crate::ld::TABLE), "{keys}");
    }
    only(ld, 0);
    assert_eq!(inputs.map(|keys| ld.search(keys).unwrap()).to_vec(), before);
    assert_ne!(only(ld, 1).search("amyooam").unwrap(), before[5]);
    ld.close();
    assert_ne!(unsafe { lime_ld_rows_only(std::ptr::null(), 1) }, OK);
}

/// The picks that the host saves move a row only with a sorted list.
#[test]
fn a_pick_counts_only_with_a_sorted_list() {
    let (_folder, database) = cj_file();
    select(&open_file(&database), "cj", "a", "曰", 3);
    for (sort, expected) in [(0, ["日", "曰"]), (1, ["曰", "日"])] {
        let ld = only(open(&database, "cj", Setup { sort, near: 0, keyboard: 3, ..SETUP }).unwrap(), 1);
        assert_eq!(ld.texts("a"), expected);
        ld.close();
    }
}

#[test]
fn a_phonetic_row_with_another_tone_is_not_there() {
    let (_folder, database) = common_file();
    let db = open_file(&database);
    for (code, word) in [("su3cl3", "擬郝"), ("sucl", "你好")] {
        add(&db, "phonetic", code, word, 0, 0);
    }
    let ld = only(open(&database, "phonetic", Setup { sort: 0, ..SETUP }).unwrap(), 1);
    assert_eq!(pairs(ld, "su3"), list(&[("你", 3), ("妳", 3)]));
    assert_eq!(pairs(ld, "su"), list(&[("你", 2), ("妳", 2), ("尼", 2)]));
    assert_eq!(pairs(ld, "wu0 "), list(&[("天", 4)]));
    assert_eq!(pairs(ld, "su3c"), list(&[("你", 3), ("妳", 3)]));
    assert_eq!(pairs(ld, "sucl")[..2], list(&[("擬郝", 4), ("你好", 4)]));
    // A phrase with the tones of its code is a row of the typed code.
    assert_eq!(pairs(ld, "su3cl3"), list(&[("擬郝", 6), ("你", 3), ("妳", 3)]));
    assert_eq!(pairs(ld, "su3cl4"), list(&[("你", 3), ("妳", 3)]));
    ld.close();
    // The same with the keyboard 許氏
    let ld = only(open(&database, "phonetic", Setup { sort: 0, keyboard: 4, ..SETUP }).unwrap(), 1);
    assert_eq!(pairs(ld, "nefhwf")[0], ("擬郝".to_string(), 6));
    assert_eq!(pairs(ld, "nehw")[..2], list(&[("擬郝", 4), ("你好", 4)]));
    ld.close();
}

/// A session of `lime_ld_open` works too.
#[test]
fn a_session_with_the_rows_of_the_host_has_the_same_switch() {
    let (_folder, database) = files();
    let mut desk = Desk::new(ROWS);
    let ld = only(desk.open(&database, true), 1);
    assert_eq!(pairs(ld, "su3cl3"), list(&[("你", 3), ("妳", 3)]));
    assert_eq!(pairs(ld, "56j4"), list(&[("植", 2), ("職", 2)]));
    ld.close();
}

/// Each code of the supplied tables, with older learned data. LIME_ROWS_ONLY_TABLES has `file|table|name` entries with `;`.
#[test]
#[ignore = "needs LIME_ROWS_ONLY_TABLES"]
fn the_supplied_tables_give_their_rows_in_their_order() {
    let tables = std::env::var("LIME_ROWS_ONLY_TABLES").unwrap();
    assert!(!tables.is_empty(), "no table");
    for entry in tables.split(';').filter(|one| !one.is_empty()) {
        let [file, source, name] = entry.split('|').collect::<Vec<_>>()[..] else { panic!("{entry}") };
        let started = std::time::Instant::now();
        let (_folder, database) = common_file();
        let db = open_file(&database);
        sql(&db, "DELETE FROM phonetic").unwrap();
        sql(&db, &format!("ATTACH '{file}' AS supplied")).unwrap();
        sql(&db, &format!("INSERT INTO main.[{name}](_id,code,code3r,word,score,basescore) SELECT _id,code,code3r,word,0,basescore FROM supplied.[{source}]")).unwrap();
        sql(&db, &format!("CREATE INDEX IF NOT EXISTS rows_code ON [{name}](code)")).unwrap();
        sql(&db, &format!("CREATE INDEX IF NOT EXISTS rows_code3r ON [{name}](code3r)")).unwrap();
        // Older learned data: uses of texts, and uses of rows
        sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,userscore) SELECT '',word,5 FROM supplied.[{source}] WHERE _id%37=0 AND word IS NOT NULL")).unwrap();
        sql(&db, &format!("INSERT OR IGNORE INTO ngram(context,word,userscore) SELECT '@#{name}/'||code,word,7 FROM supplied.[{source}] WHERE _id%11=0 AND code IS NOT NULL AND word IS NOT NULL")).unwrap();
        let mut rows = Vec::new();
        let mut db = db;
        let statement = std::ffi::CString::new(format!("SELECT coalesce(code,''),coalesce(code3r,''),coalesce(word,'') FROM main.[{name}] ORDER BY _id")).unwrap();
        let mut stmt = db.query(&statement, &[]).unwrap();
        while stmt.next().unwrap() {
            let [code, bare, word] = [0, 1, 2].map(|column| String::from_utf16_lossy(&stmt.text(column).unwrap()));
            if !word.trim_matches(' ').is_empty() {
                rows.push((code, bare, word));
            }
        }
        drop(stmt);
        drop(db);

        let phonetic = name == "phonetic";
        let mut by_code: std::collections::HashMap<&str, Vec<&str>> = Default::default();
        for (code, bare, word) in &rows {
            let key = if phonetic { bare } else { code };
            by_code.entry(key).or_default().push(word);
        }
        // Keys that a keyboard passes on without a change
        let typable = |code: &&str| !code.is_empty() && code.len() <= 20 && code.bytes().all(|key| key.is_ascii_graphic() && !key.is_ascii_uppercase());
        let mut codes: Vec<&str> = by_code.keys().copied().filter(typable).collect();
        codes.sort_unstable();
        assert!(!codes.is_empty(), "{name}");
        let expected = |keys: &str| {
            let mut seen = std::collections::HashSet::new();
            let mut list = Vec::new();
            for end in (1..=keys.len()).rev() {
                for word in by_code.get(&keys[..end]).into_iter().flatten() {
                    if seen.insert(*word) {
                        list.push((word.to_string(), end as i32));
                    }
                }
            }
            list
        };

        let before = std::fs::read(&database).unwrap();
        let setup = || Setup { sort: 0, near: 0, keyboard: if phonetic { 0 } else { 3 }, ..SETUP };
        let mut ld = only(open(&database, name, setup()).unwrap(), 1);
        for &keys in &codes {
            let mut found = pairs(ld, keys);
            let mut wanted = expected(keys);
            // A start of phonetic keys has its own rules for tones, so only the rows of all keys count here.
            if phonetic {
                found.retain(|one| one.1 as usize == keys.len());
                wanted.retain(|one| one.1 as usize == keys.len());
            }
            assert_eq!(found, wanted, "{name} {keys}");
        }
        let mut toned = 0;
        if phonetic {
            let mut own: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
            for (code, _, word) in &rows {
                if code.contains(['3', '4', '6']) && typable(&code.as_str()) {
                    let list = own.entry(code).or_default();
                    if !list.contains(&word.as_str()) {
                        list.push(word);
                    }
                }
            }
            for (code, words) in &own {
                // The neutral tone has its own rules. Two tones after each other replace one another.
                if code.contains('7') || code.as_bytes().windows(2).any(|two| two.iter().all(|key| b"346".contains(key))) {
                    continue;
                }
                let found: Vec<String> = pairs(ld, code).into_iter().filter(|one| one.1 as usize == code.len()).map(|one| one.0).collect();
                assert_eq!(found, *words, "{name} {code}");
                toned += 1;
            }
        }
        // Many picks, and a new session
        let mut picked = 0;
        for &keys in codes.iter().step_by(codes.len() / 200 + 1) {
            let (mut revision, mut edit) = (0, Edit::default());
            assert_eq!(unsafe { lime_ld_key(ld.0, Utf8::view(keys), &mut revision) }, OK);
            let mut found: Option<Vec<One>> = None;
            assert_eq!(unsafe { lime_ld_results(ld.0, Some(visit), (&raw mut found).cast(), &mut revision) }, OK);
            let last = found.unwrap().len();
            if last > 0 {
                assert_eq!(unsafe { lime_ld_pick(ld.0, revision, last - 1, &mut edit) }, OK);
                assert_eq!(unsafe { lime_ld_confirm(ld.0, edit.action, 1, &mut revision) }, OK);
                picked += 1;
            }
            assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
        }
        ld.close();
        ld = only(open(&database, name, setup()).unwrap(), 1);
        for &keys in codes.iter().step_by(codes.len() / 500 + 1) {
            let mut found = pairs(ld, keys);
            found.retain(|one| one.1 as usize == keys.len());
            let mut wanted = expected(keys);
            wanted.retain(|one| one.1 as usize == keys.len());
            assert_eq!(found, wanted, "{name} {keys} again");
        }
        ld.close();
        assert!(before == std::fs::read(&database).unwrap(), "{name}: the database file changed");
        println!("{name} ({file}): {} rows, {} codes, {toned} toned codes, {picked} picks, {:?}", rows.len(), codes.len(), started.elapsed());
    }
}
