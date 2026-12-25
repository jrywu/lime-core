//! The 連打 search. The user types the codes of several characters without an end key.
//! The search considers each way to divide the keys, and the language model ranks the results.
//! docs/LIME_CORE_LD_QP.md defines the behavior.
//!
//! The search reads only. The result depends on the keys and the data only. The work for the earlier
//! keys stays in memory, and it has the same content as a new search for these keys.
//! This module does not depend on a platform, on a SQLite provider, or on an input method.
use crate::codes::{Codes, SPACE, Word};
use crate::entry::{Entry, Result};
use crate::rank::{UNKNOWN, base, deduction, highest, score};
use crate::selection::{Dictionary, character};
use crate::spoken::{Last, Tones};
use crate::ways::{self, Choice, Cuts, Following, LONGEST_PHRASE, Match, Partial, Piece, Rules, Way, back};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The number of results that the search keeps for each position.
const PATHS: usize = 30;
/// The number of characters of one piece that can be a word alone. A phrase can use all characters.
const SINGLES: usize = 40;
/// The search uses this number of keys at most. The memory grows with the square of the length.
/// The number of keys of one character must fit into `Cuts`.
pub const LONGEST_INPUT: usize = 200;
/// The list starts with this number of phrases at most.
pub const PHRASES_FIRST: usize = 3;
/// Then the characters of the first syllable follow, up to this number.
pub const CHARACTERS_FIRST: usize = 5;
/// The number of phrases with an unfinished last syllable
pub const COMPLETED: usize = 5;
/// The number of results for the full keys that are not a row of the table or a known phrase.
pub const FULL_RESULTS: usize = 10;

type Path = Way<Listed>;

/// What the list needs from a way
#[derive(Clone)]
struct Listed {
    /// The score of the front character. It decides between equal scores.
    front: f64,
    /// The keys of the last word
    cuts: Cuts,
    /// The text of the whole way
    text: Rc<[u16]>,
    /// The user removed this text. It can still be the start of a longer result.
    blocked: bool,
}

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

/// The transitions from one word.
struct Transitions {
    fallback: f64,
    /// In the order of the words, with their score. A word can appear two times. The user taught the pairs with `true`.
    next: Vec<(Word, f64, bool)>,
}

impl Transitions {
    /// The model has no reading for a pair, so the score gets the deduction `reading`.
    fn pair(&self, word: &[u16], reading: f64) -> Option<f64> {
        let first = self.next.partition_point(|(next, ..)| next.as_slice() < word);
        let same = self.next[first..].iter().take_while(|(next, ..)| next == word);
        same.map(|&(_, score, taught)| if taught { score } else { score + reading }).reduce(f64::max)
    }

    /// The score of a word after this one. `front` is the score of the way to this word. `base` is the score of the word alone, with the
    /// deduction `reading`.
    fn join(&self, front: f64, word: &[u16], base: f64, reading: f64) -> f64 {
        let pair = self.pair(word, reading).map_or(f64::MIN, |pair| front + pair);
        highest(front + base, pair, self.fallback)
    }
}

/// The results for the keys before one position.
#[derive(Default)]
struct Position {
    /// A result can end before the last key. This is false for a key that cannot start a code.
    starts: bool,
    /// The last syllable has a typed tone.
    toned: bool,
    /// The last key has no effect, also for the keys after it.
    idle: bool,
    /// The idle keys that separate two pieces.
    boundaries: Vec<usize>,
    paths: Vec<Path>,
    partials: Vec<Partial>,
    heads: Vec<Head>,
    /// The words from the first key to this position that the model contains, with their score.
    words: Vec<(Rc<[u16]>, Cuts, f64)>,
    /// The pieces that end here, with their start position.
    pieces: Vec<(usize, Rc<Piece>)>,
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
    /// A phrase of the model. The keys have only the first part of the code of its last character.
    Completed,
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
    positions: Vec<Position>,
    /// The version of the data. Another version starts the search again.
    version: Vec<i32>,
    /// The addition to the score of each known phrase. It depends on the input method.
    bonus: f64,
    /// Rows of the model for this input. They depend on the data only.
    phrases: HashMap<Word, Rc<[Known]>>,
    following: HashMap<Rc<[u16]>, Rc<Transitions>>,
    singles: HashMap<Word, Entry>,
    pieces: HashMap<Word, Rc<Piece>>,
    /// The results of `complete` for the present keys
    completed: Vec<Completed>,
    /// The Chinese characters directly before the input. They only change scores, and the list never shows them.
    before: Word,
    /// The words that can end `before`: the score of the best way to each one, and the words that follow it
    origins: Option<Rc<[Origin]>>,
}

