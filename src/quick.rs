//! 快拼: each key is the first key of one character. The index of the model file has the phrases of each short code.
//! scripts/build_quick_index.py makes the index. docs/DESIGN_LD_QP.md, section 6, has the rules.
use crate::codes::{self, SPACE, Word};
use crate::continuous::{Candidate, Kind};
use crate::entry::{Entry, Result};
use crate::rank::score;
use crate::sqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;

/// The number of characters of a phrase
pub const SHORTEST: usize = 2;
pub const LONGEST: usize = 8;
/// The number of learned phrases before the other characters
pub const LEARNED_FIRST: usize = 3;
// The two numbers for the places of 連打. A test with a real keyboard can change them. lime_ld.h and section 15.5 name them too.
/// If the keys can also be the start of 連打, this number of its results keep their places before the phrases.
pub const OPENING: usize = 10;
/// Otherwise the best character of the first key follows this number of phrases.
pub const BEFORE_FIRST_KEY: usize = 3;
/// The form of the index that this version can read
const VERSION: &[u16] = &[b'1' as u16];

const FORM: &CStr = c"SELECT value FROM main.metadata WHERE key='quick'";
/// The same for the supplied file, see `first_model`
const SUPPLIED_FORM: &CStr = c"SELECT value FROM supplied.metadata WHERE key='quick'";
const WORDS: &CStr = c"SELECT words FROM quick WHERE code=?";
const KEYS: &CStr = c"SELECT keys FROM quick_keys WHERE word=?";

/// A learned phrase with this short code
#[derive(Clone)]
pub struct Learned {
    pub word: Word,
    /// The rows of the model and of the learning file together
    pub entry: Entry,
}

/// The index of an open model
#[derive(Default)]
pub struct Index {
    /// The first keys of the characters that a search needed
    keys: HashMap<Word, Word>,
}

impl Index {
    /// Without an index that this version can read, the result is none.
    /// `supplied`: the connection shows the index of the supplied file.
    pub fn open(model: &mut Connection, supplied: bool) -> Result<Option<Self>> {
        let form = model.query(if supplied { SUPPLIED_FORM } else { FORM }, &[]).and_then(|mut stmt| Ok(stmt.next()?.then(|| stmt.text(0)).transpose()?));
        let mut index = Self::default();
        // One read of each table shows a missing or damaged one.
        let tables = |index: &mut Self, model: &mut Connection| -> Result<()> {
            index.read_phrases(model, &[SPACE])?;
            index.read_keys(model, &[SPACE]).map(drop)
        };
        match form {
            Ok(Some(form)) if form == VERSION => usable(tables(&mut index, model).map(|()| Some(index)), None),
            form => usable(form.map(|_| None), None),
        }
    }

    /// The phrases of the model for this code, the best one first
    pub fn phrases(&self, model: &mut Connection, code: &[u16]) -> Result<Vec<Word>> {
        usable(self.read_phrases(model, code), Vec::new())
    }

    fn read_phrases(&self, model: &mut Connection, code: &[u16]) -> Result<Vec<Word>> {
        let mut stmt = model.query(WORDS, &[code])?;
        let words = if stmt.next()? { stmt.text(0)? } else { Word::new() };
        Ok(words.split(|&unit| unit == SPACE).filter(|word| !word.is_empty()).map(<[u16]>::to_vec).collect())
    }

    fn read_keys(&self, model: &mut Connection, character: &[u16]) -> Result<Word> {
        let mut stmt = model.query(KEYS, &[character])?;
        if stmt.next()? { stmt.text(0) } else { Ok(Word::new()) }
    }

    /// Can each character of the phrase start with its key?
    pub fn fits(&mut self, model: &mut Connection, word: &[u16], code: &[u16]) -> Result<bool> {
        let mut keys = code.iter();
        for character in characters(word) {
            if !self.keys.contains_key(character) {
                let found = usable(self.read_keys(model, character), Word::new())?;
                self.keys.insert(character.to_vec(), found);
            }
            if !keys.next().is_some_and(|key| self.keys[character].contains(key)) {
                return Ok(false);
            }
        }
        Ok(keys.next().is_none())
    }
}

/// 連打 works without the index, so a missing or damaged index gives `other` and no error. These are the errors of SQLite for a
/// missing table or a wrong value, a damaged page, and a file that is no database.
fn usable<T>(result: Result<T>, other: T) -> Result<T> {
    match result {
        Err(1 | 11 | 26) => Ok(other),
        result => result,
    }
}

pub fn characters(word: &[u16]) -> impl Iterator<Item = &[u16]> {
    let mut rest = word;
    std::iter::from_fn(move || {
        let (first, other) = rest.split_at(crate::selection::character(rest).len());
        rest = other;
        (!first.is_empty()).then_some(first)
    })
}

/// A short code, and the number of keys of each character. A key without an effect belongs to the character before it.
pub struct Code {
    keys: Word,
    cuts: Vec<usize>,
}

