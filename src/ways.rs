//! The common parts of the two searches: the ways through a text and the words after a word.
//! docs/DESIGN_ONE_ENGINE.md, section 8, has the plan. This module does not depend on a platform or on an input method.
use crate::entry::{Entry, Result, Rows};
use crate::rank::rest;
use crate::selection::{Dictionary, Word, character};
use std::rc::Rc;

/// How a character or a row agrees with the typed keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(not(feature = "continuous"), allow(dead_code))] // Only 連打 has the other grades.
pub enum Match {
    Exact,
    /// The character is correct only after another character of the same phrase.
    InPhrase,
    /// The keys are correct, but the user typed another tone.
    Contrary,
}

/// One character that a part of the input can be
pub struct Choice {
    pub word: Word,
    #[cfg_attr(not(feature = "continuous"), allow(dead_code))]
    pub grade: Match,
    /// The place in the list of the caller
    pub place: u32,
    /// The share of this reading of the character, as a logarithm. 0 if it is not known, or if the user selected the character.
    pub share: f64,
}

/// The characters that one part of the input can be. 智慧選字 has one piece for each unit.
#[derive(Default)]
pub struct Piece {
    /// In the order of the table, each character one time
    list: Vec<Choice>,
    /// The places in `list`, in the order of the characters
    sorted: Vec<u32>,
}

impl Piece {
    pub fn new(list: Vec<Choice>) -> Self {
        let mut sorted: Vec<_> = (0..list.len() as u32).collect();
        sorted.sort_unstable_by(|&a, &b| list[a as usize].word.cmp(&list[b as usize].word));
        Self { list, sorted }
    }

    #[cfg_attr(not(feature = "continuous"), allow(dead_code))]
    pub fn list(&self) -> &[Choice] {
        &self.list
    }

    /// The choices in the order of their characters
    pub fn sorted(&self) -> impl Iterator<Item = &Choice> {
        self.sorted.iter().map(|&i| &self.list[i as usize])
    }

    pub fn get(&self, word: &[u16]) -> Option<&Choice> {
        let found = self.sorted.binary_search_by(|&i| self.list[i as usize].word.as_slice().cmp(word));
        found.ok().map(|i| &self.list[self.sorted[i] as usize])
    }

    /// The phrases that have a character of this piece next, each one with this character. The piece has `keys` keys.
    pub fn continued<'a>(&'a self, phrases: impl Iterator<Item = &'a Partial>, keys: u8) -> impl Iterator<Item = Partial> {
        let has = |next: &[u16]| self.get(next).is_some_and(|one| one.grade != Match::Contrary);
        phrases.filter_map(move |phrase| phrase.advance(keys, has))
    }
}

/// The part of a search that depends on its purpose: 智慧選字 or 連打
pub trait Rules {
    /// Add the characters of a piece as words. The piece starts at the position `start`.
    fn characters(&mut self, start: usize, piece: &Piece) -> Result<()>;
    /// The phrases at the position `start` that the piece continues, see `Piece::continued`
    fn phrases(&mut self, start: usize, piece: &Piece) -> Result<Vec<Partial>>;
    /// Add a phrase that is complete now.
    fn complete(&mut self, phrase: Partial) -> Result<()>;
    /// Keep a phrase for the pieces after this one.
    fn keep(&mut self, phrase: Partial);
}

/// Find all words for a new position. `pieces` are the pieces that end there, with their start.
pub fn extend(rules: &mut impl Rules, pieces: &[(usize, Rc<Piece>)]) -> Result<()> {
    for (start, piece) in pieces {
        rules.characters(*start, piece)?;
        for phrase in rules.phrases(*start, piece)? {
            if phrase.complete() {
                rules.complete(phrase)?;
            } else if phrase.count < LONGEST_PHRASE {
                rules.keep(phrase);
            }
        }
    }
    Ok(())
}

/// The number of characters of the longest phrase
pub const LONGEST_PHRASE: usize = 8;

/// The number of keys of each character of a word
pub type Cuts = [u8; LONGEST_PHRASE];

/// A phrase whose first characters fit the input
#[derive(Clone)]
pub struct Partial {
    pub start: usize,
    pub word: Rc<[u16]>,
    pub entry: Entry,
    /// The number of UTF-16 units and of characters that the input contains
    pub offset: usize,
    pub count: usize,
    pub cuts: Cuts,
}

impl Partial {
    /// A phrase that starts with a character of `length` units and of `keys` keys
    pub fn new(start: usize, word: Rc<[u16]>, entry: Entry, length: usize, keys: u8) -> Self {
        let mut cuts = Cuts::default();
        cuts[0] = keys;
        Self { start, word, entry, offset: length, count: 1, cuts }
    }

    /// The first character that the input does not contain yet
    pub fn next(&self) -> &[u16] {
        character(&self.word[self.offset..])
    }

    /// The input contains all characters.
    pub fn complete(&self) -> bool {
        self.offset == self.word.len()
    }

    /// The same phrase with its next character, if the next piece has this character. The piece has `keys` keys.
    /// The phrase must not be complete, and it must have fewer than `LONGEST_PHRASE` characters now.
    pub fn advance(&self, keys: u8, has: impl Fn(&[u16]) -> bool) -> Option<Self> {
        let next = self.next();
        has(next).then(|| {
            let mut cuts = self.cuts;
            cuts[self.count] = keys;
            Self { offset: self.offset + next.len(), count: self.count + 1, cuts, ..self.clone() }
        })
    }
}

