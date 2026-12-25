/*
Copyright (c) 2012, Yahoo! Inc.  All rights reserved.

Redistribution and use of this software in source and binary forms,
with or without modification, are permitted provided that the following
conditions are met:

* Redistributions of source code must retain the above
  copyright notice, this list of conditions and the
  following disclaimer.

* Redistributions in binary form must reproduce the above
  copyright notice, this list of conditions and the
  following disclaimer in the documentation and/or other
  materials provided with the distribution.

* Neither the name of Yahoo! Inc. nor the names of its
  contributors may be used to endorse or promote products
  derived from this software without specific prior
  written permission of Yahoo! Inc.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
*/
//! Incremental Smart IM segmentation. The order of paths resolves equal scores.
use crate::entry::{Entry, FORGET_ANY, Result, Rows, TWO_KEY};
use crate::rank::{ADDED_SCORE, RARE_READING, UNKNOWN, deduction, highest, score, unknown};
use crate::spoken::{Last, Tones};
use crate::ways::{self, Following, Match, Partial, Piece, Rules, Way, back};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

pub type Word = Vec<u16>;
pub trait Dictionary {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry>;
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows>;
    /// A different value means that a restore replaced the data.
    fn generation(&self) -> i32 {
        0
    }
    /// The user removed this phrase. No search offers it. The caller read a row before, with `lookup` or `scan`.
    fn blocked(&self, _phrase: &[u16]) -> bool {
        false
    }
    /// The decisions of the user about the pairs with this first text, see `pairs::after`. Only the next words use them.
    #[cfg_attr(not(feature = "backup"), allow(dead_code))]
    fn decisions(&mut self, _first: &[u16]) -> Result<Vec<(Vec<u16>, bool)>> {
        Ok(Vec::new())
    }
    /// The supplied score of one word. -100 if the model does not have the row.
    fn supplied(&mut self, context: &[u16], word: &[u16]) -> Result<f64> {
        if context.is_empty() {
            return Ok(self.lookup(word)?.base);
        }
        Ok(self.scan(context, &[])?.into_iter().find(|(w, _)| w == word).map_or(-100.0, |(_, e)| e.base))
    }
}

/// The context of the words that start a sentence. A typed `^` is only one character, so it does not read these rows.
/// The word `^` after `END` has the share of the starts without a row.
const START: [u16; 2] = [b'^' as u16; 2];
/// The context of the words that end a sentence. The word `$` after it has the share of all words that end one.
const END: [u16; 2] = [b'$' as u16; 2];

/// The model has scores for the start and the end of a sentence. A model before them keeps the rules of 0.6.0.
#[derive(Clone, Copy)]
struct Limits {
    start: f64,
    end: f64,
}
impl Limits {
    fn read(db: &mut impl Dictionary) -> Result<Option<Self>> {
        let end = db.supplied(&END, &END[..1])?;
        if end <= -100.0 {
            return Ok(None);
        }
        let start = db.supplied(&END, &START[..1])?;
        Ok((start > -100.0).then_some(Self { start, end }))
    }
}

#[derive(Default)]
pub struct Unit<'a> {
    pub words: Vec<&'a [u16]>,
    pub scores: &'a [f64],
    pub key: &'a [u16],
    pub value: &'a [u16],
    pub selected: u32,
    pub locked: bool,
    pub punctuation: bool,
    pub span: usize,
    pub short: bool,
    pub symbol: bool,
    /// A phrase boundary follows this unit.
    pub boundary: bool,
    /// A two-key code of Dayi. The scores order its characters. A mark in the first place has priority.
    pub two_key: bool,
    /// A phrase of the result ends here.
    pub end: bool,
}

impl Unit<'_> {
    /// A two-key unit that is not a character now. It ends the phrase, but the text before it stays
    /// in the graph.
    fn mark(&self) -> bool {
        let index = if self.locked { self.selected as usize } else { 0 };
        self.two_key && self.words.get(index).is_some_and(|word| !single(word))
    }

    /// A sentence can start after this unit. A letter or a digit without a mark does not end one.
    fn ends_sentence(&self, phonetic: bool) -> bool {
        let last = char::decode_utf16(self.value.iter().copied()).last();
        phonetic && self.punctuation || self.mark() || last.is_some_and(|c| c.is_ok_and(|c| !c.is_alphanumeric()))
    }
}

pub(crate) fn tail(s: &[u16], limit: usize) -> &[u16] {
    let mut start = s.len();
    for _ in 0..limit {
        if start == 0 {
            break;
        }
        match s[start - 1] {
            0x3400..=0x4dbf | 0x4e00..=0x9fff => start -= 1,
            low @ 0xdc00..=0xdfff if start >= 2 && (0xd800..=0xdbff).contains(&s[start - 2]) => {
                let cp = 0x10000 + ((s[start - 2] as u32 - 0xd800) << 10) + (low as u32 - 0xdc00);
                if !(0x20000..=0x323af).contains(&cp) {
                    break;
                }
                start -= 2;
            }
            _ => break,
        }
    }
    &s[start..]
}

pub(crate) fn single(s: &[u16]) -> bool {
    !s.is_empty() && tail(s, 1) == s
}
pub(crate) fn character(s: &[u16]) -> &[u16] {
    match s.first() {
        Some(0xd800..=0xdbff) if s.len() > 1 => &s[..2],
        Some(_) => &s[..1],
        None => s,
    }
}

/// The base score of a word that the user imported, learned, or selected
fn known(e: Entry) -> f64 {
    if e.base < -10.0 { -6.0 } else { e.base }
}

#[cfg(test)]
thread_local! {
    /// A lower limit for the base score of a learned phrase. Only the measurement `learned` sets it.
    pub(crate) static PHRASE_LIMIT: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}
#[cfg(test)]
fn limited(word: &[u16], e: Entry) -> Entry {
    match PHRASE_LIMIT.get() {
        Some(limit) if (e.uses != 0 || e.order != 0) && character(word) != word => {
            let base = if e.base < -10.0 { -6.0 } else { e.base };
            Entry { base: base.max(limit), ..e }
        }
        _ => e,
    }
}

