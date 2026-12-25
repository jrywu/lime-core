use super::*;
use crate::fixture::{Fixture, open};
use crate::sqlite::Connection;
use std::ptr::{null, null_mut};

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
const WRONG: FileResult = FileResult { code: ARGUMENT, sqlite: 0 };
const OTHER: FileResult = FileResult { code: Code::OtherSchema as i32, sqlite: 0 };
/// The number of the characters with a score above 0 in txt/artificial_model.sqlite, and the FNV-1a value of the lines
/// "<character><tab><score><LF>" in the order of the numbers of Unicode. tests/test_hanconvert_text.py calculates the same
/// values with the script for LIME 6. The tests of a host can use them too.
const ARTIFICIAL_MODEL: (usize, u64) = (40, 0xb3fd0f081d952073);

fn sql(db: &Connection, text: &str) {
    crate::common::run(db, text).unwrap();
}

/// The scores in the hands of a host
struct Opened(*mut Scores);

impl Opened {
    fn new(model: &str) -> Self {
        let mut scores = null_mut();
        assert_eq!((unsafe { lime_scores_open(Utf8::view(model), &mut scores) }, scores.is_null()), (OK, false));
        Self(scores)
    }

    /// The texts in the order of a wildcard search
    fn sorted<'a>(&self, texts: &[&'a str]) -> Vec<&'a str> {
        let views: Vec<_> = texts.iter().map(|text| Utf8::view(text)).collect();
        let mut order = vec![usize::MAX; texts.len()];
        assert_eq!(unsafe { lime_scores_order(self.0, views.as_ptr(), views.len(), order.as_mut_ptr()) }, OK);
        order.into_iter().map(|place| texts[place]).collect()
    }

    fn get(&self, character: &str) -> i32 {
        let mut score = -1;
        assert_eq!(unsafe { lime_scores_get(self.0, Utf8::view(character), &mut score) }, OK, "{character}");
        score
    }

    /// The scores above 0 of all characters of Unicode
    fn all(&self) -> Vec<(char, i32)> {
        let each = |character: char| (character, self.get(character.encode_utf8(&mut [0; 4])));
        ('\0'..=char::MAX).map(each).filter(|one| one.1 > 0).collect()
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        assert_eq!(unsafe { lime_scores_close(self.0) }, OK);
    }
}

/// An open that fails gives no scores.
fn refused(model: Utf8) -> FileResult {
    let mut scores = std::ptr::dangling_mut();
    let result = unsafe { lime_scores_open(model, &mut scores) };
    assert!(scores.is_null());
    result
}

fn model(folder: &Fixture, name: &str, words: &[(&str, f64)]) -> String {
    let path = folder.database(name);
    let db = open(&path);
    sql(&db, "DELETE FROM ngram");
    for (word, score) in words {
        sql(&db, &format!("INSERT INTO ngram(context,word,basescore) VALUES('','{word}',{score:?})"));
    }
    path
}

/// The same words and the same scores as in tests/test_hanconvert_text.py
#[test]
fn the_three_rules() {
    let folder = Fixture::new();
    let words = [("的", -1.0), ("發", -2.0), ("發展", -2.0), ("髒", -6.0), ("內臟", -3.0), ("學", -1.0), ("里", -4.0), ("嘩", -9.0)];
    let path = model(&folder, "model #1 %3f.db", &words);
    let db = open(&path);
    // A row with a context, a learned word without a score, a word outside the BMP, and a word with one character two times
    sql(&db, "INSERT INTO ngram(context,word,basescore) VALUES('的','國',-0.1),('@su3','你',-0.1),('','他',NULL),('','𠮷',-2),('','看看',-2)");
    let scores = Opened::new(&path);
    for (character, score) in [
        ("的", 310_665), ("發", 62_149), ("展", 31_084), ("嘩", 20), ("𠮷", 31_084), ("看", 62_149),
        ("髒", 23), ("臟", 3_126), ("脏", 13), ("学", 19), ("哗", 6), ("里", 331), ("裡", 10),
        ("这", 0), ("這", 0), ("一", 0), ("國", 0), ("你", 0), ("他", 0), ("a", 0), ("😀", 0), ("\0", 0),
    ] {
        assert_eq!(scores.get(character), score, "{character}");
    }
    // The model stays as it is, without another file. The other connection can still write.
    sql(&db, "INSERT INTO ngram(context,word,basescore) VALUES('','一',-1)");
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1);
    assert_eq!(scores.get("一"), 0);
}