/// The rows of the model after one word
pub struct Following {
    /// The deduction for all words without a row here
    pub rest: f64,
    /// The pairs of words, and then the pairs of characters. A word can appear two times.
    pub rows: Rows,
}

impl Following {
    pub fn read(db: &mut impl Dictionary, word: &[u16]) -> Result<Self> {
        let mut rows = db.scan(word, &[])?;
        let rest = rest(&rows);
        if !word.is_empty() && character(word) == word {
            // The pairs of characters from the texts of the model
            rows.extend(db.scan(&[&[b'~' as u16], word].concat(), &[])?);
        }
        Ok(Self { rest, rows })
    }
}

/// A way from the start of the text to one position: the last word, and the way before it
#[derive(Clone)]
pub struct Way<T> {
    pub word: Rc<[u16]>,
    /// The score of all words of the way
    pub score: f64,
    /// The position before the last word
    pub start: usize,
    /// The number of the way before the last word, at the position `start`
    pub prior: usize,
    /// The values that only one of the searches needs
    pub more: T,
}

/// This way and all ways before it, from the end to the position `first`, each one with its end.
/// `ways` gives the ways at a position.
pub fn back<'a, T: 'a>(
    end: usize,
    way: &'a Way<T>,
    first: usize,
    ways: impl Fn(usize) -> &'a [Way<T>],
) -> impl Iterator<Item = (usize, &'a Way<T>)> {
    std::iter::successors(Some((end, way)), move |(end, way)| {
        debug_assert!(way.start < *end);
        (way.start > first).then(|| (way.start, &ways(way.start)[way.prior]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Entry;

    /// Each context has the row 天 with another score.
    struct Contexts(Vec<Vec<u16>>);
    impl Dictionary for Contexts {
        fn lookup(&mut self, _: &[u16]) -> Result<Entry> {
            Ok(Entry::default())
        }
        fn scan(&mut self, context: &[u16], _: &[u16]) -> Result<Rows> {
            self.0.push(context.to_vec());
            Ok(vec![(vec![0x5929], Entry { base: -(self.0.len() as f64), ..Entry::default() })])
        }
    }

    #[test]
    fn only_one_character_has_pairs_of_characters() {
        for (word, contexts) in [("今", vec!["今", "~今"]), ("𠮷", vec!["𠮷", "~𠮷"]), ("今天", vec!["今天"]), ("", vec![""])] {
            let mut db = Contexts(Vec::new());
            let found = Following::read(&mut db, &word.encode_utf16().collect::<Vec<_>>()).unwrap();
            assert_eq!(db.0.iter().map(|c| String::from_utf16(c).unwrap()).collect::<Vec<_>>(), contexts);
            assert_eq!(found.rows.len(), contexts.len());
            // The pairs of characters have no part in the rest.
            assert_eq!(found.rest, 0.9f64.log10());
        }
    }

    #[test]
    fn a_piece_finds_its_characters() {
        let word = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let choice = |(place, text)| Choice { word: word(text), grade: Match::Exact, place, share: 0.0 };
        let piece = Piece::new((0..).zip(["天", "一", "𠮷", "人"]).map(choice).collect());
        let places = |list: Vec<&Choice>| list.iter().map(|one| one.place).collect::<Vec<_>>();
        assert_eq!(places(piece.list().iter().collect()), [0, 1, 2, 3]);
        assert_eq!(places(piece.sorted().collect()), [1, 3, 0, 2]);
        assert_eq!(piece.get(&word("𠮷")).map(|one| one.place), Some(2));
        assert!(piece.get(&word("地")).is_none() && piece.get(&[]).is_none());
        assert!(Piece::default().get(&word("天")).is_none());
    }

    #[test]
    fn a_phrase_takes_one_character_of_each_piece() {
        let word = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let first = Partial::new(3, word("今𠮷天").into(), Entry::default(), 1, 2);
        assert!(first.advance(1, |next| *next == *word("天")).is_none());
        let second = first.advance(4, |next| *next == *word("𠮷")).unwrap();
        assert!(!second.complete());
        let third = second.advance(1, |next| *next == *word("天")).unwrap();
        assert!(third.complete());
        assert_eq!((third.start, third.count, third.offset, third.cuts), (3, 3, 4, [2, 4, 1, 0, 0, 0, 0, 0]));
    }

    #[test]
    fn a_way_goes_back_to_the_first_position() {
        let way = |word: &str, start, prior| Way { word: word.encode_utf16().collect(), score: 0.0, start, prior, more: () };
        let ways = [vec![], vec![way("今", 0, 0)], vec![way("天", 1, 0), way("今天", 0, 0)], vec![way("氣", 2, 1), way("天氣", 1, 0)]];
        let text = |way: &Way<()>, first| -> Vec<_> {
            back(3, way, first, |position| &ways[position]).map(|(end, way)| (end, String::from_utf16(&way.word).unwrap())).collect()
        };
        assert_eq!(text(&ways[3][0], 0), [(3, "氣".into()), (2, "今天".into())]);
        assert_eq!(text(&ways[3][1], 0), [(3, "天氣".into()), (1, "今".into())]);
        assert_eq!(text(&ways[3][1], 1), [(3, "天氣".into())]);
    }
}
