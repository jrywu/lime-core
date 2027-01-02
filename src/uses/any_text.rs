//! A text of a pair can have each character and each length, see docs/DESIGN_NEXT_WORD_ANY_TEXT.md. These tests use the functions of DIME.
use crate::fixture::{Fixture, open, rows};
use crate::model::{ANY_GENERATION, Model};
use crate::next::{FOLLOWING, LEARNED};
use crate::ngram::{context_of, storable, text_of, word_of};

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// These texts are no words, so they start no new pair without a pick from the list of the next words.
const NO_WORDS: [&str; 5] = ["~", "-", "\t", "\r\n", "\u{85}"];

/// Each reserved start, the marks of a sentence, texts in the form of an internal row, control characters, and long texts
pub(crate) fn texts() -> Vec<String> {
    let mut texts: Vec<String> = [
        "@", "@home", "~x", "*", "*1", "+", "+1", "-1", "!#e/", "!#e/x", "!#d/", "^^", "$$", "^#a", "^^x", "@>", "@>a", "@>@", "@>@>x", "@>。", "@#cj/ab",
        "@su3:x", "a\nb", "\na", "a\r\nb\r\n", "\tx", "\u{1}x", "x\u{7f}", "\u{80}y", "x\u{9f}", "\u{1b}[0m", "a\u{feff}", "𠀀\n", "😀\u{200d}",
    ].map(String::from).to_vec();
    texts.extend(NO_WORDS.map(String::from));
    texts.extend([65, 5_000].map(|size| format!("{}!a", "長".repeat(size - 2))));
    texts.push(format!("@{}", "x\n".repeat(2_500)));
    texts
}

#[test]
fn a_text_has_one_form_in_the_file() {
    for text in texts().iter().map(|text| wide(text)) {
        let shown = String::from_utf16_lossy(&text);
        assert!(storable(&text), "{shown:?}");
        let word = word_of(&text);
        assert_eq!(text_of(&word), Some(&text[..]), "{shown:?}");
        assert_eq!(word.len() > text.len(), shown.starts_with(['@', '~', '*', '+', '-']) || shown.starts_with("!#e/"), "{shown:?}");
        assert_eq!(context_of(&text).len() > text.len(), word.len() > text.len() || shown == "^^" || shown == "$$" || shown.starts_with("^#"), "{shown:?}");
    }
    // The rows of 智慧選字, also with the key `>` of 注音, and a form that no writer makes
    for word in ["@su3:你", "@>:。", "@> u6:一", "@u6 >:。", "@>", "@>a", "@>你", "~你", "+a", "-a", "*a", "!#e/ab"] {
        assert_eq!(text_of(&wide(word)), None, "{word}");
    }
    for text in [&[][..], &wide("a\0"), &wide("\0"), &wide("\u{feff}a"), &wide("a\u{fffe}"), &wide("a\u{ffff}"), &[0xd840], &[0x61, 0xdc00], &[0xdc00, 0xd840]] {
        assert!(!storable(text) && text_of(text).is_none(), "{text:?}");
    }
}

/// The reason for the refusal of the other texts: SQLite does not give them back.
#[test]
fn the_file_keeps_each_text_that_is_storable() {
    let folder = Fixture::new();
    let mut db = open(&folder.database("lime.db"));
    let mut back = |text: &[u16]| {
        let mut stmt = db.query(c"SELECT ?1,length(?1)", &[text]).unwrap();
        assert!(stmt.next().unwrap());
        (stmt.text(0).unwrap(), stmt.int(1) as usize)
    };
    for text in texts() {
        assert_eq!(back(&wide(&text)), (wide(&text), text.chars().count()), "{text:?}");
    }
    for code in (1..0x20).chain(0x7f..0xa0).chain([0x2028, 0x2029, 0xfffd]) {
        assert!(storable(&[code]));
        assert_eq!(back(&[code, 0x5929]), (vec![code, 0x5929], 2), "{code:x}");
    }
    let bad = [&wide("\u{feff}a")[..], &wide("\u{fffe}a"), &wide("a\u{ffff}"), &wide("a\0b"), &[0x61, 0xdc00]];
    for text in bad {
        let found = back(text);
        assert_ne!(found, (text.to_vec(), text.len()), "{text:?}");
    }
}

