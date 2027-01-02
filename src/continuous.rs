//! The input, the rules, and the lists of 連打. search.rs has the search. The user types the codes of several characters without an end key.
//! The search considers each way to divide the keys, and the language model ranks the results.
//! docs/DESIGN_LD_QP.md, section 3, defines the behavior.
//!
//! The search reads only. The result depends on the keys and the data only. The work for the earlier
//! keys stays in memory, and it has the same content as a new search for these keys.
//! This module does not depend on a platform, on a SQLite provider, or on an input method.
use crate::codes::{Begun, Codes, SPACE, Word};
use crate::entry::{Entry, Result, Rows};
use crate::rank::{UNKNOWN, base, deduction, rest, score};
use crate::selection::{Dictionary, character};
use crate::spoken::{Last, Tones};
use crate::search::{self, Choice, Cuts, LONGEST_PHRASE, Match, Next, Pair, Partial, Piece, Positions, Rules, Way};
use crate::ways::{self, ALL, FUTURE, KNOWN, Listed, Text, View, Ways, exact};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The search uses this number of keys at most. The memory grows with the square of the length.
/// The number of keys of one character must fit into `Cuts`.
pub const LONGEST_INPUT: usize = 200;
/// The list starts with this number of phrases at most.
pub const PHRASES_FIRST: usize = 3;
/// Then the characters of the first syllable follow, up to this number.
pub const CHARACTERS_FIRST: usize = 5;
/// The number of phrases with an unfinished last syllable that have an early place. `more` gives the others.
pub const COMPLETED: usize = 5;
/// The number of phrases from parts for the full keys that have an early place. `more` gives the others.
pub const FULL_RESULTS: usize = 10;
/// A phrase from parts has an early place only if it is one of this number of best texts. Otherwise it is much weaker than the characters:
/// 及𡅅 must not come before 節 for `ru,6a`. `more` gives the others.
const EARLY_TEXTS: usize = 30;
/// The number of predictions that have an early place. `more` gives the others.
pub const PREDICTED_FIRST: usize = 5;
/// The number of near rows (another number of keys) before the results of 連打. The others come after them.
pub const NEAR_FIRST: usize = 210;
/// The number of texts of a long input has no practical limit, so a list without a limit has this number of texts from parts at its end.
/// A list with a limit has no such number.
pub const FROM_PARTS: usize = 1000;

type Path = Way<Listed>;

/// A word that can continue the paths of its start position.
struct Edge {
    start: usize,
    word: Rc<[u16]>,
    cuts: Cuts,
    base: f64,
    /// The deduction for the reading. A pair that the user taught does not have it.
    reading: f64,
    /// The tones of the first character
    first: Tones,
    /// The word ends in 一 or 不. `base` and `reading` have the second and the third value if it has its spoken tone.
    spoken: Option<(Last, f64, f64)>,
}

/// The characters of the piece from `start` to this position. They can start a phrase.
#[derive(Clone)]
struct Head {
    start: usize,
    characters: Vec<Choice>,
}

type Position = search::Position<Listed, Typed>;

/// What the keys before one position give, only for 連打
#[derive(Default)]
struct Typed {
    /// The position before the first key. Its entries are the ways through the text before the input.
    is_first: bool,
    /// A result can end before the last key. This is false for a key that cannot start a code.
    starts: bool,
    /// The last syllable has a typed tone.
    toned: bool,
    /// The last key has no effect, also for the keys after it.
    idle: bool,
    /// The idle keys that separate two pieces.
    boundaries: Vec<usize>,
    heads: Vec<Head>,
    /// The words from the first key to this position that the model contains, with their score.
    words: Vec<(Rc<[u16]>, Cuts, f64)>,
    /// The rows of the table for the keys to this position as one code.
    rows: Vec<(Word, Match)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A row of the table for exactly these keys.
    Row,
    /// A phrase of the model.
    Phrase,
    /// Several words. The model does not contain the text as one phrase.
    Joined,
    /// A phrase of the model. The keys have only the first part of the code of its last character. For a table without tones, a row with
    /// a longer code.
    Completed,
    /// A word of the model or of the user. The keys have only its first characters. The next one can have the start of its code.
    Predicted,
    /// The same for a text from several words that neither the model nor the user knows as one phrase
    Begun,
    Character,
    /// The keys are correct, but the user typed another tone. This is no exact match.
    Contrary,
    /// Each key is the first key of one character. quick.rs adds these results.
    Quick,
}

/// One result. A pick uses the keys of its characters, and the other keys remain.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub text: Word,
    pub kind: Kind,
    /// The number of keys of the result.
    pub keys: usize,
    /// The number of keys of each character. It is empty for a row whose code is no joined code.
    pub cuts: Vec<usize>,
}

impl Kind {
    /// The keys do not have all characters completely.
    pub fn unfinished(self) -> bool {
        matches!(self, Self::Completed | Self::Predicted | Self::Begun)
    }
}

/// A result of `complete`
struct Completed {
    one: Candidate,
    learned: bool,
    /// The table has the phrase with a code that starts with these keys.
    table: bool,
}

/// A phrase of the dictionary
type Known = (Rc<[u16]>, Entry);

/// The search for one input. Drop it at the end of the input.
pub struct Search {
    /// The keys that count. All positions here belong to them.
    keys: Word,
    /// The number of typed keys for each number of keys that count. Only the results have it.
    typed: Vec<usize>,
    /// The position after each key. The first position is before the first key.
    positions: Positions<Listed, Typed>,
    /// The version of the data. Another version starts the search again.
    version: Vec<i32>,
    /// The addition to the score of each known phrase. It depends on the input method.
    bonus: f64,
    /// Rows of the model for this input. They depend on the data only.
    phrases: HashMap<Word, Rc<[Known]>, Quick>,
    following: HashMap<Rc<[u16]>, Rc<Next>, Quick>,
    singles: HashMap<Word, Entry, Quick>,
    pieces: HashMap<Word, Rc<Piece>>,
    /// The characters whose code starts with some keys, and the number of the input that used them last. They depend on the table only.
    begun: HashMap<Word, (Rc<Begun>, u32)>,
    input: u32,
    scored: HashMap<Word, Rc<Tail>>,
    /// The ones for the present keys, with their start
    tails: Vec<(usize, Rc<Tail>)>,
    /// The results of `complete` for the present keys
    completed: Vec<Completed>,
    /// The words that the keys only begin. They are entries at the position `FUTURE`. The first ones are the `phrases_ahead` known words,
    /// and then the best characters of `tails` follow, see `fill`.
    future: Vec<Path>,
    phrases_ahead: usize,
    /// `future` has at least this number of the characters of each tail, and `more_ahead` tells if some are not there.
    depth: usize,
    more_ahead: bool,
    first_depth: usize,
    /// The texts of the entries that somebody asked for
    ways: Ways,
    /// The first texts for the last position with a complete text, until the list has its phrases from parts. The value tells if the user
    /// removed the text.
    top: Vec<(Rc<Text>, bool)>,
    /// The words of `future` from the first key
    known: HashSet<Rc<[u16]>>,
    /// The texts from parts that the list has. The session looks at their words.
    built: HashMap<Word, Rc<Text>>,
    /// The Chinese characters directly before the input. They only change scores, and the list never shows them.
    before: Word,
}

fn cuts(keys: &Cuts) -> Vec<usize> {
    keys.iter().filter(|&&n| n > 0).map(|&n| usize::from(n)).collect()
}

/// The score of the best way to a word, and the number of the entry before the word
type Best = Option<(f64, usize)>;

fn first_position() -> Positions<Listed, Typed> {
    let mut positions = Positions::default();
    positions.restart(Typed { is_first: true, ..Typed::default() });
    positions
}

fn count(word: &[u16]) -> usize {
    char::decode_utf16(word.iter().copied()).count()
}

