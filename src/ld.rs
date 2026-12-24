//! One 連打 session for LIME: the language model, the learning file, and the table rows of the host.
//!
//! The session opens two files. It never opens `lime.db`, because on Android another copy of SQLite has that file
//! open, and two copies in one process can damage it. The host gives the rows of the table through a callback.
use crate::codes::{self, Column, Phonetic, Plain, Row, Table, Word};
use crate::common;
use crate::continuous::{Candidate, Kind, Search};
use crate::entry::{Entry, Result, Rows};
use crate::keys::{Keyboard, remap};
use crate::quick;
use crate::selection::Dictionary;
use crate::sqlite::{Connection, Statement};
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

/// The callback of the host returned an error or "busy". SQLite does not use these values.
pub const HOST: i32 = -4;
pub const HOST_BUSY: i32 = -5;
/// SQLITE_INTERRUPT. Another thread stopped the search.
const STOPPED: i32 = 9;
/// The table keeps the rows of this number of codes at most between two inputs. A search without a common first key is a
/// new input too, because the host can forget the end of an input.
const CODES: usize = 4096;
/// The addition to the score of a known phrase of the phonetic table. LIME_CORE_LD_QP.md has the measurement.
const PHONETIC_BONUS: f64 = 0.75;

// As in model.rs, the mark -3 is no mark, and the search does not see a row with a mark of a later version.
const EXACT: &CStr = c"SELECT basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context=? AND word=?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";
const FOLLOWING: &CStr = c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context=?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";
const RANGE: &CStr = c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context='' AND word>? AND word<?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";
/// The phrases with a mark of the user. The condition uses the index on `customorder` and leaves out Phrase.cin.
const MARKED: &CStr = c"SELECT word,customorder FROM ngram WHERE customorder<0 AND substr(context,1,1)='@'";
/// The phrases that the user selected or added
const LEARNT: &CStr = c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context='' AND (userscore<>0 OR customorder IS NOT NULL)
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";
const ADDED: i32 = -1;
const BLOCKED: i32 = -2;

fn entry(stmt: &Statement<'_>, column: i32) -> Entry {
    Entry { base: stmt.base(column), uses: stmt.int(column + 1), order: stmt.int(column + 2) }
}

fn exact(db: &mut Connection, word: &[u16]) -> Result<Option<Entry>> {
    let mut stmt = db.query(EXACT, &[&[], word])?;
    Ok(if stmt.next()? { Some(entry(&stmt, 0)) } else { None })
}

fn scan(db: &mut Connection, context: &[u16], head: &[u16]) -> Result<Rows> {
    let end = [head, &[0xdbff, 0xdfff]].concat();
    let mut stmt = if context.is_empty() { db.query(RANGE, &[head, &end])? } else { db.query(FOLLOWING, &[context])? };
    let mut rows = Vec::new();
    while stmt.next()? {
        rows.push((stmt.text(0)?, entry(&stmt, 1)));
    }
    Ok(rows)
}

/// The model has this phrase.
pub fn in_model(model: &mut Connection, word: &[u16]) -> Result<bool> {
    Ok(exact(model, word)?.is_some_and(|entry| entry.base > -100.0))
}

/// One row from the two files. The model has the score, and the larger number of uses counts.
fn combined(model: Entry, learned: Entry) -> Entry {
    Entry {
        base: if model.base > -100.0 { model.base } else { learned.base },
        uses: model.uses.max(learned.uses),
        order: if learned.order != 0 { learned.order } else { model.order },
    }
}

/// A stop that another thread can ask for. It is valid for the searches that started before it.
#[derive(Clone, Default)]
pub struct Stop {
    number: Arc<AtomicU32>,
    start: u32,
}

impl Stop {
    pub fn ask(&self) {
        self.number.fetch_add(1, Ordering::Release);
    }

    /// The same source of stops for a search that starts now
    pub fn now(&self) -> Self {
        Self { number: self.number.clone(), start: self.number.load(Ordering::Acquire) }
    }