impl Code {
    /// `idle` tells if the key at this place has no effect.
    pub fn new(keys: &[u16], idle: impl Fn(usize) -> bool) -> Option<Self> {
        let mut code = Self { keys: Word::new(), cuts: Vec::new() };
        for (place, &key) in keys.iter().enumerate() {
            if idle(place) {
                *code.cuts.last_mut()? += 1;
            } else if codes::tone(key) || code.keys.len() == LONGEST {
                // A tone never starts a character.
                return None;
            } else {
                code.keys.push(key);
                code.cuts.push(1);
            }
        }
        (code.keys.len() >= SHORTEST).then_some(code)
    }

    pub fn keys(&self) -> &[u16] {
        &self.keys
    }
}

/// Put the phrases of a short code into the list of 連打, which has the results for the same keys.
/// `complete` tells if all keys are complete codes of 連打. `phrases` is in the order of the model. `used` tells if the user
/// selected a row of the table before. `entry` gives the score of such a row.
pub fn compose(
    list: Vec<Candidate>,
    complete: bool,
    code: &Code,
    phrases: &[Word],
    mut learned: Vec<Learned>,
    used: impl Fn(&[u16]) -> bool,
    entry: &mut dyn FnMut(&[u16]) -> Result<Entry>,
) -> Result<Vec<Candidate>> {
    let (cuts, size) = (&code.cuts, code.keys.len());
    let keys = cuts.iter().sum();
    // Without a phrase of 快拼, the results for all keys keep the order of 連打, also the unfinished ones.
    let none = phrases.is_empty() && learned.is_empty();
    let phrase = |word: &[u16]| Candidate { text: word.to_vec(), kind: Kind::Quick, keys, cuts: cuts.clone() };
    // A row of the table with this short code is a phrase of 快拼. An unfinished phrase of 連打 can also have the same keys.
    let is_row = |one: &Candidate| {
        one.kind == Kind::Row && one.keys == keys && one.cuts.is_empty() && characters(&one.text).count() == size
    };
    let is_short = |one: &Candidate| is_row(one) || one.kind == Kind::Completed && one.cuts == *cuts;
    let mut rows: Vec<Word> = list.iter().filter(|one| is_row(one)).map(|one| one.text.clone()).collect();
    let unfinished: Vec<_> = list.iter().filter(|one| is_short(one) && !is_row(one)).map(|one| phrase(&one.text)).collect();

    for word in rows.extract_if(.., |word| used(word)) {
        if !learned.iter().any(|one| one.word == word) {
            let mut entry = entry(&word)?;
            entry.uses = entry.uses.max(1);
            learned.push(Learned { word, entry });
        }
    }
    let places: HashMap<&[u16], usize> = phrases.iter().enumerate().map(|(place, word)| (&word[..], place)).collect();
    let place = |word: &[u16]| places.get(word).copied().unwrap_or(usize::MAX);
    learned.sort_by(|a, b| {
        let order = score(b.entry).total_cmp(&score(a.entry));
        order.then_with(|| place(&a.word).cmp(&place(&b.word))).then_with(|| a.word.cmp(&b.word))
    });
    let own: HashSet<&[u16]> = learned.iter().map(|one| &one.word[..]).collect();
    // All phrases have a place, so the user can reach each one. lime_ld_limit gives the number of results that the host wants.
    let known = phrases.iter().filter(|word| !own.contains(&word[..]));
    let unknown = rows.iter().filter(|word| !places.contains_key(&word[..]));
    let first = learned.len().min(LEARNED_FIRST);
    let mut phrases = learned[first..].iter().map(|one| &one.word).chain(known).chain(unknown).map(|word| phrase(word)).chain(unfinished);

    // The results of 連打 for all keys come first. If the user can also be in the middle of 連打, its first results stay in their
    // places. This is so if the first syllable has two or more keys, or if all keys are complete codes. Otherwise the character
    // for the first key follows the first phrases, as in 連打. docs/DESIGN_LD_QP.md, section 6.2, has the measurement.
    // A row of the table with the short code of the first keys is no result of 連打. Without the exception, an unfinished phrase
    // follows the phrases of 快拼.
    let front = |one: &Candidate| one.keys < keys && !one.cuts.is_empty();
    let started = list.iter().any(|one| front(one) && (one.cuts[0] > 1 || complete));
    // A phrase of the user follows the first result for all keys.
    let whole = list.first().is_some_and(|one| one.keys == keys && !one.kind.unfinished() && !is_short(one));
    let mut free = if started { OPENING } else { 0 };
    let (mut result, mut last) = (Vec::new(), Vec::new());
    for one in list {
        let short = is_short(&one);
        let early = free > 0 && (short || !one.cuts.is_empty());
        free -= usize::from(early);
        if short {
            // Its place goes to the best phrase.
            result.extend(if early { phrases.next() } else { None });
        } else if early || one.keys == keys && (started || none || !one.kind.unfinished()) {
            result.push(one);
        } else {
            last.push(one);
        }
    }
    let place = usize::from(whole);
    result.splice(place..place, learned[..first].iter().map(|one| phrase(&one.word)));
    result.extend(phrases);
    if let Some(place) = last.iter().position(front).filter(|_| !started) {
        result.insert(result.len().min(BEFORE_FIRST_KEY), last.remove(place));
    }
    let mut seen = HashSet::new();
    Ok(result.into_iter().chain(last).filter(|one| seen.insert(one.text.clone())).collect())
}

#[cfg(test)]
mod tests;