/// Add one key to the last character.
fn longer(mut keys: Cuts) -> Cuts {
    if let Some(last) = keys.iter_mut().rev().find(|n| **n > 0) {
        *last += 1;
    }
    keys
}

fn with_longer_end(path: &Path) -> Path {
    let mut path = path.clone();
    path.more.cuts = longer(path.more.cuts);
    path
}

fn with_longer_cuts(phrase: &Partial) -> Partial {
    let mut phrase = phrase.clone();
    phrase.cuts = longer(phrase.cuts);
    phrase
}

impl Edge {
    /// `spoken`: the entry without the deduction for the last character
    fn entry(&self, spoken: bool) -> Path {
        let (last, base, reading) = match self.spoken.filter(|_| spoken) {
            Some((last, base, reading)) => (Some(last), base, reading),
            None => (None, self.base, self.reading),
        };
        let more = Listed { front: 0.0, cuts: self.cuts, base: exact(base), reading: exact(reading), first: self.first, last };
        Path { word: self.word.clone(), score: 0.0, start: self.start, prior: NO_WAY, spoken: None, more }
    }
}

/// The words after a word. `rows` are the pairs of words, and `texts` the pairs of characters from the texts of the model.
fn follow(rows: Rows, texts: Rows) -> Next {
    let rest = rest(&rows);
    // A row with `@` belongs to the corrections of 智慧選字.
    let useful = |word: &[u16], entry| word.first() != Some(&(b'@' as u16)) && base(entry) > UNKNOWN;
    let pair = |entry: Entry| Pair { score: exact(score(entry)), way: 0, taught: entry.uses != 0 };
    let rows = rows.into_iter().chain(texts).filter(|(word, entry)| useful(word, *entry));
    Next::one(0, exact(rest), rows.map(|(word, entry)| (word, pair(entry))).collect())
}

/// The characters that the last keys begin, with their scores. No text before them has an effect here, so the next keys and the next input can
/// use them again.
struct Tail {
    begun: Rc<Begun>,
    /// For each character in the order of the table, the values `base` and `reading` of `Edge`
    scores: Vec<(f64, f64)>,
    /// The places of the characters in this list, the best one first. The smaller character is first if two are equal, as in `Text::tie`.
    ranked: Vec<u32>,
}

impl Tail {
    fn new(db: &mut impl Dictionary, begun: Rc<Begun>) -> Result<Self> {
        let list = begun.piece.list();
        // Rows that are near to each other are faster to read.
        let sorted: Vec<_> = begun.piece.sorted().map(|one| (one.place as usize, &one.word[..])).collect();
        let entries = db.lookup_all(&sorted.iter().map(|one| one.1).collect::<Vec<_>>())?;
        let mut scores = vec![(0.0, 0.0); list.len()];
        for (&(place, _), &entry) in sorted.iter().zip(&entries) {
            scores[place] = alone(entry, list[place].share);
        }
        let mut ranked: Vec<_> = sorted.iter().map(|one| one.0 as u32).collect();
        ranked.sort_by(|&a, &b| exact(scores[b as usize].0).total_cmp(&exact(scores[a as usize].0)));
        Ok(Self { begun, scores, ranked })
    }
}

/// The score of one character alone, and the deduction for its reading in a pair. The uses belong to the character, so a character that the
/// user knows has no deduction.
fn alone(entry: Entry, share: f64) -> (f64, f64) {
    let share = if entry.base <= -100.0 || entry.personal() { 0.0 } else { share };
    (base(entry) + share, deduction(share))
}

/// The number of characters of a `Tail` that become entries first. `Search::fill` takes more of them if the list needs them.
const FIRST_DEPTH: usize = 64;

/// The begun characters of the last inputs stay in the memory. If there are more than this number, the ones without a use for the longest time go.
const KEPT: usize = 40_000;

/// The words are short and come from the table, so this simple hash is sufficient. The usual one takes more time than the search.
#[derive(Clone, Default)]
pub struct Short(u64);

impl std::hash::Hasher for Short {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        self.0 ^= self.0 >> 29;
    }

    fn write_usize(&mut self, _: usize) {}
}

pub type Quick = std::hash::BuildHasherDefault<Short>;

/// The entry has no way yet.
const NO_WAY: usize = usize::MAX;

impl Completed {
    /// The phrase is from the user or from the table of the user.
    fn own(&self) -> bool {
        self.table || self.learned
    }
}

impl Position {
    /// The same results with one more key, which belongs to the last character of each result. The text before the input takes no key.
    fn with_idle_key(&self) -> Self {
        Self {
            paths: if self.more.is_first { Vec::new() } else { self.paths.iter().map(with_longer_end).collect() },
            longer: self.longer.iter().map(with_longer_cuts).collect(),
            pieces: self.pieces.clone(),
            more: Typed {
                is_first: false,
                starts: false,
                toned: self.more.toned,
                idle: true,
                boundaries: self.more.boundaries.clone(),
                heads: self.more.heads.clone(),
                words: self.more.words.iter().map(|(word, cuts, base)| (word.clone(), longer(*cuts), *base)).collect(),
                rows: self.more.rows.clone(),
            },
        }
    }
}

/// The words of 連打 that end after the last key
struct KeyWords<'a, D> {
    search: &'a mut Search,
    db: &'a mut D,
    end: usize,
    edges: Vec<Edge>,
    heads: Vec<Head>,
    partials: Vec<Partial>,
}

impl<D: Dictionary> Rules for KeyWords<'_, D> {
    fn characters(&mut self, start: usize, piece: &Piece) -> Result<()> {
        if start > 0 && self.search.positions[start].paths.is_empty() {
            return Ok(());
        }
        let exact = || piece.list().iter().filter(|one| one.grade == Match::Exact);
        let missing: Vec<&[u16]> = exact().map(|one| &one.word[..]).filter(|word| !self.search.singles.contains_key(*word)).collect();
        if missing.len() > 1 {
            let entries = self.db.lookup_all(&missing)?;
            self.search.singles.extend(missing.iter().map(|word| word.to_vec()).zip(entries));
        }
        let mut singles = Vec::new();
        for one in exact() {
            let entry = self.search.single(self.db, &one.word)?;
            let (base, reading) = alone(entry, one.share);
            let share = if reading == 0.0 { 0.0 } else { one.share };
            singles.push((base, reading, share, one));
        }
        let mut cuts = Cuts::default();
        cuts[0] = (self.end - start) as u8;
        self.edges.extend(singles.iter().map(|&(base, reading, share, one)| {
            let last = Last::new(&[], &one.word, one.tones);
            let spoken = (share < 0.0 && last.is_open()).then_some((last, base - share, 0.0));
            Edge { start, word: one.word[..].into(), cuts, base, reading, first: one.tones, spoken }
        }));
        let characters: Vec<_> = exact().copied().collect();
        if !characters.is_empty() {
            self.heads.push(Head { start, characters });
        }
        Ok(())
    }

    fn phrases(&mut self, start: usize, piece: &Piece) -> Result<Vec<Partial>> {
        self.search.open_heads(self.db, start)?;
        Ok(piece.continued(self.search.positions[start].longer.iter(), (self.end - start) as u8).collect())
    }

    fn complete(&mut self, phrase: Partial) -> Result<()> {
        let reading = if phrase.entry.personal() { 0.0 } else { phrase.reading };
        let known = base(phrase.entry) + self.search.bonus;
        let base = known + reading;
        let spoken = phrase.spoken().filter(|_| reading != 0.0).map(|before| (phrase.last, known + before, before));
        self.edges.push(Edge { start: phrase.start(), word: phrase.word, cuts: phrase.cuts, base, reading, first: phrase.first, spoken });
        Ok(())
    }

    fn keep(&mut self, phrase: Partial) {
        self.partials.push(phrase);
    }
}

