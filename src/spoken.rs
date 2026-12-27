//! The spoken tones of 一 and 不. In front of another character, both can lose the tone of the dictionary: 一 is ㄧˊ before the fourth
//! tone and ㄧˋ before each other tone, and 不 is ㄅㄨˊ before the fourth tone. Many users type what they say, for example 一生 with ㄧˋ.
//!
//! The table has these readings, but late in their lists, so the share of the reading is small. With the correct spoken
//! tone, 一 and 不 get no deduction. This is so inside a phrase, and also at the end of a word in front of the next word. 智慧選字 and 連打 both
//! use this rule, through `search::Partial` and `search::Way`. A host gives only the shares, and it needs no rule.
//! docs/DESIGN_ONE_ENGINE.md, section 3.2, has the measurement.

/// The tones that a character can have with the typed keys. Without a typed tone, a character can have more than one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tones(u8);

impl Tones {
    const SECOND: Self = Self(2);
    const FOURTH: Self = Self(8);
    const NEUTRAL: Self = Self(16);
    /// Before these tones, 一 can be ㄧˊ and 不 can be ㄅㄨˊ. A neutral tone can come from a fourth one, for example in 一個.
    const FALLING: Self = Self(8 | 16);
    /// Before these tones, 一 can be ㄧˋ.
    const LEVEL: Self = Self(1 | 2 | 4 | 16);

    /// The tone of a code in 注音 with the standard keys. The first tone has no key, or a Space.
    pub fn of(code: &[u16]) -> Self {
        match code.last().map(|&key| u8::try_from(key).unwrap_or(0)) {
            Some(b'6') => Self::SECOND,
            Some(b'3') => Self(4),
            Some(b'4') => Self::FOURTH,
            Some(b'7') => Self::NEUTRAL,
            Some(_) => Self(1),
            None => Self(0),
        }
    }

    #[cfg(feature = "continuous")]
    pub fn add(&mut self, other: Self) {
        self.0 |= other.0;
    }

    fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

/// 一 has no other tone after 第 and inside a number, for example in 第一名 and 十一月.
const NUMBERS: &str = "第〇零一二三四五六七八九十百千萬億兆";
/// A digit after 一, for example in 一二月. Before 百, 千, 萬, and 億, 一 has its spoken tone.
const DIGITS: &str = "〇零一二三四五六七八九十";

const YI: u16 = 0x4e00; // 一
const BU: u16 = 0x4e0d; // 不

fn is_in(one: u16, list: &str) -> bool {
    char::from_u32(one.into()).is_some_and(|one| list.contains(one))
}

/// The last character of a phrase or of a word, with its typed tone. Only the character after it shows if this is its spoken tone.
#[derive(Clone, Copy, Debug, Default)]
pub struct Last {
    one: One,
    tones: Tones,
}

/// A long input has many phrases, so this takes only one byte.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum One {
    #[default]
    Other,
    Yi,
    /// 一 in a number
    Number,
    Bu,
}

impl Last {
    /// `before` is the text in front of the character. It can be empty.
    pub fn new(before: &[u16], word: &[u16], tones: Tones) -> Self {
        let one = match word.first() {
            Some(&YI) => One::Yi,
            Some(&BU) => One::Bu,
            _ => One::Other,
        };
        Self { one, tones }.after(before)
    }

    /// The next character can change the deduction.
    pub fn is_open(self) -> bool {
        self.one != One::Other
    }

    /// 一 in a number has no spoken tone.
    #[cfg(feature = "continuous")]
    pub fn is_number(self) -> bool {
        self.one == One::Number
    }

    /// The same character after this text
    pub fn after(mut self, before: &[u16]) -> Self {
        if self.one == One::Yi && before.last().is_some_and(|&last| is_in(last, NUMBERS)) {
            self.one = One::Number;
        }
        self
    }

