//! The common parts of the two searches: the ways through a text and the words after a word.
//! docs/DESIGN_ONE_ENGINE.md, section 8, has the plan. This module does not depend on a platform or on an input method.
use crate::entry::{Entry, Result, Rows};
use crate::rank::{RARE_READING, deduction, rest};
use crate::selection::{Dictionary, character};
use crate::spoken::{Last, Tones};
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

/// One character, in one or two UTF-16 units. A list has many characters, so they need no memory of their own.
#[derive(Clone, Copy)]
pub struct Character([u16; 2]);

impl From<&[u16]> for Character {
    /// The first character of the text
    fn from(text: &[u16]) -> Self {
        let text = character(text);
        Self([text.first().copied().unwrap_or(0), text.get(1).copied().unwrap_or(0)])
    }
}

impl std::ops::Deref for Character {
    type Target = [u16];
    fn deref(&self) -> &[u16] {
        // A lower half is never 0.
        &self.0[..if self.0[1] == 0 { 1 } else { 2 }]
    }
}

/// One character that a part of the input can be
#[derive(Clone, Copy)]
pub struct Choice {
    pub word: Character,
    #[cfg_attr(not(feature = "continuous"), allow(dead_code))]
    pub grade: Match,
    /// The place in the list of the caller
    pub place: u32,
    /// The share of this reading of the character, as a logarithm. 0 if it is not known, or if the user selected the character.
    pub share: f64,
    /// The tones of this reading
    pub tones: Tones,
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
        sorted.sort_unstable_by_key(|&i| list[i as usize].word.0);
        Self { list, sorted }
    }

    pub fn list(&self) -> &[Choice] {
        &self.list
    }

    /// The choices in the order of their characters
    pub fn sorted(&self) -> impl Iterator<Item = &Choice> {
        self.sorted.iter().map(|&i| &self.list[i as usize])
    }

    pub fn get(&self, word: &[u16]) -> Option<&Choice> {
        let found = self.sorted.binary_search_by(|&i| (*self.list[i as usize].word).cmp(word));
        found.ok().map(|i| &self.list[self.sorted[i] as usize])
    }

    /// The phrases that have a character of this piece next, each one with this character. The piece has `keys` keys.
    pub fn continued<'a>(&'a self, phrases: impl Iterator<Item = &'a Partial>, keys: u8) -> impl Iterator<Item = Partial> {
        phrases.filter_map(move |phrase| {
            let one = self.get(phrase.next()).filter(|one| one.grade != Match::Contrary)?;
            Some(phrase.advance(keys, one))
        })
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
            } else if phrase.count() < LONGEST_PHRASE {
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
    start: u32,
    pub word: Rc<[u16]>,
    pub entry: Entry,
    /// The number of UTF-16 units and of characters that the input contains. They are small, because a long input has many phrases.
    offset: u8,
    count: u8,
    pub cuts: Cuts,
    /// The deductions for the readings of these characters. The model has no reading for the score of a phrase.
    pub reading: f64,
    /// One of these readings is rare.
    pub rare: bool,
    /// The tones of the first character
    pub first: Tones,
    /// The last character, and the values of `reading` and `rare` before it, see `spoken`.
    pub last: Last,
    reading_before: f32,
    rare_before: bool,
}

impl Partial {
    /// A phrase that starts with this character, which has `keys` keys
    pub fn new(start: usize, word: Rc<[u16]>, entry: Entry, keys: u8, first: &Choice) -> Self {
        let mut cuts = Cuts::default();
        cuts[0] = keys;
        // The sum starts with 0.0, so that a share of -0.0 has no effect.
        let (reading, rare) = (0.0 + deduction(first.share), first.share < RARE_READING);
        let (offset, last) = (first.word.len() as u8, Last::new(&[], &first.word, first.tones));
        Self { start: start as u32, word, entry, offset, count: 1, cuts, reading, rare, first: first.tones, last, reading_before: 0.0, rare_before: false }
    }

    /// The position before the first character
    pub fn start(&self) -> usize {
        self.start as usize
    }

