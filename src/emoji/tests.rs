use super::*;
use crate::ffi::{DAMAGED, NEWER};
use crate::memory::MEMORY;
use std::collections::{BTreeSet, HashSet};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
static DATA: &[u8] = include_bytes!("emoji.bin");

fn error(code: i32) -> FileResult {
    FileResult { code, sqlite: 0 }
}

fn is_chinese(ch: char) -> bool {
    crate::chinese::is(ch as u32)
}

/// One row of `txt/emoji_rows.txt`, which has the names and tags as emojibase has them
struct Source {
    emoji: String,
    group: i32,
    version: i32,
    names: [String; 2],
    tags: [Vec<String>; 2],
}

fn sources() -> Vec<Source> {
    let lines = include_str!("../../txt/emoji_rows.txt").lines().filter(|line| !line.starts_with(['#', '\u{feff}']) || line.contains('\t'));
    lines
        .map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            let [emoji, group, version, name_en, name_tw, tags_en, tags_tw] = fields.try_into().unwrap();
            Source {
                emoji: emoji.into(),
                group: group.parse().unwrap(),
                version: version.parse().unwrap(),
                names: [name_en, name_tw].map(String::from),
                tags: [tags_en, tags_tw].map(|tags| tags.split('|').map(String::from).collect()),
            }
        })
        .collect()
}

type Found = (String, [String; 2], i32, i32);

unsafe extern "C" fn collect(context: *mut c_void, rows: *const RowView, count: usize) {
    let text = |view: &Utf8| unsafe { view.read() }.unwrap().to_string();
    let rows = unsafe { std::slice::from_raw_parts(rows, count) };
    let list = rows.iter().map(|row| (text(&row.emoji), [text(&row.name_en), text(&row.name_tw)], row.group, row.version));
    unsafe { (*context.cast::<Vec<Vec<Found>>>()).push(list.collect()) };
}

unsafe extern "C" fn is_in(context: *mut c_void, row: *const RowView) -> i32 {
    unsafe { (*context.cast::<HashSet<String>>()).contains((*row).emoji.read().unwrap()).into() }
}

/// A session as a host has it
struct Host(*mut Session);

unsafe impl Send for Host {}
unsafe impl Sync for Host {}

impl Drop for Host {
    fn drop(&mut self) {
        assert_eq!(unsafe { lime_emoji_close(self.0) }, OK);
    }
}

fn open(data: &[u8]) -> Result<Host, i32> {
    let mut session = std::ptr::dangling_mut();
    let result = unsafe { lime_emoji_open(data.as_ptr(), data.len(), &mut session) };
    assert_eq!((result.code == 0, result.sqlite), (!session.is_null(), 0));
    if result.code == 0 { Ok(Host(session)) } else { Err(result.code) }
}

impl Host {
    fn new() -> Self {
        open(DATA).unwrap_or_else(|code| panic!("{code}"))
    }

    /// The callback runs one time after a success, and not after an error.
    fn rows(&self, call: impl FnOnce(Option<Visit>, *mut c_void) -> FileResult) -> Result<Vec<Found>, i32> {
        let mut lists: Vec<Vec<Found>> = Vec::new();
        let result = call(Some(collect), (&raw mut lists).cast());
        assert_eq!(lists.len(), usize::from(result == OK));
        lists.pop().ok_or(result.code)
    }

    fn search(&self, mode: i32, text: &str, limit: usize) -> Vec<String> {
        let rows = self.rows(|visit, context| unsafe { lime_emoji_search(self.0, mode, Utf8::view(text), limit, visit, context) });
        rows.unwrap().into_iter().map(|row| row.0).collect()
    }

    fn group(&self, group: i32) -> Result<Vec<Found>, i32> {
        self.rows(|visit, context| unsafe { lime_emoji_group(self.0, group, visit, context) })
    }

    fn recent(&self, limit: usize) -> Vec<String> {
        let rows = self.rows(|visit, context| unsafe { lime_emoji_recent(self.0, limit, visit, context) });
        rows.unwrap().into_iter().map(|row| row.0).collect()
    }

    fn set_used(&self, used: &[(&str, i64)]) {
        let used: Vec<_> = used.iter().map(|&(emoji, last_used)| Use { emoji: Utf8::view(emoji), last_used }).collect();
        assert_eq!(unsafe { lime_emoji_set_used(self.0, used.as_ptr(), used.len()) }, OK);
    }

