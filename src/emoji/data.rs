//! The bytes of the emoji data. `scripts/build_emoji_data.py` makes them and describes the format.
//!
//! `Data::open` checks every number and every text one time. After that, no function can read outside the bytes.
use crate::ffi::{DAMAGED, NEWER};
use std::ops::Range;

const HEAD: usize = 48;
const FORMAT: u32 = 1;
/// The nine groups of Unicode, without "Component"
pub const GROUPS: u8 = 9;
const ROW: usize = 12;
const WORD: usize = 8;
const PLACE: usize = 2;

pub struct Data<'a> {
    rows: &'a [u8],
    words: &'a [u8],
    places: &'a [u8],
    text: &'a str,
}

pub struct Row<'a> {
    pub emoji: &'a str,
    pub name_en: &'a str,
    pub name_tw: &'a str,
    pub group: u8,
    pub version: u16,
}

fn u16_at(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

/// FNV-1a with 64 bits. It finds each single changed byte.
fn checksum<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    parts.into_iter().flatten().fold(0xcbf29ce484222325, |value, byte| (value ^ u64::from(*byte)).wrapping_mul(0x100000001b3))
}

/// Write the checksum into the head of new data.
pub fn sign(data: &mut [u8]) {
    let value = checksum([&data[..40], &data[HEAD..]]);
    data[40..HEAD].copy_from_slice(&value.to_le_bytes());
}

/// Take the next part with this number of entries.
fn part<'a>(rest: &mut &'a [u8], count: usize, size: usize) -> Option<&'a [u8]> {
    let (part, end) = rest.split_at_checked(count.checked_mul(size)?)?;
    *rest = end;
    Some(part)
}

impl<'a> Data<'a> {
    /// An error is the number of the C interface.
    pub fn open(bytes: &'a [u8]) -> Result<Self, i32> {
        if bytes.len() < HEAD || !bytes.starts_with(b"LIMEEMOJ") {
            return Err(DAMAGED);
        }
        if u32_at(bytes, 8) > FORMAT as usize {
            return Err(NEWER);
        }
        let data = Self::parts(bytes).ok_or(DAMAGED)?;
        if data.is_correct() { Ok(data) } else { Err(DAMAGED) }
    }

    fn parts(bytes: &'a [u8]) -> Option<Self> {
        let [format, _version, size, rows, words, places, text, notice] = std::array::from_fn(|i| u32_at(bytes, 8 + 4 * i));
        let (head, mut rest) = bytes.split_at(HEAD);
        let wanted = u64::from_le_bytes(head[40..].try_into().unwrap());
        if format != FORMAT as usize || size != bytes.len() || checksum([&head[..40], rest]) != wanted {
            return None;
        }
        let data = Self {
            rows: part(&mut rest, rows, ROW)?,
            words: part(&mut rest, words.checked_add(1)?, WORD)?,
            places: part(&mut rest, places, PLACE)?,
            text: std::str::from_utf8(part(&mut rest, text, 1)?).ok()?,
        };
        (rest.len() == notice).then_some(data)
    }

    /// The checksum is no protection against a file that somebody made with an error, so check the content too.
    fn is_correct(&self) -> bool {
        let good_row = |row| self.find_row(row).is_some_and(|row| !row.emoji.is_empty() && row.group < GROUPS);
        let entry = |word: usize| (u32_at(self.words, word * WORD), u32_at(self.words, word * WORD + 4));
        let good_word = |word: usize| {
            let ((start, first), (end, last)) = (entry(word), entry(word + 1));
            let places = || (first..last).map(|place| u16_at(self.places, place * PLACE));
            start < end
                && self.text.get(start..end).is_some()
                && first < last
                && last <= self.places.len() / PLACE
                && places().is_sorted_by(|a, b| a < b)
                && places().all(|row| row < self.row_count())
                // The word before is correct already.
                && (word == 0 || self.word(word - 1) < self.word(word))
        };
        (0..self.row_count()).all(good_row) && (0..self.word_count()).all(good_word)
    }

    pub fn row_count(&self) -> usize {
        self.rows.len() / ROW
    }

    pub fn word_count(&self) -> usize {
        self.words.len() / WORD - 1
    }

    fn find_row(&self, row: usize) -> Option<Row<'a>> {
        let entry = &self.rows[row * ROW..][..ROW];
        let mut end = u32_at(entry, 0);
        let mut next = |size: u8| {
            let start = end;
            end = start.checked_add(size.into())?;
            self.text.get(start..end)
        };
        let (emoji, name_en, name_tw) = (next(entry[4])?, next(entry[5])?, next(entry[6])?);
        Some(Row { emoji, name_en, name_tw, group: entry[7], version: u16_at(entry, 8) as u16 })
    }

    pub fn row(&self, row: usize) -> Row<'a> {
        self.find_row(row).unwrap()
    }

    pub fn word(&self, word: usize) -> &'a str {
        &self.text[u32_at(self.words, word * WORD)..u32_at(self.words, (word + 1) * WORD)]
    }

    /// The words that start with this text, or only the equal word
    pub fn find(&self, text: &str, whole: bool) -> Range<usize> {
        let first = |before: &dyn Fn(&str) -> bool| {
            let (mut low, mut high) = (0, self.word_count());
            while low < high {
                let middle = (low + high) / 2;
                if before(self.word(middle)) { low = middle + 1 } else { high = middle }
            }
            low
        };
        first(&|word| word < text)..first(&|word| if whole { word <= text } else { word < text || word.starts_with(text) })
    }

    /// The rows with one of these words
    pub fn places(&self, words: Range<usize>) -> impl Iterator<Item = usize> {
        let place = |word: usize| u32_at(self.words, word * WORD + 4);
        (place(words.start)..place(words.end)).map(|at| u16_at(self.places, at * PLACE))
    }
}
