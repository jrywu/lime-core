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
use crate::model::{Entry, FORGET_ANY, Rows, TWO_KEY};
use crate::sqlite::Result;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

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
    fn decisions(&mut self, _first: &[u16]) -> Result<Vec<(Vec<u16>, bool)>> {
        Ok(Vec::new())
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
fn character(s: &[u16]) -> &[u16] {
    match s.first() {
        Some(0xd800..=0xdbff) if s.len() > 1 => &s[..2],
        Some(_) => &s[..1],
        None => s,
    }
}

fn score(e: Entry) -> f64 {
    let base = if (e.order != 0 || e.uses != 0) && e.base < -10.0 {
        -6.0
    } else {
        e.base
    };
    base + (1.0 + 30.0 * f64::from(e.uses)).log10()
}
pub fn highest(unigram: f64, bigram: f64, backoff: f64) -> f64 {
    let fallback = unigram + backoff;
    if bigram > fallback { bigram } else { fallback }
}

/// The added score of a word in the list of readings.
const READING_BONUS: f64 = 0.75;
/// A reading with a smaller share (1/3, as a logarithm) is rare.
const RARE_READING: f64 = -0.478;

/// The share of a character that is only in the list. The text gets it if the user selected it for this code. 注音 does not
/// use this value, because the host calculates its shares.
const LISTED_ONLY: f64 = f64::NEG_INFINITY;

/// The deduction for a rare reading counts two times.
fn deduction(share: f64) -> f64 {
    if share < RARE_READING { 2.0 * share } else { share }
}

/// Uses without keys can come from another reading of the word. If the word has a supplied score, they do
/// not count for a rare reading. The row with the keys of the selection stays.
fn ignore_other_readings(e: &mut Entry) {
    if e.base > -100.0 && e.order == 0 {
        e.uses = 0;
    }
}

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
        !ch.is_empty() && layer.choices.contains_key(ch)
    });
    valid && rest.is_empty()
}

struct Path {
    word: Word,
    score: f64,
    start: usize,
    prior: usize,
    linked: bool,
    /// The user imported or learned this word.
    personal: bool,
    /// The score of the supplied model for the fixed order of a menu. Learning does not change it.
    supplied: f64,
    /// The supplied model has this phrase, or the user added it. A phrase without this mark is only learned.
    known: bool,
}
/// The supplied score of a word that is not in the model
const NOT_SUPPLIED: f64 = -100.0;

struct Partial {
    word: Word,
    entry: Entry,
    start: usize,
    offset: usize,
}
#[derive(Default)]
pub struct Layer {
    choices: BTreeMap<Word, u32>,
    /// The share of this reading for each choice, as a logarithm. Empty if the user selected the character.
    readings: Vec<f64>,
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
    /// The learned words after a path for the keys `@#e/xx:` of the two-key mode.
    decided: HashMap<(usize, Word), Vec<Word>>,
    ready: bool,
    key: Word,
    /// A word that ends here must not start before this layer.
    barrier: usize,
    boundary: bool,
    pub fallback: f64,
    prior: usize,
}

impl Layer {
    /// Give the last path its supplied score and the mark of an added phrase. `Graph::add` leaves out a word that
    /// crosses a boundary.
    fn supply(&mut self, start: usize, word: &[u16], row: Entry, extra: f64) {
        if let Some(path) = self.paths.last_mut()
            && path.start == start
            && path.word == word
        {
            if row.base > NOT_SUPPLIED {
                path.supplied = row.base + extra;
            }
            path.known = row.base > NOT_SUPPLIED || row.order != 0;
        }
    }

