//! The search through a text: the positions, the ways to each one, the words that end there, and the words after a way.
//! 智慧選字 (selection.rs) and 連打 (continuous.rs) use it. Each one gives its input, its rules, and a view of the result.
//! docs/DESIGN_ONE_ENGINE.md, section 2, has the design. This module does not depend on a platform or on an input method.
use crate::entry::{Entry, Result, Rows};
use crate::rank::{RARE_READING, deduction, highest, rest};
use crate::selection::{Dictionary, character};
use crate::spoken::{Last, Tones};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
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
    reading_before: f64,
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
        (self.last.is_open() && self.reading < self.reading_before).then_some(self.reading_before)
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
            reading_before: reading,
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

/// The score of a word after another word
#[derive(Clone, Copy)]
pub struct Pair {
    pub score: f64,
    /// The number of the way that ends with the first word
    pub way: u32,
    pub taught: bool,
}

/// The best pair of each word
enum Pairs {
    /// The pairs of one way, in the order of the words. The database gives them nearly in this order, so the list is fast to make.
    Sorted(Vec<(Vec<u16>, Pair)>),
    /// The pairs of several ways. A sort of all of them takes more time than this table.
    Joined(HashMap<Vec<u16>, Pair>),
}

/// The words after one way, or after all ways of a position together. 連打 has one table for each way, because it needs several results.
/// 智慧選字 needs only the best way to each word, so one table has all ways of a position, and the scores contain the ones of the ways.
pub struct Next {
    /// The best score for a word without a pair, and the way that it belongs to
    pub rest: f64,
    pub way: usize,
    pairs: Pairs,
    /// The best pair that the user taught. Another pair can be better before its deduction. In the list of one way, only the words with
    /// two pairs are here.
    taught: HashMap<Vec<u16>, Pair>,
}

/// The best way to a word
pub struct Joined {
    pub score: f64,
    pub way: usize,
    /// A pair gave the score.
    pub linked: bool,
}

impl Default for Next {
    fn default() -> Self {
        Self::one(0, 0.0, Vec::new())
    }
}

/// Keep the better pair of a word. The first one stays if two are equal.
fn keep(table: &mut HashMap<Vec<u16>, Pair>, word: Vec<u16>, pair: Pair) {
    let best = table.entry(word).or_insert(pair);
    if pair.score > best.score {
        *best = pair;
    }
}

impl Next {
    /// The words after one way. A word can have two pairs, see `Following`.
    pub fn one(way: usize, rest: f64, mut pairs: Vec<(Vec<u16>, Pair)>) -> Self {
        let mut taught = HashMap::new();
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        pairs.dedup_by(|(next, pair), (word, best)| {
            let same = next == word;
            if same {
                for one in [*best, *pair].into_iter().filter(|one| one.taught) {
                    keep(&mut taught, word.clone(), one);
                }
                if pair.score > best.score {
                    *best = *pair;
                }
            }
            same
        });
        Self { rest, way, pairs: Pairs::Sorted(pairs), taught }
    }

    /// The words after several ways. `way` has the best score `rest` for a word without a pair. The first pair of a word counts if two
    /// are equal.
    pub fn joined(way: usize, rest: f64, pairs: Vec<(Vec<u16>, Pair)>) -> Self {
        let (mut all, mut taught) = (HashMap::with_capacity(pairs.len()), HashMap::new());
        for (word, pair) in pairs {
            if pair.taught {
                keep(&mut taught, word.clone(), pair);
            }
            keep(&mut all, word, pair);
        }
        Self { rest, way, pairs: Pairs::Joined(all), taught }
    }

    /// The words after one way, each one time
    #[cfg(feature = "continuous")]
    pub fn words(&self) -> &[(Vec<u16>, Pair)] {
        if let Pairs::Sorted(list) = &self.pairs { list } else { &[] }
    }

    pub fn pair(&self, word: &[u16]) -> Option<Pair> {
        match &self.pairs {
            Pairs::Sorted(list) => list.binary_search_by(|(one, _)| one.as_slice().cmp(word)).ok().map(|i| list[i].1),
            Pairs::Joined(table) => table.get(word).copied(),
        }
    }