/// The added score of a word in the list of readings.
const READING_BONUS: f64 = 0.75;
/// The same for a model with `Limits`. The start and the end of a sentence do a part of the work of the bonus.
const LIMITS_READING_BONUS: f64 = 0.4;

/// The share of a character that is only in the list. The text gets it if the user selected it for this code. 注音 does not
/// use this value, because the host calculates its shares.
const LISTED_ONLY: f64 = f64::NEG_INFINITY;
/// The supplied score of a word that is not in the model
const NOT_SUPPLIED: f64 = -100.0;

/// Uses without keys can come from another reading of the word. If the word has a supplied score, they do
/// not count for a rare reading. The row with the keys of the selection stays.
fn ignore_other_readings(e: &mut Entry) {
    if e.base > -100.0 && e.order == 0 {
        e.uses = 0;
    }
}

/// The effect of the corrections of one character in 注音 and 二碼. Many characters have the same reading, and the text
/// around the character decides. So one correction does not make the character the first choice everywhere, and one
/// accidental choice has a small effect.
fn character_bonus(uses: i32) -> f64 {
    let uses = f64::from(uses.max(0));
    (0.3 * uses).min((1.0 + 30.0 * uses).log10())
}
/// The score of such a character after the word that was before it at the correction, for one use.
const CHARACTER_AFTER_WORD: f64 = -1.0;

/// The effect of text that the user sent without a selection. A selection adds 1.49 or more.
fn accepted_bonus(uses: i32) -> f64 {
    f64::from(1 + uses.clamp(0, 4)).log10()
}

/// Each character of the word is a choice of its layer.
fn fits(layers: &[Layer], last: &Layer, word: &[u16]) -> bool {
    let mut rest = word;
    let valid = layers.iter().chain([last]).all(|layer| {
        let ch = character(rest);
        rest = &rest[ch.len()..];
        !ch.is_empty() && layer.piece.get(ch).is_some()
    });
    valid && rest.is_empty()
}

/// The deductions of a word for its reading.
#[derive(Clone, Copy, Default)]
struct Cost {
    /// For the word.
    share: f64,
    /// For a pair. A pair that the user taught has no deduction.
    pair: f64,
    /// The score already has the choice of the user.
    chosen: bool,
    /// The tones of the first character
    first: Tones,
    /// The last character, and the deduction if it is 一 or 不 with its spoken tone. In other words, `before` is `pair`.
    last: Last,
    before: f64,
}

type Path = Way<Known>;

/// What a way knows about its last word
struct Known {
    /// A pair gave the score.
    linked: bool,
    /// The same for the score with the spoken tone
    spoken_linked: bool,
    /// The user imported or learned this word.
    personal: bool,
    /// The user imported, learned, or selected this word. The end of a sentence does not lower its score.
    chosen: bool,
    /// The score of the supplied model for the fixed order of a menu. Learning does not change it.
    supplied: f64,
    /// The supplied model has this phrase, or the user added it. A phrase without this mark is only learned.
    known: bool,
}
#[derive(Default)]
pub struct Layer {
    piece: Rc<Piece>,
    paths: Vec<Path>,
    longer: Vec<Partial>,
    best: usize,
    evidence: bool,
    /// The score, the path before, and if the user taught this pair.
    transitions: HashMap<Word, (f64, usize, bool)>,
    /// The best pair that the user taught. An untaught pair can be better before its deduction.
    taught: HashMap<Word, (f64, usize)>,
    /// The pairs without keys that the user learned, with their value before the learning.
    unlearned: HashMap<Word, f64>,
    /// The words after each path that can end in 一 or 不 with a spoken tone: the score of the pair, and if the user taught it.
    spoken: Vec<(usize, HashMap<Word, (f64, bool)>)>,
    /// The learned words after a path for the keys `@#e/xx:` of the two-key mode.
    decided: HashMap<(usize, Word), Vec<Word>>,
    ready: bool,
    key: Word,
    /// A word that ends here must not start before this layer.
    barrier: usize,
    boundary: bool,
    pub fallback: f64,
    prior: usize,
    /// For each path, the share of the next words that have no pair. `prepare` sets it.
    rests: Vec<f64>,
    /// A mark, for example a comma. The next word starts a sentence.
    mark: bool,
}

impl Layer {
    /// Give the last path its supplied score and the mark of an added phrase. `Graph::add` leaves out a word that
    /// crosses a boundary.
    fn supply(&mut self, start: usize, word: &[u16], row: Entry, extra: f64) {
        if let Some(path) = self.paths.last_mut()
            && path.start == start
            && *path.word == *word
        {
            if row.base > NOT_SUPPLIED {
                path.more.supplied = row.base + extra;
            }
            path.more.known = row.base > NOT_SUPPLIED || row.order != 0;
        }
    }

    /// The choice of a character that a way has here. A mark is one choice, also if it has several characters or none.
    fn choice(&self, ch: &[u16]) -> &ways::Choice {
        let found = if self.mark { self.piece.list().first() } else { self.piece.get(ch) };
        found.expect("each character of a way is a choice")
    }

