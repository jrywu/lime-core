//! The common parts of the two searches: the ways through a text and the words after a word.
//! docs/DESIGN_ONE_ENGINE.md, section 8, has the plan. This module does not depend on a platform or on an input method.
use crate::entry::{Entry, Result, Rows};
use crate::rank::rest;
use crate::selection::{Dictionary, character};
use std::rc::Rc;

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