    fn show_only(&self, emoji: &HashSet<String>) {
        assert_eq!(unsafe { lime_emoji_filter(self.0, Some(is_in), (&raw const *emoji).cast_mut().cast()) }, OK);
    }
}

fn panel(host: &Host, text: &str) -> Vec<String> {
    host.search(PANEL, text, usize::MAX)
}

fn candidates(host: &Host, text: &str) -> Vec<String> {
    host.search(CANDIDATE, text, usize::MAX)
}

#[test]
fn the_groups_have_all_rows_in_the_order_of_unicode() {
    let (host, sources) = (Host::new(), sources());
    assert_eq!(sources.len(), 1914);
    let found: Vec<Found> = (0..9).flat_map(|group| host.group(group).unwrap()).collect();
    let wanted: Vec<Found> = sources.into_iter().map(|row| (row.emoji, row.names, row.group, row.version)).collect();
    assert_eq!(found, wanted);
    let counts: Vec<_> = (0..9).map(|group| wanted.iter().filter(|row| row.2 == group).count()).collect();
    assert_eq!(counts, [171, 388, 160, 131, 219, 85, 266, 224, 270]);
    // Some of the 207 emoji that the present data of LIME does not have
    for emoji in ["❤️", "☀️", "✈️", "☎️", "✏️", "☁️", "⚠️", "✂️", "♻️", "©️", "1️⃣", "🏳️"] {
        assert!(wanted.iter().any(|row| row.0 == emoji), "{emoji}");
    }
}

#[test]
fn the_words_of_a_search() {
    let host = Host::new();
    for (text, emoji) in [("飛機", "✈️"), ("太陽", "☀️"), ("heart", "❤️"), ("電話", "☎️"), ("cat", "🐱"), ("國王", "🫅"), ("旗", "🇹🇼")] {
        assert!(panel(&host, text).contains(&emoji.to_string()), "{text}");
    }
    // The start of a word, but not its end
    assert!(panel(&host, "airpl").contains(&"✈️".to_string()));
    assert!(!panel(&host, "irplane").contains(&"✈️".to_string()));
    // Capital letters and accents, also as characters of their own
    let pinata = panel(&host, "piñata");
    assert_eq!(pinata, ["🪅"]);
    for text in ["pinata", "PINATA", "PIÑATA", "pin\u{303}ata", "Piñat", "Pi-ñata!"] {
        assert_eq!(panel(&host, text), pinata, "{text}");
    }
    // All words in the panel, and one word for a candidate
    let both = panel(&host, "cat face");
    assert!(both.contains(&"🐱".to_string()) && !both.contains(&"🐈".to_string()));
    let one = candidates(&host, "cat face");
    let union: BTreeSet<_> = [candidates(&host, "cat"), candidates(&host, "face")].concat().into_iter().collect();
    assert_eq!(one.iter().cloned().collect::<BTreeSet<_>>(), union);
    assert_eq!(panel(&host, " face\u{3000}cat\t"), both);
    assert!(panel(&host, "cat 沒有這個詞").is_empty());
    // An underscore divides a word, also for a candidate. Only the last part can be the start of a word.
    assert!(!panel(&host, "cat_face").is_empty());
    assert_eq!(candidates(&host, "cat_face"), panel(&host, "cat_face"));
    assert!(panel(&host, "ca_face").len() < panel(&host, "ca face").len());
    for text in ["", " ", "_", "__ _", "!?", "，"] {
        assert!(panel(&host, text).is_empty() && candidates(&host, text).is_empty(), "{text}");
    }
    assert_eq!(panel(&host, "_ cat"), panel(&host, "cat"));
    // One letter finds something only in the panel. A letter with an accent and a digit are no letters from A to Z.
    assert!(candidates(&host, "a").is_empty() && candidates(&host, "Z b").is_empty() && !panel(&host, "a").is_empty());
    assert_eq!(candidates(&host, "a cat"), candidates(&host, "cat"));
    assert!(!candidates(&host, "é").is_empty() && !candidates(&host, "1").is_empty());
    // A Chinese word also finds its first character, but only for a candidate.
    assert!(panel(&host, "國中").is_empty());
    let country = candidates(&host, "國中");
    assert_eq!(country, panel(&host, "國"));
    assert!(["🫅", "🐉", "🏞️"].iter().all(|emoji| country.contains(&emoji.to_string())));
    // The operators of the search of SQLite are normal words.
    for text in ["AND", "OR", "NOT", "NEAR"] {
        assert_eq!(panel(&host, text), panel(&host, &text.to_lowercase()));
    }
    assert_eq!(panel(&host, "cat AND face"), panel(&host, "face cat and"));
}