    fn check(&self) -> Result<()> {
        if self.number.load(Ordering::Acquire) == self.start { Ok(()) } else { Err(STOPPED) }
    }
}

/// The model and the learning file as one dictionary
pub(crate) struct Files {
    stop: Stop,
    model: Connection,
    learning: Option<Connection>,
    /// `data_version` and the generation of the learning file
    version: [i32; 2],
    /// The marks of the user apply to the text, in each input method.
    added: HashSet<Word>,
    blocked: HashSet<Word>,
    /// The index of 快拼. It is none if the host does not want it, or if the model does not have it.
    index: Option<quick::Index>,
    /// The learned phrases for 快拼, with their number of characters, and the version that they belong to
    learned: Vec<(usize, Word, Entry)>,
    learned_version: [i32; 2],
}

impl Files {
    pub(crate) fn open(model: &str, learning: Option<&str>, quick: bool) -> Result<Self> {
        let mut model = Connection::open_immutable(model)?;
        // An error here shows a file that is no model.
        exact(&mut model, &[])?;
        let index = if quick { quick::Index::open(&mut model)? } else { None };
        let learning = learning.map(|path| -> Result<Connection> {
            let mut db = Connection::open(path, true)?;
            db.execute(c"PRAGMA busy_timeout=100", &[])?;
            exact(&mut db, &[])?;
            Ok(db)
        });
        let learning = learning.transpose()?;
        let (added, blocked) = (HashSet::new(), HashSet::new());
        let (stop, version, learned_version) = (Stop::default(), [-1; 2], [-2; 2]);
        Ok(Self { stop, model, learning, version, added, blocked, index, learned: Vec::new(), learned_version })
    }

    /// Start to read one state of the learning file.
    pub(crate) fn begin(&mut self) -> Result<()> {
        let Some(db) = &mut self.learning else { return Ok(()) };
        db.execute(c"BEGIN", &[])?;
        let generation = common::generation(db)?;
        let version = [db.number(c"PRAGMA data_version")?, generation];
        if version == self.version {
            return Ok(());
        }
        let (mut added, mut blocked) = (HashSet::new(), HashSet::new());
        let mut stmt = db.query(MARKED, &[])?;
        while stmt.next()? {
            let word = stmt.text(0)?;
            match stmt.int(1) {
                ADDED => added.insert(word),
                // A character always stays, because the table has it.
                BLOCKED if !codes::one_character(&word) => blocked.insert(word),
                _ => false,
            };
        }
        drop(stmt);
        (self.version, self.added, self.blocked) = (version, added, blocked);
        Ok(())
    }

    fn read_generation(&mut self) -> Result<i32> {
        self.learning.as_mut().map_or(Ok(-1), common::generation)
    }

    pub(crate) fn end(&mut self) {
        if let Some(db) = &self.learning {
            // Without a transaction, this statement is an error without an effect.
            let _ = db.execute(c"ROLLBACK", &[]);
        }
    }

    /// The rows of the model and of the learning file for one text
    fn both(&mut self, word: &[u16]) -> Result<(Entry, Entry)> {
        self.stop.check()?;
        let model = exact(&mut self.model, word)?.unwrap_or_default();
        let learned = self.learning.as_mut().map(|db| exact(db, word)).transpose()?.flatten();
        let mut learned = learned.unwrap_or_default();
        if learned.order == 0 && self.added.contains(word) {
            learned.order = ADDED;
        }
        Ok((model, learned))
    }