    /// Is the typed tone the spoken one before this text? `next` has the tones of its first character.
    pub fn is_spoken(self, text: &[u16], next: Tones) -> bool {
        let falls = self.tones.has(Tones::SECOND) && next.has(Tones::FALLING);
        match self.one {
            One::Yi => !text.first().is_some_and(|&one| is_in(one, DIGITS)) && (falls || self.tones.has(Tones::FOURTH) && next.has(Tones::LEVEL)),
            One::Bu => falls,
            One::Number | One::Other => false,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Lists of the table of DIME. 一 has its real places, and most of the other lists are shorter.
    pub const LISTS: [(&str, &str); 19] = [
        ("u4", "意義易議亦益異藝億憶譯液役翼疫毅逸邑抑肄一翌"), ("u6", "遺疑移宜怡姨儀夷一"), ("u", "一"), ("su06", "年"), ("t;3", "場"),
        ("bp6", "人"), ("2j/4", "動洞凍棟"), ("u,4", "業葉頁夜"), ("2k7", "的"), ("g4", "是事"), ("u.3", "有"), ("2l4", "到"), ("ao3", "美每"),
        ("g6", "十時"), ("54", "致"), ("g/", "生"), ("z;6", "房"), ("y7", "子"), ("x96", "來"),
    ];
    /// Rows of the model: the context, the word, and the score
    pub const ROWS: [(&str, &str, f64); 98] = [
        ("", "的", -1.26), ("~的", "義", -4.51), ("~的", "議", -3.84), ("~的", "異", -4.59), ("~的", "藝", -4.12), ("的", "一", -2.1),
        ("", "義", -4.49), ("", "易", -4.26), ("", "議", -5.11), ("", "亦", -3.85), ("", "異", -4.84), ("", "藝", -5.49),
        ("", "億", -5.12), ("", "翌", -6.45), ("", "一", -1.88), ("", "翌年", -5.49), ("", "一年", -6.77), ("一", "年", -1.66),
        ("", "年", -2.58), ("", "是", -1.69), ("", "事", -3.05), ("~是", "義", -4.25), ("~是", "異", -5.17), ("~是", "藝", -4.37),
        ("是", "一", -1.15), ("~事", "亦", -4.94), ("事", "一", -1.87), ("", "議場", -5.34), ("~議", "場", -3.82), ("~藝", "場", -3.77),
        ("", "一場", -4.9), ("一", "場", -1.75), ("", "場", -3.43), ("", "有", -1.99), ("", "有義", -6.07), ("~有", "義", -4.44),
        ("~有", "易", -4.78), ("", "有異", -5.47), ("~有", "異", -3.43), ("有", "一", -1.17), ("", "義人", -6.78), ("~議", "人", -4.19),
        ("", "異人", -5.86), ("", "藝人", -4.41), ("~藝", "人", -2.49), ("~億", "人", -2.58), ("", "一人", -5.33), ("一", "人", -2.08),
        ("", "人", -2.32), ("", "到", -2.58), ("~到", "移", -5.19), ("到", "一", -2.59), ("", "移", -4.74), ("", "遺", -6.16),
        ("", "移動", -4.31), ("~移", "動", -1.84), ("", "一動", -5.82), ("一", "動", -3.91), ("", "一棟", -5.83), ("一", "棟", -2.67),
        ("", "動", -3.87), ("", "棟", -4.2), ("", "一夜", -5.87), ("一", "夜", -2.85), ("", "一頁", -5.65), ("一", "頁", -2.82),
        ("", "業", -4.82), ("", "夜", -4.08), ("", "頁", -4.01), ("", "美", -3.58), ("", "每", -2.8), ("美", "一", -2.3),
        ("", "每一", -4.83), ("每", "一", -0.87), ("", "時", -2.78), ("", "十", -3.6), ("時", "亦", -2.31), ("", "時藝", -6.42),
        ("~時", "一", -3.61), ("", "十億", -5.34), ("~十", "億", -3.55), ("", "十一", -4.57), ("~十", "一", -2.32), ("", "十一年", -5.34),
        ("", "一致", -4.34), ("~一", "致", -3.21), ("", "致", -4.4), ("易", "生", -1.34), ("", "藝生", -6.92), ("", "一生", -4.18),
        ("~一", "生", -3.47), ("", "生", -3.74),
        ("", "房", -4.3), ("", "子", -4.36), ("", "房子", -3.9), ("棟", "房子", -0.64), ("夜", "來", -0.77), ("", "來", -2.44),
    ];
    /// The keys of a text, and the text. The searches of 智慧選字 and 連打 have these tests.
    pub const TEXTS: [(&str, &str); 10] = [
        // A phrase of the model
        ("u6 54", "一致"), ("u4 g/", "一生"), ("u4 t;3", "一場"),
        // The best way has 一 as a word of its own, or at the end of a word. Without the rule, the text has 翌年, 議場, 藝人, 移動, 一頁, or 美意年.
        ("2k7 u4 su06", "的一年"), ("g4 u4 t;3", "是一場"), ("u.3 u4 bp6", "有一人"), ("u6 2j/4 z;6 y7", "一棟房子"), ("u6 u,4 x96", "一夜來"),
        ("ao3 u4 su06", "每一年"),
        // 一 in a number has only its usual tone.
        ("g6 u su06", "十一年"),
    ];

    #[test]
    fn a_code_shows_its_tone() {
        for (code, tone) in [("u", 1), ("ru,", 1), ("u ", 1), ("u6", 2), ("u3", 4), ("u4", 8), ("ek7", 16), ("", 0), ("永", 1)] {
            assert_eq!(Tones::of(&code.encode_utf16().collect::<Vec<_>>()), Tones(tone), "{code:?}");
        }
    }

    fn is_spoken(phrase: &[u16], at: usize, typed: Tones, next: Tones) -> bool {
        Last::new(&phrase[..at], &phrase[at..], typed).is_spoken(&phrase[at + 1..], next)
    }

    #[test]
    fn a_spoken_tone_depends_on_the_next_character() {
        // The phrase, the place of the character, and the correct ones of its typed tones 1, 2, 3, 4, and 5 (neutral) for each tone of the
        // next character
        let cases = [
            ("一生", 0, ["4", "4", "4", "2", "24"]),
            ("看一看", 1, ["4", "4", "4", "2", "24"]),
            ("一百", 0, ["4", "4", "4", "2", "24"]),
            ("統一體", 1, ["4", "4", "4", "2", "24"]),
            ("不要", 0, ["", "", "", "2", "2"]),
            ("要不要", 1, ["", "", "", "2", "2"]),
            // A number, the end of a phrase, and another character
            ("第一名", 1, [""; 5]),
            ("十一月", 1, [""; 5]),
            ("一二月", 0, [""; 5]),
            ("一一九", 0, [""; 5]),
            ("其他", 0, [""; 5]),
            ("一生", 1, [""; 5]),
            ("一𠮷", 0, ["4", "4", "4", "2", "24"]),
        ];
        for (phrase, at, right) in cases {
            let phrase: Vec<u16> = phrase.encode_utf16().collect();
            for (next, right) in (0..).zip(right) {
                let spoken = |typed: u8| is_spoken(&phrase, at, Tones(1 << typed), Tones(1 << next));
                let found: String = (0..5).filter(|&typed| spoken(typed)).map(|typed| (b'1' + typed) as char).collect();
                assert_eq!(found, right, "{} before tone {}", String::from_utf16_lossy(&phrase), next + 1);
            }
            // Nobody knows the tones.
            assert!(!is_spoken(&phrase, at, Tones::default(), Tones(8)) && !is_spoken(&phrase, at, Tones(2), Tones::default()));
        }
        // Without a typed tone, the next character can have each of its readings.
        assert!(is_spoken(&[YI, 0x500b], 0, Tones(2), Tones(1 | 8)) && is_spoken(&[YI, 0x500b], 0, Tones(8), Tones(1 | 8)));
    }
}