/// The owner decided this order for the candidates: first the emoji of the whole word, then the ones of its first character.
#[test]
fn the_whole_word_comes_before_its_first_character() {
    let host = Host::new();
    let joined = |parts: &[&str]| {
        let mut rows: Vec<String> = Vec::new();
        parts.iter().flat_map(|part| panel(&host, part)).for_each(|emoji| if !rows.contains(&emoji) { rows.push(emoji) });
        rows
    };
    // 😘 has 飛吻. It was the first one before.
    let (plane, kiss, airplane) = ("✈️".to_string(), "😘".to_string(), candidates(&host, "飛機"));
    let words = panel(&host, "飛機").len();
    assert!(airplane[..words.min(8)].contains(&plane) && airplane[words..].contains(&kiss), "{airplane:?}");
    assert_eq!(panel(&host, "飛")[0], kiss);
    assert!(words < airplane.len());
    assert_eq!(airplane, joined(&["飛機", "飛"]));
    // A use changes the order inside a group only. Both groups have a recent emoji here, and 😘 has the last use of all.
    let (last, other) = (airplane[words - 1].clone(), airplane[words + 3].clone());
    host.set_used(&[(&last, 5), (&kiss, 9), (&other, 7)]);
    let found = candidates(&host, "飛機");
    assert_eq!((&found[0], &found[words..words + 2]), (&last, &[kiss.clone(), other][..]));
    assert_eq!(found, joined(&["飛機", "飛"]));
    // The panel does not change: it has the whole word only.
    assert_eq!(panel(&host, "飛機"), found[..words]);
    // The limit counts both groups together.
    for limit in [0, 1, words - 1, words, words + 1, words + 2, found.len(), usize::MAX] {
        assert_eq!(host.search(CANDIDATE, "飛機", limit), found[..limit.min(found.len())]);
    }
    // One word of several is sufficient for the first group. One character alone is a whole word.
    assert_eq!(candidates(&host, "飛"), panel(&host, "飛"));
    assert_eq!(candidates(&host, "飛 國中"), joined(&["飛", "國"]));
    let (cat, dog) = (panel(&host, "貓咪"), panel(&host, "cat"));
    let both = candidates(&host, "貓咪 cat");
    let first: HashSet<_> = cat.iter().chain(&dog).collect();
    assert_eq!(both[..first.len()].iter().collect::<HashSet<_>>(), first);
    // A hidden emoji leaves its group, and the next ones move up.
    host.show_only(&found.iter().filter(|&emoji| *emoji != last).cloned().collect());
    assert_eq!(candidates(&host, "飛機"), found[1..]);
}

/// The lists that LIME expects for its new order, when nobody used an emoji. They came with the exact rule of LIME.
#[test]
fn the_expected_lists_of_lime() {
    let host = Host::new();
    for (text, wanted) in [
        ("愛心", "💓 ❤️ 🤎 🩶 🤍 🫰 🫶 🥰"),
        ("太陽", "😎 ☀️ 🌞 🕶️ 😳 👵 🧑‍🚀 👨‍🚀"),
        ("飛機", "🧑‍✈️ ✈️ 🛫 🛬 😘 👨‍✈️ 👩‍✈️ 🕊️"),
    ] {
        assert_eq!(host.search(CANDIDATE, text, 8).join(" "), wanted, "{text}");
    }
    // The whole word finds nothing, so only its first character counts.
    assert_eq!(host.search(CANDIDATE, "愛的人", 8), host.search(CANDIDATE, "愛", 8));
}

