use super::*;
use crate::fixture::{Fixture, open};

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn texts(words: impl IntoIterator<Item = Vec<u16>>) -> Vec<String> {
    let mut texts: Vec<_> = words.into_iter().map(|word| String::from_utf16(&word).unwrap()).collect();
    texts.sort();
    texts
}

fn database(folder: &Fixture, rows: &str) -> Connection {
    let db = open(&folder.database("model.db"));
    db.execute(&std::ffi::CString::new(format!("INSERT INTO ngram VALUES{rows}")).unwrap(), &[]).unwrap();
    db
}

#[test]
fn a_reader_sees_no_row_of_a_removed_phrase_or_a_later_version() {
    let folder = Fixture::new();
    let mut db = database(
        &folder,
        "('','天一',-3.0,2,NULL),('','天二',-3.0,0,-1),('','天三',-3.0,0,-3),('','天四',NULL,0,-3),('','天五',NULL,1,-3),
        ('','天六',-3.0,5,-2),('','天七',-3.0,5,-4),('','天八',NULL,0,7),
        ('甲','一',-3.0,2,NULL),('甲','三',-3.0,0,-3),('甲','四',NULL,0,-3),('甲','六',-3.0,5,-2),('甲','七',-3.0,5,-4)",
    );
    let entry = |base, uses, order| Entry { base, uses, order };
    for (context, word, expected) in [
        ("", "天一", entry(-3.0, 2, 0)),
        ("", "天二", entry(-3.0, 0, -1)),
        ("", "天三", entry(-3.0, 0, 0)),
        ("", "天五", entry(-100.0, 1, 0)),
        ("", "天八", entry(-100.0, 0, 7)),
        ("甲", "一", entry(-3.0, 2, 0)),
        ("甲", "三", entry(-3.0, 0, 0)),
    ] {
        assert_eq!(exact(&mut db, &units(context), &units(word)), Ok(expected), "{context} {word}");
        let head = if context.is_empty() { "天" } else { "" };
        let rows = scan(&mut db, &units(context), &units(head)).unwrap();
        assert_eq!(rows.iter().find(|row| row.0 == units(word)).unwrap().1, expected, "{context} {word}");
    }
    // These rows give no information, so `exact` gives the values of a word without a row.
    for (context, word) in [("", "天四"), ("", "天六"), ("", "天七"), ("", "天九"), ("甲", "四"), ("甲", "六"), ("甲", "七")] {
        assert_eq!(exact(&mut db, &units(context), &units(word)), Ok(Entry::default()), "{context} {word}");
    }
    let words = |rows: Rows| texts(rows.into_iter().map(|row| row.0));
    assert_eq!(words(scan(&mut db, &[], &units("天")).unwrap()), ["天一", "天三", "天二", "天五", "天八", "天氣"]);
    assert_eq!(words(scan(&mut db, &units("甲"), &[]).unwrap()), ["一", "三"]);
}

#[test]
fn a_scan_gives_only_longer_words_with_the_same_start() {
    let folder = Fixture::new();
    let mut db = database(&folder, "('','天',-1.0,0,NULL),('','天𠀀好',-3.0,0,NULL),('','天\u{10fffd}',-3.0,0,NULL),('','夫人',-3.0,0,NULL)");
    let words = texts(scan(&mut db, &[], &units("天")).unwrap().into_iter().map(|row| row.0));
    assert_eq!(words, ["天氣", "天𠀀好", "天\u{10fffd}"]);
}

#[test]
fn the_marks_are_in_the_rows_with_keys() {
    let folder = Fixture::new();
    let mut db = database(
        &folder,
        "('@a b','加入',NULL,0,-1),('@#c/a #c/b','位置',NULL,0,3),('@a c','取代',NULL,1,-3),('@a d','刪除',NULL,0,-2),
        ('@a','刪',NULL,0,-2),('@b','𠀀',NULL,0,-2),('','詞典',NULL,0,-1),('','表格',NULL,0,5),('*#e/a #e/b','二碼',NULL,0,-1)",
    );
    assert_eq!(texts(added(&mut db, false).unwrap()), ["加入"]);
    assert_eq!(texts(added(&mut db, true).unwrap()), ["位置", "加入"]);
    assert_eq!(texts(blocked(&mut db).unwrap()), ["刪除"]);
}

#[test]
fn an_added_phrase_is_in_the_list_with_its_mark() {
    let row = |word: &str, uses, order| (units(word), Entry { base: -3.0, uses, order });
    let mut rows = vec![row("天氣", 2, 0), row("天空", 0, 4), row("天下", 0, 0)];
    let added: Words = ["天氣", "天空", "天天", "天", "地上"].map(units).into();
    include(&mut rows, &added, &units("天"));
    let new = (units("天天"), Entry { order: ADDED, ..Entry::default() });
    assert_eq!(rows, [row("天氣", 2, ADDED), row("天空", 0, 4), row("天下", 0, 0), new]);
}

#[cfg(all(feature = "backup", feature = "continuous"))]
#[test]
fn a_learned_word_has_uses_or_a_mark() {
    let folder = Fixture::new();
    let mut db = database(
        &folder,
        "('','使用',-3.0,2,NULL),('','標記',NULL,0,-1),('','無用',NULL,0,-3),('','刪除',-3.0,1,-2),('@a','鍵',NULL,2,NULL)",
    );
    assert_eq!(texts(learned(&mut db).unwrap().into_iter().map(|row| row.0)), ["使用", "標記"]);
}