#[test]
fn the_script_for_lime_6_gives_the_same_scores() {
    let folder = Fixture::new();
    let path = folder.path("model.db");
    std::fs::write(&path, include_bytes!("../../../txt/artificial_model.sqlite")).unwrap();
    let scores = Opened::new(&path).all();
    let lines: String = scores.iter().map(|(character, score)| format!("{character}\t{score}\n")).collect();
    let value = lines.bytes().fold(0xcbf29ce484222325, |value, byte| (value ^ u64::from(byte)).wrapping_mul(0x100000001b3));
    assert_eq!((scores.len(), value), ARTIFICIAL_MODEL, "{value:#x}");
}

#[test]
fn the_order_of_a_wildcard_search() {
    let folder = Fixture::new();
    // 嘩 and 髒 have the same score 20, so they keep their order. 𠮷 has two units of UTF-16.
    let words = [("的", -1.0), ("發", -2.0), ("嘩", -9.0), ("髒", -8.0), ("𠮷", -3.0), ("臟", -2.5)];
    let scores = Opened::new(&model(&folder, "model.db", &words));
    assert_eq!((scores.get("嘩"), scores.get("髒")), (20, 20));
    // 发 and 哗 have only a partner in the model. A phrase is between them and the unknown characters. Equal texts keep their order.
    let texts = ["一", "台灣", "哗", "嘩", "", "髒", "发", "乙", "臟", "𠮷", "發", "的", "大學"];
    assert_eq!(scores.sorted(&texts), ["的", "發", "臟", "𠮷", "嘩", "髒", "发", "哗", "台灣", "大學", "一", "", "乙"]);
    assert!(scores.sorted(&[]).is_empty());
    // Repeated texts keep their order too.
    let texts = [Utf8::view("一"), Utf8::view("的"), Utf8 { data: b"\xff".as_ptr(), size: 1 }, Utf8 { data: null(), size: 3 }, Utf8::view("的")];
    let mut order = [9; 5];
    unsafe {
        assert_eq!((lime_scores_order(scores.0, texts.as_ptr(), 5, order.as_mut_ptr()), order), (OK, [1, 4, 0, 2, 3]));
        let mut order = [9; 5];
        assert_eq!(lime_scores_order(null(), texts.as_ptr(), 5, order.as_mut_ptr()), WRONG);
        assert_eq!(lime_scores_order(scores.0, null(), 5, order.as_mut_ptr()), WRONG);
        assert_eq!(lime_scores_order(scores.0, texts.as_ptr(), 5, null_mut()), WRONG);
        assert_eq!(lime_scores_order(scores.0, texts.as_ptr(), usize::MAX, order.as_mut_ptr()), WRONG);
        assert_eq!((lime_scores_order(scores.0, null(), 0, null_mut()), order), (OK, [9; 5]));
    }
}

#[test]
fn a_file_that_is_no_model() {
    let folder = Fixture::new();
    let code = |code: Code, sqlite| FileResult { code: code as i32, sqlite };
    assert_eq!(refused(Utf8::view(&folder.path("missing.db"))), code(Code::Sqlite, 14));
    // The function does not make the file.
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 0);
    let path = folder.path("text.db");
    std::fs::write(&path, "text ".repeat(1000)).unwrap();
    assert_eq!(refused(Utf8::view(&path)), code(Code::Damaged, 26));
    std::fs::write(&path, "").unwrap();
    assert_eq!(refused(Utf8::view(&path)), OTHER);
    // No word, no 的, and a 的 without an amount
    for (name, words) in [("a", &[][..]), ("b", &[("天", -1.0)]), ("c", &[("的", -400.0), ("天", -1.0)]), ("d", &[("的", 400.0)])] {
        assert_eq!(refused(Utf8::view(&model(&folder, name, words))), OTHER, "{name}");
    }
    // Large numbers in a wrong model
    let scores = Opened::new(&model(&folder, "e", &[("的", -1.0), ("天", 300.0), ("地", 400.0), ("學", -400.0)]));
    assert_eq!(["的", "天", "地", "學", "学"].map(|character| scores.get(character)), [310_665, i32::MAX, i32::MAX, 0, 0]);
}

