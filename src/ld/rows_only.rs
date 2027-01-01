//! The list of a session with `rows_only`: only rows of the table, in the order of the table. It does no 連打 search, and it
//! takes nothing from the model, the learning, or 快拼.
use super::{Found, Host, MORE_NEAR, Result, Session, Source, TABLE, UNFINISHED, USED, Word};
use crate::codes::{self, Codes, Column, Dual, Phonetic, Plain};
use crate::continuous::{Candidate, Kind, LONGEST_INPUT, NEAR_FIRST};
use crate::search::Match;
use std::collections::HashSet;

impl Session {
    /// The codes that the rows of all starts of the keys need. One request gets them before the read of the database starts.
    pub(super) fn load_starts(&mut self, host: &mut impl Host, column: Column, keys: &[u16]) -> Result<()> {
        let phonetic = self.options.phonetic;
        let mut starts: Vec<Word> = (1..=keys.len()).map(|end| if phonetic { codes::bare(&keys[..end]) } else { keys[..end].to_vec() }).collect();
        starts.retain(|code| !code.is_empty());
        starts.dedup();
        self.cache.load(host, column, starts)
    }

    /// The order: the rows of all keys, then the rows of longer and shorter codes if the host wants them, and then the rows that
    /// take only the first keys, the longest start first. The other keys stay typed. 注音 has only longer codes in the second
    /// part. A text that the user removed is in no part.
    pub(super) fn table_only(&mut self, host: &mut impl Host, keys: &[u16]) -> Result<Vec<Found>> {
        let used = &keys[..keys.len().min(LONGEST_INPUT)];
        let keyboard = self.options.keyboard;
        let source = Source { cache: &mut self.cache, host: &mut *host, shares: None };
        let (counted, starts) = if self.options.phonetic && keyboard.dual() {
            starts(&mut Dual { table: source, keyboard }, used)?
        } else if self.options.phonetic {
            starts(&mut Phonetic(source), used)?
        } else {
            starts(&mut Plain(source), used)?
        };
        let mut list = List { found: Vec::new(), seen: HashSet::new(), most: self.most };
        let mut starts = starts.into_iter().peekable();
        while let Some((end, words)) = starts.next_if(|(end, _)| *end == used.len()) {
            self.add_rows(host, &mut list, keys, end, words)?;
        }
        let later = if used.len() < keys.len() {
            Vec::new()
        } else if self.options.phonetic {
            let meanings = |&key: &u16| if keyboard.dual() { keyboard.meanings(key).to_vec() } else { vec![key] };
            let meanings: Vec<Word> = counted.iter().map(meanings).collect();
            self.near_rows(host, &mut list, keys, &counted, Some(&meanings))?
        } else {
            self.near_rows(host, &mut list, keys, keys, None)?
        };
        for (end, words) in starts {
            self.add_rows(host, &mut list, keys, end, words)?;
        }
        for one in later {
            list.add(one);
        }
        Ok(list.found)
    }

    fn add_rows(&mut self, host: &mut impl Host, list: &mut List, keys: &[u16], end: usize, words: Vec<Word>) -> Result<()> {
        for word in words {
            if list.full() {
                break;
            }
            if list.seen.contains(&word) || self.files.model.blocked(&word) {
                continue;
            }
            // The number of keys of each character of a phrase is not known without the search.
            let cuts = if codes::one_character(&word) { vec![end] } else { Vec::new() };
            let one = Candidate { text: word, kind: Kind::Row, keys: end, cuts };
            let part = self.code(host, &one, &keys[..end])?;
            let mut code = if self.options.phonetic { codes::bare(&part) } else { part.clone() };
            if code.is_empty() {
                code = part.clone(); // The code of a symbol can be a tone only.
            }
            let used = self.cache.rows.get(&code).is_some_and(|rows| rows.iter().any(|(row, used)| *used && row.word == one.text));
            let flags = if used { USED } else { 0 };
            list.add(Found { text: one.text, keys: end, cuts: one.cuts, source: TABLE, flags, code: part });
        }
        Ok(())
    }

    /// The rows of longer and shorter codes, in the order of the host. The result has the ones after the first `NEAR_FIRST`.
    /// `asked` has the keys for the host. With `meanings`, all rows have a longer code of 注音.
    fn near_rows(&mut self, host: &mut impl Host, list: &mut List, keys: &[u16], asked: &[u16], meanings: Option<&[Word]>) -> Result<Vec<Found>> {
        let mut most = self.most.max(NEAR_FIRST).saturating_add(MORE_NEAR);
        loop {
            self.cache.load_near(host, asked, meanings, most)?;
            let (rows, complete) = self.cache.near.get(asked).map_or((&[][..], true), |(rows, complete)| (rows, *complete));
            let model = &self.files.model;
            // A host can also give the shorter codes. 注音 has them only as rows for a start of the keys.
            let wanted = |code: &[u16]| meanings.is_none() || code.len() > keys.len();
            let kept = || rows.iter().filter(|(row, _)| wanted(&row.code) && !model.blocked(&row.word));
            if !complete {
                let count = kept().count();
                if count < NEAR_FIRST || count < list.most {
                    most = usize::MAX;
                    continue;
                }
            }
            let mut found = kept().map(|(row, used)| {
                let begun = meanings.is_some() || row.code.len() > keys.len();
                let end = if begun { keys.len() } else { row.code.len() };
                let cuts = if codes::one_character(&row.word) { vec![end] } else { Vec::new() };
                let flags = if begun { UNFINISHED } else { 0 } | if *used { USED } else { 0 };
                let code = if begun { row.code.clone() } else { keys[..end].to_vec() };
                Found { text: row.word.clone(), keys: end, cuts, source: TABLE, flags, code }
            });
            for one in found.by_ref().take(NEAR_FIRST) {
                list.add(one);
            }
            return Ok(found.collect());
        }
    }
}

/// A number of typed keys, and the words that take them
type Start = (usize, Vec<Word>);

/// The words of each start of the keys that has a row of the typed code, the longest start first. A word with another tone is
/// not a row of the typed code. The number is the number of typed keys that the words take.
/// The first value has the keys that count.
fn starts(codes: &mut impl Codes, keys: &[u16]) -> Result<(Word, Vec<Start>)> {
    // A tone that a later tone replaces does not count, as in the search.
    let counting = codes.counting(keys)?;
    let counted: Word = counting.iter().map(|&key| keys[key]).collect();
    let mut found = Vec::new();
    for end in (1..=counted.len()).rev() {
        // A result does not end before a key that cannot start a code, for example a tone.
        if end < counted.len() && !codes.starts(counted[end]) {
            continue;
        }
        let mut last = end;
        while last > 0 && codes.idle(&counted[..last])? {
            last -= 1;
        }
        if last == 0 {
            continue;
        }
        let written = codes.written(&counted[..last])?;
        let trusted: HashSet<&Word> = written.iter().collect();
        let words = codes.direct(&counted[..last])?.into_iter().filter(|(word, grade)| *grade == Match::Exact || trusted.contains(word));
        let mut words: Vec<Word> = words.map(|(word, _)| word).collect();
        drop(trusted);
        words.extend(written); // The list has each word one time.
        found.push((counting[end - 1] + 1, words));
    }
    Ok((counted, found))
}

struct List {
    found: Vec<Found>,
    seen: HashSet<Word>,
    most: usize,
}

impl List {
    fn full(&self) -> bool {
        self.found.len() >= self.most
    }

    fn add(&mut self, one: Found) {
        if !self.full() && self.seen.insert(one.text.clone()) {
            self.found.push(one);
        }
    }
}
