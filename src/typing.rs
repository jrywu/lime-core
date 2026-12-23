//! The typing session of 連打: the typed keys, the picks of one phrase, and the phrases that ended.
//! docs/LIME_CORE_LD_QP.md, section 3, has the rules. This module writes nothing and does not search.
//! ld_ffi.rs gives it a lock of its own, so a key never waits for a search.
use crate::codes::Word;
use crate::ld::Found;
use std::collections::VecDeque;

/// Learning keeps a phrase with this number of characters at most.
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
}

/// The picks of one input
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phrase(pub Vec<Part>);

impl Phrase {
    /// The text that learning can save as a new phrase
    pub fn learned(&self) -> Option<Word> {
        let text: Word = self.0.iter().flat_map(|part| part.text.iter().copied()).collect();
        let count = char::decode_utf16(text.iter().copied()).count();
        (self.0.len() > 1 && count <= LONGEST_LEARNED).then_some(text)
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

pub struct Typing {
    phonetic: bool,
    /// The keys without a pick, as ASCII
    keys: String,
    open: Phrase,
    /// Each change of the keys or of the picks has a new number. 0 is never a revision.
    revision: u64,
    list: Option<List>,
    waiting: Option<(Edit, Part)>,
    ended: VecDeque<Phrase>,
}

impl Typing {
    pub fn new(phonetic: bool) -> Self {
        let (keys, open, ended) = (String::new(), Phrase::default(), VecDeque::new());
        Self { phonetic, keys, open, revision: 1, list: None, waiting: None, ended }
    }

    pub fn keys(&self) -> &str {
        &self.keys
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The phrases that ended, the oldest one first
    pub fn ended(&self) -> impl Iterator<Item = &Phrase> {
        self.ended.iter()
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
    pub fn show(&mut self, revision: u64, table: u64, results: Vec<Found>) -> Result<(), Refusal> {
        if revision != self.revision {
            return Err(Refusal::Outdated);
        }
        self.list = Some(List { revision, table, results });
        Ok(())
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
        self.waiting = Some((edit, Part { text, keys, cuts, source: one.source, flags: one.flags }));
        Ok(edit)
    }

    /// The host committed the text of the pick, or it could not commit it. Then nothing changes.
    pub fn confirm(&mut self, action: u64, applied: bool) -> Result<u64, Refusal> {
        let (edit, part) = self.waiting.take_if(|(edit, _)| edit.action == action).ok_or(Refusal::Unknown)?;
        if !applied {
            return Ok(self.revision);
        }
        self.keys.drain(..edit.keys);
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
        self.close(true);
        self.change()
    }

    fn close(&mut self, early: bool) {
        let phrase = std::mem::take(&mut self.open);
        if phrase.0.len() >= if early { EARLY_PICKS } else { 1 } {
            if self.ended.len() == WAITING {
                self.ended.pop_front();
            }
            self.ended.push_back(phrase);
        }
    }
}

#[cfg(test)]
mod tests;