    fn prepare(&mut self, db: &mut impl Dictionary, phonetic: bool) -> Result<()> {
        if self.ready {
            return Ok(());
        }
        for (i, node) in self.paths.iter().enumerate() {
            let mut spoken = node.spoken.map(|_| HashMap::new());
            let mut transition = |next: Word, pair: Entry| {
                if next.starts_with(&[b'@' as u16]) && pair.uses == 0 {
                    return;
                }
                let more = if pair.uses != 0 {
                        // `@keys:` and one character. A pair without keys can be a selection with a 簡碼 in 行列, so it is as
                        // strong as in DIME 2.0. A pair that the user only typed looks the same.
                        let keys = next.iter().rposition(|&ch| ch == b':' as u16).filter(|_| next[0] == b'@' as u16);
                        let character = keys.is_some_and(|i| single(&next[i + 1..])) && (phonetic || next[1..].starts_with(&TWO_KEY));
                        (if character { CHARACTER_AFTER_WORD } else { -0.1 }) / f64::from(pair.uses)
                    } else {
                        score(pair)
                    };
                let value = node.score + more;
                if let Some(spoken) = &mut spoken {
                    let one = spoken.entry(next.clone()).or_insert((more, pair.uses != 0));
                    if more > one.0 {
                        *one = (more, pair.uses != 0);
                    }
                }
                if pair.uses != 0 {
                    if next.starts_with(&[b'@' as u16]) {
                        // Only the two-key mode has these keys. The other modes compare the uses.
                        if next[1..].starts_with(&TWO_KEY)
                            && let Some(end) = next.iter().rposition(|&ch| ch == b':' as u16)
                        {
                            let words = self.decided.entry((i, next[..=end].to_vec())).or_default();
                            words.push(next[end + 1..].to_vec());
                        }
                    } else {
                        let old = node.score + score(Entry { uses: 0, ..pair });
                        let before = self.unlearned.entry(next.clone()).or_insert(old);
                        *before = before.max(old);
                        let hit = self.taught.entry(next.clone()).or_insert((value, i));
                        if value > hit.0 {
                            *hit = (value, i);
                        }
                    }
                }
                let hit = self.transitions.entry(next).or_insert((value, i, pair.uses != 0));
                if value > hit.0 {
                    *hit = (value, i, pair.uses != 0);
                }
            };
            let Following { rest, rows } = Following::read(db, &node.word)?;
            for (word, e) in rows {
                transition(word, e);
            }
            self.rests.push(rest);
            self.spoken.extend(spoken.map(|spoken| (i, spoken)));
            let value = node.score + rest;
            if i == 0 || value > self.fallback {
                self.fallback = value;
                self.prior = i;
            }
        }
        self.ready = true;
        Ok(())
    }
}

/// The words of 智慧選字 that end with one unit
struct UnitWords<'a, D> {
    graph: &'a mut Graph,
    db: &'a mut D,
    out: Layer,
    /// One learned character has a small effect.
    weak: bool,
    /// See `Graph::replaced`.
    replaced: HashMap<(usize, Word), i32>,
    /// The words with uses that do not count, see `ignore_other_readings`.
    ignored: HashMap<(usize, Word), Entry>,
}

impl<D: Dictionary> Rules for UnitWords<'_, D> {
    fn characters(&mut self, start: usize, piece: &Piece) -> Result<()> {
        for one in piece.list() {
            let (word, mut share) = (&one.word, one.share);
            if !self.graph.phonetic && share == LISTED_ONLY {
                let cost = Cost { share, pair: share, before: share, ..Cost::default() };
                self.graph.add(self.db, &mut self.out, start, word, Entry::default(), cost)?;
                continue;
            }
            let mut e = self.db.lookup(word)?;
            if share < RARE_READING {
                ignore_other_readings(&mut e);
            }
            if e.base <= -100.0 || e.personal() {
                share = 0.0;
            }
            let chosen = self.weak && e.uses != 0;
            if chosen {
                e.base = known(e) + character_bonus(e.uses);
                e.uses = 0;
            }
            let last = Last::new(&[], word, one.tones);
            self.graph.add(self.db, &mut self.out, start, word, e, Cost { share, pair: deduction(share), chosen, first: one.tones, last, before: 0.0 })?;
        }
        Ok(())
    }

    /// The phrases stay on their layer, so the graph can use them again.
    fn phrases(&mut self, start: usize, piece: &Piece) -> Result<Vec<Partial>> {
        // A mark starts no phrase. It can be a word, and its piece has only the first character of it.
        let Some(prev) = self.graph.layers[..start].last().filter(|prev| !prev.mark) else { return Ok(Vec::new()) };
        let mut new = Vec::new();
        if !self.graph.phonetic || !prev.key.is_empty() || start <= self.graph.fixed {
            for one in prev.piece.sorted() {
                let head = &one.word;
                for (word, e) in self.db.scan(&[], head)? {
                    // Most of the phrases do not fit, so check this before the copy.
                    if word.len() > head.len() && piece.get(character(&word[head.len()..])).is_some() {
                        new.push(Partial::new(start - 1, word.into(), e, 1, one));
                    }
                }
            }
        }
        Ok(piece.continued(new.iter().chain(&prev.longer), 1).collect())
    }

    fn complete(&mut self, phrase: Partial) -> Result<()> {
        let (start, before) = (phrase.start(), phrase.spoken().unwrap_or(phrase.reading));
        let Partial { word, entry: mut e, mut reading, rare, first, last, .. } = phrase;
        if self.db.blocked(&word) {
            return Ok(());
        }
        if let Some(uses) = self.replaced.get(&(start, word.to_vec())) {
            e.uses = (e.uses - uses).max(0);
        }
        let (original, deductions) = (e, reading);
        let listed_only = !self.graph.phonetic && reading == LISTED_ONLY;
        if e.order != 0 && !listed_only {
            reading = 0.0;
        } else if rare {
            ignore_other_readings(&mut e);
        }
        if e.uses != 0 && !listed_only {
            reading = 0.0;
        } else if original.uses != 0 {
            self.ignored.insert((start, word.to_vec()), original);
        }
        self.graph.add(self.db, &mut self.out, start, &word, e, Cost { share: reading, pair: reading, chosen: false, first, last, before })?;
        self.out.supply(start, &word, original, deductions);
        Ok(())
    }

    fn keep(&mut self, phrase: Partial) {
        self.out.longer.push(phrase);
    }
}