impl Search {
    pub fn new(bonus: f64) -> Self {
        Self {
            keys: Word::new(),
            typed: vec![0],
            positions: first_position(),
            version: Vec::new(),
            bonus,
            phrases: HashMap::default(),
            following: HashMap::default(),
            singles: HashMap::default(),
            pieces: HashMap::new(),
            begun: HashMap::new(),
            input: 0,
            scored: HashMap::new(),
            tails: Vec::new(),
            completed: Vec::new(),
            future: Vec::new(),
            phrases_ahead: 0,
            depth: FIRST_DEPTH,
            more_ahead: false,
            first_depth: FIRST_DEPTH,
            ways: Ways::default(),
            top: Vec::new(),
            known: HashSet::new(),
            built: HashMap::new(),
            before: Word::new(),
        }
    }

    fn clear(&mut self) {
        *self = Self { before: std::mem::take(&mut self.before), first_depth: self.first_depth, ..Self::new(self.bonus) };
    }

    /// The input ended. Only the characters for unfinished codes stay, because they need the most time.
    pub fn next_input(&mut self) {
        let mut next = Self { first_depth: self.first_depth, input: self.input.wrapping_add(1), ..Self::new(self.bonus) };
        let mut free = KEPT;
        let mut begun: Vec<_> = std::mem::take(&mut self.begun).into_iter().collect();
        begun.sort_by_key(|(_, (_, used))| self.input.wrapping_sub(*used));
        begun.retain(|(_, (begun, _))| {
            let size = begun.piece.list().len() + 1;
            let keep = size <= free;
            free -= if keep { size } else { 0 };
            keep
        });
        self.scored.retain(|keys, _| begun.iter().any(|one| one.0 == *keys));
        next.begun = begun.into_iter().collect();
        (next.scored, next.version) = (std::mem::take(&mut self.scored), std::mem::take(&mut self.version));
        *self = next;
    }

    /// The memory has the characters that these keys begin.
    pub fn has_begun(&self, keys: &[u16]) -> bool {
        self.begun.contains_key(keys)
    }

    /// The shares of the readings are other ones now.
    pub fn forget_begun(&mut self) {
        self.begun.clear();
        self.scored.clear();
        self.forget_list();
    }

    /// Take only this number of characters first, so that a test sees the others come.
    #[cfg(test)]
    pub fn set_first_depth(&mut self, depth: usize) {
        self.first_depth = depth;
    }

    /// The characters directly before the input, see `selection::tail`. No text gives the results of a search without this call.
    /// The next `update` joins the words again, but it does not read the rows of the input again.
    pub fn set_before(&mut self, text: &[u16]) {
        if self.before == text {
            return;
        }
        self.before = text.to_vec();
        self.keys.clear();
        self.positions.restart(Typed { is_first: true, ..Typed::default() });
        self.completed.clear();
        self.forget_list();
        self.ways = Ways::default();
    }

    fn forget_list(&mut self) {
        self.future.clear();
        self.tails.clear();
        (self.phrases_ahead, self.depth, self.more_ahead) = (0, self.first_depth, false);
        self.top.clear();
        self.known.clear();
        self.built.clear();
    }

    /// The ways through the text before the input. The input starts after them, so the last ones are at the first position. The best one
    /// has the score 0. A phrase cannot start in this text and end in the input.
    fn open(&mut self, db: &mut impl Dictionary) -> Result<()> {
        let text = self.before.clone();
        let mut ends = vec![0];
        while let Some(&last) = ends.last().filter(|&&last| last < text.len()) {
            ends.push(last + character(&text[last..]).len());
        }
        for end in 1..ends.len() {
            let mut here = Position::new(Typed { is_first: true, ..Typed::default() });
            for start in 0..end {
                let word: Rc<[u16]> = text[ends[start]..ends[end]].into();
                let entry = db.lookup(&word)?;
                let known = entry.base > -100.0 || entry.personal();
                if end - start > 1 && (!known || db.blocked(&word)) {
                    continue;
                }
                let mut word = Edge { start, word, cuts: Cuts::default(), base: base(entry), reading: 0.0, first: Tones::default(), spoken: None }.entry(false);
                let mut best: Best = if start == 0 { Some((word.more.base, 0)) } else { None };
                for (prior, path) in self.positions[start].paths.iter().enumerate() {
                    let score = path.score + ways::step(path, &self.following[&path.word], &word).unwrap();
                    if best.is_none_or(|best| score > best.0) {
                        best = Some((score, prior));
                    }
                }
                (word.score, word.prior) = best.unwrap();
                here.paths.push(word);
            }
            self.positions.push(here);
            self.read_following(db, self.positions.end())?;
        }
        self.positions.begin();
        let last = &mut self.positions[0].paths;
        let best = last.iter().map(|path| path.score).fold(f64::MIN, f64::max);
        last.iter_mut().for_each(|path| path.score -= best);
        Ok(())
    }

    /// Search for these standard keys. The search uses the results for the keys that are the same as
    /// before. `version` changes when the data of the model or of the table changes. Its last number is the one of the table.
    /// The keys after `LONGEST_INPUT` have no effect, as an unfinished code at the end.
    pub fn update(
        &mut self,
        db: &mut impl Dictionary,
        codes: &mut impl Codes,
        version: &[i32],
        keys: &[u16],
    ) -> Result<()> {
        if self.version != version {
            // A pick of the user changes the model only.
            let begun = if self.version.last() == version.last() { std::mem::take(&mut self.begun) } else { HashMap::new() };
            let input = self.input;
            self.clear();
            (self.begun, self.input, self.version) = (begun, input, version.to_vec());
        }
        self.completed.clear();
        let keys = &keys[..keys.len().min(LONGEST_INPUT)];
        // A tone that a later tone replaces is like a key that the user took back.
        let counting = match codes.counting(keys) {
            Ok(counting) => counting,
            Err(error) => {
                self.clear();
                return Err(error);
            }
        };
        self.typed = [0].into_iter().chain(counting.iter().map(|&key| key + 1)).collect();
        let keys: Word = counting.iter().map(|&key| keys[key]).collect();
        let same = self.keys.iter().zip(&keys).take_while(|(a, b)| a == b).count();
        self.keys.truncate(same);
        self.positions.keep(same);
        self.ways.keep(same);
        self.forget_list();
        let result = self.add_keys(db, codes, &keys[same..]);
        if result.is_err() {
            self.clear();
        }
        result
    }

    /// A later tone replaced an earlier one, so the places of the keys here are not the ones of the typed keys.
    pub fn replaced(&self) -> bool {
        self.typed.last().is_some_and(|&typed| typed != self.keys.len())
    }

    /// The result with the numbers of the typed keys
    fn with_typed_keys(&self, mut one: Candidate) -> Candidate {
        let mut before = 0;
        for cut in &mut one.cuts {
            let after = before + *cut;
            *cut = self.typed[after] - self.typed[before];
            before = after;
        }
        one.keys = self.typed[one.keys];
        one
    }

    /// These keys are the last input with more or fewer keys at its end.
    pub fn continues(&self, keys: &[u16]) -> bool {
        self.keys.first().is_some_and(|first| keys.first() == Some(first))
    }