    /// The learned phrases with this short code
    fn learned(&mut self, code: &[u16]) -> Result<Vec<quick::Learned>> {
        let (Some(index), Some(db)) = (&mut self.index, &mut self.learning) else { return Ok(Vec::new()) };
        if self.learned_version != self.version {
            let mut rows: HashMap<Word, Entry> = HashMap::new();
            let mut stmt = db.query(LEARNT, &[])?;
            while stmt.next()? {
                let one = entry(&stmt, 1);
                if one.uses != 0 || one.order != 0 {
                    rows.insert(stmt.text(0)?, one);
                }
            }
            drop(stmt);
            for word in &self.added {
                let one = rows.entry(word.clone()).or_default();
                one.order = if one.order == 0 { ADDED } else { one.order };
            }
            let count = |word: &[u16]| quick::characters(word).count();
            let rows = rows.into_iter().map(|(word, entry)| (count(&word), word, entry));
            self.learned = rows.filter(|(count, ..)| (quick::SHORTEST..=quick::LONGEST).contains(count)).collect();
            self.learned_version = self.version;
        }
        let mut found = Vec::new();
        for (_, word, learned) in self.learned.iter().filter(|(count, ..)| *count == code.len()) {
            if !self.blocked.contains(word) && index.fits(&mut self.model, word, code)? {
                let model = exact(&mut self.model, word)?.unwrap_or_default();
                found.push(quick::Learned { word: word.clone(), entry: combined(model, *learned) });
            }
        }
        Ok(found)
    }
}

impl Dictionary for Files {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        self.both(word).map(|(model, learned)| combined(model, learned))
    }

    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        self.stop.check()?;
        let mut rows = scan(&mut self.model, context, head)?;
        let mut learned = self.learning.as_mut().map(|db| scan(db, context, head)).transpose()?.unwrap_or_default();
        if context.is_empty() {
            let known: HashSet<_> = learned.iter().map(|row| row.0.clone()).collect();
            let added = self.added.iter().filter(|word| word.len() > head.len() && word.starts_with(head));
            learned.extend(added.filter(|word| !known.contains(*word)).map(|word| (word.clone(), Entry::default())));
            for row in learned.iter_mut().filter(|row| row.1.order == 0 && self.added.contains(&row.0)) {
                row.1.order = ADDED;
            }
        }
        if !learned.is_empty() {
            let places: HashMap<Word, usize> = rows.iter().enumerate().map(|(i, row)| (row.0.clone(), i)).collect();
            for (word, entry) in learned {
                match places.get(&word) {
                    Some(&place) => rows[place].1 = combined(rows[place].1, entry),
                    None => rows.push((word, entry)),
                }
            }
        }
        Ok(rows)
    }

    fn blocked(&self, phrase: &[u16]) -> bool {
        self.blocked.contains(phrase)
    }
}

/// A row of the host. `used` tells if the user selected it before.
pub struct HostRow {
    /// The place of the requested code in the list of the request
    pub asked: usize,
    pub row: Row,
    pub used: bool,
}

/// Read all rows for these codes. The rows of one code are in the order of the host.
pub trait Host {
    fn read(&mut self, column: Column, codes: &[Word]) -> Result<Vec<HostRow>>;
}

/// The rows that the host gave. They stay until the table changes.
#[derive(Default)]
struct Cache {
    longest: usize,
    rows: HashMap<Word, Vec<(Row, bool)>>,
}

impl Cache {
    fn limit(&mut self) {
        if self.rows.len() > CODES {
            self.rows = HashMap::new();
        }
    }

    /// Ask the host one time for all codes that are not here. After an error, no code of the request is here.
    fn load(&mut self, host: &mut impl Host, column: Column, codes: Vec<Word>) -> Result<()> {
        let missing: Vec<Word> = codes.into_iter().filter(|code| !self.rows.contains_key(code)).collect();
        if missing.is_empty() {
            return Ok(());
        }
        let mut found: Vec<Vec<_>> = missing.iter().map(|_| Vec::new()).collect();
        for HostRow { asked, row, used } in host.read(column, &missing)? {
            if !row.word.is_empty() {
                found.get_mut(asked).ok_or(HOST)?.push((row, used));
            }
        }
        self.rows.extend(missing.into_iter().zip(found));
        Ok(())
    }
}

/// The table for one search. One input method uses one column only.
struct Source<'a, H> {
    cache: &'a mut Cache,
    host: &'a mut H,
}