#[derive(Default)]
pub struct Graph {
    pub layers: Vec<Layer>,
    pub fixed: usize,
    pub skipped: usize,
    phonetic: bool,
    generation: i32,
    limits: Option<Limits>,
    /// The caller knows that a sentence starts at the first unit. Without this, an empty text before the units can also
    /// mean that the application does not give its text. Then the start of the buffer is not the start of a sentence.
    pub sentence: bool,
    /// The words of the first layer start a sentence.
    opening: bool,
}
pub struct Choice {
    pub position: usize,
    pub selected: u32,
    pub end: bool,
}
pub struct MenuItem {
    pub word: Word,
    pub start: usize,
    pub indices: Vec<u32>,
    pub score: f64,
}
impl Graph {
    fn add(
        &mut self,
        db: &mut impl Dictionary,
        out: &mut Layer,
        start: usize,
        word: &[u16],
        e: Entry,
        cost: Cost,
    ) -> Result<()> {
        if start < out.barrier {
            return Ok(());
        }
        #[cfg(test)]
        let e = limited(word, e);
        let listed_only = !self.phonetic && cost.pair == LISTED_ONLY;
        let base = if listed_only {
            LISTED_ONLY
        } else if unknown(e) {
            UNKNOWN
        } else {
            score(e) + cost.share
        };
        let mut path = Path {
            word: word.into(),
            score: base,
            start,
            prior: 0,
            spoken: None,
            more: Known {
                linked: false,
                spoken_linked: false,
                personal: e.personal(),
                chosen: cost.chosen || e.personal(),
                supplied: NOT_SUPPLIED,
                known: false,
            },
        };
        // 一 or 不 at the end can have its spoken tone. Then `spoken` is the score of the same way without the deduction for it.
        let mut last = (!unknown(e) && cost.last.is_open() && cost.pair < cost.before).then_some(cost.last);
        let plain = score(e) + cost.before;
        let mut spoken = plain;
        if start != 0 {
            self.layers[start - 1].prepare(db, self.phonetic)?;
            let prev = &self.layers[start - 1];
            path.prior = prev.prior;
            path.score += prev.fallback;
            spoken += prev.fallback;
            let mut hit = if listed_only { None } else { prev.transitions.get(word).copied() };
            if !out.key.is_empty() {
                let mut query = vec![b'@' as u16];
                for layer in &self.layers[start..] {
                    query.extend(&layer.key);
                    query.push(b' ' as u16);
                }
                query.extend(&out.key);
                query.push(b':' as u16);
                // In the two-key mode, a learned choice for these keys has priority over a pair that
                // all modes share. The choice must be possible now.
                if let Some((value, index, learned)) = &mut hit
                    && let Some(&old) = prev.unlearned.get(word)
                    && let Some(words) = prev.decided.get(&(*index, query.clone()))
                    && words.iter().any(|w| !db.blocked(w) && fits(&self.layers[start..], out, w))
                {
                    (*value, *learned) = (old, false);
                }
                query.extend(word);
                hit = prev.transitions.get(&query).copied().or(hit);
            }
            if let Some((mut value, mut index, learned)) = hit {
                let pair = (index, if learned { value } else { value + cost.before });
                if !learned && cost.pair < 0.0 {
                    value += cost.pair;
                    if let Some(&taught) = prev.taught.get(word)
                        && taught.0 > value
                    {
                        (value, index) = taught;
                    }
                }
                out.evidence = true;
                let best = highest(path.score, value, 0.0);
                if best > path.score {
                    path.score = best;
                    path.prior = index;
                    path.more.linked = true;
                    spoken = prev.paths[index].score + prev.rests[index] + plain;
                }
                if path.prior == pair.0 && pair.1 > spoken {
                    spoken = pair.1;
                    path.more.spoken_linked = true;
                }
            }
            // A way before this word can end in 一 or 不 with the spoken tone.
            for (index, pairs) in &prev.spoken {
                let front = prev.paths[*index].before(word, cost.first);
                if front == prev.paths[*index].score {
                    continue;
                }
                let pair = pairs.get(word).map(|&(value, taught)| (front + value, taught));
                let value = |deduction: f64| pair.map_or(f64::MIN, |(value, taught)| if taught { value } else { value + deduction });
                let front = front + prev.rests[*index];
                let best = highest(front + base, value(cost.pair), 0.0);
                out.evidence |= pair.is_some();
                if best > path.score {
                    (path.score, path.prior) = (best, *index);
                    path.more.linked = best > front + base;
                    spoken = highest(front + plain, value(cost.before), 0.0);
                    path.more.spoken_linked = spoken > front + plain;
                }
            }
            if word.len() == 1 {
                last = last.map(|last| last.after(&prev.paths[path.prior].word));
            }
        }
        if let Some(limits) = self.limits
            && (if start == 0 { self.opening } else { self.layers[start - 1].mark })
        {
            let listed = db.supplied(&START, word)?;
            // A start of a sentence is no evidence, because each sentence has one.
            if path.more.chosen {
                // The choice of the user has no deduction, and it gets the same advantage as the other words.
                let usual = db.supplied(&[], word)?;
                if usual > -100.0 {
                    path.score += (listed - usual).max(0.0);
                }
            } else {
                path.score = (path.score + limits.start).max(listed + cost.pair);
                spoken = (spoken + limits.start).max(listed + cost.before);
            }
        }
        path.spoken = last.filter(|_| spoken > path.score).map(|last| (last, spoken - path.score));
        if listed_only && path.score == LISTED_ONLY {
            return Ok(());
        }
        out.evidence |= start < self.layers.len() || e.uses != 0;
        if out.paths.is_empty() || path.score > out.paths[out.best].score {
            out.best = out.paths.len();
        }
        out.paths.push(path);
        Ok(())
    }