#[test]
fn an_emoji_in_the_text_has_no_effect() {
    let host = Host::new();
    // U+FE0F, a skin tone, a joiner, a flag, and a tag sequence
    for emoji in ["❤️", "❤", "👍🏽", "👨‍👩‍👧", "🧑🏽‍🚀", "🇹🇼", "🏴󠁧󠁢󠁥󠁮󠁧󠁿"] {
        assert!(panel(&host, emoji).is_empty() && candidates(&host, emoji).is_empty(), "{emoji}");
        for text in [format!("{emoji}cat"), format!("cat{emoji}"), format!("{emoji} cat"), format!("ca{emoji}t")] {
            assert_eq!(panel(&host, &text), panel(&host, "cat"), "{text}");
        }
    }
    // A keycap has a digit.
    assert_eq!(panel(&host, "1️⃣"), panel(&host, "1"));
}

#[test]
fn the_limit_counts_only_what_the_device_can_show() {
    let host = Host::new();
    let all = candidates(&host, "face");
    assert!(all.len() > 20);
    for limit in [0, 1, 8, all.len(), all.len() + 1] {
        assert_eq!(host.search(CANDIDATE, "face", limit), all[..limit.min(all.len())]);
    }
    let shown: HashSet<_> = all.iter().skip(5).step_by(2).cloned().chain(["🇹🇼".to_string()]).collect();
    host.set_used(&[(&all[0], 9), (&all[7], 8), (&all[9], 7)]);
    host.show_only(&shown);
    let rest = (11..all.len()).step_by(2).map(|at| all[at].clone());
    let wanted: Vec<_> = [&all[7], &all[9], &all[5]].into_iter().cloned().chain(rest).collect();
    assert_eq!(host.search(CANDIDATE, "face", usize::MAX), wanted);
    assert_eq!(host.search(CANDIDATE, "face", 8), wanted[..8]);
    assert_eq!(host.search(CANDIDATE, "face", 1), wanted[..1]);
    assert_eq!(host.recent(9), [all[7].as_str(), &all[9]]);
    assert_eq!(host.group(8).unwrap().len(), 1);
    assert!(host.group(3).unwrap().is_empty());
    // The hidden emoji comes back with its use.
    assert_eq!(unsafe { lime_emoji_filter(host.0, None, null_mut()) }, OK);
    assert_eq!(host.recent(9), [all[0].as_str(), &all[7], &all[9]]);
    assert_eq!(host.group(8).unwrap().len(), 270);
}

#[test]
fn the_recent_emoji() {
    let host = Host::new();
    assert!(host.recent(9).is_empty());
    // The order of the list has no effect. Two emoji of the same second stay in the order of Unicode.
    host.set_used(&[("🐈", 5), ("❤️", 30), ("🐱", 20), ("😀", 5)]);
    assert_eq!(host.recent(usize::MAX), ["❤️", "🐱", "😀", "🐈"]);
    assert_eq!(host.recent(2), ["❤️", "🐱"]);
    assert_eq!(host.recent(0), [""; 0]);
    let cat = panel(&host, "cat");
    assert_eq!(cat[..2], ["🐱", "🐈"]);
    assert_eq!(cat.iter().collect::<HashSet<_>>().len(), cat.len());
    // The same emoji with and without U+FE0F is one emoji, and the last use counts. Unknown emoji have no effect.
    host.set_used(&[("❤", 7), ("❤️", 3), ("👍🏽", 90), ("abc", 91), ("", 92), ("✈", 6), ("😀", i64::MIN), ("🐱", i64::MAX)]);
    assert_eq!(host.recent(9), ["🐱", "❤️", "✈️", "😀"]);
    // A text that is no UTF-8 does not stop the others.
    let used = [Use { emoji: Utf8 { data: b"\xf0\x9f".as_ptr(), size: 2 }, last_used: 9 }, Use { emoji: Utf8::view("🐈"), last_used: 1 }];
    assert_eq!(unsafe { lime_emoji_set_used(host.0, used.as_ptr(), 2) }, OK);
    assert_eq!(host.recent(9), ["🐈"]);
    // All emoji
    let sources = sources();
    let used: Vec<_> = sources.iter().zip(1..).map(|(row, time)| (row.emoji.as_str(), time)).collect();
    host.set_used(&used);
    assert!(host.recent(usize::MAX).iter().eq(sources.iter().rev().map(|row| &row.emoji)));
    host.set_used(&[]);
    assert!(host.recent(9).is_empty());
}