    /// The number of texts and codes in the memory
    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.phrases.len() + self.following.len() + self.singles.len() + self.pieces.len()
    }

    fn add_keys(&mut self, db: &mut impl Dictionary, codes: &mut impl Codes, keys: &[u16]) -> Result<()> {
        if !self.before.is_empty() && self.positions[0].paths.is_empty() && !keys.is_empty() {
            self.open(db)?;
        }
        for &key in keys {
            self.keys.push(key);
            let position = self.extend(db, codes)?;
            self.positions.push(position);
        }
        self.find_top(db);
        Ok(())
    }

    /// The first texts for the last position that has one. The list of the user needs the best one and some phrases from parts.
    fn find_top(&mut self, db: &impl Dictionary) {
        let end = self.last_complete();
        let mut free = FULL_RESULTS;
        while end > 0 && free > 0 && self.top.len() < EARLY_TEXTS {
            let Some(text) = self.text(end, ALL, self.top.len()) else { break };
            let word = text.text();
            let blocked = db.blocked(&word);
            let joined = text.count() > 1 && !blocked && !self.positions[end].more.words.iter().any(|(known, ..)| **known == word[..]);
            if joined {
                free -= 1;
                self.built.insert(word, text.clone());
            }
            self.top.push((text, blocked));
        }
    }

    /// The text with this number for a position
    fn text(&mut self, position: usize, list: u32, number: usize) -> Option<Rc<Text>> {
        while position == FUTURE && list == ALL && self.more_ahead && number >= self.depth {
            self.depth *= 4;
            self.fill();
        }
        let Self { positions, future, following, ways, .. } = self;
        let view = View { at: &|position| if position == FUTURE { future } else { &positions[position].paths }, following };
        ways.get(&view, position, list, number)
    }

    fn last_complete(&self) -> usize {
        (1..=self.positions.end()).rev().find(|&end| !self.positions[end].paths.is_empty()).unwrap_or(0)
    }

    /// Find the phrases for all keys whose last code is unfinished, for example 體育會 for `wu3m4cj`.
    /// The list has them until the next `update`. Without this call, it has none.
    pub fn complete(&mut self, db: &mut impl Dictionary, codes: &mut impl Codes) -> Result<()> {
        let result = self.find_completed(db, codes);
        if result.is_err() {
            self.clear();
        }
        result
    }

    fn find_completed(&mut self, db: &mut impl Dictionary, codes: &mut impl Codes) -> Result<()> {
        self.completed.clear();
        // A typed tone ends the last syllable, also if no character has this tone. A Space after it changes nothing.
        if self.keys.iter().rfind(|&&key| key != SPACE).is_none_or(|&key| !codes.starts(key)) {
            return Ok(());
        }
        let end = self.keys.len();
        let mut found: Vec<(f64, f64, Completed)> = Vec::new();
        let starts: Vec<_> = (1..end).rev().filter(|&start| !self.idle(start)).take(codes.longest()).collect();
        for start in starts {
            if self.positions[start].pieces.is_empty() {
                continue;
            }
            let longer = codes.longer(&self.active(start..end, &[]));
            if longer.is_empty() {
                continue;
            }
            self.open_heads(db, start)?;
            let last = |p: &&Partial| p.start() == 0 && p.rest() == p.next().len();
            let partials: Vec<_> = self.positions[start].longer.iter().filter(last).cloned().collect();
            if partials.is_empty() {
                continue;
            }
            let pieces = longer.iter().map(|code| self.piece(codes, code)).collect::<Result<Vec<_>>>()?;
            let before = self.active(0..start, &[]);
            let mut rows = HashSet::new();
            for code in &longer {
                rows.extend(codes.direct(&[&before[..], code].concat())?.into_iter().map(|(word, _)| word));
            }
            for partial in partials {
                if pieces.iter().any(|piece| piece.get(partial.next()).is_some()) {
                    let front = base(self.single(db, character(&partial.word))?);
                    let mut keys = partial.cuts;
                    keys[partial.count()] = (end - start) as u8;
                    let one = Candidate { text: partial.word.to_vec(), kind: Kind::Completed, keys: end, cuts: cuts(&keys) };
                    let table = rows.contains(&one.text);
                    let one = Completed { one, learned: partial.entry.personal(), table };
                    found.push((base(partial.entry), front, one));
                }
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.total_cmp(&a.1)).then_with(|| a.2.one.text.cmp(&b.2.one.text)));
        let mut seen = HashSet::new();
        let mut found: Vec<_> = found.into_iter().map(|(.., one)| one).filter(|one| seen.insert(one.one.text.clone())).collect();
        // The phrases of the user have places in the list, also behind many better phrases of the model.
        let own = found.iter().filter(|one| one.own()).count().min(PHRASES_FIRST);
        let (mut own, mut other) = (own, COMPLETED - own);
        found.retain(|one| {
            let free = if one.own() && own > 0 { &mut own } else { &mut other };
            let keep = *free > 0;
            *free -= usize::from(keep);
            keep
        });
        self.completed = found;
        Ok(())
    }

    /// Does the table have this result of `complete`?
    pub fn completed_in_table(&self, text: &[u16]) -> bool {
        self.completed.iter().any(|one| one.table && one.one.text == text)
    }

    /// The characters for one piece. It has no idle keys.
    fn piece(&mut self, codes: &mut impl Codes, keys: &[u16]) -> Result<Rc<Piece>> {
        if let Some(piece) = self.pieces.get(keys) {
            return Ok(piece.clone());
        }
        let piece = Rc::new(Piece::new(codes.piece(keys)?));
        self.pieces.insert(keys.to_vec(), piece.clone());
        Ok(piece)
    }

    /// The key at this place has no effect.
    pub fn idle(&self, key: usize) -> bool {
        self.positions.get(key + 1).is_some_and(|position| position.more.idle)
    }

    /// The keys of this range without the idle keys that `keep` does not contain.
    fn active(&self, range: std::ops::Range<usize>, keep: &[usize]) -> Word {
        range.filter(|key| !self.idle(*key) || keep.contains(key)).map(|key| self.keys[key]).collect()
    }

    /// A full code of the last character of a prediction. `last` is the number of its typed keys. It is none if the character is complete.
    pub fn begun_code(&self, last: usize, character: &[u16]) -> Option<&[u16]> {
        let start = self.typed.iter().position(|&typed| typed == self.typed[self.keys.len()] - last).unwrap_or(0);
        let keys = self.active(start..self.keys.len(), &[]);
        // A complete code can also be the start of a longer code of another character.
        let complete = self.positions[self.keys.len()].pieces.iter().any(|(from, piece)| *from == start && piece.get(character).is_some_and(|one| one.grade != Match::Contrary));
        if complete { None } else { self.begun.get(&keys)?.0.code(character) }
    }

    /// An idle key is a boundary if the parts before and after it are complete pieces. Without the key,
    /// they would join to one other piece.
    fn boundary(&mut self, codes: &mut impl Codes, start: usize, end: usize) -> Result<Option<usize>> {
        for key in (start + 1..end - 1).filter(|key| self.idle(*key)).collect::<Vec<_>>() {
            let (before, after) = (self.active(start..key, &[]), self.active(key + 1..end, &[]));
            let complete = |piece: Rc<Piece>| !piece.list().is_empty();
            if !before.is_empty() && !after.is_empty() && complete(self.piece(codes, &before)?) && complete(self.piece(codes, &after)?) {
                return Ok(Some(key));
            }
        }
        Ok(None)
    }

    fn single(&mut self, db: &mut impl Dictionary, word: &[u16]) -> Result<Entry> {
        if let Some(&value) = self.singles.get(word) {
            return Ok(value);
        }
        let value = db.lookup(word)?;
        self.singles.insert(word.to_vec(), value);
        Ok(value)
    }

    /// Read the phrases that start with the characters of a finished piece.
    fn open_heads(&mut self, db: &mut impl Dictionary, position: usize) -> Result<()> {
        for head in std::mem::take(&mut self.positions[position].more.heads) {
            for one in head.characters {
                let first = one.word;
                if !self.phrases.contains_key(&first[..]) {
                    let rows = db.scan(&[], &first)?.into_iter().filter(|(word, entry)| {
                        let known = entry.base > -100.0 || entry.personal();
                        known && count(word) <= LONGEST_PHRASE && !db.blocked(word)
                    });
                    let rows = rows.map(|(word, entry)| (word.into(), entry)).collect();
                    self.phrases.insert(first.to_vec(), rows);
                }
                let keys = (position - head.start) as u8;
                let partials = self.phrases[&first[..]].iter();
                let partials = partials.map(|(word, entry)| Partial::new(head.start, word.clone(), *entry, keys, &one));
                self.positions[position].longer.extend(partials);
            }
        }
        Ok(())
    }

    /// The results for the position after the last key.
    fn extend(&mut self, db: &mut impl Dictionary, codes: &mut impl Codes) -> Result<Position> {
        let end = self.keys.len();
        // A key without an effect now also has no effect later, so the next key does not change the list
        // in a way that the user cannot expect.
        if codes.idle(&self.keys)? {
            return Ok(self.positions[end - 1].with_idle_key());
        }
        let boundaries = self.positions[end - 1].more.boundaries.clone();
        let starts = codes.starts(self.keys[end - 1]);
        let mut out = Position::new(Typed { starts, toned: !starts, boundaries, ..Typed::default() });
        let longest = codes.longest().min(usize::from(u8::MAX));
        let (mut first, mut count) = (end, 0);
        while first > 0 && count < longest {
            first -= 1;
            count += usize::from(!self.idle(first));
        }
        // Idle keys before the first piece belong to it.
        if (0..first).all(|key| self.idle(key)) {
            first = 0;
        }
        for start in first..end {
            // An idle key belongs to the piece before it.
            if start > 0 && (self.idle(start) || self.positions[start].pieces.is_empty()) {
                continue;
            }
            let keys = self.active(start..end, &[]);
            let piece = self.piece(codes, &keys)?;
            if !piece.list().is_empty() {
                if let Some(key) = self.boundary(codes, start, end)? {
                    if !out.more.boundaries.contains(&key) {
                        out.more.boundaries.push(key);
                    }
                    continue;
                }
                out.pieces.push((start, piece));
            }
        }
        let mut words = KeyWords { search: self, db, end, edges: Vec::new(), heads: Vec::new(), partials: Vec::new() };
        search::extend(&mut words, &out.pieces)?;
        let KeyWords { edges, heads, partials, .. } = words;
        (out.more.heads, out.longer) = (heads, partials);
        let keys = self.active(0..end, &out.more.boundaries);
        out.more.rows = codes.direct(&keys)?;
        out.more.rows.retain(|(word, _)| !db.blocked(word));
        // Two divisions of the keys can give the same phrase.
        let mut seen = HashSet::new();
        out.longer.retain(|p| seen.insert((p.start(), p.word.clone(), p.count())));
        self.rank(db, edges, &mut out)?;
        let known = out.paths.iter().filter(|path| path.start == 0 && path.more.cuts[1] > 0 && path.more.last.is_none());
        out.more.words = known.map(|path| (path.word.clone(), path.more.cuts, path.score)).collect();
        // A key that cannot start a code, for example a tone, is idle if it gives no result here: a
        // second tone, or a tone that no character has. It must not remove the earlier results.
        let result = !out.paths.is_empty() || out.more.rows.iter().any(|(_, grade)| *grade == Match::Exact);
        if !out.more.starts && !result {
            return Ok(self.positions[end - 1].with_idle_key());
        }
        Ok(out)
    }

    /// Find the best way to each of these words, from all entries at its start.
    fn rank(&mut self, db: &mut impl Dictionary, edges: Vec<Edge>, out: &mut Position) -> Result<()> {
        out.paths = Vec::with_capacity(edges.len());
        for edge in edges {
            // The user can type the spoken tone of 一 or 不. A second entry has the score for it, see `Listed::last`.
            out.paths.extend(edge.spoken.is_some().then(|| edge.entry(true)));
            out.paths.push(edge.entry(false));
        }
        self.find_ways(db, &mut out.paths)
    }

    fn find_ways(&mut self, db: &mut impl Dictionary, words: &mut Vec<Path>) -> Result<()> {
        // The words are in the order of their start.
        words.sort_by_key(|word| word.start);
        let mut done = 0;
        while let Some(start) = words.get(done).map(|word| word.start) {
            let end = done + words[done..].iter().take_while(|word| word.start == start).count();
            if start == 0 {
                for word in &mut words[done..end] {
                    word.more.front = base(self.single(db, character(&word.word))?);
                }
            }
            self.read_following(db, start)?;
            self.find_ways_from(start, &mut words[done..end]);
            done = end;
        }
        words.retain(|word| word.prior != NO_WAY);
        Ok(())
    }

    /// Read the words after each entry of a position, all of them together. A list of characters has hundreds of entries.
    fn read_following(&mut self, db: &mut impl Dictionary, position: usize) -> Result<()> {
        let mut seen = HashSet::new();
        let missing = self.positions[position].paths.iter().map(|path| &path.word);
        let missing: Vec<_> = missing.filter(|word| !self.following.contains_key(*word) && seen.insert(*word)).cloned().collect();
        if missing.is_empty() {
            return Ok(());
        }
        let texts: Vec<_> = missing.iter().filter(|word| character(word) == &word[..]).map(|word| [&[u16::from(b'~')], &word[..]].concat()).collect();
        let contexts: Vec<_> = missing.iter().map(|word| &word[..]).chain(texts.iter().map(|text| &text[..])).collect();
        let mut rows = db.scan_all(&contexts)?;
        let mut texts = rows.split_off(missing.len()).into_iter();
        for (word, rows) in missing.into_iter().zip(rows) {
            let texts = if character(&word) == &word[..] { texts.next().unwrap_or_default() } else { Rows::new() };
            self.following.insert(word, Rc::new(follow(rows, texts)));
        }
        Ok(())
    }

    /// The same for words with one start, after `read_following`. A word that no entry can have before it gets no way.
    fn find_ways_from(&mut self, start: usize, words: &mut [Path]) {
        if start == 0 && self.positions[0].paths.is_empty() {
            words.iter_mut().for_each(|word| (word.score, word.prior) = (word.more.base, 0));
            return;
        }
        let next: Vec<_> = self.positions[start].paths.iter().map(|path| self.following[&path.word].clone()).collect();
        let Self { positions, future, following, ways, .. } = self;
        let view = View { at: &|position| if position == FUTURE { future } else { &positions[position].paths }, following };
        let paths = &positions[start].paths;
        let mut better = |best: Best, score: f64, prior: usize| -> bool {
            best.is_none_or(|(old, before)| {
                score > old || score == old && prior != before && start > 0 && ways.tie(&view, start, prior, before).is_lt()
            })
        };
        // Most entries have no pair with most words. Only the best one of them counts.
        let mut rest: Best = None;
        for (prior, (path, next)) in paths.iter().zip(&next).enumerate().filter(|(_, (path, _))| path.more.last.is_none()) {
            let score = path.score + next.rest;
            if better(rest, score, prior) {
                rest = Some((score, prior));
            }
        }
        let mut best: Vec<Best> = Vec::with_capacity(words.len());
        let mut places: HashMap<&[u16], Vec<usize>, Quick> = HashMap::with_capacity_and_hasher(words.len(), Quick::default());
        for (i, word) in words.iter().enumerate() {
            // Such a word cannot follow each entry.
            let open = word.more.last.is_some() && word.word.len() == 1;
            best.push(rest.filter(|_| !open).map(|(score, prior)| (score + word.more.base, prior)));
            if !open {
                places.entry(&word.word).or_default().push(i);
            }
        }
        for (prior, (path, next)) in paths.iter().zip(&next).enumerate() {
            let mut look = |i: usize| {
                if let Some(score) = ways::step(path, next, &words[i]).map(|step| path.score + step)
                    && better(best[i], score, prior)
                {
                    best[i] = Some((score, prior));
                }
            };
            if path.more.last.is_some() {
                (0..words.len()).for_each(look);
                continue;
            }
            for (word, _) in next.words() {
                if let Some(places) = places.get(&word[..]) {
                    places.iter().for_each(|&i| look(i));
                }
            }
            (0..words.len()).filter(|&i| words[i].more.last.is_some() && words[i].word.len() == 1).for_each(look);
        }
        for (word, best) in words.iter_mut().zip(best) {
            let Some((score, prior)) = best else { continue };
            (word.score, word.prior) = (score, prior);
            if start > 0 {
                word.more.front = paths[prior].more.front;
            }
        }
    }

    /// Find the words that the keys only begin, see docs/DESIGN_LD_UNFINISHED.md. The list has them until the next `update`.
    pub fn predict(&mut self, db: &mut impl Dictionary, codes: &mut impl Codes) -> Result<()> {
        let result = self.find_future(db, codes);
        if result.is_err() {
            self.clear();
        }
        result
    }

    fn find_future(&mut self, db: &mut impl Dictionary, codes: &mut impl Codes) -> Result<()> {
        self.future.clear();
        self.tails.clear();
        let end = self.keys.len();
        if end == 0 {
            return Ok(());
        }
        // All characters with a key are complete.
        self.open_heads(db, end)?;
        let mut words = KeyWords { search: self, db, end, edges: Vec::new(), heads: Vec::new(), partials: Vec::new() };
        for phrase in words.search.positions[end].longer.clone() {
            words.complete(phrase)?;
        }
        // The last keys start the code of the next character.
        if words.search.keys.iter().rfind(|&&key| key != SPACE).is_some_and(|&key| codes.starts(key)) {
            let starts: Vec<_> = (1..end).rev().filter(|&start| !words.search.idle(start)).take(codes.longest()).collect();
            for start in starts {
                if words.search.positions[start].pieces.is_empty() {
                    continue;
                }
                let keys = words.search.active(start..end, &[]);
                let input = words.search.input;
                let begun = match words.search.begun.get_mut(&keys) {
                    Some((begun, used)) => {
                        *used = input;
                        begun.clone()
                    }
                    None => {
                        let begun = Rc::new(codes.begun(&keys)?);
                        words.search.begun.insert(keys.clone(), (begun.clone(), input));
                        begun
                    }
                };
                let tail = match words.search.scored.get(&keys) {
                    Some(tail) => tail.clone(),
                    None => {
                        let tail = Rc::new(Tail::new(words.db, begun)?);
                        words.search.scored.insert(keys, tail.clone());
                        tail
                    }
                };
                if tail.ranked.is_empty() {
                    continue;
                }
                for phrase in words.phrases(start, &tail.begun.piece)? {
                    words.complete(phrase)?;
                }
                if !words.search.positions[start].paths.is_empty() {
                    words.search.read_following(words.db, start)?;
                    words.search.tails.push((start, tail));
                }
            }
        }
        let edges = words.edges;
        let complete = |edge: &Edge| edge.start == 0 || !self.positions[edge.start].paths.is_empty();
        let mut future: Vec<_> = edges.iter().filter(|edge| complete(edge)).map(|edge| edge.entry(false)).collect();
        self.find_ways(db, &mut future)?;
        self.known = future.iter().filter(|path| path.start == 0).map(|path| path.word.clone()).collect();
        self.phrases_ahead = future.len();
        self.future = future;
        self.fill();
        Ok(())
    }

    /// Make the entries for the characters of `tails`. The table has thousands of characters for some keys, and the list shows few of them.
    /// An entry must be there if it can give one of the first `depth` texts. These are:
    ///
    /// - The best `depth` characters. All characters without a pair have the same best way before them, so each of these ones gives a
    ///   better text than each other one.
    /// - All characters that are a pair with an entry before them.
    /// - The best `depth` characters after each entry that ends in 一 or 不 with its spoken tone, for the same reason. Only some
    ///   characters can follow it.
    ///
    /// `text` asks for a larger `depth` before it reads a later text. So no result is missing, and none has another place.
    fn fill(&mut self) {
        self.ways.forget(FUTURE);
        self.future.truncate(self.phrases_ahead);
        self.more_ahead = false;
        let end = self.keys.len();
        for (start, tail) in self.tails.clone() {
            let (piece, depth) = (&tail.begun.piece, self.depth);
            let list = piece.list();
            let mut wanted = vec![list.len() <= depth; list.len()];
            if list.len() > depth {
                tail.ranked[..depth].iter().for_each(|&place| wanted[place as usize] = true);
                for path in &self.positions[start].paths {
                    if let Some(last) = path.more.last {
                        let fits = |place: &&u32| last.is_spoken(&list[**place as usize].word, list[**place as usize].tones);
                        tail.ranked.iter().filter(fits).take(depth).for_each(|&place| wanted[place as usize] = true);
                    }
                    for (word, _) in self.following[&path.word].words() {
                        if let Some(one) = piece.get(word) {
                            wanted[one.place as usize] = true;
                        }
                    }
                }
                self.more_ahead |= wanted.contains(&false);
            }
            let mut cuts = Cuts::default();
            cuts[0] = (end - start) as u8;
            let chosen = list.iter().zip(&tail.scores).zip(&wanted).filter(|(_, wanted)| **wanted);
            let edge = |(one, &(base, reading)): (&Choice, &(f64, f64))| Edge { start, word: one.word[..].into(), cuts, base, reading, first: one.tones, spoken: None };
            let mut words: Vec<_> = chosen.map(|(one, _)| edge(one).entry(false)).collect();
            self.find_ways_from(start, &mut words);
            self.future.extend(words.into_iter().filter(|word| word.prior != NO_WAY));
        }
    }

    /// The score of a word as the first one of the input. `base` is its score alone. The text before the input changes it, as in
    /// the search.
    pub fn after_before(&self, word: &[u16], base: f64) -> f64 {
        let word = Edge { start: 0, word: word.into(), cuts: Cuts::default(), base, reading: 0.0, first: Tones::default(), spoken: None }.entry(false);
        let scores = self.positions[0].paths.iter().filter_map(|path| Some(path.score + ways::step(path, &self.following[&path.word], &word)?));
        scores.reduce(f64::max).unwrap_or(base)
    }

    /// The best predictions for the early places of the list. `known` leaves out the texts from parts.
    pub fn predicted_first(&mut self, db: &impl Dictionary, known: bool, seen: &HashSet<Word>) -> Vec<Candidate> {
        let mut found = Vec::new();
        let mut number = 0;
        while found.len() < PREDICTED_FIRST
            && let Some(text) = self.text(FUTURE, if known { KNOWN } else { ALL }, number)
        {
            number += 1;
            let word = text.text();
            if !seen.contains(&word) && !db.blocked(&word) {
                found.push(self.future_candidate(&text));
            }
        }
        found
    }

    /// Add each known prediction whose characters all have a typed key, the best score first. `predicted_first` gives only the first
    /// ones, and such a phrase takes all keys as they do, see ld/known.rs.
    pub fn typed_predictions(&mut self, db: &impl Dictionary, list: &mut Vec<Candidate>) {
        let mut seen: HashSet<Word> = list.iter().map(|one| one.text.clone()).collect();
        let mut number = 0;
        while let Some(text) = self.text(FUTURE, KNOWN, number) {
            number += 1;
            let word = text.text();
            if text.cuts().len() == count(&word) && !seen.contains(&word) && !db.blocked(&word) {
                list.push(self.future_candidate(&text));
                seen.insert(word);
            }
        }
    }

    fn future_candidate(&mut self, text: &Rc<Text>) -> Candidate {
        let word = text.text();
        let known = self.known.contains(&word[..]);
        if !known {
            self.built.insert(word.clone(), text.clone());
        }
        let kind = if known { Kind::Predicted } else { Kind::Begun };
        self.with_typed_keys(Candidate { text: word, kind, keys: self.positions.end(), cuts: text.cuts() })
    }

    /// Add all other texts to the end of the list, the best one first, until the list has `most` results: the predictions, and without
    /// `known` also the texts from parts.
    pub fn more(&mut self, db: &impl Dictionary, known: bool, list: &mut Vec<Candidate>, most: usize) {
        if list.len() >= most {
            return;
        }
        let mut seen: HashSet<Word> = list.iter().map(|one| one.text.clone()).collect();
        let end = self.last_complete();
        let (mut future, mut complete) = (0, 0);
        let mut parts = if most == usize::MAX { FROM_PARTS } else { usize::MAX };
        while list.len() < most {
            let only = known || parts == 0;
            let first = self.text(FUTURE, if only { KNOWN } else { ALL }, future);
            let second = if only || end == 0 { None } else { self.text(end, ALL, complete) };
            // A complete text comes first if two are equal.
            let later = match (&first, &second) {
                (None, None) if only => break,
                (None, None) => {
                    parts = 0;
                    future = 0;
                    continue;
                }
                (Some(first), Some(second)) => first.score > second.score,
                (first, _) => first.is_some(),
            };
            let text = if later { first } else { second }.unwrap();
            if later { future += 1 } else { complete += 1 }
            let word = text.text();
            if seen.contains(&word) || db.blocked(&word) {
                continue;
            }
            let one = if later {
                self.future_candidate(&text)
            } else {
                let kind = if text.count() == 1 { Kind::Character } else { Kind::Joined };
                self.built.insert(word.clone(), text.clone());
                self.with_typed_keys(Candidate { text: word.clone(), kind, keys: end, cuts: text.cuts() })
            };
            if matches!(one.kind, Kind::Begun | Kind::Joined) {
                parts -= 1;
                if parts == 0 {
                    // The known words start again from the first one, and `seen` leaves out the ones of the list.
                    future = 0;
                }
            }
            seen.insert(word);
            list.push(one);
        }
    }

    /// The number of keys of each character of a phrase, if its characters fit the typed keys.
    /// `failed` holds the parts without a result, so that the time does not grow with the number of
    /// divisions.
    fn align(&self, word: &[u16], end: usize, failed: &mut HashSet<(usize, usize)>) -> Option<Vec<usize>> {
        if failed.contains(&(word.len(), end)) {
            return None;
        }
        let mut before = word;
        let last = match word {
            [] => return None,
            [.., 0xd800..=0xdbff, 0xdc00..=0xdfff] => word.len() - 2,
            _ => word.len() - 1,
        };
        before = &before[..last];
        let found = self.positions[end].pieces.iter().find_map(|(start, piece)| {
            let grade = piece.get(&word[last..])?.grade;
            if before.is_empty() {
                return (*start == 0 && grade == Match::Exact).then(|| vec![end]);
            }
            if grade == Match::Contrary || *start == 0 {
                return None;
            }
            let mut parts = self.align(before, *start, failed)?;
            parts.push(end - start);
            Some(parts)
        });
        if found.is_none() {
            failed.insert((word.len(), end));
        }
        found
    }

    /// The words of a text from parts in the list. It is empty for another text.
    pub fn parts(&self, text: &[u16]) -> Vec<Word> {
        self.built.get(text).map_or_else(Vec::new, |text| text.parts())
    }

    /// The first results for all keys that form complete codes, in the order of their score.
    /// The number is the position after these keys.
    pub fn results(&self) -> (usize, impl Iterator<Item = (Word, f64)>) {
        (self.last_complete(), self.top.iter().map(|(text, _)| (text.text(), text.score)))
    }

    /// The list for the user. Each text appears one time.
    ///
    /// The first entry is the result that the user gets without a choice.
    /// The order is: phrases, characters of the first syllable, other phrases, other characters, and
    /// the rows that contradict a typed tone. With a typed tone, the characters that start the first
    /// phrases follow the first character of the table. After the first characters, the list also shows the first
    /// characters of a shorter or longer front syllable with a typed tone, and the phrases of `complete`.
    /// A phrase with more keys is before a phrase with fewer
    /// keys. With equal keys, the rows of the table are first, then the known phrases, and then the
    /// phrases from parts. If a known phrase takes all keys, the phrases from parts are behind the first characters.
    /// If the full input is one code, its characters are before the phrases.
    pub fn candidates(&self) -> Vec<Candidate> {
        self.list(PHRASES_FIRST, CHARACTERS_FIRST, FULL_RESULTS, &[])
    }

    /// The same list with these predictions. `known`: without phrases from parts.
    pub fn candidates_with(&self, predicted: &[Candidate], known: bool) -> Vec<Candidate> {
        self.list(PHRASES_FIRST, CHARACTERS_FIRST, if known { 0 } else { FULL_RESULTS }, predicted)
    }

    /// The same list without phrases from parts
    pub fn known_candidates(&self) -> Vec<Candidate> {
        self.list(PHRASES_FIRST, CHARACTERS_FIRST, 0, &[])
    }

    /// The list for a table without tones. `rest` is a list of this search, and `near` has the codes and the words of the
    /// longer and shorter codes, in the order of the host. The order is the one of LIME:
    ///
    /// - The rows of the full code are first, all of them in the order of the table, because its author decided it. The best
    ///   known phrase for all keys is the second result.
    /// - Without such a row, up to three phrases for all keys are first: the known ones, or the ones from parts if no known
    ///   phrase takes all keys. If a longer code starts with the keys, only one
    ///   known phrase can be there, because the user has probably only begun this code.
    /// - Then `near` and the other results follow.
    pub fn table_candidates(&self, rest: Vec<Candidate>, near: impl Iterator<Item = (Word, Word)>) -> Vec<Candidate> {
        let last = self.positions.end();
        let row = |word: Word, keys: usize| {
            let one = count(&word) == 1;
            let cuts = if one { Some(vec![keys]) } else { self.align(&word, keys, &mut HashSet::new()) };
            Candidate { text: word, kind: if one { Kind::Character } else { Kind::Row }, keys, cuts: cuts.unwrap_or_default() }
        };
        let rows: Vec<_> = self.positions[last].more.rows.iter().map(|(word, _)| row(word.clone(), last)).collect();
        let mut begun = false;
        let mut others = Vec::new();
        for (code, word) in near {
            if code.len() <= last {
                others.push(row(word, code.len()));
            } else {
                begun = true;
                let cuts = if count(&word) == 1 { vec![last] } else { Vec::new() };
                others.push(Candidate { text: word, kind: Kind::Completed, keys: last, cuts });
            }
        }
        let full = |kind: Kind| rest.iter().filter(move |c| c.kind == kind && c.keys == last).cloned();
        let mut list = Vec::with_capacity(rows.len() + others.len() + rest.len());
        let mut rows = rows.into_iter();
        if let Some(first) = rows.next() {
            list.push(first);
            list.extend(full(Kind::Phrase).take(1));
        } else {
            list.extend(full(Kind::Phrase).take(if begun { 1 } else { PHRASES_FIRST }));
            // `rest` starts with a prediction if this one is before the texts from parts, see ld/known.rs.
            if list.is_empty() && !begun && rest.first().is_none_or(|c| c.kind != Kind::Predicted) {
                // Not the texts from parts that ld/known.rs left behind a prediction.
                let front = rest.iter().take_while(|c| c.kind != Kind::Predicted);
                list.extend(front.filter(|c| c.kind == Kind::Joined && c.keys == last).take(PHRASES_FIRST).cloned());
            }
        }
        list.extend(rows);
        let later = others.split_off(others.len().min(NEAR_FIRST));
        list.extend(others);
        list.extend(rest);
        list.extend(later);
        let mut seen = HashSet::new();
        list.retain(|c| seen.insert(c.text.clone()));
        list
    }

    /// The same list with other limits
    pub(crate) fn list(&self, phrases_first: usize, characters_first: usize, full_results: usize, predicted: &[Candidate]) -> Vec<Candidate> {
        let last = self.positions.end();
        let (end, _) = self.results();
        let ends = || (1..=last).rev().filter(|&end| end == last || self.positions[end + 1].more.starts);
        let mut phrases = Vec::new();
        let mut contrary = Vec::new();
        for position in ends() {
            let here = &self.positions[position];
            for (word, grade) in here.more.rows.iter().filter(|(word, _)| count(word) > 1) {
                let cuts = self.align(word, position, &mut HashSet::new());
                let fits = *grade == Match::Exact || cuts.is_some();
                let kind = if fits { Kind::Row } else { Kind::Contrary };
                let row = Candidate { text: word.clone(), kind, keys: position, cuts: cuts.unwrap_or_default() };
                if fits { phrases.push(row) } else { contrary.push(row) }
            }
            let known = |text: &[u16]| here.more.words.iter().any(|(word, ..)| **word == *text);
            let phrase = |text: &[u16], cuts| {
                let kind = if known(text) { Kind::Phrase } else { Kind::Joined };
                Candidate { text: text.to_vec(), kind, keys: position, cuts }
            };
            let mut words: Vec<_> = here.more.words.iter().collect();
            words.sort_by(|a, b| {
                let front = |word: &[u16]| self.singles.get(character(word)).map_or(UNKNOWN, |&entry| base(entry));
                b.2.total_cmp(&a.2).then_with(|| front(&b.0).total_cmp(&front(&a.0))).then_with(|| a.0.cmp(&b.0))
            });
            phrases.extend(words.into_iter().map(|(word, keys, _)| phrase(word, cuts(keys))));
            // A phrase that the model knows as a whole is before each phrase from parts.
            if position == end {
                let joined = self.top.iter().filter(|(text, blocked)| text.count() > 1 && !blocked && !known(&text.text()));
                let joined = joined.take(full_results);
                phrases.extend(joined.map(|(text, _)| phrase(&text.text(), text.cuts())));
            }
        }

        let characters = |position: usize| -> Vec<Candidate> {
            let here = &self.positions[position];
            let piece = here.pieces.iter().find(|(start, _)| *start == 0);
            // The rows for the full input also contain the symbols.
            let list: Vec<_> = if position == last {
                here.more.rows.iter().map(|(word, grade)| (&word[..], grade)).collect()
            } else {
                piece.iter().flat_map(|(_, piece)| piece.list()).map(|one| (&one.word[..], &one.grade)).collect()
            };
            let list = list.into_iter().filter(|(word, _)| count(word) == 1);
            let kind = |grade| if grade == Match::Exact { Kind::Character } else { Kind::Contrary };
            list.map(|(word, grade)| Candidate {
                text: word.to_vec(),
                kind: kind(*grade),
                keys: position,
                cuts: vec![position],
            })
            .collect()
        };
        let whole = last > 0 && characters(last).iter().any(|c| c.kind == Kind::Character);
        let known = phrases.iter().find(|c| c.kind == Kind::Phrase && c.keys == end);
        let first = match self.top.first() {
            _ if whole => last,
            Some(_) if known.is_some() => known.map_or(last, |c| c.cuts[0]),
            Some((text, _)) if end > 0 => text.cuts()[0],
            _ => last,
        };
        let (mut near, mut toned, mut far) = (Vec::new(), Vec::new(), Vec::new());
        for position in [first].into_iter().chain(ends().filter(|&p| p != first)) {
            let mut free = if self.positions[position].more.toned { characters_first } else { 0 };
            for one in characters(position) {
                match one.kind {
                    Kind::Contrary => contrary.push(one),
                    _ if position == first => near.push(one),
                    _ if free > 0 => {
                        toned.push(one);
                        free -= 1;
                    }
                    _ => far.push(one),
                }
            }
        }

        let mut seen = HashSet::new();
        phrases.retain(|c| seen.insert(c.text.clone()));
        let new = self.completed.iter().filter(|c| !seen.contains(&c.one.text));
        let mut completed: Vec<_> = new.map(|c| (c.own(), c.one.clone())).collect();
        // The user probably wants a known phrase for all keys more than a longer one.
        let full = |c: &Candidate| c.keys == last && matches!(c.kind, Kind::Row | Kind::Phrase);
        let full = whole || phrases.iter().any(full);
        // With a typed tone, an unfinished phrase is probably the wanted one, so the first group can have some of them.
        let mut middle = Vec::new();
        let typed_tone = self.positions.iter().any(|position| position.more.toned);
        if !whole && typed_tone {
            if let Some(keys) = phrases.first().map(|c| c.keys) {
                // They follow the first phrase and the known phrases with the same keys.
                let same = |c: &&Candidate| c.keys == keys && matches!(c.kind, Kind::Row | Kind::Phrase);
                let place = phrases.iter().take_while(same).count().max(1);
                let rest = completed.split_off(completed.len().min(phrases_first.saturating_sub(place)));
                phrases.splice(place..place, completed.into_iter().map(|(_, one)| one));
                completed = rest;
            } else {
                // Only characters are complete. A phrase of the user comes before them. A phrase that only the model has
                // is never first, so it follows the first character.
                let mut free = phrases_first;
                for own in [true, false] {
                    let (mut taken, mut rest) = (Vec::new(), Vec::new());
                    for one in completed {
                        if one.0 == own && free > 0 {
                            free -= 1;
                            taken.push(one.1);
                        } else {
                            rest.push(one);
                        }
                    }
                    if own { phrases = taken } else { middle = taken }
                    completed = rest;
                }
            }
        }
        let (mut early, mut late): (Vec<_>, _) = (completed.into_iter().map(|(_, one)| one).collect(), Vec::new());
        // Their numbers of keys are the typed ones already.
        let (mut predicted, mut predicted_late) = (predicted.to_vec(), Vec::new());
        if full {
            std::mem::swap(&mut early, &mut late);
            std::mem::swap(&mut predicted, &mut predicted_late);
        }
        // If a known phrase takes all keys, no phrase from parts is before the characters.
        let mut joined = Vec::new();
        if !whole && phrases.iter().any(|c| c.keys >= end && matches!(c.kind, Kind::Row | Kind::Phrase)) {
            (joined, phrases) = phrases.into_iter().partition(|c| c.kind == Kind::Joined);
        }
        joined.extend(phrases.split_off(phrases.len().min(phrases_first)));
        let more = joined;
        if !whole && typed_tone && !near.is_empty() {
            // The user often picks the characters that start the first phrases. The first character of the table stays
            // first, because it is the most frequent one. docs/DESIGN_LD_QP.md, section 3.3, has the measurement.
            // A phrase whose first character takes another number of keys starts with another reading of it.
            let same = |c: &&Candidate| c.cuts.first().is_none_or(|&keys| keys == near[0].keys);
            let known = phrases.iter().filter(|c| c.kind != Kind::Joined).filter(same);
            let mut fronts: Vec<&[u16]> = Vec::new();
            for one in known.map(|c| character(&c.text)) {
                if !fronts.contains(&one) {
                    fronts.push(one);
                }
            }
            near[1..].sort_by_key(|c| fronts.iter().position(|front| *front == c.text).unwrap_or(fronts.len()));
        }
        let others = near.split_off(near.len().min(characters_first));
        let rest = near.split_off(near.len().min(1));
        let groups = if whole {
            [near, middle, rest, toned, early, predicted, phrases, others, more, late, predicted_late, far, contrary]
        } else {
            [phrases, near, middle, rest, toned, early, predicted, more, late, predicted_late, others, far, contrary]
        };
        let mut seen = HashSet::new();
        let typed = |c: Candidate| if matches!(c.kind, Kind::Predicted | Kind::Begun) { c } else { self.with_typed_keys(c) };
        groups.into_iter().flatten().filter(|c| seen.insert(c.text.clone())).map(typed).collect()
    }
}

#[cfg(test)]
mod tests;