    pub fn extend(&mut self, db: &mut impl Dictionary, unit: &Unit) -> Result<bool> {
        let end = self.layers.len();
        let mut out = Layer {
            key: unit.key.to_vec(),
            boundary: unit.boundary,
            barrier: match self.layers.last() {
                Some(prev) if prev.boundary => end,
                Some(prev) => prev.barrier,
                None => 0,
            },
            ..Layer::default()
        };
        if unit.two_key || self.phonetic && self.limits.is_some() {
            // The table order of a two-key code has no meaning for the user. With `Limits`, the best score of a
            // 注音 reading is better than the table order.
            out.evidence = true;
        }
        let tones = if self.phonetic { Tones::of(unit.key) } else { Tones::default() };
        let (mut choices, mut seen) = (Vec::new(), HashSet::new());
        for (i, &word) in unit.words.iter().enumerate() {
            if (unit.locked && i != unit.selected as usize) || !single(word) || !seen.insert(word) {
                continue;
            }
            let share = if unit.locked { 0.0 } else { unit.scores.get(i).copied().unwrap_or(0.0) };
            choices.push(ways::Choice { word: word.into(), grade: Match::Exact, place: i as u32, share, tones });
        }
        if choices.is_empty() {
            return Ok(false);
        }
        // `add` needs all choices of the unit.
        out.piece = Rc::new(Piece::new(choices));
        let pieces = [(end, out.piece.clone())];
        // One learned character has a small effect, see `character_bonus`.
        let weak = self.phonetic || unit.two_key;
        let replaced = if unit.two_key { self.replaced(db, unit.key)? } else { HashMap::new() };
        let mut words = UnitWords { graph: self, db, out, weak, replaced, ignored: HashMap::new() };
        ways::extend(&mut words, &pieces)?;
        let UnitWords { mut out, replaced, ignored, .. } = words;
        let mut query = Vec::new();
        for n in 1..=8.min(end + 1) {
            let start = end + 1 - n;
            let key = if start == end {
                unit.key
            } else {
                &self.layers[start].key
            };
            if key.is_empty() {
                break;
            }
            if !query.is_empty() {
                query[0] = b' ' as u16;
            }
            query = [&[b'@' as u16], key, query.as_slice()].concat();
            let mut selected = false;
            for (word, mut e) in db.scan(&query, &[])? {
                if db.blocked(&word) {
                    continue;
                }
                selected |= e.uses != 0;
                if n == 1 && e.uses == 0 {
                    continue;
                }
                if !fits(&self.layers[start..], &out, &word) {
                    continue;
                }
                // The word has this reading, so its uses without keys count here too.
                if let Some(&original) = ignored.get(&(start, word.clone())) {
                    self.add(db, &mut out, start, &word, original, Cost::default())?;
                }
                let (row, chosen) = (e, e.uses != 0 || e.order != 0);
                if e.uses != 0 {
                    let full = (if n == 1 { -2.5 } else { -0.6 }) / f64::from(e.uses);
                    e.base = if weak && n == 1 {
                        full.min(known(db.lookup(&word)?) + character_bonus(e.uses))
                    } else {
                        full
                    };
                    e.uses = 0;
                    out.evidence = true;
                } else if e.order != 0 {
                    e.base = score(db.lookup(&word)?).max(ADDED_SCORE);
                } else {
                    e.base += self.reading_bonus();
                }
                // This score already has the choice of the user.
                e.order = 0;
                self.add(db, &mut out, start, &word, e, Cost { chosen, ..Cost::default() })?;
                out.supply(start, &word, row, self.reading_bonus());
            }
            if !unit.two_key {
                continue;
            }
            // The phrases that the user corrected in the two-key mode. A use counts as in the empty context.
            // The larger number counts, because both rows can come from the same selection.
            query[0] = b'*' as u16;
            for (word, corrected) in db.scan(&query, &[])? {
                if corrected.uses == 0 || db.blocked(&word) || !fits(&self.layers[start..], &out, &word) {
                    continue;
                }
                let mut e = db.lookup(&word)?;
                let old = replaced.get(&(start, word.clone())).copied().unwrap_or(0);
                e.uses = (e.uses - old).max(corrected.uses);
                self.add(db, &mut out, start, &word, e, Cost::default())?;
            }
            // Text that the user sent without a selection. A selection for the same keys has priority.
            // The shared uses have their own path, so they do not count here again.
            if selected {
                continue;
            }
            query[0] = b'+' as u16;
            for (word, accepted) in db.scan(&query, &[])? {
                if accepted.uses == 0 || db.blocked(&word) || !fits(&self.layers[start..], &out, &word) {
                    continue;
                }
                let mut e = db.lookup(&word)?;
                e.uses = 0;
                e.base = score(e) + accepted_bonus(accepted.uses);
                e.order = 0;
                self.add(db, &mut out, start, &word, e, Cost { chosen: true, ..Cost::default() })?;
            }
        }
        // Without a selection of the user, a code that has only such characters and marks ends the phrase.
        if out.paths.is_empty() {
            return Ok(false);
        }
        self.layers.push(out);
        Ok(true)
    }

    /// The phrases that end at this unit and that the user replaced in the two-key mode. The value is
    /// the number of shared uses before that. A later selection in any mode counts again.
    fn replaced(&self, db: &mut impl Dictionary, key: &[u16]) -> Result<HashMap<(usize, Word), i32>> {
        let mut result = HashMap::new();
        let mut keys = key.to_vec();
        for (start, layer) in self.layers.iter().enumerate().rev().take(7) {
            if key.is_empty() || layer.key.is_empty() {
                break;
            }
            keys = [layer.key.as_slice(), &[b' ' as u16], keys.as_slice()].concat();
            for (word, e) in db.scan(&[&[b'!' as u16], keys.as_slice()].concat(), &[])? {
                result.insert((start, word), e.uses);
            }
        }
        Ok(result)
    }