/// The best origin has the score 0.
type Origin = (f64, Rc<Transitions>);

fn cuts(keys: &Cuts) -> Vec<usize> {
    keys.iter().filter(|&&n| n > 0).map(|&n| usize::from(n)).collect()
}

/// The best score of a word after one of these words, see `Transitions::join`.
fn join(origins: &[Origin], word: &[u16], base: f64, reading: f64) -> f64 {
    let scores = origins.iter().map(|(score, next)| next.join(*score, word, base, reading));
    scores.fold(f64::MIN, f64::max)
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

impl Completed {
    /// The phrase is from the user or from the table of the user.
    fn own(&self) -> bool {
        self.table || self.learned
    }
}

impl Position {
    /// The same results with one more key, which belongs to the last character of each result.
    fn with_idle_key(&self) -> Self {
        Self {
            starts: false,
            toned: self.toned,
            idle: true,
            boundaries: self.boundaries.clone(),
            paths: self.paths.iter().map(with_longer_end).collect(),
            partials: self.partials.iter().map(with_longer_cuts).collect(),
            heads: self.heads.clone(),
            words: self.words.iter().map(|(word, cuts, base)| (word.clone(), longer(*cuts), *base)).collect(),
            pieces: self.pieces.clone(),
            rows: self.rows.clone(),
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
        let mut singles = Vec::new();
        for one in exact() {
            let entry = self.search.single(self.db, &one.word)?;
            // The uses belong to the character, so a character that the user knows has no deduction.
            let share = if entry.base <= -100.0 || entry.personal() { 0.0 } else { one.share };
            singles.push((base(entry) + share, deduction(share), share, one));
        }
        // The sort is stable, so equal scores keep the order of the table.
        singles.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut cuts = Cuts::default();
        cuts[0] = (self.end - start) as u8;
        let singles = singles.iter().take(SINGLES);
        self.edges.extend(singles.map(|&(base, reading, share, one)| {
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
        Ok(piece.continued(self.search.positions[start].partials.iter(), (self.end - start) as u8).collect())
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
            positions: vec![Position::default()],
            version: Vec::new(),
            bonus,
            phrases: HashMap::new(),
            following: HashMap::new(),
            singles: HashMap::new(),
            pieces: HashMap::new(),
            completed: Vec::new(),
            before: Word::new(),
            origins: None,
        }
    }

    fn clear(&mut self) {
        *self = Self { before: std::mem::take(&mut self.before), ..Self::new(self.bonus) };
    }

    /// The characters directly before the input, see `selection::tail`. No text gives the results of a search without this call.
    /// The next `update` joins the words again, but it does not read the rows of the input again.
    pub fn set_before(&mut self, text: &[u16]) {
        if self.before == text {
            return;
        }
        self.before = text.to_vec();
        self.origins = None;
        self.keys.clear();
        self.positions.truncate(1);
        self.completed.clear();
    }

    /// Divide the text before the input into words in each way, and keep the last words.
    fn origins(&mut self, db: &mut impl Dictionary) -> Result<Rc<[Origin]>> {
        if let Some(origins) = &self.origins {
            return Ok(origins.clone());
        }
        let text = self.before.clone();
        let mut ends = vec![0];
        while let Some(&last) = ends.last().filter(|&&last| last < text.len()) {
            ends.push(last + character(&text[last..]).len());
        }
        let mut ways: Vec<Vec<Origin>> = vec![Vec::new()];
        for end in 1..ends.len() {
            let mut here = Vec::new();
            for start in 0..end {
                let word: Rc<[u16]> = text[ends[start]..ends[end]].into();
                let entry = db.lookup(&word)?;
                let known = entry.base > -100.0 || entry.personal();
                if end - start > 1 && (!known || db.blocked(&word)) {
                    continue;
                }
                let score = if start == 0 { base(entry) } else { join(&ways[start], &word, base(entry), 0.0) };
                here.push((score, self.follow(db, &word)?));
            }
            ways.push(here);
        }
        let mut last = ways.pop().unwrap_or_default();
        let best = last.iter().map(|one| one.0).fold(f64::MIN, f64::max);
        last.iter_mut().for_each(|one| one.0 -= best);
        let origins: Rc<[Origin]> = last.into();
        self.origins = Some(origins.clone());
        Ok(origins)
    }

    /// Search for these standard keys. The search uses the results for the keys that are the same as
    /// before. `version` changes when the data of the model or of the table changes.
    /// The keys after `LONGEST_INPUT` have no effect, as an unfinished code at the end.
    pub fn update(
        &mut self,
        db: &mut impl Dictionary,
        codes: &mut impl Codes,
        version: &[i32],
        keys: &[u16],
    ) -> Result<()> {
        if self.version != version {
            self.clear();
            self.version = version.to_vec();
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
        self.positions.truncate(same + 1);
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
        for &key in keys {
            self.keys.push(key);
            let position = self.extend(db, codes)?;
            self.positions.push(position);
        }
        Ok(())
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
            let partials: Vec<_> = self.positions[start].partials.iter().filter(last).cloned().collect();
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
        self.positions.get(key + 1).is_some_and(|position| position.idle)
    }

    /// The keys of this range without the idle keys that `keep` does not contain.
    fn active(&self, range: std::ops::Range<usize>, keep: &[usize]) -> Word {
        range.filter(|key| !self.idle(*key) || keep.contains(key)).map(|key| self.keys[key]).collect()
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
        for head in std::mem::take(&mut self.positions[position].heads) {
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
                self.positions[position].partials.extend(partials);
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
        let boundaries = self.positions[end - 1].boundaries.clone();
        let starts = codes.starts(self.keys[end - 1]);
        let mut out = Position { starts, toned: !starts, boundaries, ..Position::default() };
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
                    if !out.boundaries.contains(&key) {
                        out.boundaries.push(key);
                    }
                    continue;
                }
                out.pieces.push((start, piece));
            }
        }
        let mut words = KeyWords { search: self, db, end, edges: Vec::new(), heads: Vec::new(), partials: Vec::new() };
        ways::extend(&mut words, &out.pieces)?;
        let KeyWords { mut edges, heads, partials, .. } = words;
        if !self.before.is_empty() {
            let origins = self.origins(db)?;
            for edge in edges.iter_mut().filter(|edge| edge.start == 0) {
                edge.base = join(&origins, &edge.word, edge.base, edge.reading);
                if let Some((last, base, reading)) = &mut edge.spoken {
                    *last = last.after(if edge.word.len() == 1 { &self.before } else { &[] });
                    *base = join(&origins, &edge.word, *base, *reading);
                }
            }
        }
        (out.heads, out.partials) = (heads, partials);
        let keys = self.active(0..end, &out.boundaries);
        out.rows = codes.direct(&keys)?;
        out.rows.retain(|(word, _)| !db.blocked(word));
        // Two divisions of the keys can give the same phrase.
        let mut seen = HashSet::new();
        out.partials.retain(|p| seen.insert((p.start(), p.word.clone(), p.count())));
        out.words = edges
            .iter()
            .filter(|edge| edge.start == 0 && edge.cuts[1] > 0)
            .map(|edge| (edge.word.clone(), edge.cuts, edge.base))
            .collect();
        out.paths = self.rank(db, edges)?;
        // A key that cannot start a code, for example a tone, is idle if it gives no result here: a
        // second tone, or a tone that no character has. It must not remove the earlier results.
        let result = !out.paths.is_empty() || out.rows.iter().any(|(_, grade)| *grade == Match::Exact);
        if !out.starts && !result {
            return Ok(self.positions[end - 1].with_idle_key());
        }
        Ok(out)
    }

    fn follow(&mut self, db: &mut impl Dictionary, word: &Rc<[u16]>) -> Result<Rc<Transitions>> {
        if let Some(found) = self.following.get(word) {
            return Ok(found.clone());
        }
        let Following { rest: fallback, mut rows } = Following::read(db, word)?;
        // A row with `@` belongs to the corrections of 智慧選字.
        rows.retain(|(word, entry)| word.first() != Some(&(b'@' as u16)) && base(*entry) > UNKNOWN);
        let mut next: Vec<_> = rows.into_iter().map(|(word, entry)| (word, score(entry), entry.uses != 0)).collect();
        next.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let found = Rc::new(Transitions { fallback, next });
        self.following.insert(word.clone(), found.clone());
        Ok(found)
    }

    /// Join the words to the paths of their start position, and keep the best different texts.
    fn rank(&mut self, db: &mut impl Dictionary, edges: Vec<Edge>) -> Result<Vec<Path>> {
        struct Joined {
            score: f64,
            front: f64,
            edge: usize,
            prior: usize,
        }
        let mut found = Vec::new();
        let mut follow: HashMap<usize, Vec<Rc<Transitions>>> = HashMap::new();
        for (i, edge) in edges.iter().enumerate() {
            if edge.start == 0 {
                let front = base(self.single(db, character(&edge.word))?);
                found.push(Joined { score: edge.base, front, edge: i, prior: 0 });
                continue;
            }
            if !follow.contains_key(&edge.start) {
                let last: Vec<_> = self.positions[edge.start].paths.iter().map(|p| p.word.clone()).collect();
                let rows = last.iter().map(|word| self.follow(db, word)).collect::<Result<_>>()?;
                follow.insert(edge.start, rows);
            }
            let paths = &self.positions[edge.start].paths;
            for (prior, (path, next)) in paths.iter().zip(&follow[&edge.start]).enumerate() {
                let score = next.join(path.before(&edge.word, edge.first), &edge.word, edge.base, edge.reading);
                found.push(Joined { score, front: path.more.front, edge: i, prior });
            }
        }
        let text = |joined: &Joined| -> Word {
            let edge = &edges[joined.edge];
            let before = self.positions[edge.start].paths.get(joined.prior).filter(|_| edge.start > 0);
            [before.map_or(&[][..], |path| &path.more.text), &edge.word].concat()
        };
        let order = |a: &Joined, b: &Joined| -> Ordering {
            b.score.total_cmp(&a.score).then_with(|| b.front.total_cmp(&a.front)).then_with(|| text(a).cmp(&text(b)))
        };
        // Only a small part of the list is necessary. Sort more of it only if many texts are equal.
        let mut paths = Vec::new();
        let mut seen: HashSet<Rc<[u16]>> = HashSet::new();
        let mut done = 0;
        while done < found.len() && paths.len() < PATHS {
            let rest = &mut found[done..];
            let size = rest.len().min(PATHS * 4);
            if size < rest.len() {
                rest.select_nth_unstable_by(size, order);
            }
            rest[..size].sort_by(order);
            for joined in &rest[..size] {
                let whole: Rc<[u16]> = text(joined).into();
                if paths.len() < PATHS && seen.insert(whole.clone()) {
                    let edge = &edges[joined.edge];
                    // The same way without the deduction for the last character
                    let spoken = edge.spoken.map(|(mut last, base, reading)| {
                        if edge.start == 0 {
                            return (last, base - joined.score);
                        }
                        let path = &self.positions[edge.start].paths[joined.prior];
                        if edge.word.len() == 1 {
                            last = last.after(&path.word);
                        }
                        let next = &follow[&edge.start][joined.prior];
                        (last, next.join(path.before(&edge.word, edge.first), &edge.word, base, reading) - joined.score)
                    });
                    paths.push(Path {
                        spoken,
                        word: edge.word.clone(),
                        score: joined.score,
                        start: edge.start,
                        prior: joined.prior,
                        more: Listed { front: joined.front, cuts: edge.cuts, blocked: db.blocked(&whole), text: whole },
                    });
                }
            }
            done += size;
        }
        Ok(paths)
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

    /// The number of keys of each character of a path.
    fn path_cuts(&self, end: usize, path: &Path) -> Vec<usize> {
        let ways = back(end, path, 0, |position| &self.positions[position].paths);
        let parts: Vec<_> = ways.map(|(_, path)| cuts(&path.more.cuts)).collect();
        parts.into_iter().rev().flatten().collect()
    }

    /// The words of a phrase from parts that takes all keys. It is empty for another text.
    pub fn parts(&self, text: &[u16]) -> Vec<Word> {
        let end = self.results().0;
        let Some(path) = self.positions[end].paths.iter().find(|path| *path.more.text == *text) else { return Vec::new() };
        let ways = back(end, path, 0, |position| &self.positions[position].paths);
        let mut parts: Vec<_> = ways.map(|(_, path)| path.word.to_vec()).collect();
        parts.reverse();
        parts
    }

    /// The results for all keys that form complete codes, in the order of their score.
    /// The number is the position after these keys.
    pub fn results(&self) -> (usize, impl Iterator<Item = (&[u16], f64)>) {
        let end = (1..self.positions.len()).rev().find(|&end| !self.positions[end].paths.is_empty());
        let end = end.unwrap_or(0);
        (end, self.positions[end].paths.iter().map(|path| (&path.more.text[..], path.score)))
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
        self.list(PHRASES_FIRST, CHARACTERS_FIRST, FULL_RESULTS)
    }

    /// The same list without phrases from parts
    pub fn known_candidates(&self) -> Vec<Candidate> {
        self.list(PHRASES_FIRST, CHARACTERS_FIRST, 0)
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
        let last = self.positions.len() - 1;
        let row = |word: Word, keys: usize| {
            let one = count(&word) == 1;
            let cuts = if one { Some(vec![keys]) } else { self.align(&word, keys, &mut HashSet::new()) };
            Candidate { text: word, kind: if one { Kind::Character } else { Kind::Row }, keys, cuts: cuts.unwrap_or_default() }
        };
        let rows: Vec<_> = self.positions[last].rows.iter().map(|(word, _)| row(word.clone(), last)).collect();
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
            if list.is_empty() && !begun {
                list.extend(full(Kind::Joined).take(PHRASES_FIRST));
            }
        }
        list.extend(rows);
        list.extend(others);
        list.extend(rest);
        let mut seen = HashSet::new();
        list.retain(|c| seen.insert(c.text.clone()));
        list
    }

    /// The same list with other limits
    pub(crate) fn list(&self, phrases_first: usize, characters_first: usize, full_results: usize) -> Vec<Candidate> {
        let last = self.positions.len() - 1;
        let (end, _) = self.results();
        let ends = || (1..=last).rev().filter(|&end| end == last || self.positions[end + 1].starts);
        let mut phrases = Vec::new();
        let mut contrary = Vec::new();
        for position in ends() {
            let here = &self.positions[position];
            for (word, grade) in here.rows.iter().filter(|(word, _)| count(word) > 1) {
                let cuts = self.align(word, position, &mut HashSet::new());
                let fits = *grade == Match::Exact || cuts.is_some();
                let kind = if fits { Kind::Row } else { Kind::Contrary };
                let row = Candidate { text: word.clone(), kind, keys: position, cuts: cuts.unwrap_or_default() };
                if fits { phrases.push(row) } else { contrary.push(row) }
            }
            let known = |text: &[u16]| here.words.iter().any(|(word, ..)| **word == *text);
            let phrase = |text: &[u16], cuts| {
                let kind = if known(text) { Kind::Phrase } else { Kind::Joined };
                Candidate { text: text.to_vec(), kind, keys: position, cuts }
            };
            let mut words: Vec<_> = here.words.iter().collect();
            words.sort_by(|a, b| {
                let front = |word: &[u16]| self.singles.get(character(word)).map_or(UNKNOWN, |&entry| base(entry));
                b.2.total_cmp(&a.2).then_with(|| front(&b.0).total_cmp(&front(&a.0))).then_with(|| a.0.cmp(&b.0))
            });
            phrases.extend(words.into_iter().map(|(word, keys, _)| phrase(word, cuts(keys))));
            // A phrase that the model knows as a whole is before each phrase from parts.
            if position == end {
                let joined = here.paths.iter().filter(|path| count(&path.more.text) > 1 && !path.more.blocked && !known(&path.more.text));
                let joined = joined.take(full_results);
                phrases.extend(joined.map(|path| phrase(&path.more.text, self.path_cuts(position, path))));
            }
        }

        let characters = |position: usize| -> Vec<Candidate> {
            let here = &self.positions[position];
            let piece = here.pieces.iter().find(|(start, _)| *start == 0);
            // The rows for the full input also contain the symbols.
            let list: Vec<_> = if position == last {
                here.rows.iter().map(|(word, grade)| (&word[..], grade)).collect()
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
        let first = match self.positions[end].paths.first() {
            _ if whole => last,
            Some(_) if known.is_some() => known.map_or(last, |c| c.cuts[0]),
            Some(path) if end > 0 => self.path_cuts(end, path)[0],
            _ => last,
        };
        let (mut near, mut toned, mut far) = (Vec::new(), Vec::new(), Vec::new());
        for position in [first].into_iter().chain(ends().filter(|&p| p != first)) {
            let mut free = if self.positions[position].toned { characters_first } else { 0 };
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
        let typed_tone = self.positions.iter().any(|position| position.toned);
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
        let (mut early, mut late) = (completed.into_iter().map(|(_, one)| one).collect(), Vec::new());
        if full {
            std::mem::swap(&mut early, &mut late);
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
            // first, because it is the most frequent one. LIME_LD_RESULTS.md has the measurement.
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
            [near, middle, rest, toned, early, phrases, others, more, late, far, contrary]
        } else {
            [phrases, near, middle, rest, toned, early, more, late, others, far, contrary]
        };
        let mut seen = HashSet::new();
        groups.into_iter().flatten().filter(|c| seen.insert(c.text.clone())).map(|c| self.with_typed_keys(c)).collect()
    }
}

#[cfg(test)]
mod tests;