#[test]
fn each_text_is_learned_and_listed() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    let find = |model: &mut Model, text: &str, last: usize| -> Vec<(String, i32)> {
        let list = model.next(&wide(text), last, &[], usize::MAX).unwrap();
        list.iter().map(|one| (String::from_utf16(&one.text).unwrap(), one.kind)).collect()
    };
    let texts = texts();
    for text in &texts {
        let (all, characters, word) = (wide(text), text.chars().count(), !NO_WORDS.contains(&&text[..]));
        // The text comes from a table, and then from the list of the next words.
        assert_eq!(model.picked_next(&wide("天氣"), 2, &all, 0, ANY_GENERATION), Ok(word), "{text:?}");
        assert_eq!(find(&mut model, "天氣", 2).iter().filter(|one| one.0 == *text).count(), usize::from(word), "{text:?}");
        assert_eq!(model.picked_next(&wide("天氣"), 2, &all, FOLLOWING, ANY_GENERATION), Ok(true), "{text:?}");
        let found = find(&mut model, "我看天氣", 2);
        assert_eq!(found.iter().filter(|one| **one == (text.clone(), FOLLOWING | LEARNED)).count(), 1, "{text:?}");
        // The same for the text before the cursor
        let before = wide(&format!("好{text}"));
        assert_eq!(model.picked_next(&before, characters, &wide("店"), 0, ANY_GENERATION), Ok(word), "{text:?}");
        assert_eq!(model.picked_next(&before, characters, &wide("@店"), FOLLOWING, ANY_GENERATION), Ok(true), "{text:?}");
        let mut wanted = vec!["@店"];
        wanted.extend(word.then_some("店"));
        let mut found: Vec<_> = find(&mut model, &format!("好{text}"), characters).into_iter().map(|one| one.0).collect();
        found.sort();
        assert_eq!(found, wanted, "{text:?}");
        // Without the length of the last commit, only a text with a Chinese character at its end has next words.
        assert_eq!(find(&mut model, &format!("好{text}"), 0), [], "{text:?}");
    }
    // The start of a sentence has no words of these pairs. No text is in the file a second time in another form.
    let db = open(&path);
    assert_eq!(rows(&db, "SELECT count(*) FROM ngram WHERE context IN ('^^','$$') OR context GLOB '^#*' OR context GLOB '@[^>w]*' OR word GLOB '@[^>]*'"), ["0"]);
    assert_eq!(find(&mut model, "天氣", 2).len(), texts.len());

    // The user deletes each pair. Its rows stay, and no use counts.
    crate::common::run(&db, "CREATE TABLE pair_decision(first TEXT,second TEXT,removed INTEGER,time INTEGER,PRIMARY KEY(first,second)) WITHOUT ROWID").unwrap();
    for text in &texts {
        // A typed text counts after 天氣 and after 氣.
        for [first, second] in [["天氣", text], ["氣", text], [text, "店"], [text, "@店"]] {
            db.execute(c"INSERT INTO pair_decision VALUES(?,?,1,5)", &[&wide(first), &wide(second)]).unwrap();
        }
    }
    let before = rows(&db, "ngram");
    assert_eq!(find(&mut model, "天氣", 2), []);
    for text in &texts {
        let characters = text.chars().count();
        assert_eq!(find(&mut model, text, characters), [], "{text:?}");
        for kind in [0, FOLLOWING] {
            assert_eq!(model.picked_next(&wide("天氣"), 2, &wide(text), kind, ANY_GENERATION), Ok(false), "{text:?}");
            assert_eq!(model.picked_next(&wide(text), characters, &wide("店"), kind, ANY_GENERATION), Ok(false), "{text:?}");
        }
    }
    assert_eq!(rows(&db, "ngram"), before);
    // The user adds them again.
    crate::common::run(&db, "UPDATE pair_decision SET removed=0,time=6").unwrap();
    assert_eq!(find(&mut model, "天氣", 2).len(), texts.len());
}

/// A text that the file cannot keep is an error, and it changes no other row.
#[test]
fn a_text_that_the_file_cannot_keep_is_an_error() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    let before = rows(&open(&path), "ngram");
    let error = Err(crate::phrases::MISUSE);
    for bad in [wide("a\0b"), wide("\u{feff}a"), wide("\u{fffe}a"), wide("a\u{ffff}"), vec![0x61, 0xdc00], vec![0xd840]] {
        assert_eq!(model.typed_next(&wide("天氣"), &bad, ANY_GENERATION), error, "{bad:?}");
        for kind in [0, FOLLOWING] {
            assert_eq!(model.picked_next(&wide("天氣"), 2, &bad, kind, ANY_GENERATION), error, "{bad:?}");
            // The text before the cursor with half of a character has no last commit.
            let half = String::from_utf16(&bad).is_err();
            let characters = String::from_utf16_lossy(&bad).chars().count();
            assert_eq!(model.picked_next(&bad, characters, &wide("店"), kind, ANY_GENERATION), if half { Ok(false) } else { error }, "{bad:?}");
        }
    }
    assert_eq!(rows(&open(&path), "ngram"), before);
}

/// A mark of a phrase has a context that starts with `@`, and a `customorder`. A pair with `@>` never becomes one.
#[test]
fn a_mark_of_a_phrase_is_never_a_pair() {
    let folder = Fixture::new();
    let path = folder.database("lime.db");
    let mut model = Model::open(&path, "", false, false).unwrap();
    for (context, word) in [("天", "@>氣候"), ("@>天", "氣候"), ("@>@天", "氣候"), ("@>^^", "天空")] {
        crate::common::run(&open(&path), &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',NULL,3,NULL)")).unwrap();
    }
    let read = |model: &mut Model| {
        model.begin().unwrap();
        model.lookup(&[], &wide("天")).unwrap();
        model.end().unwrap();
    };
    read(&mut model);
    assert!(!model.blocked(&wide("氣候")) && !model.blocked(&wide("天空")));
    let next = |model: &mut Model| -> Vec<String> {
        model.next(&wide("天@天"), 2, &[], 9).unwrap().iter().map(|one| String::from_utf16(&one.text).unwrap()).collect()
    };
    // 氣 is from the phrase 天氣. The form `@>氣候` is no text, because no writer makes it.
    assert_eq!(next(&mut model), ["氣候", "氣"]);
    // The mark of the same phrase works, and it stays apart from the pairs.
    crate::common::run(&open(&path), "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@fu4 cl4','氣候',NULL,0,-2)").unwrap();
    read(&mut model);
    assert!(model.blocked(&wide("氣候")));
    assert_eq!(next(&mut model), ["氣"]);
}