#[test]
fn wrong_arguments() {
    let host = Host::new();
    let word = Utf8::view("cat");
    unsafe {
        assert_eq!(lime_emoji_open(DATA.as_ptr(), DATA.len(), null_mut()), error(ARGUMENT));
        let mut session = std::ptr::dangling_mut();
        assert_eq!(lime_emoji_open(std::ptr::null(), DATA.len(), &mut session), error(ARGUMENT));
        assert!(session.is_null());
        assert_eq!(lime_emoji_filter(null_mut(), None, null_mut()), error(ARGUMENT));
        assert_eq!(lime_emoji_set_used(null_mut(), std::ptr::null(), 0), error(ARGUMENT));
        assert_eq!(lime_emoji_set_used(host.0, std::ptr::null(), 1), error(ARGUMENT));
        assert_eq!(lime_emoji_recent(null_mut(), 1, Some(collect), null_mut()), error(ARGUMENT));
        assert_eq!(lime_emoji_recent(host.0, 1, None, null_mut()), error(ARGUMENT));
        assert_eq!(lime_emoji_group(host.0, 1, None, null_mut()), error(ARGUMENT));
        assert_eq!(lime_emoji_search(host.0, PANEL, word, 1, None, null_mut()), error(ARGUMENT));
        assert_eq!(lime_emoji_search(null_mut(), PANEL, word, 1, Some(collect), null_mut()), error(ARGUMENT));
        for (mode, text) in [
            (2, word), (-1, word), (PANEL, Utf8 { data: std::ptr::null(), size: 1 }), (PANEL, Utf8 { data: b"a\xff".as_ptr(), size: 2 }),
        ] {
            let result = host.rows(|visit, context| lime_emoji_search(host.0, mode, text, 1, visit, context));
            assert_eq!(result.unwrap_err(), ARGUMENT);
        }
        assert_eq!(lime_emoji_close(null_mut()), OK);
    }
    for group in [-1, 9, i32::MIN, i32::MAX] {
        assert_eq!(host.group(group).unwrap_err(), ARGUMENT);
    }
}

#[test]
#[cfg(feature = "backup")]
fn the_numbers_of_the_errors_are_the_same_in_each_header() {
    use crate::failure::Code;
    assert_eq!((crate::ffi::DAMAGED, crate::ffi::NEWER), (Code::Damaged as i32, Code::Newer as i32));
}

/// The rows of `txt/emoji_rows.txt` as the table `emoji_data` has them
fn table() -> Vec<super::Source> {
    const GROUPS: [&str; 9] = ["Smileys & Emotion", "People & Body", "Animals & Nature", "Food & Drink", "Travel & Places", "Activities",
        "Objects", "Symbols", "Flags"];
    let row = |row: Source| super::Source {
        emoji: row.emoji, group: GROUPS[row.group as usize].into(), version: row.version as u16, names: row.names,
        tags: row.tags.map(|tags| tags.join("|")),
    };
    sources().into_iter().map(row).collect()
}

/// The rows of the database give the same rows, words, and places as the file, so each search has the same result.
#[test]
fn the_rows_of_the_database_give_the_bytes_of_the_file() {
    let made = bytes(&table()).unwrap();
    let head = |data: &[u8]| data[8..40].chunks(4).map(|number| u32::from_le_bytes(number.try_into().unwrap())).collect::<Vec<_>>();
    let ([format, version, size, counts @ .., _], file) = (&head(&made)[..], head(DATA)) else { unreachable!() };
    assert_eq!(([*format, *version], counts), ([file[0], file[1]], &file[3..7]));
    assert_eq!((*size as usize, &made[48..]), (made.len(), &DATA[48..made.len()]));
    let session = Session::owned(made).unwrap();
    // The session has its own bytes, so a move of it changes nothing.
    let host = Host(Box::into_raw(std::hint::black_box(session)));
    assert_eq!(candidates(&host, "飛機"), candidates(&Host::new(), "飛機"));
}

#[test]
fn wrong_rows_of_the_database() {
    let refused = |change: fn(&mut Vec<super::Source>)| {
        let mut rows = table();
        change(&mut rows);
        bytes(&rows).is_none_or(|bytes| Session::owned(bytes).is_err())
    };
    assert!(!refused(|_| ()));
    assert!(refused(|rows| rows.clear()));
    assert!(refused(|rows| rows[3].group = "Component".into()));
    assert!(refused(|rows| rows[3].emoji.clear()));
    assert!(refused(|rows| rows[3].names[0] = "a".repeat(256)));
    assert!(refused(|rows| rows.extend((0..40).flat_map(|_| table()))));
}