    /// The best score of a word. `front` is the score of the ways, if the table does not contain it. `base` is the score of the word alone, with
    /// its deductions. `pair` is the best pair of the word, see `pair`. The model has no reading for a pair, so the score gets the deduction
    /// `reading`, but a pair that the user taught does not.
    /// The order of the sums has an effect on the last digit, and so on the order of texts that are nearly equal.
    pub fn join(&self, front: f64, word: &[u16], base: f64, pair: Option<Pair>, reading: f64) -> Joined {
        let mut best = Joined { score: front + base + self.rest, way: self.way, linked: false };
        let Some(mut pair) = pair else { return best };
        if !pair.taught && reading < 0.0 {
            pair.score += reading;
            if let Some(taught) = self.taught.get(word).filter(|taught| taught.score > pair.score) {
                pair = *taught;
            }
        }
        let score = highest(best.score, front + pair.score, 0.0);
        if score > best.score {
            best = Joined { score, way: pair.way as usize, linked: true };
        }
        best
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

/// A position in the text: what ends here, and what the next positions need of it
pub struct Position<T, M> {
    pub paths: Vec<Way<T>>,
    /// The phrases that need more text
    pub longer: Vec<Partial>,
    /// The pieces that end here, with their start position. A position of 智慧選字 has one.
    pub pieces: Vec<(usize, Rc<Piece>)>,
    /// The values that only one of the searches needs
    pub more: M,
}

impl<T, M> Position<T, M> {
    pub fn new(more: M) -> Self {
        Self { paths: Vec::new(), longer: Vec::new(), pieces: Vec::new(), more }
    }
}

/// The positions of one text. The first one is before the text, and each part of the input adds one. The work for the parts that stay the
/// same stays.
pub struct Positions<T, M>(Vec<Position<T, M>>);

impl<T, M: Default> Default for Positions<T, M> {
    fn default() -> Self {
        Self(vec![Position::new(M::default())])
    }
}

impl<T, M> Deref for Positions<T, M> {
    type Target = [Position<T, M>];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T, M> DerefMut for Positions<T, M> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<T, M: Default> Positions<T, M> {
    /// The number of the last position. It is also the number of the parts of the input.
    pub fn end(&self) -> usize {
        self.0.len() - 1
    }

    pub fn push(&mut self, position: Position<T, M>) {
        self.0.push(position);
    }

    /// Keep the work for this number of parts.
    #[cfg(feature = "continuous")]
    pub fn keep(&mut self, end: usize) {
        self.0.truncate(end + 1);
    }

    /// Forget the text. `first` is the state in front of the next one.
    pub fn restart(&mut self, first: M) {
        *self = Self(vec![Position::new(first)]);
    }

    /// The input starts at the last position, so this one becomes the first one.
    #[cfg(feature = "continuous")]
    pub fn begin(&mut self) {
        self.0.drain(..self.0.len() - 1);
    }

    /// This way and all ways before it, from the position `end` to the position `first`, each one with its end
    pub fn back<'a>(&'a self, end: usize, way: &'a Way<T>, first: usize) -> impl Iterator<Item = (usize, &'a Way<T>)> {
        std::iter::successors(Some((end, way)), move |(end, way)| {
            debug_assert!(way.start < *end);
            (way.start > first).then(|| (way.start, &self.0[way.start].paths[way.prior]))
        })
    }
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
    fn the_join_takes_the_best_pair() {
        // Few words and few scores, so a word has several pairs, and equal scores are frequent. Quarters have exact sums.
        let mut state = 7_u32;
        let mut chance = |n: u32| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) % n
        };
        let mut linked = 0;
        for _ in 0..2000 {
            let count = chance(12);
            let mut pairs: Vec<_> = (0..count)
                .map(|_| (vec![chance(5) as u16], Pair { score: -0.25 * f64::from(chance(9)), way: chance(3), taught: chance(3) == 0 }))
                .collect();
            let (base, rest, reading) = (-0.25 * f64::from(chance(9)), -0.25 * f64::from(chance(3)), -0.25 * f64::from(chance(4)));
            for front in [0.0, -1.0] {
                let ways = Next::joined(2, rest, pairs.clone());
                pairs.iter_mut().for_each(|(_, pair)| pair.way = 2);
                for (next, word) in [ways, Next::one(2, rest, pairs.clone())].iter().flat_map(|next| (0..5).map(move |word| (next, [word]))) {
                    let of = pairs.iter().filter(|(one, _)| *one == word).map(|(_, pair)| pair.score + if pair.taught { 0.0 } else { reading });
                    let best = of.fold(f64::MIN, f64::max);
                    let joined = next.join(front, &word, base, next.pair(&word), reading);
                    assert_eq!(joined.score, front + best.max(base + rest), "{word:?}");
                    assert_eq!(joined.linked, best > base + rest);
                    linked += usize::from(joined.linked);
                }
            }
        }
        assert!(linked > 2000);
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
        assert!(size_of::<Partial>() <= 72);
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
    fn a_text_keeps_its_first_position() {
        let part = |n: u8| Position::<(), u8>::new(n);
        let mut positions = Positions::<(), u8>::default();
        assert_eq!((positions.end(), positions[0].more), (0, 0));
        positions.restart(7);
        (1..=3).for_each(|n| positions.push(part(n)));
        assert_eq!((positions.end(), positions[0].more, positions[3].more), (3, 7, 3));
        #[cfg(feature = "continuous")]
        {
            positions.keep(2);
            assert_eq!((positions.end(), positions[2].more), (2, 2));
            positions.begin();
            assert_eq!((positions.end(), positions[0].more), (0, 2));
            positions.keep(0);
        }
        positions.restart(9);
        assert_eq!((positions.end(), positions[0].more), (0, 9));
    }

    #[test]
    fn a_way_goes_back_to_the_first_position() {
        let way = |word: &str, start, prior| Way { word: word.encode_utf16().collect(), score: 0.0, start, prior, spoken: None, more: () };
        let mut positions = Positions::<(), ()>::default();
        let ways = [vec![way("今", 0, 0)], vec![way("天", 1, 0), way("今天", 0, 0)], vec![way("氣", 2, 1), way("天氣", 1, 0)]];
        ways.into_iter().for_each(|paths| positions.push(Position { paths, ..Position::new(()) }));
        let text = |i: usize, first| -> Vec<_> {
            positions.back(3, &positions[3].paths[i], first).map(|(end, way)| (end, String::from_utf16(&way.word).unwrap())).collect()
        };
        assert_eq!(text(0, 0), [(3, "氣".into()), (2, "今天".into())]);
        assert_eq!(text(1, 0), [(3, "天氣".into()), (1, "今".into())]);
        assert_eq!(text(1, 1), [(3, "天氣".into())]);
    }
}
