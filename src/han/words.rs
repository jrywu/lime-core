//! The words of the 繁簡 conversion. The longest word at each place wins over the single characters.
//!
//! `scripts/build_han_words.py` makes `words.bin` and describes its format. The data has no index that the start of the
//! library must build. A conversion reads the numbers at the start of its direction, and then it only searches.
use super::pairs;

static DATA: &[u8] = include_bytes!("words.bin");

/// The longest word that a bit of the format permits
const LONGEST: usize = 16;

fn number(data: &[u8], place: usize) -> usize {
    usize::from(u16::from_le_bytes([data[2 * place], data[2 * place + 1]]))
}

/// Rows of one length, in the order of their words
#[derive(Clone, Copy, Default)]
struct Rows {
    data: &'static [u8],
    length: usize,
    /// The numbers of a row: the word, and its result if it has one
    size: usize,
}

impl Rows {
    /// The place of the row for the start of the text
    fn find(&self, text: &[char]) -> Option<usize> {
        let (mut low, mut high) = (0, self.data.len() / (2 * self.size.max(1)));
        while low < high {
            let middle = (low + high) / 2;
            let row = (0..self.length).map(|place| number(self.data, middle * self.size + place));
            match row.cmp(text[..self.length].iter().map(|&character| character as usize)) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => return Some(middle * self.size),
            }
        }
        None
    }

    fn result(&self, row: usize) -> impl Iterator<Item = char> {
        let data = self.data;
        // The data has no surrogates, so each number is a character.
        (row + self.length..row + self.size).filter_map(move |place| char::from_u32(number(data, place) as u32))
    }
}

/// The words of one direction
struct Words {
    pairs: &'static super::Pairs,
    /// Each first character, and a bit for each length of its words
    first: Rows,
    /// For each length: the rows with a result, and the rows that take the results of their single characters
    rows: [[Rows; 2]; LONGEST],
}

impl Words {
    fn new(direction: i32) -> Option<Self> {
        let mut data = DATA;
        for number in 1..=2 {
            let (words, end) = Self::read(pairs(number)?, data);
            if number == direction {
                return Some(words);
            }
            data = &data[end..];
        }
        None
    }

    /// The words at the start of the data, and the place of the next direction
    fn read(pairs: &'static super::Pairs, data: &'static [u8]) -> (Self, usize) {
        let (first, longest) = (number(data, 0), number(data, 1));
        let mut place = 2 * (2 + 2 * longest);
        let mut part = |length, size, count| {
            let start = place;
            place += 2 * size * count;
            Rows { data: &data[start..place], length, size }
        };
        let first = part(1, 2, first);
        let mut rows = [[Rows::default(); 2]; LONGEST];
        for (index, rows) in rows.iter_mut().enumerate().take(longest) {
            let length = index + 1;
            *rows = [
                part(length, 2 * length, number(data, 2 + 2 * index)),
                part(length, length, number(data, 3 + 2 * index)),
            ];
        }
        (Self { pairs, first, rows }, place)
    }

    fn character(&self, character: char) -> char {
        let row = self.rows[0][0];
        let own = row.find(&[character]).and_then(|place| row.result(place).next());
        own.unwrap_or_else(|| super::convert(self.pairs, character))
    }

    /// Write the result of the longest word at the start of the text. Return its length, or 0 without a word.
    fn word(&self, text: &[char], output: &mut Vec<char>) -> usize {
        let Some(row) = self.first.find(text) else { return 0 };
        let lengths = number(self.first.data, row + 1);
        for length in (2..=text.len().min(LONGEST)).rev().filter(|length| lengths >> (length - 1) & 1 == 1) {
            let [changed, plain] = &self.rows[length - 1];
            if let Some(row) = changed.find(text) {
                output.extend(changed.result(row));
                return length;
            }
            if plain.find(text).is_some() {
                output.extend(text[..length].iter().map(|&character| self.character(character)));
                return length;
            }
        }
        0
    }
}

/// The result always has as many characters as the text.
pub fn convert(direction: i32, text: &[char]) -> Option<Vec<char>> {
    if direction == 0 {
        return Some(text.to_vec());
    }
    let words = Words::new(direction)?;
    let mut output = Vec::with_capacity(text.len());
    while let Some(&character) = text.get(output.len()) {
        if words.word(&text[output.len()..], &mut output) == 0 {
            output.push(words.character(character));
        }
    }
    Some(output)
}

/// All rows of a direction: the word, and its result. For each length: the rows with a result, and the others.
#[cfg(test)]
pub fn rows(direction: i32) -> Vec<[Vec<(String, String)>; 2]> {
    let words = Words::new(direction).unwrap();
    let text = |data, place, length| -> String {
        (place..place + length).map(|place| char::from_u32(number(data, place) as u32).unwrap()).collect()
    };
    let all = |rows: Rows| {
        let places = (0..rows.data.len() / 2).step_by(rows.size.max(1));
        places.map(|place| {
            let word = text(rows.data, place, rows.length);
            let result = match rows.size > rows.length {
                true => text(rows.data, place + rows.length, rows.length),
                false => word.chars().map(|character| words.character(character)).collect(),
            };
            (word, result)
        })
        .collect()
    };
    words.rows.map(|rows| rows.map(all)).into()
}