impl<H: Host> Table for Source<'_, H> {
    fn longest(&self, _: Column) -> usize {
        self.cache.longest
    }

    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>> {
        self.cache.load(self.host, column, vec![code.to_vec()])?;
        Ok(self.cache.rows[code].iter().map(|(row, _)| row.clone()).collect())
    }
}

/// The sources of a result. The values are bits and a part of the C interface.
pub const TABLE: u32 = 1;
pub const MODEL: u32 = 2;
pub const LEARNED: u32 = 4;
pub const BUILT: u32 = 8;
/// The flags of a result. The values are bits and a part of the C interface.
pub const USED: u32 = 1;
pub const OTHER_TONE: u32 = 2;
pub const UNFINISHED: u32 = 4;
pub const QUICK: u32 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub text: Word,
    pub keys: usize,
    pub cuts: Vec<usize>,
    pub source: u32,
    pub flags: u32,
}

/// The settings of a session
#[derive(Clone, Copy)]
pub struct Options {
    pub phonetic: bool,
    pub keyboard: Keyboard,
    /// Build phrases from parts
    pub build: bool,
    /// 快拼
    pub quick: bool,
}

pub struct Session {
    files: Files,
    search: Search,
    cache: Cache,
    options: Options,
    /// The number of the last change of the table
    table: i32,
}

impl Session {
    pub fn open(model: &str, learning: Option<&str>, options: Options, longest: usize) -> Result<Self> {
        Ok(Self {
            files: Files::open(model, learning, options.quick && options.phonetic)?,
            search: Search::new(if options.phonetic { PHONETIC_BONUS } else { 0.0 }),
            cache: Cache { longest, ..Cache::default() },
            options,
            table: 0,
        })
    }

    /// The model has the index of 快拼, and the host wants it.
    pub fn quick(&self) -> bool {
        self.files.index.is_some()
    }

    /// The generation in the last search
    pub fn searched_generation(&self) -> i32 {
        self.files.version[1]
    }

    /// The generation of the learning file, or -1 without a file
    pub fn generation(&mut self) -> Result<i32> {
        self.files.read_generation()
    }

    /// `table` is another number after each change of the table.
    pub fn search(&mut self, host: &mut impl Host, table: i32, longest: usize, stop: Stop, keys: &str) -> Result<Vec<Found>> {
        stop.check()?;
        self.files.stop = stop;
        if table != self.table {
            self.cache = Cache { longest, ..Cache::default() };
            self.table = table;
        }
        let keys = remap(self.options.keyboard, keys);
        let used = &keys[..keys.len().min(crate::continuous::LONGEST_INPUT)];
        let (column, longest) = if self.options.phonetic { (Column::Code3r, longest + 1) } else { (Column::Code, longest) };
        if !self.search.continues(used) {
            // The host did not end the last input.
            self.search = Search::new(if self.options.phonetic { PHONETIC_BONUS } else { 0.0 });
            self.cache.limit();
        }
        // Ask the host before the read of the learning file starts, so that a slow host does not stop a write there.
        self.cache.load(host, column, codes::wanted(self.options.phonetic, longest, used))?;
        let result = self.files.begin().and_then(|()| self.find(host, column, &keys));
        self.files.end();
        result
    }

    fn find(&mut self, host: &mut impl Host, column: Column, keys: &[u16]) -> Result<Vec<Found>> {
        let version = [self.files.version[0], self.files.version[1], self.table];
        let source = Source { cache: &mut self.cache, host };
        if column == Column::Code3r {
            let mut codes = Phonetic(source);
            self.search.update(&mut self.files, &mut codes, &version, keys)?;
            self.search.complete(&mut self.files, &mut codes)?;
        } else {
            self.search.update(&mut self.files, &mut Plain(source), &version, keys)?;
        }
        let list = if self.options.build { self.search.candidates() } else { self.search.known_candidates() };
        // A tone that counts is no key of a short code.
        let code = if self.search.replaced() { None } else { quick::Code::new(keys, |place| self.search.idle(place)) };
        match code {
            Some(code) if self.files.index.is_some() => self.with_quick(list, keys, &code),
            _ => list.into_iter().map(|one| self.found(one, keys)).collect(),
        }
    }