    pub fn build(
        &mut self,
        db: &mut impl Dictionary,
        before: &[u16],
        units: &[Unit],
        phonetic: bool,
    ) -> Result<()> {
        self.phonetic = phonetic;
        // The scores of the finished layers come from the data before the restore.
        if self.generation != db.generation() {
            self.generation = db.generation();
            self.layers.clear();
            self.fixed = 0;
        }
        if self.layers.is_empty() {
            self.limits = Limits::read(db)?;
            // The caller can skip the units up to a mark. The next unit starts a sentence, as in a graph of all units.
            self.opening = match self.skipped {
                0 => self.sentence && tail(before, 1).is_empty(),
                n => units.get(n - 1).is_some_and(|unit| unit.ends_sentence(phonetic)),
            };
        }
        if self.layers.is_empty() && self.skipped == 0 {
            let mut rest = tail(before, 8);
            while !rest.is_empty() {
                let ch = character(rest);
                self.extend(
                    db,
                    &Unit {
                        words: vec![ch],
                        ..Default::default()
                    },
                )?;
                rest = &rest[ch.len()..];
            }
            self.fixed = self.layers.len();
        }
        for (i, unit) in units
            .iter()
            .enumerate()
            .skip(self.skipped + self.layers.len() - self.fixed)
        {
            if phonetic && unit.punctuation || unit.mark() {
                let prior = self.last_word(db)?;
                let choice = ways::Choice { word: unit.value.into(), grade: Match::Exact, place: unit.selected, share: 0.0, tones: Tones::default() };
                let mut boundary = Layer {
                    piece: Rc::new(Piece::new(vec![choice])),
                    evidence: true,
                    mark: true,
                    ..Default::default()
                };
                boundary.paths.push(Path {
                    word: unit.value.into(),
                    score: 0.0,
                    start: self.layers.len(),
                    prior,
                    spoken: None,
                    more: Known { linked: false, spoken_linked: false, personal: false, chosen: false, supplied: NOT_SUPPLIED, known: false },
                });
                self.layers.push(boundary);
            } else if !self.extend(db, unit)? {
                self.layers.clear();
                self.fixed = 0;
                self.skipped = i + 1;
                self.opening = unit.ends_sentence(phonetic);
            }
        }
        Ok(())
    }

    fn reading_bonus(&self) -> f64 {
        if self.limits.is_some() { LIMITS_READING_BONUS } else { READING_BONUS }
    }

    /// The best path of the last layer if a mark follows it. With `Limits`, its last word ends a sentence.
    /// The user can still type a word after the last word of the text, so the end has an effect only here.
    fn last_word(&mut self, db: &mut impl Dictionary) -> Result<usize> {
        let Some(layer) = self.layers.last_mut() else { return Ok(0) };
        let Some(limits) = self.limits.filter(|_| !layer.mark) else { return Ok(layer.best) };
        layer.prepare(db, self.phonetic)?;
        let mut result = (f64::NEG_INFINITY, layer.best);
        for (i, path) in layer.paths.iter().enumerate() {
            let end = if path.more.chosen {
                0.0
            } else {
                db.supplied(&END, &path.word)?.max(limits.end + layer.rests[i])
            };
            if path.score + end > result.0 {
                result = (path.score + end, i);
            }
        }
        Ok(result.1)
    }

    fn best_path(&self) -> impl Iterator<Item = (usize, &Path)> {
        let last = self.layers.last().filter(|_| self.layers.len() > self.fixed);
        last.into_iter().flat_map(|layer| {
            back(self.layers.len(), &layer.paths[layer.best], self.fixed, |end| &self.layers[end - 1].paths)
        })
    }

    pub fn choices(&self) -> Vec<Choice> {
        let mut linked = false;
        let mut result = Vec::new();
        let mut next: Option<&Path> = None;
        for (end, path) in self.best_path() {
            let mut rest = &path.word[..];
            for i in path.start..end {
                let ch = character(rest);
                if i >= self.fixed {
                    let selected = if self.layers[end - 1].evidence || linked {
                        self.layers[i].choice(ch).place
                    } else {
                        0
                    };
                    result.push(Choice {
                        position: self.skipped + i - self.fixed,
                        selected,
                        end: i + 1 == end,
                    });
                }
                rest = &rest[ch.len()..];
            }
            let spoken = next.is_some_and(|next| path.before(&next.word, self.layers[end].choice(character(&next.word)).tones) > path.score);
            linked = if spoken { path.more.spoken_linked } else { path.more.linked };
            next = Some(path);
        }
        result
    }
    pub fn first(&self) -> usize {
        self.best_path()
            .last()
            .map_or(1, |(end, _)| end - self.fixed)
    }

    pub fn menu(
        db: Option<&mut impl Dictionary>,
        units: &mut [Unit],
        cursor: usize,
        before: &[u16],
        phonetic: bool,
        sentence: bool,
        fixed_order: bool,
    ) -> Result<Vec<MenuItem>> {
        let mut graph = Graph { sentence, ..Graph::default() };
        if let Some(db) = db
            && units.get(cursor).is_some_and(|u| !u.punctuation)
        {
            let end = menu_end(units, cursor, phonetic);
            for u in &mut units[..end] {
                u.locked = false;
            }
            graph.build(db, before, &units[..end], phonetic)?;
        }
        Ok(graph.items(units, cursor, fixed_order))
    }

    /// The menu from the graph of the same two-key units, without a new calculation.
    /// None if the graph does not show all choices. Then `menu` must make a new graph.
    pub fn current_menu(&self, units: &[Unit], cursor: usize, fixed_order: bool) -> Option<Vec<MenuItem>> {
        let current = units.get(cursor)?;
        if !current.two_key
            || self.skipped != 0
            || self.layers.len() != self.fixed + units.len()
            || units[..menu_end(units, cursor, false)].iter().any(|u| u.locked)
        {
            return None;
        }
        Some(self.items(units, cursor, fixed_order))
    }