#[test]
fn wrong_arguments() {
    let folder = Fixture::new();
    let path = model(&folder, "model.db", &[("的", -1.0)]);
    for size in [0, 1, usize::MAX] {
        assert_eq!(refused(Utf8 { data: null(), size }), WRONG);
    }
    assert_eq!((refused(Utf8::view("")), refused(Utf8::view("a\0b"))), (WRONG, WRONG));
    assert_eq!(refused(Utf8 { data: b"\xff".as_ptr(), size: 1 }), WRONG);
    assert_eq!(unsafe { lime_scores_open(Utf8::view(&path), null_mut()) }, WRONG);
    assert_eq!(unsafe { lime_scores_close(null_mut()) }, OK);
    let scores = Opened::new(&path);
    let bytes = |bytes: &[u8]| Utf8 { data: bytes.as_ptr(), size: bytes.len() };
    // Nothing, two characters, an emoji with U+FE0F, a wrong byte, a part of a character, and a surrogate
    let texts = [&b""[..], "的的".as_bytes(), "❤️".as_bytes(), b"\xff", &"的".as_bytes()[..2], b"\xed\xa1\x82"];
    for text in texts.map(bytes).into_iter().chain([Utf8 { data: null(), size: 3 }]) {
        let mut score = 9;
        assert_eq!((unsafe { lime_scores_get(scores.0, text, &mut score) }, score), (WRONG, 0));
    }
    let mut score = 9;
    unsafe {
        assert_eq!((lime_scores_get(null(), Utf8::view("的"), &mut score), score), (WRONG, 0));
        assert_eq!(lime_scores_get(scores.0, Utf8::view("的"), null_mut()), WRONG);
    }
    assert_ne!(ARGUMENT, INTERNAL);
}

#[test]
fn several_threads_read_the_same_scores() {
    let folder = Fixture::new();
    let scores = Opened::new(&model(&folder, "model.db", &[("的", -1.0), ("發", -2.0)]));
    let scores = unsafe { &*scores.0 };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(move || {
                for (character, wanted) in [("的", 310_665), ("發", 31_084), ("一", 0)].repeat(1000) {
                    let mut score = -1;
                    assert_eq!((unsafe { lime_scores_get(scores, Utf8::view(character), &mut score) }, score), (OK, wanted));
                }
            });
        }
    });
}

/// Compare with the file for LIME 6 that scripts/build_hanconvert_text.py made from the same model. The repository has neither file.
/// Use: LIME_MODEL=<model> LIME_HANCONVERT=<hanconvert.txt> cargo test --release --features backup the_real_scores -- --ignored
/// --nocapture
#[test]
#[ignore]
fn the_real_scores() {
    let [model, file] = ["LIME_MODEL", "LIME_HANCONVERT"].map(|name| std::env::var(name).expect(name));
    let start = std::time::Instant::now();
    let scores = Opened::new(&model);
    println!("open: {:?}", start.elapsed());
    let text = std::fs::read_to_string(file).unwrap();
    let wanted: Vec<(char, i32)> = text
        .lines()
        .filter_map(|line| line.strip_prefix("SCORE\t")?.split_once('\t'))
        .map(|(character, score)| (character.parse().unwrap(), score.parse().unwrap()))
        .collect();
    // The file has no character outside the BMP.
    let (found, others): (Vec<_>, Vec<_>) = scores.all().into_iter().partition(|one| one.0 <= '\u{ffff}');
    assert!(found == wanted, "{} and {} scores", found.len(), wanted.len());
    println!("{} equal scores, and {} above U+FFFF", found.len(), others.len());
}