    /// Add the phrases of 快拼 to the list of 連打.
    fn with_quick(&mut self, list: Vec<Candidate>, keys: &[u16], code: &quick::Code) -> Result<Vec<Found>> {
        self.files.stop.check()?;
        let learned = self.files.learned(code.keys())?;
        let index = self.files.index.as_ref().unwrap();
        let mut phrases = index.phrases(&mut self.files.model, code.keys())?;
        phrases.retain(|word| !self.files.blocked.contains(word));
        let rows = self.cache.rows.get(code.keys()).map_or(&[][..], |rows| rows);
        let table: HashMap<Word, bool> = rows.iter().fold(HashMap::new(), |mut found, (row, used)| {
            *found.entry(row.word.clone()).or_default() |= used;
            found
        });
        let known: HashSet<&[u16]> = phrases.iter().map(|word| &word[..]).collect();
        let uses: HashMap<Word, Entry> = learned.iter().map(|one| (one.word.clone(), one.entry)).collect();
        let used = |word: &[u16]| table.get(word) == Some(&true);
        let files = &mut self.files;
        let list = quick::compose(list, self.search.results().0 == keys.len(), code, &phrases, learned, used, &mut |word| files.lookup(word))?;
        let mut found = Vec::with_capacity(list.len());
        for one in list {
            if one.kind != Kind::Quick {
                found.push(self.found(one, keys)?);
                continue;
            }
            // The index and the list of the learned phrases answer everything, so a long list needs no other query.
            let mut source = 0;
            let learned = uses.get(&one.text);
            for (has, bit) in [(table.contains_key(&one.text), TABLE), (known.contains(&one.text[..]), MODEL), (learned.is_some(), LEARNED)] {
                source |= if has { bit } else { 0 };
            }
            let flags = QUICK | if used(&one.text) || learned.is_some_and(|entry| entry.uses > 0) { USED } else { 0 };
            found.push(Found { text: one.text, keys: one.keys, cuts: one.cuts, source, flags });
        }
        Ok(found)
    }

    fn found(&mut self, one: Candidate, keys: &[u16]) -> Result<Found> {
        let (model, learned) = self.files.both(&one.text)?;
        let known = |entry: Entry| entry.base > -100.0 || entry.uses != 0 || entry.order != 0;
        let part = &keys[..one.keys];
        let code = if self.options.phonetic { codes::bare(part) } else { part.to_vec() };
        let rows = self.cache.rows.get(&code).map_or(&[][..], |rows| rows);
        let mut same = rows.iter().filter(|(row, _)| row.word == one.text).peekable();
        let table = !matches!(one.kind, Kind::Phrase | Kind::Joined | Kind::Completed)
            || same.peek().is_some()
            || (one.kind == Kind::Completed && self.search.completed_in_table(&one.text));
        let mut source = 0;
        for (has, bit) in [(table, TABLE), (known(model), MODEL), (known(learned), LEARNED), (one.kind == Kind::Joined, BUILT)] {
            source |= if has { bit } else { 0 };
        }
        let used = learned.uses > 0 || same.any(|(_, used)| *used);
        let kind = match one.kind {
            Kind::Contrary => OTHER_TONE,
            Kind::Completed => UNFINISHED,
            _ => 0,
        };
        let flags = if used { USED } else { 0 } | kind;
        Ok(Found { text: one.text, keys: one.keys, cuts: one.cuts, source, flags })
    }

    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.search.size()
    }

    /// The memory of the search is for one input. The rows of the table stay for the next input.
    pub fn end_input(&mut self) {
        self.search = Search::new(if self.options.phonetic { PHONETIC_BONUS } else { 0.0 });
        self.files.end();
        self.cache.limit();
    }
}

#[cfg(test)]
mod tests;