    fn prepare(&mut self, db: &mut impl Dictionary) -> Result<()> {
        if self.ready {
            return Ok(());
        }
        for (i, node) in self.paths.iter().enumerate() {
            let mut mass = 0.0;
            let mut transition = |next: Word, pair: Entry| {
                if next.starts_with(&[b'@' as u16]) && pair.uses == 0 {
                    return;
                }
                let value = node.score
                    + if pair.uses != 0 {
                        -0.1 / f64::from(pair.uses)
                    } else {
                        score(pair)
                    };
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
            for (word, e) in db.scan(&node.word, &[])? {
                if e.base > -100.0 {
                    mass += 10f64.powf(e.base);
                }
                transition(word, e);
            }
            if node.word.len() == 1 {
                for (word, e) in db.scan(&[b'~' as u16, node.word[0]], &[])? {
                    transition(word, e);
                }
            }
            let value = node.score + (1.0 - mass).max(0.001).log10();
            if i == 0 || value > self.fallback {
                self.fallback = value;
                self.prior = i;
            }
        }
        self.ready = true;
        Ok(())
    }
}

#[derive(Default)]
pub struct Graph {
    pub layers: Vec<Layer>,
    pub fixed: usize,
    pub skipped: usize,
    phonetic: bool,
    generation: i32,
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
    /// `share` is the deduction of the word, and `reading` is the deduction of a pair. A pair that the user
    /// taught has no deduction.
    fn add(
        &mut self,
        db: &mut impl Dictionary,
        out: &mut Layer,
        start: usize,
        word: &[u16],
        e: Entry,
        share: f64,
        reading: f64,
    ) -> Result<()> {
        if start < out.barrier {
            return Ok(());
        }
        let listed_only = !self.phonetic && reading == LISTED_ONLY;
        let base = if listed_only {
            LISTED_ONLY
        } else if e.base <= -100.0 && e.order == 0 && e.uses == 0 {
            -10.0
        } else {
            score(e) + share
        };
        let mut path = Path {
            word: word.to_vec(),
            score: base,
            start,
            prior: 0,
            linked: false,
            personal: e.order != 0 || e.uses != 0,
            supplied: NOT_SUPPLIED,
            known: false,
        };
        if start != 0 {
            self.layers[start - 1].prepare(db)?;
            let prev = &self.layers[start - 1];
            path.prior = prev.prior;
            path.score += prev.fallback;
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
                if !learned && reading < 0.0 {
                    value += reading;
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
                    path.linked = true;
                }
            }
        }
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
            readings: if unit.locked { Vec::new() } else { unit.scores.to_vec() },
            boundary: unit.boundary,
            barrier: match self.layers.last() {
                Some(prev) if prev.boundary => end,
                Some(prev) => prev.barrier,
                None => 0,
            },
            ..Layer::default()
        };
        if unit.two_key {
            // The table order of a two-key code has no meaning for the user.
            out.evidence = true;
        }
        // `add` needs all choices of the unit.
        let mut singles = Vec::new();
        for (i, &word) in unit.words.iter().enumerate() {
            if (unit.locked && i != unit.selected as usize)
                || !single(word)
                || out.choices.contains_key(word)
            {
                continue;
            }
            out.choices.insert(word.to_vec(), i as u32);
            singles.push((i, word));
        }
        let mut listed_only = false;
        for (i, word) in singles {
            let mut share = out.readings.get(i).copied().unwrap_or(0.0);
            if !self.phonetic && share == LISTED_ONLY {
                listed_only = true;
                self.add(db, &mut out, end, word, Entry::default(), share, share)?;
                continue;
            }
            let mut e = db.lookup(word)?;
            if share < RARE_READING {
                ignore_other_readings(&mut e);
            }
            if e.base <= -100.0 || e.uses != 0 || e.order != 0 {
                share = 0.0;
            }
            self.add(db, &mut out, end, word, e, share, deduction(share))?;
        }
        if out.paths.is_empty() && !listed_only {
            return Ok(false);
        }
        // The words with uses that do not count, see `ignore_other_readings`.
        let mut ignored: HashMap<(usize, Word), Entry> = HashMap::new();
        let replaced = if unit.two_key { self.replaced(db, unit.key)? } else { HashMap::new() };
        if let Some(prev) = self.layers.last() {
            // Keep unfinished words on their original layer for reuse by the graph.
            let mut matches = Vec::new();
            let mut advance = |word: &[u16], entry: Entry, start: usize, offset: usize| {
                if offset >= word.len() {
                    return;
                }
                let ch = character(&word[offset..]);
                if !out.choices.contains_key(ch) {
                    return;
                }
                let offset = offset + ch.len();
                if offset == word.len() {
                    matches.push((start, word.to_vec(), entry));
                } else if end + 1 - start < 8 {
                    out.longer.push(Partial {
                        word: word.to_vec(),
                        entry,
                        start,
                        offset,
                    });
                }
            };
            if !self.phonetic || !prev.key.is_empty() || end <= self.fixed {
                for head in prev.choices.keys() {
                    for (word, e) in db.scan(&[], head)? {
                        advance(&word, e, end - 1, head.len());
                    }
                }
            }
            for p in &prev.longer {
                advance(&p.word, p.entry, p.start, p.offset);
            }
            matches.retain(|(_, word, _)| !db.blocked(word));
            for (start, word, mut e) in matches {
                if let Some(uses) = replaced.get(&(start, word.clone())) {
                    e.uses = (e.uses - uses).max(0);
                }
                // The empty context has no reading. A phrase gets the deductions of its characters.
                let mut reading = 0.0;
                let original = e;
                let mut rest = word.as_slice();
                for layer in self.layers[start..].iter().chain([&out]) {
                    let ch = character(rest);
                    rest = &rest[ch.len()..];
                    let share = *layer.readings.get(layer.choices[ch] as usize).unwrap_or(&0.0);
                    reading += deduction(share);
                    if share < RARE_READING {
                        ignore_other_readings(&mut e);
                    }
                }
                let deductions = reading;
                if (e.uses != 0 || e.order != 0) && (self.phonetic || reading != LISTED_ONLY) {
                    reading = 0.0;
                } else if original.uses != 0 {
                    ignored.insert((start, word.clone()), original);
                }
                self.add(db, &mut out, start, &word, e, reading, reading)?;
                out.supply(start, &word, original, deductions);
            }
        }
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
                    self.add(db, &mut out, start, &word, original, 0.0, 0.0)?;
                }
                let row = e;
                if e.uses != 0 {
                    e.base = (if n == 1 { -2.5 } else { -0.6 }) / f64::from(e.uses);
                    e.uses = 0;
                    out.evidence = true;
                } else if e.order != 0 {
                    e.base = -1.5;
                } else {
                    e.base += READING_BONUS;
                }
                // This score already has the choice of the user.
                e.order = 0;
                self.add(db, &mut out, start, &word, e, 0.0, 0.0)?;
                out.supply(start, &word, row, READING_BONUS);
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
                self.add(db, &mut out, start, &word, e, 0.0, 0.0)?;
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
                self.add(db, &mut out, start, &word, e, 0.0, 0.0)?;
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
                let mut boundary = Layer {
                    evidence: true,
                    ..Default::default()
                };
                boundary.choices.insert(unit.value.to_vec(), unit.selected);
                boundary.paths.push(Path {
                    word: unit.value.to_vec(),
                    score: 0.0,
                    start: self.layers.len(),
                    prior: self.layers.last().map_or(0, |l| l.best),
                    linked: false,
                    personal: false,
                    supplied: NOT_SUPPLIED,
                    known: false,
                });
                self.layers.push(boundary);
            } else if !self.extend(db, unit)? {
                self.layers.clear();
                self.fixed = 0;
                self.skipped = i + 1;
            }
        }
        Ok(())
    }

    fn best_path(&self) -> impl Iterator<Item = (usize, &Path)> {
        let mut end = self.layers.len();
        let mut index = self.layers.last().map_or(0, |l| l.best);
        std::iter::from_fn(move || {
            if end <= self.fixed {
                return None;
            }
            let path = &self.layers[end - 1].paths[index];
            let result = (end, path);
            index = path.prior;
            end = path.start;
            Some(result)
        })
    }

    pub fn choices(&self) -> Vec<Choice> {
        let mut linked = false;
        let mut result = Vec::new();
        for (end, path) in self.best_path() {
            let mut rest = path.word.as_slice();
            for i in path.start..end {
                let ch = character(rest);
                if i >= self.fixed {
                    let selected = if self.layers[end - 1].evidence || linked {
                        self.layers[i].choices[ch]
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
            linked = path.linked;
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
        fixed_order: bool,
    ) -> Result<Vec<MenuItem>> {
        let mut graph = Graph::default();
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
                path.supplied
            } else {
                path.score + if graph.phonetic && path.personal { READING_BONUS } else { 0.0 }
            }
        };
        if cursor >= graph.skipped {
            let pos = graph.fixed + cursor - graph.skipped;
            for end in pos..graph.layers.len().min(pos + 8) {
                for path in &graph.layers[end].paths {
                    if path.start < graph.fixed || path.start > pos || path.start == end {
                        continue;
                    }
                    if path.known {
                        known.insert(&path.word);
                    }
                    if !seen.insert(&path.word) {
                        // A learned row of the two-key mode or a reading row gives the same phrase a higher score.
                        let start = graph.skipped + path.start - graph.fixed;
                        if (units[cursor].two_key || graph.phonetic || fixed_order)
                            && let Some(item) = items.iter_mut().find(|i| i.word == path.word && i.start == start)
                        {
                            item.score = item.score.max(list_score(path));
                        }
                        continue;
                    }
                    let mut rest = path.word.as_slice();
                    let mut indices = Vec::new();
                    for layer in &graph.layers[path.start..=end] {
                        let ch = character(rest);
                        indices.push(layer.choices[ch]);
                        rest = &rest[ch.len()..];
                    }
                    items.push(MenuItem {
                        word: path.word.clone(),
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
            (items, learned) = items.into_iter().partition(|item| known.contains(&item.word));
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
                let value = scores.entry(path.word.as_slice()).or_insert(path.score);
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
            if !word.is_empty() && tail(&word, 8) == word {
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
            let mut rest = path.word.as_slice();
            let mut different = false;
            for (i, u) in part.iter().enumerate() {
                let ch = character(rest);
                rest = &rest[ch.len()..];
                different |= (start..end).contains(&(first + i)) && ch != u.value;
            }
            if different && seen.insert((first, &path.word)) {
                result.push((keys(b'!', part), path.word.clone()));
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

#[cfg(test)]
mod tests;