    /// `fixed_order`: the phrases have the order of the supplied model, and the characters have the order of the table.
    /// A phrase that the user added comes after the supplied phrases with its length. A phrase that is only learned comes at the
    /// end of the menu, after the characters. So learning does not move an entry, and each selection key stays.
    /// The model does not keep the time of learning. The learned phrases have a fixed order: the longer one first, then the
    /// place of the characters in the table. So a phrase that is learned later can come before another learned phrase, and
    /// only there.
    fn items(&self, units: &[Unit], cursor: usize, fixed_order: bool) -> Vec<MenuItem> {
        let graph = self;
        if units.get(cursor).is_none_or(|u| u.punctuation) {
            return vec![];
        }
        let mut items: Vec<MenuItem> = Vec::new();
        let mut known = HashSet::new();
        let mut seen = HashSet::new();
        // The words in the list of readings have a bonus. A word of the user gets the same bonus in the menu,
        // so it keeps its place.
        let list_score = |path: &Path| {
            if fixed_order {
                path.more.supplied
            } else {
                path.score + if graph.phonetic && path.more.personal { graph.reading_bonus() } else { 0.0 }
            }
        };
        if cursor >= graph.skipped {
            let pos = graph.fixed + cursor - graph.skipped;
            for end in pos..graph.layers.len().min(pos + 8) {
                for path in &graph.layers[end].paths {
                    if path.start < graph.fixed || path.start > pos || path.start == end {
                        continue;
                    }
                    if path.more.known {
                        known.insert(&*path.word);
                    }
                    if !seen.insert(&path.word) {
                        // A learned row of the two-key mode or a reading row gives the same phrase a higher score.
                        let start = graph.skipped + path.start - graph.fixed;
                        if (units[cursor].two_key || graph.phonetic || fixed_order)
                            && let Some(item) = items.iter_mut().find(|i| *i.word == *path.word && i.start == start)
                        {
                            item.score = item.score.max(list_score(path));
                        }
                        continue;
                    }
                    let mut rest = &path.word[..];
                    let mut indices = Vec::new();
                    for layer in &graph.layers[path.start..=end] {
                        let ch = character(rest);
                        indices.push(layer.choice(ch).place);
                        rest = &rest[ch.len()..];
                    }
                    items.push(MenuItem {
                        word: path.word.to_vec(),
                        start: graph.skipped + path.start - graph.fixed,
                        indices,
                        score: list_score(path),
                    });
                }
            }
        }
        items.sort_by(|a, b| {
            let order = b.indices.len().cmp(&a.indices.len()).then_with(|| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            // The order of equal phrases does not depend on the row that gave them.
            if fixed_order { order.then_with(|| a.word.cmp(&b.word)) } else { order }
        });
        let mut learned = Vec::new();
        if fixed_order {
            (items, learned) = items.into_iter().partition(|item| known.contains(&item.word[..]));
            learned.retain(|item| !units[cursor].words.contains(&&item.word[..]));
            learned.sort_by(|a, b| b.indices.len().cmp(&a.indices.len()).then_with(|| a.indices.cmp(&b.indices)).then(a.start.cmp(&b.start)));
        }
        let mut singles: Vec<_> = units[cursor]
            .words
            .iter()
            .enumerate()
            .map(|(i, word)| MenuItem {
                word: word.to_vec(),
                start: cursor,
                indices: vec![i as u32],
                score: 0.0,
            })
            .collect();
        if units[cursor].two_key
            && !fixed_order
            && cursor >= graph.skipped
            && let Some(layer) = graph.layers.get(graph.fixed + cursor - graph.skipped)
        {
            let pos = graph.fixed + cursor - graph.skipped;
            let mut scores = HashMap::new();
            for path in layer.paths.iter().filter(|p| p.start == pos) {
                let value = scores.entry(&path.word[..]).or_insert(path.score);
                *value = value.max(path.score);
            }
            for item in &mut singles {
                // A mark stays in front of the characters.
                let score = scores.get(item.word.as_slice()).copied();
                item.score = match score {
                    _ if !single(&item.word) => f64::MAX,
                    Some(score) => score,
                    None => f64::MIN,
                };
            }
            singles.sort_by(|a, b| b.score.total_cmp(&a.score));
        }
        items.extend(singles);
        items.extend(learned);
        items
    }
}

/// The end of the text that has an effect on the menu.
fn menu_end(units: &[Unit], cursor: usize, phonetic: bool) -> usize {
    if phonetic {
        return units.len();
    }
    let characters = units[cursor..].iter().take_while(|u| tail(u.value, 1) == u.value);
    cursor + characters.count()
}

fn learnable(u: &Unit) -> bool {
    !u.symbol && single(u.value)
}

/// The phrases that the user corrected, for the empty context. All modes read these rows.
/// The two-key mode shares only a phrase in which the user selected each character.
/// `context_choices` gives its other phrases.
pub fn corrections(units: &[Unit], phonetic: bool) -> Vec<Word> {
    let words = corrected(units, phonetic).into_iter();
    let words = words.filter(|part| !units[part.clone()].iter().any(|u| u.two_key) || shared(&units[part.clone()]));
    words.map(|part| units[part].iter().flat_map(|u| u.value).copied().collect()).collect()
}

/// The user selected each character of this phrase of the two-key mode.
fn shared(part: &[Unit]) -> bool {
    part.len() > 1 && part.iter().all(|u| two_key_choice(u) && u.locked)
}

fn corrected(units: &[Unit], phonetic: bool) -> Vec<Range<usize>> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let u = &units[i];
        i += 1;
        if !u.locked {
            continue;
        }
        if phonetic {
            if u.key.is_empty() {
                continue;
            }
            let first = i - 1;
            let mut word = u.value.to_vec();
            while i < units.len()
                && units[i].locked
                && !units[i].key.is_empty()
                && units[i].span <= 1
                && word.len() < 8
            {
                word.extend(units[i].value);
                i += 1;
            }
            let beside = |i: usize| units.get(i).is_some_and(|v| !v.key.is_empty() && !v.locked && learnable(v));
            let (before, after) = (first > 0 && beside(first - 1), beside(i));
            if i - first == 1 && learnable(u) && (before || after) {
                // One character alone teaches nothing about its reading. Its neighbors show the word or the name.
                if before {
                    result.push(first - 1..i);
                }
                if after {
                    result.push(first..i + 1);
                }
            } else if !word.is_empty() && tail(&word, 8) == word {
                result.push(first..i);
            }
            continue;
        }
        if u.span == 0 || !learnable(u) {
            continue;
        }
        if (2..=8).contains(&u.span) && u.span <= units.len() + 1 - i {
            let rest = &units[i..i - 1 + u.span];
            if rest.iter().all(|v| learnable(v) && v.locked && v.span == 0) {
                result.push(i - 1..i - 1 + u.span);
                i += rest.len();
            }
            continue;
        }
        if u.short && units.len() > 1 {
            result.push(i - 1..i);
        }
        if i > 1 && learnable(&units[i - 2]) && !units[i - 2].boundary {
            if i == units.len() || !units[i].locked || units[i - 2].locked {
                result.push(i - 2..i);
            }
        } else if i < units.len() && !u.boundary && !units[i].locked && learnable(&units[i]) {
            result.push(i - 1..i + 1);
        } else if units.len() == 1 {
            result.push(i - 1..i);
        }
    }
    result
}

