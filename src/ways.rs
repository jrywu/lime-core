//! The texts of 連打 one by one, the best first. docs/DESIGN_LD_UNFINISHED.md, section 3, has the design.
//!
//! A position has one entry for each word that ends there, with the score of the best way to it. The next best ways of an entry come from
//! the ways of the entries before it, and only when somebody asks for them. There is no limit for the number of texts.
use crate::codes::Word;
use crate::continuous::Quick;
use crate::search::{Cuts, Next, Way};
use crate::selection::character;
use crate::spoken::{Last, Tones};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// What an entry of 連打 needs besides its word and its best way
#[derive(Clone)]
pub struct Listed {
    /// The score of the front character of the best way. It decides between equal scores.
    pub front: f64,
    /// The keys of the word
    pub cuts: Cuts,
    /// The score of the word alone, with its deductions
    pub base: f64,
    /// The deduction for the reading. A pair that the user taught does not have it.
    pub reading: f64,
    /// The tones of the first character
    pub first: Tones,
    /// The word ends in 一 or 不, and `base` and `reading` have no deduction for it. Only a word that shows the spoken tone can follow.
    pub last: Option<Last>,
}

pub type Entry = Way<Listed>;

/// The place of the predictions, after the last key
pub const FUTURE: usize = usize::MAX;

/// A part of the numbers of a score, so that a sum does not depend on the order of its parts
pub fn exact(score: f64) -> f64 {
    const PARTS: f64 = (1u64 << 30) as f64;
    (score * PARTS).round() / PARTS
}

/// The score of a word after an entry, without the score of the entry. It is none if the word cannot follow.
pub fn step(before: &Entry, next: &Next, word: &Entry) -> Option<f64> {
    if before.more.last.is_some_and(|last| !last.is_spoken(&word.word, word.more.first)) {
        return None;
    }
    // 一 has no spoken tone in a number.
    if word.word.len() == 1 && word.more.last.is_some_and(|last| last.after(&before.word).is_number()) {
        return None;
    }
    Some(next.join(0.0, &word.word, word.more.base, next.pair(&word.word), word.more.reading).score)
}

/// One text with its way
#[derive(Debug)]
pub struct Text {
    pub score: f64,
    front: f64,
    /// Each character as its UTF-16 units, and the position after it. A character without a key has the last position.
    characters: Vec<(u32, u16)>,
    /// The number of characters of each word
    words: Vec<u8>,
}

const NOT_STARTED: u16 = u16::MAX;

impl Text {
    /// The text before the input. The list never shows it.
    fn before(score: f64) -> Self {
        Self { score, front: 0.0, characters: Vec::new(), words: Vec::new() }
    }

    fn with(&self, word: &Entry, score: f64) -> Self {
        let mut characters = self.characters.clone();
        let (mut rest, mut end, mut count) = (&word.word[..], word.start as u16, 0);
        while !rest.is_empty() {
            let (one, other) = rest.split_at(character(rest).len());
            let keys = word.more.cuts.get(count).copied().unwrap_or(0);
            end += u16::from(keys);
            characters.push((u32::from(one[0]) << 16 | one.get(1).map_or(0, |&unit| unit.into()), if keys > 0 { end } else { NOT_STARTED }));
            (rest, count) = (other, count + 1);
        }
        let front = if self.characters.is_empty() { word.more.front } else { self.front };
        Self { score, front, characters, words: self.words.iter().copied().chain([count as u8]).collect() }
    }

    pub fn text(&self) -> Word {
        self.units(0..self.characters.len())
    }

    fn units(&self, range: std::ops::Range<usize>) -> Word {
        self.characters[range].iter().flat_map(|&(units, _)| [(units >> 16) as u16, units as u16]).filter(|&unit| unit != 0).collect()
    }

    pub fn count(&self) -> usize {
        self.characters.len()
    }

    /// The number of keys of each character with a key
    pub fn cuts(&self) -> Vec<usize> {
        let mut before = 0;
        let ends = self.characters.iter().map(|one| one.1).filter(|&end| end != NOT_STARTED);
        ends.map(|end| usize::from(end - std::mem::replace(&mut before, end))).collect()
    }

    pub fn parts(&self) -> Vec<Word> {
        let mut end = 0;
        let mut part = |count: usize| {
            end += count;
            self.units(end - count..end)
        };
        self.words.iter().map(|&count| part(count.into())).collect()
    }

    /// The order of two texts that have the same score
    fn tie(&self, other: &Self) -> Ordering {
        other.front.total_cmp(&self.front).then_with(|| self.characters.cmp(&other.characters))
    }
}

/// The entries of an input, and the words after each word
pub struct View<'a> {
    pub at: &'a dyn Fn(usize) -> &'a [Entry],
    pub following: &'a HashMap<Rc<[u16]>, Rc<Next>, Quick>,
}

/// A way that waits for its turn
struct Waiting {
    score: f64,
    entry: u32,
    number: u32,
    text: Option<Rc<Text>>,
}

/// The texts of one entry, or of all entries at a position
#[derive(Default)]
struct List {
    done: Vec<Rc<Text>>,
    seen: HashSet<Word, Quick>,
    open: bool,
    /// The best way of each entry before, the best one last
    fresh: Vec<Waiting>,
    /// The ways at the end of `fresh` that have their place among equal scores
    ready: usize,
    /// The next ways of the entries that gave a text
    more: Vec<Waiting>,
    /// The entry of the last text and the number of its way
    last: Option<(u32, u32)>,
}

/// All lists of an input
#[derive(Default)]
pub struct Ways {
    lists: HashMap<(usize, u32), List>,
}