/// Write the FNV-1a value into the head.
fn sign(data: &mut [u8]) {
    let parts = data[..40].iter().chain(&data[48..]);
    let value = parts.fold(0xcbf29ce484222325u64, |value, byte| (value ^ u64::from(*byte)).wrapping_mul(0x100000001b3));
    data[40..48].copy_from_slice(&value.to_le_bytes());
}

/// A small file, made from the description of the format in scripts/build_emoji_data.py
fn small() -> Vec<u8> {
    let rows = [("😀", "a face", "笑臉", 0u8, 10u16), ("❤️", "red heart", "紅心", 7, 6), ("🇹🇼", "Taiwan", "台灣", 8, 6)];
    let words: [(&str, &[u16]); 5] = [("face", &[0]), ("red", &[1]), ("台", &[2]), ("心", &[1]), ("笑", &[0, 1, 2])];
    let (mut text, mut entries, mut table, mut places) = (String::new(), Vec::new(), Vec::new(), Vec::new());
    for (emoji, english, chinese, group, version) in rows {
        entries.extend((text.len() as u32).to_le_bytes());
        entries.extend([emoji.len() as u8, english.len() as u8, chinese.len() as u8, group]);
        entries.extend([version.to_le_bytes(), [0; 2]].concat());
        text.extend([emoji, english, chinese]);
    }
    for (word, numbers) in words.into_iter().chain([("", &[][..])]) {
        table.extend([(text.len() as u32).to_le_bytes(), (places.len() as u32 / 2).to_le_bytes()].concat());
        text.push_str(word);
        places.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
    }
    let counts = [1, 170, 0, 3, 5, places.len() / 2, text.len(), 2].map(|number| (number as u32).to_le_bytes());
    let mut data = [b"LIMEEMOJ", &counts.concat()[..], &[0; 8], &entries, &table, &places, text.as_bytes(), b"ok"].concat();
    let size = data.len() as u32;
    data[16..20].copy_from_slice(&size.to_le_bytes());
    sign(&mut data);
    data
}

/// Use each function, so that a wrong number in the data gives a wrong read.
fn exercise(host: &Host) {
    host.set_used(&[("❤️", 1), ("😀", 2)]);
    for text in ["a", "face", "red", "zz", "台灣", "心", "笑", "\u{10ffff}"] {
        candidates(host, text);
        panel(host, text);
    }
    (0..9).for_each(|group| assert!(host.group(group).is_ok()));
    host.recent(9);
}

#[test]
fn a_changed_byte_is_found() {
    let good = small();
    let host = open(&good).unwrap_or_else(|code| panic!("{code}"));
    assert_eq!((panel(&host, "笑").len(), panel(&host, "fa"), candidates(&host, "台北")), (3, vec!["😀".into()], vec!["🇹🇼".into()]));
    exercise(&host);
    let mut data = good.clone();
    for at in 0..data.len() {
        for change in 1..=255 {
            data[at] ^= change;
            let code = open(&data).err().expect("damaged");
            // A larger number of the format is a newer format.
            assert!(code == DAMAGED || code == NEWER && (8..12).contains(&at), "{at} {code}");
            data[at] ^= change;
        }
    }
    assert_eq!(data, good);
}

#[test]
fn cut_and_longer_data() {
    let mut data = small();
    data.extend([0; 3]);
    for size in (0..data.len() - 3).chain([data.len() - 2, data.len()]) {
        assert_eq!(open(&data[..size]).err(), Some(DAMAGED), "{size}");
    }
    let pages: Vec<_> = (0..DATA.len()).step_by(4096).chain([DATA.len() - 1]).collect();
    std::thread::scope(|scope| {
        for size in pages.chunks(18) {
            scope.spawn(move || size.iter().for_each(|&size| assert_eq!(open(&DATA[..size]).err(), Some(DAMAGED), "{size}")));
        }
    });
}