pub fn context_choices(units: &[Unit], phonetic: bool, graph: Option<&Graph>) -> Vec<(Word, Word)> {
    let mut result = Vec::new();
    if !phonetic {
        for window in units.windows(2) {
            if window.iter().any(|u| u.short && u.locked) && window.iter().all(learnable) {
                result.push((window[0].value.to_vec(), window[1].value.to_vec()));
            }
        }
    }
    if units.iter().any(|u| u.two_key) {
        for part in corrected(units, phonetic).into_iter().map(|part| &units[part]) {
            if part.iter().all(two_key_choice) && !shared(part) {
                result.push((keys(b'*', part), part.iter().flat_map(|u| u.value).copied().collect()));
            }
        }
    }
    let mut previous = Vec::new();
    let mut selected = false; // The user selected the previous word.
    let mut i = 0;
    while i < units.len() {
        let u = &units[i];
        if u.key.is_empty() || (!phonetic && u.locked && u.span == 0) {
            previous.clear();
            i += 1;
            continue;
        }
        let mut end = i + 1;
        if u.locked {
            while end < units.len()
                && end - i < 8
                && !units[end - 1].boundary
                && units[end].locked
                && !units[end].key.is_empty()
                && (end - i < u.span || units[end].span == 1 || (phonetic && units[end].span == 0))
            {
                end += 1;
            }
        } else if let Some(g) = graph
            && i >= g.skipped
            && let Some((limit, _)) = g
                .best_path()
                .find(|(_, p)| p.start == i - g.skipped + g.fixed)
        {
            while end < limit - g.fixed + g.skipped && end < units.len() && !units[end].locked {
                end += 1;
            }
        }
        let mut word = Vec::new();
        let mut query = Vec::new();
        for (j, v) in units[i..end].iter().enumerate() {
            word.extend(v.value);
            query.push(if j == 0 { b'@' as u16 } else { b' ' as u16 });
            query.extend(v.key);
        }
        if u.locked && !word.is_empty() && tail(&word, 8) == word {
            // The two-key mode already learned one selection at once (selection_choices).
            if !u.two_key || end - i != u.span {
                result.push((query.clone(), word.clone()));
            }
            if !previous.is_empty() {
                if u.two_key && selected {
                    // All modes share a pair of selected words. The row with the keys stays the
                    // choice for this code.
                    result.push((previous.clone(), word.clone()));
                }
                query.push(b':' as u16);
                query.extend(&word);
                result.push((previous, query));
            }
        }
        previous = word;
        selected = u.locked;
        i = end;
    }
    result
}

fn two_key_choice(u: &Unit) -> bool {
    u.two_key && !u.key.is_empty() && learnable(u)
}

/// The keys of some units after a prefix, as a context of the model.
fn keys(prefix: u8, units: &[Unit]) -> Word {
    let mut query = vec![u16::from(prefix)];
    for (i, u) in units.iter().enumerate() {
        if i > 0 {
            query.push(b' ' as u16);
        }
        query.extend(u.key);
    }
    query
}

/// One selection in the two-key mode, for `Model::learn`. First, the model forgets the learned words
/// that have a different character at the selected units. Then it learns the selection.
/// The other units can still change, so they have no effect.
/// `before` is the graph of the text before the selection. It has the phrases that the selection
/// replaces. The model keeps their shared rows, and the two-key mode ignores the earlier uses.
pub fn selection_choices(units: &[Unit], start: usize, before: Option<&Graph>) -> Vec<(Word, Word)> {
    let count = units.get(start).map_or(0, |u| u.span);
    let end = start + count;
    if count == 0 || end > units.len() || !units[start..end].iter().all(two_key_choice) {
        return vec![];
    }
    let mut result = Vec::new();
    for first in end.saturating_sub(7 + count)..end {
        for last in first.max(start)..units.len().min(first + 8) {
            let part = &units[first..=last];
            if !part.iter().all(two_key_choice) {
                break;
            }
            let mut pattern = Word::new();
            for (i, u) in part.iter().enumerate() {
                if (start..end).contains(&(first + i)) {
                    pattern.extend(u.value);
                } else {
                    pattern.push(FORGET_ANY);
                }
            }
            result.push((keys(b'-', part), pattern));
        }
    }
    let current = before.filter(|g| g.skipped == 0 && g.layers.len() == g.fixed + units.len());
    let mut seen = HashSet::new();
    for (last, layer) in current.iter().flat_map(|g| g.layers[g.fixed..].iter().enumerate()) {
        for path in &layer.paths {
            let Some(first) = path.start.checked_sub(current.map_or(0, |g| g.fixed)) else {
                continue;
            };
            let part = &units[first..=last];
            if part.len() < 2 || first >= end || last < start || !part.iter().all(two_key_choice) {
                continue;
            }
            let mut rest = &path.word[..];
            let mut different = false;
            for (i, u) in part.iter().enumerate() {
                let ch = character(rest);
                rest = &rest[ch.len()..];
                different |= (start..end).contains(&(first + i)) && ch != u.value;
            }
            if different && seen.insert((first, &path.word)) {
                result.push((keys(b'!', part), path.word.to_vec()));
            }
        }
    }
    let word = units[start..end].iter().flat_map(|u| u.value).copied().collect();
    result.push((keys(b'@', &units[start..end]), word));
    result
}

/// The phrases without a selected character, when the user sends the text of the two-key mode.
pub fn accepted_choices(units: &[Unit]) -> Vec<(Word, Word)> {
    units
        .split_inclusive(|u| u.end)
        .filter(|part| part.len() <= 8 && part.iter().all(|u| two_key_choice(u) && !u.locked))
        .map(|part| (keys(b'+', part), part.iter().flat_map(|u| u.value).copied().collect()))
        .collect()
}

#[cfg(all(test, any(windows, target_vendor = "apple", feature = "backup")))]
mod tests;