/// The number of the list that has the texts of all entries at a position. With one less, only the words from the first key count.
pub const ALL: u32 = u32::MAX;
pub const KNOWN: u32 = u32::MAX - 1;

impl Ways {
    /// Forget the ways to all positions after this one.
    pub fn keep(&mut self, end: usize) {
        self.lists.retain(|&(position, number), _| position <= end && number < KNOWN);
    }

    /// Forget the ways to one position.
    pub fn forget(&mut self, position: usize) {
        self.lists.retain(|&(place, _), _| place != position);
    }

    /// The text with this number of an entry, or of the lists `ALL` and `KNOWN`. The first one has the number 0.
    pub fn get(&mut self, view: &View, position: usize, entry: u32, number: usize) -> Option<Rc<Text>> {
        if let Some(found) = self.lists.get(&(position, entry)).and_then(|list| list.done.get(number)) {
            return Some(found.clone());
        }
        let mut list = self.lists.remove(&(position, entry)).unwrap_or_default();
        while list.done.len() <= number && self.next(view, position, entry, &mut list) {}
        let found = list.done.get(number).cloned();
        self.lists.insert((position, entry), list);
        found
    }

    /// The order of the best ways to two entries at one position, without their scores
    pub fn tie(&mut self, view: &View, position: usize, a: usize, b: usize) -> Ordering {
        let mut best = |entry: usize| self.get(view, position, entry as u32, 0).expect("each entry has a way");
        best(a).tie(&best(b))
    }

    /// Find one more text.
    fn next(&mut self, view: &View, position: usize, entry: u32, list: &mut List) -> bool {
        let word = (entry < KNOWN).then(|| &(view.at)(position)[entry as usize]);
        let before = word.map_or(position, |word| word.start);
        if let Some(word) = word.filter(|_| list.done.is_empty()) {
            // The search knows the best way.
            let front = if word.start == 0 { Rc::new(Text::before(0.0)) } else { self.get(view, before, word.prior as u32, 0).unwrap() };
            list.done.push(Rc::new(front.with(word, word.score)));
            list.last = Some((word.prior as u32, 0));
            return true;
        }
        if word.is_some_and(|word| word.start == 0) {
            // All other ways have the same text.
            return false;
        }
        let entries = (view.at)(before);
        // The score of the word after this entry
        let step = |entry: u32| {
            let front = &entries[entry as usize];
            word.map_or(Some(0.0), |word| step(front, &view.following[&front.word], word))
        };
        if !list.open {
            list.open = true;
            let used = list.last.map(|last| last.0);
            for (number, front) in (0u32..).zip(entries).filter(|(number, _)| Some(*number) != used) {
                // The spoken tone of the last word needs a next word.
                let ends = word.is_some() || front.more.last.is_none() && (entry == ALL || front.start == 0);
                if let Some(more) = step(number).filter(|_| ends) {
                    list.fresh.push(Waiting { score: front.score + more, entry: number, number: 0, text: None });
                }
            }
            list.fresh.sort_by(|a, b| a.score.total_cmp(&b.score));
            if let Some(word) = word {
                list.seen.insert(list.done[0].text());
                debug_assert!(list.fresh.last().is_none_or(|best| best.score <= word.score));
            }
        }
        loop {
            if let Some((last, number)) = list.last.take()
                && let Some(text) = self.get(view, before, last, number as usize + 1)
            {
                let score = text.score + step(last).expect("the way was possible");
                list.more.push(Waiting { score, entry: last, number: number + 1, text: Some(text) });
            }
            let Some(one) = self.best(view, before, list) else { return false };
            let front = one.text.unwrap_or_else(|| self.get(view, before, one.entry, one.number as usize).expect("each entry has a way"));
            list.last = Some((one.entry, one.number));
            let text = word.map_or_else(|| front.clone(), |word| Rc::new(front.with(word, one.score)));
            if list.seen.insert(text.text()) {
                list.done.push(text);
                return true;
            }
        }
    }

    /// Take the best way that waits.
    fn best(&mut self, view: &View, position: usize, list: &mut List) -> Option<Waiting> {
        if list.ready == 0
            && let Some(score) = list.fresh.last().map(|one| one.score)
        {
            let equal = list.fresh.iter().rev().take_while(|one| one.score == score).count();
            let start = list.fresh.len() - equal;
            if equal > 1 {
                for one in &mut list.fresh[start..] {
                    one.text = self.get(view, position, one.entry, 0);
                }
                list.fresh[start..].sort_by(|a, b| b.text.as_ref().unwrap().tie(a.text.as_ref().unwrap()));
            }
            list.ready = equal;
        }
        let mut order = |a: &mut Waiting, b: &mut Waiting| {
            b.score.total_cmp(&a.score).then_with(|| {
                for one in [&mut *a, &mut *b] {
                    if one.text.is_none() {
                        one.text = self.get(view, position, one.entry, one.number as usize);
                    }
                }
                a.text.as_ref().unwrap().tie(b.text.as_ref().unwrap())
            })
        };
        let mut best: Option<usize> = None;
        for i in 0..list.more.len() {
            best = Some(match best {
                Some(old) => {
                    let (a, b) = list.more.split_at_mut(i);
                    if order(&mut b[0], &mut a[old]).is_lt() { i } else { old }
                }
                None => i,
            });
        }
        let fresh = match (list.fresh.last_mut(), best) {
            (Some(fresh), Some(best)) => order(fresh, &mut list.more[best]).is_le(),
            (fresh, _) => fresh.is_some(),
        };
        if fresh {
            list.ready -= 1;
            list.fresh.pop()
        } else {
            best.map(|best| list.more.swap_remove(best))
        }
    }
}
