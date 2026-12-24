//! One 連打 session for LIME: the language model and the learning in `lime.db`, and the table rows of the host.
//!
//! A row of `ngram` has the score of the model in `basescore`, and the data of the user in `userscore` and `customorder`.
//! The session only reads. All connections of the process to this file must be from the same copy of SQLite.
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
/// The phrases that the user selected or added. This statement reads all words, so the session keeps the result.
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

/// The table `ngram` of the open database as a dictionary
pub(crate) struct Files {
    stop: Stop,
    db: Connection,
    /// `data_version` and the generation of the database
    version: [i32; 2],
    /// The marks of the user apply to the text, in each input method.
    added: HashSet<Word>,
    blocked: HashSet<Word>,
    /// The host wants 快拼.
    quick: bool,
    /// The index of 快拼. It is none if the host does not want it, or if the database does not have it.
    index: Option<quick::Index>,
    /// The learned phrases for 快拼, with their number of characters, and the version that they belong to
    learned: Vec<(usize, Word, Entry)>,
    learned_version: [i32; 2],
}

impl Files {
    pub(crate) fn open(database: &str, quick: bool) -> Result<Self> {
        let mut db = Connection::open(database, true)?;
        db.execute(c"PRAGMA busy_timeout=100", &[])?;
        // An error here shows a file without the table.
        exact(&mut db, &[])?;
        let index = if quick { quick::Index::open(&mut db)? } else { None };
        let (added, blocked) = (HashSet::new(), HashSet::new());
        let (stop, version, learned_version) = (Stop::default(), [-1; 2], [-2; 2]);
        Ok(Self { stop, db, version, added, blocked, quick, index, learned: Vec::new(), learned_version })
    }

    /// Start to read one state of the database.
    pub(crate) fn begin(&mut self) -> Result<()> {
        let db = &mut self.db;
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
        // A renewal of the model can have changed or removed the index.
        self.index = if self.quick { quick::Index::open(db)? } else { None };
        (self.version, self.added, self.blocked) = (version, added, blocked);
        Ok(())
    }

    fn read_generation(&mut self) -> Result<i32> {
        common::generation(&mut self.db)
    }

    pub(crate) fn end(&mut self) {
        // Without a transaction, this statement is an error without an effect.
        let _ = self.db.execute(c"ROLLBACK", &[]);
    }

    /// The row of one text
    fn row(&mut self, word: &[u16]) -> Result<Entry> {
        self.stop.check()?;
        let mut found = exact(&mut self.db, word)?.unwrap_or_default();
        if found.order == 0 && self.added.contains(word) {
            found.order = ADDED;
        }
        Ok(found)
    }

    /// The learned phrases with this short code
    fn learned(&mut self, code: &[u16]) -> Result<Vec<quick::Learned>> {
        let (Some(index), db) = (&mut self.index, &mut self.db) else { return Ok(Vec::new()) };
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
        for (_, word, entry) in self.learned.iter().filter(|(count, ..)| *count == code.len()) {
            if !self.blocked.contains(word) && index.fits(db, word, code)? {
                found.push(quick::Learned { word: word.clone(), entry: *entry });
            }
        }
        Ok(found)
    }
}

impl Dictionary for Files {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        self.row(word)
    }

    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        self.stop.check()?;
        let mut rows = scan(&mut self.db, context, head)?;
        if context.is_empty() {
            // The mark of an added phrase is in the row with its keys. The phrase can be without a row for the text only.
            let added: Vec<_> = self.added.iter().filter(|word| word.len() > head.len() && word.starts_with(head)).collect();
            if !added.is_empty() {
                let places: HashMap<Word, usize> = rows.iter().enumerate().map(|(i, row)| (row.0.clone(), i)).collect();
                for word in added {
                    match places.get(word) {
                        Some(&place) if rows[place].1.order == 0 => rows[place].1.order = ADDED,
                        Some(_) => {}
                        None => rows.push((word.clone(), Entry { order: ADDED, ..Entry::default() })),
                    }
                }
            }
        }
        Ok(rows)
    }

    fn blocked(&self, phrase: &[u16]) -> bool {
        self.blocked.contains(phrase)
    }

    fn decisions(&mut self, first: &[u16]) -> Result<Vec<(Word, bool)>> {
        crate::pairs::after(&mut self.db, first)
    }
}

/// A row of the host. `used` tells if the user selected it before.
pub struct HostRow {
    /// The place of the requested code in the list of the request
    pub asked: usize,
    pub row: Row,
    pub used: bool,
}

/// The source of the table rows
pub trait Host {
    /// Read all rows for these codes. The rows of one code are in the order of the host.
    fn read(&mut self, column: Column, codes: &[Word]) -> Result<Vec<HostRow>>;

    /// Look for a change of the table before a search. The host told these two values: a number that is another one after
    /// each change, and the longest code of one character. The result has the values that apply.
    fn refresh(&mut self, told: i32, longest: usize) -> Result<(i32, usize)> {
        Ok((told, longest))
    }

    /// The rows with a longer code that starts with these keys, in the order of the table. Each word is there one time.
    /// The callback cannot search for the start of a code, so it has no such rows.
    #[allow(dead_code)] // The list of the unfinished codes will use it.
    fn longer(&mut self, _keys: &[u16], _limit: usize) -> Result<Vec<HostRow>> {
        Ok(Vec::new())
    }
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
    pub fn open(database: &str, options: Options, longest: usize) -> Result<Self> {
        Ok(Self {
            files: Files::open(database, options.quick && options.phonetic)?,
            search: Search::new(if options.phonetic { PHONETIC_BONUS } else { 0.0 }),
            cache: Cache { longest, ..Cache::default() },
            options,
            table: 0,
        })
    }

    /// The database has the index of 快拼, and the host wants it.
    pub fn quick(&self) -> bool {
        self.files.index.is_some()
    }

    /// The generation in the last search
    pub fn searched_generation(&self) -> i32 {
        self.files.version[1]
    }

    /// The generation of the learning
    pub fn generation(&mut self) -> Result<i32> {
        self.files.read_generation()
    }

    /// `table` is another number after each change of the table.
    pub fn search(&mut self, host: &mut impl Host, table: i32, longest: usize, stop: Stop, keys: &str) -> Result<Vec<Found>> {
        stop.check()?;
        self.files.stop = stop;
        let (table, longest) = host.refresh(table, longest)?;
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
        // Ask the host before the read of `ngram` starts, so that a slow host does not stop a write there.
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
        let mut phrases = index.phrases(&mut self.files.db, code.keys())?;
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
        let row = self.files.row(&one.text)?;
        let (model, learned) = (row.base > -100.0, row.uses != 0 || row.order != 0);
        let part = &keys[..one.keys];
        let code = if self.options.phonetic { codes::bare(part) } else { part.to_vec() };
        let rows = self.cache.rows.get(&code).map_or(&[][..], |rows| rows);
        let mut same = rows.iter().filter(|(row, _)| row.word == one.text).peekable();
        let table = !matches!(one.kind, Kind::Phrase | Kind::Joined | Kind::Completed)
            || same.peek().is_some()
            || (one.kind == Kind::Completed && self.search.completed_in_table(&one.text));
        let mut source = 0;
        for (has, bit) in [(table, TABLE), (model, MODEL), (learned, LEARNED), (one.kind == Kind::Joined, BUILT)] {
            source |= if has { bit } else { 0 };
        }
        let used = row.uses > 0 || same.any(|(_, used)| *used);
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

pub mod table;
#[cfg(test)]
mod tests;
