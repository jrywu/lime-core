//! The typing session of 連打: the typed keys, the picks of one phrase, and the phrases that ended.
//! docs/DESIGN_LD_QP.md, section 4, has the rules. This module writes nothing and does not search.
//! ld_ffi.rs gives it a lock of its own, so a key never waits for a search.
use crate::codes::Word;
use crate::ld::{Found, LEARNED, MODEL, TABLE, UNFINISHED};
use std::collections::{HashSet, VecDeque};

/// The learning keeps a phrase from several picks with this number of characters at most.
pub const LONGEST_LEARNED: usize = 4;
/// An input that ends early keeps the open phrase if it has this number of picks. A smaller phrase has no effect.
pub const EARLY_PICKS: usize = 2;
/// The number of ended phrases that wait for the learning. The oldest one goes first.
const WAITING: usize = 64;

/// One pick
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub text: Word,
    /// The typed keys of the text, before the map of the keyboard
    pub keys: String,
    /// The number of keys of each character. It is empty if the row of the table has another code.
    pub cuts: Vec<usize>,
    pub source: u32,
    pub flags: u32,
    /// It was the first result of the list.
    pub first: bool,
}

impl Part {
    /// The table, the model, or the words of the user have the text.
    pub fn known(&self) -> bool {
        self.source & (TABLE | MODEL | LEARNED) != 0
    }

    /// The pick teaches the text. The first result only confirms the order if it is known.
    pub fn teaches(&self) -> bool {
        !self.known() || !self.first
    }
}

/// The picks of one input
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phrase(pub Vec<Part>);

impl Phrase {
    /// The text that learning can save as a new phrase
    #[cfg(test)]
    pub fn learned(&self) -> Option<Word> {
        let text: Word = self.0.iter().flat_map(|part| part.text.iter().copied()).collect();
        let count = char::decode_utf16(text.iter().copied()).count();
        (self.0.len() > 1 && count <= LONGEST_LEARNED).then_some(text)
    }
}

/// A phrase that ended, for the learning
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    pub phrase: Phrase,
    /// The generation of the learning file at this time
    pub generation: i32,
    /// A list of this input had the complete text from the table, the model, or the learning file.
    pub known: bool,
    /// The first result for the same keys, if the user wanted another text. With a text before the input, it is the first result
    /// without this text, because the text must not make another phrase weaker.
    pub rejected: Option<Word>,
}

impl Ended {
    pub fn text(&self) -> Word {
        self.phrase.0.iter().flat_map(|part| part.text.iter().copied()).collect()
    }

    /// The input teaches the phrase. The first result for all keys only confirms the order, but an unknown phrase that
    /// lime-core built becomes known. docs/ONE_LEARNING_RULE.md, section 2, has the rule.
    pub fn teaches(&self) -> bool {
        !self.known || !matches!(&self.phrase.0[..], [Part { first: true, .. }])
    }
}

/// The reason why a call has no effect
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// The keys, the picks, or the table changed after this list.
    Outdated,
    /// The list has no such result, or no such pick waits.
    Unknown,
    /// A pick waits for `confirm`.
    Waiting,
}

/// The effect of a pick after the host commits the text
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    pub action: u64,
    /// The number of keys that leave the input
    pub keys: usize,
    /// The number of keys that stay
    pub rest: usize,
}

struct List {
    revision: u64,
    table: u64,
    results: Vec<Found>,
}

/// The first result for all these keys, for the learning. The user did not type all keys of an unfinished result, so another pick does not
/// reject it, except if it was the result without a choice.
pub fn usual(list: &[Found], keys: usize) -> Option<&Found> {
    let mut found = list.iter().enumerate().filter(|(_, one)| one.keys == keys);
    found.find(|(place, one)| *place == 0 || one.flags & UNFINISHED == 0).map(|(_, one)| one)
}

/// The state at the first pick of a phrase
struct Usual {
    /// The first result for all keys
    first: Word,
    /// The same without the text before the input. It is none if nobody knows it. Then no phrase loses uses.
    plain: Option<Word>,
    /// The number of all keys
    keys: usize,
}

pub struct Typing {
    phonetic: bool,
    /// The keys without a pick, as ASCII
    keys: String,
    open: Phrase,
    /// Each change of the keys or of the picks has a new number. 0 is never a revision.
    revision: u64,
    list: Option<List>,
    waiting: Option<(Edit, Part)>,
    ended: VecDeque<Ended>,
    /// The number of ended phrases that had no place in `ended`
    lost: usize,
    /// The known phrases in the lists of this input
    seen: HashSet<Word>,
    usual: Option<Usual>,
    /// The first result for all keys without the text before the input, for this revision
    plain: Option<(u64, Word)>,
    /// The number of keys that left the input with the picks of the open phrase
    used: usize,
    generation: i32,
    /// The Chinese characters directly before the input, for the search only. No phrase and no list contains them.
    before: Word,
}

impl Typing {
    pub fn new(phonetic: bool, generation: i32) -> Self {
        let (keys, open, ended) = (String::new(), Phrase::default(), VecDeque::new());
        Self { phonetic, keys, open, revision: 1, list: None, waiting: None, ended, lost: 0, seen: HashSet::new(), usual: None, plain: None, used: 0, generation, before: Word::new() }
    }

    pub fn keys(&self) -> &str {
        &self.keys
    }

    pub fn before(&self) -> &[u16] {
        &self.before
    }

