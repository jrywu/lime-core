//! What a Chinese character is, and which texts the learning takes. Each part of the library uses these functions, so the programs
//! cannot have different rules. include/lime_learn.h has the same text for the hosts.
use std::ops::RangeInclusive;

/// The number of characters in a phrase that the user can add, remove, or teach with one pick
pub const PHRASE: RangeInclusive<usize> = 2..=8;
/// The number of characters in a new phrase that the program joins. A longer one is often a part of a sentence.
const JOINED: RangeInclusive<usize> = 2..=4;

/// The Chinese characters of Unicode with the planes 2 and 3 and the compatibility characters, 〇, and the characters for private use:
/// the table `phonetic` has them, and a user can have own characters there. Marks, letters, digits, 注音 signs, and radicals are none.
pub fn is(code: u32) -> bool {
    matches!(code, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0x20000..=0x3ffff | 0xf900..=0xfaff | 0x3007 | 0xe000..=0xf8ff | 0xf0000..=0x10fffd)
}

/// The characters of a text, or None for wrong UTF-16
fn characters(text: &[u16]) -> Option<Vec<char>> {
    char::decode_utf16(text.iter().copied()).collect::<Result<_, _>>().ok()
}

/// Only Chinese characters. An empty text has no other one.
pub fn all(text: &[u16]) -> bool {
    char::decode_utf16(text.iter().copied()).all(|ch| ch.is_ok_and(|ch| is(ch as u32)))
}

/// At least one Chinese character and no control character, for example 3C店
pub fn any(text: &[u16]) -> bool {
    characters(text).is_some_and(|text| text.iter().any(|&ch| is(ch as u32)) && !text.iter().any(|ch| ch.is_control()))
}

/// One pick can teach this text. `ngram` uses some signs at the start for other data.
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))] // As `ngram`
pub fn is_phrase(text: &[u16]) -> bool {
    any(text) && !crate::ngram::reserved(text) && PHRASE.contains(&char::decode_utf16(text.iter().copied()).count())
}

/// The program can join this text from several picks.
pub fn is_joined(text: &[u16]) -> bool {
    all(text) && JOINED.contains(&char::decode_utf16(text.iter().copied()).count())
}

#[cfg(all(test, any(windows, target_vendor = "apple", feature = "backup")))]
mod tests {
    use super::*;

    #[test]
    fn a_text_has_the_rule_of_its_pick() {
        for (text, any_, phrase, joined) in [
            ("天氣", true, true, true), ("天氣你好", true, true, true), ("𠮷好", true, true, true), ("二〇", true, true, true),
            ("\u{fd851}好", true, true, true), ("\u{e000}\u{f907}", true, true, true), ("\u{323b0}\u{fa0d}", true, true, true),
            ("天", true, false, false), ("3C店", true, true, false), ("卡拉OK", true, true, false), ("天，", true, true, false),
            ("天😀", true, true, false), ("天氣你好嗎", true, true, false), ("一二三四五六七八", true, true, false),
            ("𠀀𠀁𠀂𠀃𠀄𠀅𠀆𠀇", true, true, false), ("一二三四五六七八九", true, false, false), ("@家家", true, false, false), ("天\n氣", false, false, false),
            ("", false, false, false), ("3C", false, false, false), ("ㄋㄧ", false, false, false), ("⺀⼀", false, false, false), ("，。", false, false, false),
            ("😀😀", false, false, false),
        ] {
            let wide: Vec<u16> = text.encode_utf16().collect();
            assert_eq!((any(&wide), is_phrase(&wide), is_joined(&wide)), (any_, phrase, joined), "{text}");
        }
        for wrong in [&[0x5929, 0xd842][..], &[0xdc00, 0x5929], &[0xd842, 0x5929]] {
            assert!(!any(wrong) && !all(wrong) && !is_phrase(wrong));
        }
        assert!(all(&[]));
    }
}