/// The checksum is correct here, so only the check of the content protects the reads.
#[test]
fn wrong_content_with_a_correct_checksum() {
    let (good, mut accepted) = (small(), 0);
    for at in (0..40).chain(48..good.len()) {
        for change in 1..=255 {
            let mut data = good.clone();
            data[at] ^= change;
            sign(&mut data);
            match open(&data) {
                // For example another letter in a name, or another version
                Ok(host) => {
                    exercise(&host);
                    accepted += 1;
                }
                Err(code) => assert!(code == DAMAGED || code == NEWER && (8..12).contains(&at), "{at} {code}"),
            }
        }
    }
    assert!(accepted > 0);
    // Large numbers in the head cannot overflow on a system with 32 bits.
    for at in (16..40).step_by(4) {
        for number in [u32::MAX, u32::MAX / 2, u32::MAX / 8, u32::MAX / 12 + 1] {
            let mut data = good.clone();
            data[at..at + 4].copy_from_slice(&number.to_le_bytes());
            sign(&mut data);
            assert_eq!(open(&data).err(), Some(DAMAGED));
        }
    }
}

#[test]
fn a_callback_can_use_the_session() {
    struct Context<'a>(&'a Host, Vec<String>);
    unsafe extern "C" fn nested(context: *mut c_void, _: *const RowView, count: usize) {
        let Context(host, found) = unsafe { &mut *context.cast::<Context>() };
        host.set_used(&[("🐈", 1)]);
        found.push(count.to_string());
        found.extend(panel(host, "cat").into_iter().take(1));
    }
    unsafe extern "C" fn ask(context: *mut c_void, row: *const RowView) -> i32 {
        let Context(host, found) = unsafe { &mut *context.cast::<Context>() };
        if found.is_empty() {
            *found = host.recent(1);
        }
        unsafe { (*row).group.eq(&2).into() }
    }
    let host = Host::new();
    let mut context = Context(&host, Vec::new());
    let result = unsafe { lime_emoji_search(host.0, PANEL, Utf8::view("piñata"), 5, Some(nested), (&raw mut context).cast()) };
    assert_eq!((result, context.1), (OK, vec!["1".into(), "🐈".into()]));
    let mut context = Context(&host, Vec::new());
    assert_eq!(unsafe { lime_emoji_filter(host.0, Some(ask), (&raw mut context).cast()) }, OK);
    assert_eq!((context.1, host.group(2).unwrap().len(), host.group(3).unwrap().len()), (vec!["🐈".into()], 160, 0));
}

#[test]
fn several_threads() {
    let host = Host::new();
    let all: HashSet<String> = sources().into_iter().map(|row| row.emoji).collect();
    let few: HashSet<String> = all.iter().filter(|emoji| !emoji.contains('\u{fe0f}')).cloned().collect();
    let food = sources().iter().filter(|row| row.group == 3 && few.contains(&row.emoji)).count();
    let words = ["heart", "sun", "太陽", "國", "s", "cat face"];
    let uses: [&[(&str, i64)]; 2] = [&[("❤️", 2), ("🌞", 1)], &[("🌞", 2), ("🐱", 1), ("💛", 3)]];
    // Each search gives the list of one state of the filter and of one list of the recent emoji, and never a mix.
    let mut wanted = vec![Vec::new(); words.len()];
    for shown in [&all, &few] {
        for used in uses {
            host.show_only(shown);
            host.set_used(used);
            words.iter().zip(&mut wanted).for_each(|(word, wanted)| wanted.push(host.search(PANEL, word, 40)));
        }
    }
    let (stop, seen) = (AtomicBool::new(false), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        let changes: Vec<_> = (0..2)
            .map(|part| {
                let (host, all, few) = (&host, &all, &few);
                scope.spawn(move || {
                    for turn in 0..60 {
                        match part {
                            0 => host.show_only(if turn % 2 == 0 { all } else { few }),
                            _ => host.set_used(uses[turn % 2]),
                        }
                    }
                })
            })
            .collect();
        for start in 0..4 {
            let (host, wanted, stop, seen) = (&host, &wanted, &stop, &seen);
            scope.spawn(move || {
                for turn in start.. {
                    let word = turn % words.len();
                    assert!(wanted[word].contains(&host.search(PANEL, words[word], 40)), "{}", words[word]);
                    assert!([131, food].contains(&host.group(3).unwrap().len()));
                    assert!(host.recent(5).len() <= 3);
                    seen.fetch_add(1, Ordering::Relaxed);
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
            });
        }
        changes.into_iter().for_each(|thread| thread.join().unwrap());
        stop.store(true, Ordering::Relaxed);
    });
    assert!(seen.load(Ordering::Relaxed) >= 4);
}