    /// Set the text before the input. Another text gives another list, so a pick in the old list is not possible.
    pub fn set_before(&mut self, text: &[u16]) -> u64 {
        if self.before == text {
            return self.revision;
        }
        self.before = text.to_vec();
        self.change()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The phrases that ended, the oldest one first
    #[cfg(test)]
    pub fn ended(&self) -> impl Iterator<Item = &Phrase> {
        self.ended.iter().map(|one| &one.phrase)
    }

    /// Take the ended phrases and the number of lost ones.
    pub fn take_ended(&mut self) -> (VecDeque<Ended>, usize) {
        (std::mem::take(&mut self.ended), std::mem::take(&mut self.lost))
    }

    /// The session read this generation of the learning file.
    pub fn saw(&mut self, generation: i32) {
        self.generation = generation;
    }

    pub fn generation(&self) -> i32 {
        self.generation
    }

    fn change(&mut self) -> u64 {
        self.list = None;
        self.revision += 1;
        self.revision
    }

    fn free(&self) -> Result<(), Refusal> {
        if self.waiting.is_some() { Err(Refusal::Waiting) } else { Ok(()) }
    }

    /// The keys are printable ASCII. Each table and each keyboard map uses only these keys.
    pub fn key(&mut self, keys: &str) -> Result<u64, Refusal> {
        self.free()?;
        self.keys.push_str(keys);
        Ok(self.change())
    }

    pub fn backspace(&mut self) -> Result<u64, Refusal> {
        self.free()?;
        self.keys.pop();
        if self.keys.is_empty() {
            self.close(true);
        }
        Ok(self.change())
    }

    /// Keep the list of a search. It is outdated if the user typed during the search.
    /// `generation` belongs to the state of the learning file that the search used.
    pub fn show(&mut self, revision: u64, table: u64, generation: i32, results: Vec<Found>) -> Result<(), Refusal> {
        if revision != self.revision {
            return Err(Refusal::Outdated);
        }
        self.generation = generation;
        let known = results.iter().filter(|one| one.source & (TABLE | MODEL | LEARNED) != 0);
        self.seen.extend(known.map(|one| &one.text).filter(|text| crate::chinese::is_phrase(text)).cloned());
        self.list = Some(List { revision, table, results });
        Ok(())
    }

    /// The learning needs the first result without the text before the input, see `without_text`.
    pub fn needs_plain(&self, revision: u64) -> bool {
        revision == self.revision && !self.before.is_empty() && self.open.0.is_empty()
    }

    /// The first result for all keys without the text before the input. It can come after the pick, but not after `confirm`.
    pub fn without_text(&mut self, revision: u64, first: Word) {
        if self.needs_plain(revision) {
            if let Some(usual) = &mut self.usual {
                usual.plain = Some(first.clone());
            }
            self.plain = Some((revision, first));
        }
    }

    /// Select a result. The keys stay until `confirm`.
    pub fn pick(&mut self, revision: u64, table: u64, index: usize) -> Result<Edit, Refusal> {
        self.free()?;
        let list = self.list.as_ref().filter(|list| list.revision == revision && list.table == table);
        let one = list.ok_or(Refusal::Outdated)?.results.get(index).ok_or(Refusal::Unknown)?;
        let (used, rest) = self.keys.split_at_checked(one.keys).ok_or(Refusal::Unknown)?;
        // A Space directly after a pick is the first tone of the pick or an end key.
        let spare = usize::from(self.phonetic && rest.starts_with(' '));
        let edit = Edit { action: self.revision, keys: one.keys + spare, rest: rest.len() - spare };
        let (text, keys, cuts) = (one.text.clone(), used.to_string(), one.cuts.clone());
        if self.open.0.is_empty() {
            let all = self.keys.len();
            let first = self.list.as_ref().and_then(|list| usual(&list.results, all)).map(|one| one.text.clone());
            let plain = if self.before.is_empty() {
                first.clone()
            } else {
                self.plain.as_ref().filter(|(of, _)| *of == revision).map(|(_, first)| first.clone())
            };
            self.usual = first.map(|first| Usual { first, plain, keys: all });
        }
        self.waiting = Some((edit, Part { text, keys, cuts, source: one.source, flags: one.flags, first: index == 0 }));
        Ok(edit)
    }

    /// The host committed the text of the pick, or it could not commit it. Then nothing changes.
    pub fn confirm(&mut self, action: u64, applied: bool) -> Result<u64, Refusal> {
        let (edit, part) = self.waiting.take_if(|(edit, _)| edit.action == action).ok_or(Refusal::Unknown)?;
        if !applied {
            return Ok(self.revision);
        }
        self.keys.drain(..edit.keys);
        // The picked text is before the rest now, and only the host knows the complete text there.
        self.before.clear();
        self.used += edit.keys;
        self.open.0.push(part);
        if self.keys.is_empty() {
            self.close(false);
        }
        Ok(self.change())
    }

    /// The input ends, also with a rest or a pick that waits.
    pub fn end(&mut self) -> u64 {
        self.waiting = None;
        self.keys.clear();
        self.before.clear();
        self.close(true);
        self.change()
    }

    fn close(&mut self, early: bool) {
        let (phrase, used, usual) = (std::mem::take(&mut self.open), std::mem::take(&mut self.used), self.usual.take());
        if phrase.0.len() >= if early { EARLY_PICKS } else { 1 } {
            if self.ended.len() == WAITING {
                self.ended.pop_front();
                self.lost += 1;
            }
            let mut one = Ended { phrase, generation: self.generation, known: false, rejected: None };
            let text = one.text();
            one.known = self.seen.contains(&text);
            // The pick of the first result confirms the list. Otherwise the first result without the text loses uses.
            let usual = usual.filter(|usual| usual.keys == used && usual.first != text);
            one.rejected = usual.and_then(|usual| usual.plain).filter(|plain| *plain != text);
            self.ended.push_back(one);
        }
        if self.keys.is_empty() {
            self.seen.clear();
        }
    }
}

#[cfg(test)]
mod tests;