    /// `reading` without the last character, if this is 一 or 不 with a deduction
    pub fn spoken(&self) -> Option<f64> {
        let before = f64::from(self.reading_before);
        // The value before has less digits, so a character without a deduction can have a very small difference.
        (self.last.is_open() && self.reading < before - 0.001).then_some(before)
    }

    /// The first character that the input does not contain yet
    pub fn next(&self) -> &[u16] {
        character(&self.word[usize::from(self.offset)..])
    }

    /// The input contains this number of characters.
    pub fn count(&self) -> usize {
        self.count.into()
    }

    /// The number of UTF-16 units after the characters that the input contains
    pub fn rest(&self) -> usize {
        self.word.len() - usize::from(self.offset)
    }

    /// The input contains all characters.
    pub fn complete(&self) -> bool {
        self.rest() == 0
    }

    /// The same phrase with its next character, which has `keys` keys.
    /// The phrase must not be complete, and it must have fewer than `LONGEST_PHRASE` characters now.
    fn advance(&self, keys: u8, one: &Choice) -> Self {
        let (before, rest) = self.word.split_at(self.offset.into());
        let spoken = self.spoken().filter(|_| self.last.is_spoken(rest, one.tones));
        let (reading, rare) = spoken.map_or((self.reading, self.rare), |before| (before, self.rare_before));
        let mut cuts = self.cuts;
        cuts[self.count()] = keys;
        Self {
            offset: self.offset + self.next().len() as u8,
            count: self.count + 1,
            cuts,
            reading: reading + deduction(one.share),
            rare: rare || one.share < RARE_READING,
            last: Last::new(before, &one.word, one.tones),
            reading_before: reading as f32,
            rare_before: rare,
            ..self.clone()
        }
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
    /// An empty word is a mark without a text. Nothing follows it, and an empty context has all words of the model.
    pub fn read(db: &mut impl Dictionary, word: &[u16]) -> Result<Self> {
        if word.is_empty() {
            return Ok(Self { rest: 0.0, rows: Rows::new() });
        }
        let mut rows = db.scan(word, &[])?;
        let rest = rest(&rows);
        if character(word) == word {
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
    /// The last word can end in 一 or 不 with a spoken tone. Then `score` with the second value added has no deduction for this tone.
    pub spoken: Option<(Last, f64)>,
    /// The values that only one of the searches needs
    pub more: T,
}

impl<T> Way<T> {
    /// The score of this way in front of a word. `first` has the tones of the first character of the word.
    pub fn before(&self, word: &[u16], first: Tones) -> f64 {
        match self.spoken {
            Some((last, more)) if last.is_spoken(word, first) => self.score + more,
            _ => self.score,
        }
    }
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
        for (word, contexts) in [("今", vec!["今", "~今"]), ("𠮷", vec!["𠮷", "~𠮷"]), ("今天", vec!["今天"]), ("", vec![])] {
            let mut db = Contexts(Vec::new());
            let found = Following::read(&mut db, &word.encode_utf16().collect::<Vec<_>>()).unwrap();
            assert_eq!(db.0.iter().map(|c| String::from_utf16(c).unwrap()).collect::<Vec<_>>(), contexts);
            assert_eq!(found.rows.len(), contexts.len());
            // The pairs of characters have no part in the rest.
            assert_eq!(found.rest, if word.is_empty() { 0.0 } else { 0.9f64.log10() });
        }
    }

    #[test]
    fn a_piece_finds_its_characters() {
        let word = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let choice = |(place, text)| Choice { word: word(text)[..].into(), grade: Match::Exact, place, share: 0.0, tones: Tones::default() };
        let piece = Piece::new((0..).zip(["天", "一", "𠮷", "人"]).map(choice).collect());
        let places = |list: Vec<&Choice>| list.iter().map(|one| one.place).collect::<Vec<_>>();
        assert_eq!(places(piece.list().iter().collect()), [0, 1, 2, 3]);
        assert_eq!(places(piece.sorted().collect()), [1, 3, 0, 2]);
        assert_eq!(piece.get(&word("𠮷")).map(|one| one.place), Some(2));
        assert_eq!(piece.list().iter().map(|one| one.word.len()).collect::<Vec<_>>(), [1, 1, 2, 1]);
        assert!(piece.get(&word("地")).is_none() && piece.get(&[]).is_none());
        assert!(Piece::default().get(&word("天")).is_none());
    }

    #[test]
    fn a_phrase_takes_one_character_of_each_piece() {
        let word = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let choice = |text, grade, share| Choice { word: word(text)[..].into(), grade, place: 0, share, tones: Tones::default() };
        let piece = |text, grade, share| Piece::new(vec![choice(text, grade, share)]);
        let next = |phrase: &Partial, keys, piece: Piece| piece.continued([phrase].into_iter(), keys).next();
        let first = Partial::new(3, word("今𠮷天").into(), Entry::default(), 2, &choice("今", Match::Exact, 0.0));
        assert!(next(&first, 1, piece("天", Match::Exact, 0.0)).is_none());
        assert!(next(&first, 4, piece("𠮷", Match::Contrary, 0.0)).is_none());
        let second = next(&first, 4, piece("𠮷", Match::InPhrase, -0.25)).unwrap();
        assert!(!second.complete() && !second.rare);
        let third = next(&second, 1, piece("天", Match::Exact, -1.0)).unwrap();
        assert!(third.complete() && third.rare);
        // The deduction for a rare reading counts two times.
        assert_eq!((first.reading, second.reading, third.reading), (0.0, -0.25, -2.25));
        // A long input has thousands of phrases.
        assert!(size_of::<Partial>() <= 64);
        assert_eq!((third.start, third.count, third.offset, third.cuts), (3, 3, 4, [2, 4, 1, 0, 0, 0, 0, 0]));
    }

    /// 一 with ㄧˋ is right before 生, and 一 with ㄧˊ is not. The deduction then goes away, also the mark for a rare reading.
    #[test]
    fn a_spoken_tone_has_no_deduction() {
        let word = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let tones = |code: &str| Tones::of(&word(code));
        for (code, reading, rare) in [("u4", -0.5, false), ("u6", -2.5, true)] {
            let choice = |text, share, code| Choice { word: word(text)[..].into(), grade: Match::Exact, place: 0, share, tones: tones(code) };
            let next = |phrase: &Partial, one| Piece::new(vec![one]).continued([phrase].into_iter(), 2).next().unwrap();
            let first = Partial::new(0, word("這一生").into(), Entry::default(), 2, &choice("這", -0.25, "5k4"));
            let second = next(&first, choice("一", -1.0, code));
            assert_eq!((second.reading, second.rare, second.spoken(), second.first), (-2.25, true, Some(-0.25), tones("5k4")));
            assert_eq!(first.spoken(), None);
            let third = next(&second, choice("生", -0.25, "g/"));
            assert_eq!((third.reading, third.rare), (reading, rare), "{code}");
            // The end of a way before the next word
            let way = Way { word: word("一")[..].into(), score: -4.0, start: 0, prior: 0, spoken: Some((Last::new(&[], &word("一"), tones(code)), 1.5)), more: () };
            assert_eq!(way.before(&word("生"), tones("g/")), if rare { -4.0 } else { -2.5 });
        }
    }

    #[test]
    fn a_way_goes_back_to_the_first_position() {
        let way = |word: &str, start, prior| Way { word: word.encode_utf16().collect(), score: 0.0, start, prior, spoken: None, more: () };
        let ways = [vec![], vec![way("今", 0, 0)], vec![way("天", 1, 0), way("今天", 0, 0)], vec![way("氣", 2, 1), way("天氣", 1, 0)]];
        let text = |way: &Way<()>, first| -> Vec<_> {
            back(3, way, first, |position| &ways[position]).map(|(end, way)| (end, String::from_utf16(&way.word).unwrap())).collect()
        };
        assert_eq!(text(&ways[3][0], 0), [(3, "氣".into()), (2, "今天".into())]);
        assert_eq!(text(&ways[3][1], 0), [(3, "天氣".into()), (1, "今".into())]);
        assert_eq!(text(&ways[3][1], 1), [(3, "天氣".into())]);
    }
}
