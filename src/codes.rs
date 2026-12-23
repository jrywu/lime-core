//! The part of the 連打 search that depends on the input method: the characters for one piece of
//! the keys, and the rows of the table for the full keys. Everything else is in continuous.rs.
use crate::entry::Result;
use crate::selection::single;

pub type Word = Vec<u16>;

/// A row of the table of an input method.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub code: Word,
    pub word: Word,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Column {
    Code,
    /// The code without tones.
    Code3r,
}

/// The table of an input method. The rows come in the order of the table.
pub trait Table {
    /// The number of keys of the longest code of one character in this column.
    fn longest(&self, column: Column) -> usize;
    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>>;
}

/// The codes of the table that the search for these keys reads, in one list. A host can then read them
/// together. An idle key can make one more code necessary, so the list is not always complete.
pub fn wanted(phonetic: bool, longest: usize, keys: &[u16]) -> Vec<Word> {
    let mut seen = std::collections::HashSet::new();
    let mut codes = Vec::new();
    let mut add = |code: Word| {
        if !code.is_empty() && seen.insert(code.clone()) {
            codes.push(code);
        }
    };
    for end in 1..=keys.len() {
        for start in (0..end).rev() {
            let part = &keys[start..end];
            let code = if phonetic { bare(part) } else { part.to_vec() };
            // A tone divides two pieces. Space can be a key without an effect.
            let divided = phonetic && part[..part.len() - 1].iter().any(|&key| tone(key) && key != SPACE);
            if divided || code.len() > longest {
                break;
            }
            add(code);
        }
        add(if phonetic { bare(&keys[..end]) } else { keys[..end].to_vec() });
    }
    codes
}

/// The code without its tones
pub fn bare(keys: &[u16]) -> Word {
    keys.iter().copied().filter(|&key| !tone(key)).collect()
}

/// How a character or a row agrees with the typed keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    Exact,
    /// The character is correct only after another character of the same phrase.
    InPhrase,
    /// The keys are correct, but the user typed another tone.
    Contrary,
}

/// An input method.
pub trait Codes {
    fn longest(&self) -> usize;
    /// Can a code start with this key? A result must not end before a key that cannot start a code.
    fn starts(&self, _key: u16) -> bool {
        true
    }
    /// Has the last of these keys no effect? The answer depends only on these keys, so it stays the same
    /// when other keys follow.
    fn idle(&mut self, _keys: &[u16]) -> Result<bool> {
        Ok(false)
    }
    /// The characters for one piece, each one time, in the order of the table.
    fn piece(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>>;
    /// The rows for these keys as one code. A row can be a character, a symbol, or a phrase.
    /// A phrase row is `Contrary` if the code does not show that the typed tones are correct.
    /// The search then compares its characters with the pieces.
    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>>;
}

/// Keep each word one time, at its first place and with its best match.
fn distinct(rows: impl Iterator<Item = (Word, Match)>) -> Vec<(Word, Match)> {
    let mut found: Vec<(Word, Match)> = Vec::new();
    let mut places = std::collections::HashMap::new();
    for (word, grade) in rows {
        match places.get(&word) {
            Some(&place) => {
                let old: &mut (Word, Match) = &mut found[place];
                old.1 = old.1.min(grade);
            }
            None => {
                places.insert(word.clone(), found.len());
                found.push((word, grade));
            }
        }
    }
    found
}

pub fn one_character(word: &[u16]) -> bool {
    char::decode_utf16(word.iter().copied()).count() == 1
}

/// Dayi, Array, Cangjie, and all other tables without tones.
pub struct Plain<T>(pub T);

impl<T: Table> Codes for Plain<T> {
    fn longest(&self) -> usize {
        self.0.longest(Column::Code)
    }

    fn piece(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let rows = self.direct(keys)?;
        Ok(rows.into_iter().filter(|(word, _)| one_character(word)).collect())
    }

    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let rows = self.0.rows(Column::Code, keys)?;
        Ok(distinct(rows.into_iter().map(|row| (row.word, Match::Exact))))
    }
}

/// The phonetic table. `code` has the tones, and `code3r` has no tones. A first tone has no key in
/// `code`, and the user can type Space for it.
pub struct Phonetic<T>(pub T);

const SPACE: u16 = b' ' as u16;
const NEUTRAL: u16 = b'7' as u16;

fn tone(key: u16) -> bool {
    [b'3', b'4', b'6', b'7', b' '].iter().any(|&t| u16::from(t) == key)
}

/// The sounds and the typed tone. A tone ends a syllable, so another place gives no result.
fn syllable(keys: &[u16]) -> Option<(&[u16], Option<u16>)> {
    let (body, end) = match keys {
        [body @ .., last] if tone(*last) => (body, Some(*last)),
        _ => (keys, None),
    };
    (!body.is_empty() && !body.iter().any(|&key| tone(key))).then_some((body, end))
}

fn grade(row: &Row, body: &[u16], typed: Option<u16>) -> Match {
    match typed {
        None => Match::Exact,
        Some(SPACE) if row.code == body => Match::Exact,
        Some(end) if row.code.split_last() == Some((&end, body)) => Match::Exact,
        // Many characters lose their tone after the first syllable of a phrase.
        Some(NEUTRAL) => Match::InPhrase,
        Some(_) => Match::Contrary,
    }
}

impl<T: Table> Codes for Phonetic<T> {
    fn longest(&self) -> usize {
        self.0.longest(Column::Code3r) + 1
    }

    fn starts(&self, key: u16) -> bool {
        !tone(key)
    }

    /// Space is the first tone of the syllable before it only if the user typed the tone or Space of each
    /// earlier syllable. Otherwise the user types no tones, and Space must not remove the results.
    /// This is the rule of LIME.
    fn idle(&mut self, keys: &[u16]) -> Result<bool> {
        let Some((&SPACE, before)) = keys.split_last() else {
            return Ok(false);
        };
        for part in before.split(|&key| tone(key)).filter(|part| !part.is_empty()) {
            // More than one syllable without a tone between them.
            if self.piece(part)?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The rows for a single symbol, for example ㄋ, are no syllables. All of them have one key. Some
    /// characters are not in the main blocks of Unicode, for example 〇.
    fn piece(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let Some((body, end)) = syllable(keys) else {
            return Ok(Vec::new());
        };
        let rows = self.0.rows(Column::Code3r, body)?.into_iter();
        let characters = rows.filter(|row| single(&row.word) || (body.len() > 1 && one_character(&row.word)));
        Ok(distinct(characters.map(|row| {
            let grade = grade(&row, body, end);
            (row.word, grade)
        })))
    }

    /// The code of a phrase has no tones.
    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let bare = bare(keys);
        if bare.is_empty() {
            return Ok(Vec::new());
        }
        let typed = syllable(keys);
        let rows = self.0.rows(Column::Code3r, &bare)?.into_iter();
        Ok(distinct(rows.filter_map(|row| {
            let grade = match (one_character(&row.word), typed) {
                (true, Some((body, end))) => grade(&row, body, end),
                (true, None) => return None,
                (false, _) if bare == keys => Match::Exact,
                (false, _) => Match::Contrary,
            };
            Some((row.word, grade))
        })))
    }
}