/// LIME permits 1 MB in the keyboard of the iPhone, with the data.
#[test]
fn the_memory_is_small() {
    let start = || {
        let now = MEMORY.get().0;
        MEMORY.set((now, now));
        now
    };
    let before = start();
    let host = Host::new();
    let session = MEMORY.get().0 - before;
    assert!(session < 1_000, "{session}");
    assert!(MEMORY.get().1 - before < 1_000);
    let used: Vec<_> = sources().into_iter().take(200).map(|row| row.emoji).collect();
    let used: Vec<_> = used.iter().zip(1..).map(|(emoji, time)| (emoji.as_str(), time)).collect();
    let before = start();
    host.set_used(&used);
    let (kept, most) = (MEMORY.get().0 - before, MEMORY.get().1 - before);
    assert!(kept <= 200 * 8 * 2 && most < 60_000, "{kept} {most}");
    let before = start();
    // The callback of this test keeps nothing.
    unsafe extern "C" fn nothing(_: *mut c_void, _: *const RowView, _: usize) {}
    for text in ["a", "s", "旗", "國旗 cat face heart"] {
        for mode in [CANDIDATE, PANEL] {
            let result = unsafe { lime_emoji_search(host.0, mode, Utf8::view(text), usize::MAX, Some(nothing), null_mut()) };
            assert_eq!(result, OK);
        }
    }
    let (kept, most) = (MEMORY.get().0 - before, MEMORY.get().1 - before);
    assert!(kept == 0 && most < 150_000, "{kept} {most}");
    assert!(DATA.len() + 150_000 + 60_000 < 1_000_000);
}

/// Use: cargo test --release measure_the_emoji -- --ignored --nocapture
#[test]
#[ignore]
fn measure_the_emoji() {
    let time = |name: &str, runs: u32, work: &mut dyn FnMut(u32)| {
        let (mut most, start) = (0.0f64, std::time::Instant::now());
        for run in 0..runs {
            let start = std::time::Instant::now();
            work(run);
            most = most.max(start.elapsed().as_secs_f64() * 1e6);
        }
        println!("{name}: {:.1} µs on average, {most:.1} µs at most", start.elapsed().as_secs_f64() * 1e6 / f64::from(runs));
    };
    println!("data: {} bytes", DATA.len());
    time("open and close", 1_000, &mut |_| drop(Host::new()));
    let (host, sources) = (Host::new(), sources());
    let all: HashSet<String> = sources.iter().map(|row| row.emoji.clone()).collect();
    time("filter with a quick answer", 1_000, &mut |_| host.show_only(&all));
    let used: Vec<_> = sources.iter().step_by(9).zip(1..).map(|(row, time)| (row.emoji.as_str(), time)).collect();
    time(&format!("set_used with {} emoji", used.len()), 1_000, &mut |_| host.set_used(&used));
    let words: Vec<_> = words(&sources).into_iter().collect();
    for (name, mode, limit) in [("candidates, each word", CANDIDATE, 8), ("panel, each word", PANEL, 160)] {
        time(name, words.len() as u32, &mut |run| drop(host.search(mode, &words[run as usize], limit)));
    }
    let letters: Vec<_> = ('a'..='z').map(String::from).collect();
    time("panel, one letter", 2_600, &mut |run| drop(host.search(PANEL, &letters[run as usize % 26], 160)));
    time("group", 900, &mut |run| drop(host.group(run as i32 % 9).unwrap()));
}

/// The words of all names and tags, with small letters
fn words(sources: &[Source]) -> BTreeSet<String> {
    let texts = sources.iter().flat_map(|row| row.names.iter().chain(row.tags.iter().flatten()));
    texts.flat_map(|text| text.split(|ch: char| !ch.is_alphanumeric())).filter(|word| !word.is_empty()).map(str::to_lowercase).collect()
}

/// The rules for flags, with an own test list
mod flags;
/// The same searches with SQLite, as released LIME does them
#[cfg(feature = "backup")]
mod sqlite;
