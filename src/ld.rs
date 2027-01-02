//! One 連打 session for LIME: the language model and the learning in `lime.db`, and the table rows of the host.
//!
//! A row of `ngram` has the score of the model in `basescore`, and the data of the user in `userscore` and `customorder`.
//! The session only reads. All connections of the process to this file must be from the same copy of SQLite.
use crate::codes::{self, Codes, Column, Dual, Phonetic, Plain, Row, Table, Word};
use crate::common;
use crate::continuous::{Candidate, Kind, NEAR_FIRST, Search};
use crate::entry::{Entry, Result, Rows};
use crate::first_model::{self, SuppliedFile};
use crate::keys::{Keyboard, remap};
use crate::model::{Model, Phrases};
use crate::next;
use crate::ngram;
use crate::phrases::ADDED;
use crate::quick;
use crate::typing::{self, LONGEST_LEARNED};
use crate::selection::{Dictionary, character};
use crate::sqlite::Connection;
use shares::Shares;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// The callback of the host returned an error or "busy". SQLite does not use these values.
pub const HOST: i32 = -4;
pub const HOST_BUSY: i32 = -5;
/// SQLITE_INTERRUPT. Another thread stopped the search.
const STOPPED: i32 = 9;
/// The table keeps the rows of this number of codes at most between two inputs. A search without a common first key is a
/// new input too, because the host can forget the end of an input.
const CODES: usize = 4096;
/// The user can have removed some of the first near rows, so the session reads this number of rows more than the list needs.
const MORE_NEAR: usize = 16;
/// The addition to the score of a known phrase of the phonetic table. docs/DESIGN_LD_QP.md, section 3.3, has the measurement.
const PHONETIC_BONUS: f64 = 0.75;
/// While the first model comes in, the shares of the readings can be this old. Each part of the work changes the file.
const SHARES: Duration = Duration::from_secs(2);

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

/// What a session can use of `ngram`. LIME searches at once after an update from LIME 6, before the model is there.
#[derive(Clone, PartialEq)]
enum Content {
    /// The model and the learning
    Complete,
    /// lime_model_renew works on the first model. The session reads the model from the supplied file until the end.
    Supplied(SuppliedFile),
    /// lime_model_renew did not write the first model completely yet, and no supplied file is known. Some phrases could be there and
    /// better ones not, so the session sees only the rows of the user.
    Learned,
    /// The table is not there. The session has only the table of the input method.
    Nothing,
}

impl Content {
    fn read(db: &Connection) -> Result<Self> {
        Ok(if !common::exists(db, "main", "ngram")? {
            Self::Nothing
        } else if first_model::wanted(db)? {
            SuppliedFile::read(db)?.map_or(Self::Learned, Self::Supplied)
        } else {
            Self::Complete
        })
    }

    /// A temporary view hides the table from this connection. No transaction may be open, because its end would remove the view.
    /// The result tells if the connection shows a complete model. `trusted`: the supplied file had no error before.
    fn show(&self, db: &Connection, trusted: bool) -> Result<bool> {
        // See Connection::open: a connection that only reads cannot make a temporary view.
        let only_reads = db.number(c"PRAGMA query_only")?;
        db.execute(c"PRAGMA query_only=OFF", &[])?;
        let made = first_model::hide(db).and_then(|()| match self {
            Self::Complete => Ok(()),
            Self::Supplied(source) if trusted && source.show(db) => Ok(()),
            Self::Learned | Self::Supplied(_) => db.execute(c"CREATE TEMP VIEW ngram AS SELECT context,word,NULL AS basescore,userscore,customorder
                FROM main.ngram WHERE userscore<>0 OR customorder IS NOT NULL", &[]),
            Self::Nothing => db.execute(c"CREATE TEMP VIEW ngram AS SELECT '' AS context,'' AS word,NULL AS basescore,0 AS userscore,
                NULL AS customorder WHERE 0", &[]),
        });
        if only_reads != 0 {
            db.execute(c"PRAGMA query_only=ON", &[])?;
        }
        made?;
        Ok(*self == Self::Complete || first_model::shown(db)?)
    }
}

/// The model of `lime.db` for one session of LIME, with a stop and the index of 快拼. The marks of the user apply to the
/// text, in each input method.
pub(crate) struct Files {
    stop: Stop,
    model: Model,
    /// What the connection shows of `ngram`. It is none after an error in `show`, so the next search does it again.
    content: Option<Content>,
    /// The connection shows a complete model.
    complete: bool,
    /// The supplied file of `content` had no error in a search.
    trusted: bool,
    /// The state of the model that the index belongs to
    version: [i32; 2],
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
        let db = Connection::open(database, true)?;
        db.execute(c"PRAGMA busy_timeout=100", &[])?;
        let content = Content::read(&db)?;
        let complete = content.show(&db, true)?;
        // An error here shows a table of another form.
        let mut model = Model::with(db, true, PathBuf::new())?;
        (model.placed, model.keep) = (false, false);
        let index = if quick && complete { quick::Index::open(&mut model.db, content != Content::Complete)? } else { None };
        let (stop, version, learned_version) = (Stop::default(), [-1; 2], [-2; 2]);
        Ok(Self { stop, model, content: Some(content), complete, trusted: true, version, quick, index, learned: Vec::new(), learned_version })
    }

    /// Start to read one state of the database.
    pub(crate) fn begin(&mut self) -> Result<()> {
        let mut tries = 3;
        loop {
            self.model.begin()?;
            if self.model.state() == self.version {
                break;
            }
            // The first model can be complete now, or a restore took it away.
            let content = Content::read(&self.model.db)?;
            if self.content.as_ref() == Some(&content) {
                // A renewal of the model can have changed or removed the index.
                let quick = self.quick && self.complete;
                self.index = if quick { quick::Index::open(&mut self.model.db, content != Content::Complete)? } else { None };
                self.version = self.model.state();
                break;
            }
            self.model.end()?;
            tries -= 1;
            if tries == 0 {
                return Err(5); // SQLITE_BUSY. The next search asks again.
            }
            (self.content, self.trusted) = (None, true);
            self.complete = content.show(&self.model.db, true)?;
            self.content = Some(content);
        }
        // `blocked` can come before the first row.
        self.model.read_blocked()
    }

    /// After an error in a search: stop the use of the supplied file, and return true if the search can start again. The live file
    /// is good without it. A busy file, a stop, and an error of the host are no error of the file.
    pub(crate) fn distrust(&mut self, error: i32) -> bool {
        let other = error < 0 || [5, 6, 7, STOPPED].contains(&(error & 255));
        let Some(content @ Content::Supplied(_)) = &self.content else { return false };
        if other || !self.complete || !self.trusted {
            return false;
        }
        let _ = self.model.end();
        let shown = content.show(&self.model.db, false);
        (self.complete, self.trusted, self.index, self.version) = (false, false, None, [-1; 2]);
        if shown.is_err() {
            self.content = None;
        }
        shown.is_ok()
    }

    fn read_generation(&mut self) -> Result<i32> {
        common::generation(&mut self.model.db)
    }

    pub(crate) fn end(&mut self) {
        // Without a transaction, this statement is an error without an effect.
        let _ = self.model.end();
    }

    /// The row of one text
    fn row(&mut self, word: &[u16]) -> Result<Entry> {
        self.stop.check()?;
        Phrases(&mut self.model).lookup(word)
    }

    /// The learned phrases with this short code
    fn learned(&mut self, code: &[u16]) -> Result<Vec<quick::Learned>> {
        let Some(index) = &mut self.index else { return Ok(Vec::new()) };
        if self.learned_version != self.version {
            let mut rows: HashMap<Word, Entry> = ngram::learned(&mut self.model.db)?.into_iter().collect();
            for word in self.model.added()? {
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
            if !self.model.blocked(word) && index.fits(&mut self.model.db, word, code)? {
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
        Phrases(&mut self.model).scan(context, head)
    }

    fn lookup_all(&mut self, words: &[&[u16]]) -> Result<Vec<Entry>> {
        self.stop.check()?;
        Phrases(&mut self.model).lookup_all(words)
    }

    fn scan_all(&mut self, contexts: &[&[u16]]) -> Result<Vec<Rows>> {
        self.stop.check()?;
        Phrases(&mut self.model).scan_all(contexts)
    }

    fn blocked(&self, phrase: &[u16]) -> bool {
        self.model.blocked(phrase)
    }

    fn decisions(&mut self, first: &[u16]) -> Result<Vec<(Word, bool)>> {
        Phrases(&mut self.model).decisions(first)
    }
}

/// Do the work of the search for these keys.
fn read(search: &mut Search, files: &mut Files, codes: &mut impl Codes, version: &[i32], keys: &[u16], predict: bool) -> Result<()> {
    search.update(files, codes, version, keys)?;
    if predict { search.predict(files, codes) } else { Ok(()) }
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
    /// `Column::Near` has one code, and its rows are one list.
    fn read(&mut self, column: Column, codes: &[Word]) -> Result<Vec<HostRow>>;

    /// The rows of `Column::Near`. A host can stop after `most` rows, and the second value tells if these are all of them.
    fn near(&mut self, keys: &Word, _most: usize) -> Result<(Vec<HostRow>, bool)> {
        Ok((self.read(Column::Near, std::slice::from_ref(keys))?, true))
    }

    /// The rows of longer codes in 注音, for a list of only the rows of the table. `meanings` has the keys of the table that
    /// each typed key can be. A host with its own rows gets the typed keys.
    fn phonetic_near(&mut self, keys: &Word, _meanings: &[Word], most: usize) -> Result<(Vec<HostRow>, bool)> {
        self.near(keys, most)
    }

    /// The rows whose `code` is longer than keys that had their tones removed, see `rows_only`. A host with its own rows gets
    /// the typed keys, and it removes the tones itself.
    fn longer_without_tones(&mut self, typed: &Word, _codes: &[Word]) -> Result<Vec<HostRow>> {
        Ok(self.near(typed, usize::MAX)?.0)
    }

    /// The rows whose `code` is one of these codes.
    fn rows_of_codes(&mut self, codes: &[Word]) -> Result<Vec<HostRow>> {
        let mut rows = self.read(Column::Code, codes)?;
        rows.sort_by_key(|one| one.asked); // Stable, so each code keeps the order of the host.
        Ok(rows)
    }

    /// For a list of only the rows of the table without tones: the place of each code among the shorter codes, as LIME 6 has
    /// it. It is that of the best row of the code, and a higher value comes first. A host with its own rows has none.
    fn ranks(&mut self, _codes: &[&[u16]]) -> Result<Option<Vec<(i32, i32)>>> {
        Ok(None)
    }

    /// For a list of only the rows of the table in 注音: the words of these shorter codes as one list in the order of
    /// LIME 6. `toned`: the codes are compared with `code`, otherwise with `code3r`. A host with its own rows has none.
    fn lime_shorter(&mut self, _codes: &[Word], _toned: bool) -> Result<Option<Vec<Word>>> {
        Ok(None)
    }

    /// For 許氏 and 倚天26: all rows that LIME 6 has for these typed keys, in its order. A host with its own rows has none.
    fn lime_dual(&mut self, _keyboard: Keyboard, _keys: &[u16]) -> Result<Option<Vec<HostRow>>> {
        Ok(None)
    }

    /// Does the list put the characters that start the first phrases first, also without `sort`, as LIME 6 does?
    fn lime_front(&self) -> bool {
        false
    }

    /// Does the table have this code, or a longer one with this start? A host with its own rows cannot tell.
    fn has_code(&mut self, _code: &[u16]) -> Result<bool> {
        Ok(true)
    }

    /// Does the list have the rows of longer codes?
    fn has_near(&self) -> bool {
        true
    }

    /// The rows of this `code3r` in the order of LIME 6, if it is not the order of `read`.
    fn lime_order(&mut self, _code: &[u16]) -> Result<Vec<HostRow>> {
        Ok(Vec::new())
    }

    /// For 注音: the rows that can be a phrase of `count` syllables with these keys without tones, or of a start of them,
    /// in the order of LIME 6. A host with its own rows has none.
    fn phrases(&mut self, _keys: &[u16], _starts: &[Word], _count: usize) -> Result<Vec<HostRow>> {
        Ok(Vec::new())
    }

    /// `longer_without_tones` uses the request that `phonetic_near` uses too, so only one of the two can ask.
    fn removes_tones(&self) -> bool {
        true
    }

    /// Look for a change of the table before a search. The host told these two values: a number that is another one after
    /// each change, and the longest code of one character. The result has the values that apply.
    fn refresh(&mut self, told: i32, longest: usize) -> Result<(i32, usize)> {
        Ok((told, longest))
    }
}

/// The rows that the host gave. They stay until the table changes.
#[derive(Default)]
struct Cache {
    longest: usize,
    rows: HashMap<Word, Vec<(Row, bool)>>,
    /// The rows of `Column::Near`, and whether these are all of them
    near: HashMap<Word, (Vec<(Row, bool)>, bool)>,
    /// The rows of `Column::Begun`, only during one search. `Search` keeps the characters.
    begun: HashMap<Word, Rc<Vec<Row>>>,
    /// The rows of `Column::Readings` for a list of codes
    readings: HashMap<Vec<Word>, Vec<Row>>,
    /// For a keyboard whose keys have two meanings: the readings, and the typed keys whose rows are here
    known: codes::Known,
    loaded: Word,
}

impl Cache {
    fn limit(&mut self) {
        if self.near.len() > CODES / 16 {
            self.near = HashMap::new();
        }
        if self.rows.len() > CODES {
            let near = std::mem::take(&mut self.near);
            *self = Self { longest: self.longest, near, ..Self::default() };
        }
    }

    /// The rows of these codes as one list. Each code also gets its own rows.
    fn load_readings(&mut self, host: &mut impl Host, codes: &[Word]) -> Result<()> {
        if self.readings.contains_key(codes) {
            return Ok(());
        }
        let mut own: Vec<Vec<_>> = codes.iter().map(|_| Vec::new()).collect();
        let mut list = Vec::new();
        for HostRow { asked, row, used } in host.read(Column::Readings, codes)?.into_iter().filter(|one| !one.row.word.is_empty()) {
            own.get_mut(asked).ok_or(HOST)?.push((row.clone(), used));
            list.push(row);
        }
        self.rows.extend(codes.iter().cloned().zip(own));
        self.readings.insert(codes.to_vec(), list);
        Ok(())
    }

    /// `meanings`: only for the longer codes of 注音.
    fn load_near(&mut self, host: &mut impl Host, keys: &[u16], meanings: Option<&[Word]>, most: usize) -> Result<()> {
        if !keys.is_empty() && self.near.get(keys).is_none_or(|(rows, complete)| !complete && rows.len() < most) {
            let keys_of_host = keys.to_vec();
            let (rows, complete) = match meanings {
                Some(meanings) => host.phonetic_near(&keys_of_host, meanings, most)?,
                None => host.near(&keys_of_host, most)?,
            };
            let rows = rows.into_iter().filter(|one| !one.row.word.is_empty() && !one.row.code.is_empty());
            self.near.insert(keys.to_vec(), (rows.map(|one| (one.row, one.used)).collect(), complete));
        }
        Ok(())
    }

    fn load_begun(&mut self, host: &mut impl Host, keys: &[u16]) -> Result<Rc<Vec<Row>>> {
        if let Some(rows) = self.begun.get(keys) {
            return Ok(rows.clone());
        }
        let rows = host.read(Column::Begun, &[keys.to_vec()])?.into_iter().map(|one| one.row);
        let rows = Rc::new(rows.filter(|row| row.code.len() > keys.len() && row.code.starts_with(keys)).collect::<Vec<_>>());
        self.begun.insert(keys.to_vec(), rows.clone());
        Ok(rows)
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
    shares: Option<&'a Shares>,
}

impl<H: Host> Table for Source<'_, H> {
    fn longest(&self, _: Column) -> usize {
        self.cache.longest
    }

    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>> {
        self.cache.load(self.host, column, vec![code.to_vec()])?;
        Ok(self.cache.rows[code].iter().map(|(row, _)| row.clone()).collect())
    }

    fn readings(&mut self, codes: &[Word]) -> Result<Vec<Row>> {
        if let [code] = codes {
            return self.rows(Column::Code3r, code);
        }
        self.cache.load_readings(self.host, codes)?;
        Ok(self.cache.readings[codes].clone())
    }

    fn begun(&mut self, code: &[u16]) -> Result<Rc<Vec<Row>>> {
        self.cache.load_begun(self.host, code)
    }

    fn share(&self, row: &Row) -> f64 {
        self.shares.map_or(1.0, |shares| shares.get(row))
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
pub const LOOSE: u32 = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub text: Word,
    pub keys: usize,
    pub cuts: Vec<usize>,
    pub source: u32,
    pub flags: u32,
    /// The code of the row for an unfinished code, else the keys of the result, both as keys of the table
    pub code: Word,
}

fn digits(keys: &[u16]) -> bool {
    keys.iter().all(|&key| (u16::from(b'0')..=u16::from(b'9')).contains(&key))
}

/// Is the text joined only because punctuation and spaces need no known step? It has such a sign, and no two other characters
/// are side by side, so the model and the user confirm nothing in it.
fn only_signs_join(text: &[u16]) -> bool {
    let words: Vec<_> = quick::characters(text).map(next::is_word).collect();
    words.contains(&false) && !words.windows(2).any(|two| two[0] && two[1])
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
    /// Without a result for all keys, the one that takes more keys is first. The phones keep the order of LIME 6 except in 大易.
    pub more_keys_first: bool,
}

pub struct Session {
    files: Files,
    search: Search,
    /// The search for the same keys without the text before them, see `first_without_text`
    plain: Search,
    cache: Cache,
    options: Options,
    /// The number of the last change of the table
    table: i32,
    /// The shares of the readings in 注音, and the state of the data that they belong to
    shares: Option<Arc<Shares>>,
    /// The readings of the model, for the order of the known phrases
    readings: known::Readings,
    checked: Option<([i32; 2], i32)>,
    read_at: Instant,
    /// The most results of a list
    pub most: usize,
    /// The list has only rows of the table, see `rows_only`.
    pub rows_only: bool,
    /// For `rows_only`: the rows of the keys without their tones
    without_tones: rows_only::WithoutTones,
    /// The Chinese characters directly before the input. Only the search uses them.
    pub before: Word,
}

impl Session {
    pub fn open(database: &str, options: Options, longest: usize) -> Result<Self> {
        let mut files = Files::open(database, options.quick && options.phonetic)?;
        // The first key must not wait for them.
        let shares = if options.phonetic { Shares::read(&mut files.model.db).unwrap_or(None) } else { None };
        let search = || Search::new(if options.phonetic { PHONETIC_BONUS } else { 0.0 });
        Ok(Self {
            files,
            search: search(),
            plain: search(),
            cache: Cache { longest, ..Cache::default() },
            options,
            table: 0,
            readings: Default::default(),
            shares,
            checked: None,
            read_at: Instant::now(),
            most: usize::MAX,
            rows_only: false,
            without_tones: Default::default(),
            before: Word::new(),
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
        if table != self.table || longest != self.cache.longest {
            self.cache = Cache { longest, ..Cache::default() };
            self.table = table;
        }
        self.results(host, keys, true)
    }

    /// The first result for all keys if no text is before them. The learning needs it, because the text must not decide which phrase
    /// loses uses. It is none without a text, and for more keys than a learned phrase has. So the second search stays small.
    /// Call it after `search` for the same keys.
    pub fn first_without_text(&mut self, host: &mut impl Host, stop: Stop, keys: &str) -> Result<Option<Word>> {
        if self.rows_only || self.before.is_empty() || keys.len() > LONGEST_LEARNED * (self.cache.longest + 1) {
            return Ok(None);
        }
        self.files.stop = stop;
        let before = std::mem::take(&mut self.before);
        std::mem::swap(&mut self.search, &mut self.plain);
        let found = self.results(host, keys, false);
        std::mem::swap(&mut self.search, &mut self.plain);
        self.before = before;
        Ok(typing::usual(&found?, keys.len()).map(|one| one.text.clone()))
    }

    /// `predict`: the list also has the words that the keys only begin.
    fn results(&mut self, host: &mut impl Host, keys: &str, predict: bool) -> Result<Vec<Found>> {
        let result = self.results_once(host, keys, predict);
        match result {
            Err(error) if self.files.distrust(error) => {
                // The results until now can have rows of the damaged file.
                let new = || Search::new(if self.options.phonetic { PHONETIC_BONUS } else { 0.0 });
                (self.search, self.plain) = (new(), new());
                self.results_once(host, keys, predict)
            }
            result => result,
        }
    }

    fn results_once(&mut self, host: &mut impl Host, keys: &str, predict: bool) -> Result<Vec<Found>> {
        let longest = self.cache.longest;
        let keyboard = self.options.keyboard;
        let keys = remap(keyboard, keys);
        let used = &keys[..keys.len().min(crate::continuous::LONGEST_INPUT)];
        let (column, longest) = if self.options.phonetic { (Column::Code3r, longest + 1) } else { (Column::Code, longest) };
        if !self.search.continues(used) {
            // The host did not end the last input.
            self.search.next_input();
            self.cache.limit();
        }
        // Ask the host before the read of `ngram` starts, so that a slow host does not stop a write there.
        if self.dual() {
            let same = self.cache.loaded.iter().zip(used).take_while(|(a, b)| a == b).count();
            self.cache.loaded.clear(); // An error leaves nothing here.
            // This only loads the rows.
            let mut codes = Dual { table: Source { cache: &mut self.cache, host, shares: None }, keyboard };
            for end in same + 1..=used.len() {
                for start in end.saturating_sub(codes.longest())..end {
                    codes.piece(&used[start..end])?;
                }
                codes.direct(&used[..end])?;
            }
            for start in used.len().saturating_sub(codes.longest()).max(1)..used.len() {
                codes.begun_rows(&used[start..])?;
            }
            self.cache.loaded = used.to_vec();
        } else {
            self.cache.load(host, column, codes::wanted(self.options.phonetic, longest, used))?;
        }
        if self.rows_only {
            self.load_starts(host, column, used)?;
            self.load_without_tones(host, &keys)?;
        } else if !self.options.phonetic {
            if used.len() == keys.len() {
                // The list has the first rows before the results of 連打, see `table_candidates`. `find` reads the others if they have a place.
                let most = self.most.max(NEAR_FIRST).saturating_add(MORE_NEAR);
                self.cache.load_near(host, used, None, most)?;
            }
            for start in used.len().saturating_sub(self.cache.longest).max(1)..used.len() {
                if !self.search.has_begun(&used[start..]) {
                    self.cache.load_begun(host, &used[start..])?;
                }
            }
        }
        let result = self.files.begin().and_then(|()| {
            if self.rows_only {
                return self.table_only(host, &keys);
            }
            self.read_shares();
            self.find(host, column, &keys, predict)
        });
        self.files.end();
        self.cache.begun.clear();
        result
    }

    /// Look at the table again after a change of the file, and not for each key. Another program can have changed any row. The search also works without them, so an error
    /// here takes no result away, and the next search tries it again.
    fn read_shares(&mut self) {
        let now = Some((self.files.version, self.table));
        // The work on the first model changes the file many times, but not the table of the input method.
        let bringing = matches!(self.files.content, Some(Content::Supplied(_)))
            && self.read_at.elapsed() < SHARES
            && self.checked.is_some_and(|(_, table)| table == self.table);
        if self.options.phonetic && self.checked != now && !bringing {
            self.read_at = Instant::now();
            let shares = Shares::read(&mut self.files.model.db);
            self.checked = if shares.is_ok() { now } else { None };
            let shares = shares.unwrap_or(None);
            if !match (&self.shares, &shares) {
                (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                (old, new) => old.is_none() && new.is_none(),
            } {
                self.search.forget_begun();
            }
            self.shares = shares;
        }
    }

    fn find(&mut self, host: &mut impl Host, column: Column, keys: &[u16], predict: bool) -> Result<Vec<Found>> {
        let version = [self.files.version[0], self.files.version[1], self.table];
        self.search.set_before(&self.before);
        let source = Source { cache: &mut self.cache, host, shares: self.shares.as_deref() };
        // The keys after the last one that counts have no effect, so nothing is known about the end of the input.
        let predict = predict && keys.len() <= crate::continuous::LONGEST_INPUT;
        if self.options.phonetic && self.options.keyboard.dual() {
            read(&mut self.search, &mut self.files, &mut Dual { table: source, keyboard: self.options.keyboard }, &version, keys, predict)?;
        } else if column == Column::Code3r {
            let mut codes = Phonetic(source);
            read(&mut self.search, &mut self.files, &mut codes, &version, keys, false)?;
            self.search.complete(&mut self.files, &mut codes)?;
            if predict {
                self.search.predict(&mut self.files, &mut codes)?;
            }
        } else {
            read(&mut self.search, &mut self.files, &mut Plain(source), &version, keys, predict)?;
        }
        // Without the model, no score tells which words fit together, and a pick would teach the phrase.
        let known = !self.options.build || !self.files.complete;
        // A tone that counts is no key of a short code.
        let code = if self.search.replaced() || self.files.index.is_none() { None } else { quick::Code::new(keys, |place| self.search.idle(place)) };
        let mut list = if known { self.search.known_candidates() } else { self.search.candidates() };
        if predict && code.is_none() {
            let seen = list.iter().map(|one| one.text.clone()).collect();
            let predicted = self.search.predicted_first(&self.files, known, &seen);
            list = self.search.candidates_with(&predicted, known);
        }
        // `known`: the number of known phrases that are now at the start.
        let known_count;
        list = self.backed(list, usize::MAX)?;
        // A list for one code of a character does not change.
        if predict && !list.iter().any(|one| one.kind == Kind::Character && one.keys == keys.len()) {
            self.search.typed_predictions(&self.files, &mut list);
        }
        // With 快拼 too: its phrases take the places of the short codes in this order, see `with_quick`.
        (list, known_count) = self.known_first(list, keys)?;
        if !self.options.phonetic {
            // The known phrases for all keys that `known_first` put at the start. The rows of the table keep their own places.
            let front = list[..known_count.min(list.len())].iter().filter(|one| one.keys == keys.len() && one.kind != Kind::Completed && known::typed(one));
            let front: Vec<Word> = front.map(|one| one.text.clone()).collect();
            let rest = list;
            loop {
                let (near, complete) = self.cache.near.get(keys).map_or((&[][..], true), |(rows, complete)| (rows, *complete));
                let near = near.iter().filter(|(row, _)| !self.files.model.blocked(&row.word));
                let near: Vec<_> = near.map(|(row, _)| (row.code.clone(), row.word.clone())).collect();
                let count = near.len();
                list = self.search.table_candidates(rest.clone(), near.into_iter());
                if complete || count >= NEAR_FIRST && list.len() >= self.most {
                    break;
                }
                self.cache.load_near(host, keys, None, usize::MAX)?;
            }
            // They are before the rows of the table that leave keys. The rows keep their order.
            if !front.is_empty()
                && let Some(at) = list.iter().position(|one| one.keys < keys.len())
            {
                let rest = list.split_off(at);
                let (mut found, rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(|one| front.contains(&one.text));
                found.sort_by_key(|one| front.iter().position(|text| *text == one.text));
                list.extend(found);
                list.extend(rest);
            }
            // Without a result for all keys, the one that takes more keys is first. Equal ones keep their order.
            if self.options.more_keys_first && code.is_none() && !list.iter().any(|one| one.keys == keys.len()) {
                list.sort_by_key(|one| std::cmp::Reverse(one.keys));
            }
        }
        if let Some(code) = code {
            let mut found = self.with_quick(host, list, keys, &code)?;
            if predict && found.len() < self.most {
                // These texts stay behind all others, so the list of 快拼 does not change.
                let start = found.len();
                let mut list: Vec<_> = found.iter().map(|one| Candidate { text: one.text.clone(), kind: Kind::Quick, keys: 0, cuts: Vec::new() }).collect();
                self.search.more(&self.files, known, &mut list, self.most);
                let added = list.split_off(start);
                for one in self.backed(added, usize::MAX)? {
                    found.push(self.found(host, one, keys)?);
                }
            }
            return Ok(found);
        }
        if predict {
            self.search.more(&self.files, known, &mut list, self.most);
        }
        // Each result reads `ngram`, so the limit comes before that.
        let list = self.backed(list, self.most)?;
        list.into_iter().map(|one| self.found(host, one, keys)).collect()
    }

    fn known_first(&mut self, list: Vec<Candidate>, keys: &[u16]) -> Result<(Vec<Candidate>, usize)> {
        // The readings of the model are codes of 注音 with the standard keys.
        let standard = self.options.phonetic && !self.options.keyboard.dual();
        // A text from several words is known too if the model or the user knows each step from one word to the next.
        let mut paired = HashSet::new();
        // The complete texts from parts for all keys with only known steps, and their scores: it is what the user typed.
        let mut complete = HashMap::new();
        let scores: HashMap<Word, f64> = self.search.results().1.collect();
        for one in &list {
            if one.keys != keys.len() {
                continue;
            }
            if matches!(one.kind, Kind::Begun) && !self.loose(&one.text)? {
                paired.insert(one.text.clone());
            }
            if matches!(one.kind, Kind::Joined)
                && let Some(&score) = scores.get(&one.text)
                && !self.loose(&one.text)?
            {
                complete.insert(one.text.clone(), score);
            }
        }
        known::first(list, keys, &paired, &complete, &mut self.files, standard.then_some(&mut self.readings), &self.search)
    }

    /// The first `most` results without the texts that lime-core made up: a text from parts is offered only if the model or the user
    /// knows the step at each place. Rows of the table, phrases and learned texts always stay.
    fn backed(&mut self, list: Vec<Candidate>, most: usize) -> Result<Vec<Candidate>> {
        let mut found = Vec::with_capacity(list.len().min(most));
        for one in list {
            if found.len() == most {
                break;
            }
            if matches!(one.kind, Kind::Joined | Kind::Begun) {
                let row = self.files.row(&one.text)?;
                if row.base <= -100.0 && row.uses == 0 && row.order == 0 && self.loose(&one.text)? {
                    continue;
                }
            }
            found.push(one);
        }
        Ok(found)
    }

    /// Does a phrase from parts have a place where neither the model nor the user knows the step from one word to the next? The two
    /// words can be a pair, or the two characters at this place can be a pair or a word. Punctuation and spaces can follow each word, and each
    /// word can follow them, so such a step needs no knowledge. Another sign, a letter, or a digit needs it as a Chinese character does.
    fn loose(&mut self, text: &[u16]) -> Result<bool> {
        let known = |entry: Entry| entry.base > -100.0 || entry.uses > 0 || entry.order != 0;
        for two in self.search.parts(text).windows(2) {
            let start = two[0].len() - if matches!(two[0].last(), Some(0xdc00..=0xdfff)) { 2 } else { 1 };
            let (last, first) = (&two[0][start..], character(&two[1]));
            if !next::is_word(last) || !next::is_word(first) {
                continue;
            }
            let texts = [&b"~".map(u16::from)[..], last].concat();
            let mut found = false;
            for (context, word) in [(&two[0][..], &two[1][..]), (last, first), (&texts, first), (&[], &[last, first].concat())] {
                self.files.stop.check()?;
                found = known(self.files.model.lookup(context, word)?);
                if found {
                    break;
                }
            }
            if !found {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The keys are the typed ones, and not the keys of the table.
    fn dual(&self) -> bool {
        self.options.phonetic && self.options.keyboard.dual()
    }

    /// The keys of the table for a result
    fn code(&mut self, host: &mut impl Host, one: &Candidate, part: &[u16]) -> Result<Word> {
        let found = if self.dual() {
            let mut codes = Dual { table: Source { cache: &mut self.cache, host, shares: None }, keyboard: self.options.keyboard };
            let mut known = std::mem::take(&mut codes.table.cache.known);
            let found = codes.code(&mut known, &one.text, part, &one.cuts);
            codes.table.cache.known = known;
            found?
        } else {
            None
        };
        Ok(found.unwrap_or_else(|| part.to_vec()))
    }

    /// Add the phrases of 快拼 to the list of 連打.
    fn with_quick(&mut self, host: &mut impl Host, list: Vec<Candidate>, keys: &[u16], code: &quick::Code) -> Result<Vec<Found>> {
        self.files.stop.check()?;
        let learned = self.files.learned(code.keys())?;
        let index = self.files.index.as_ref().unwrap();
        let mut phrases = index.phrases(&mut self.files.model.db, code.keys())?;
        phrases.retain(|word| !self.files.model.blocked(word));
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
        let list = self.backed(list, self.most)?;
        let mut found = Vec::with_capacity(list.len().min(self.most));
        for one in list {
            if one.kind != Kind::Quick {
                found.push(self.found(host, one, keys)?);
                continue;
            }
            // The index and the list of the learned phrases answer everything, so a long list needs no other query.
            let mut source = 0;
            let learned = uses.get(&one.text);
            for (has, bit) in [(table.contains_key(&one.text), TABLE), (known.contains(&one.text[..]), MODEL), (learned.is_some(), LEARNED)] {
                source |= if has { bit } else { 0 };
            }
            let flags = QUICK | if used(&one.text) || learned.is_some_and(|entry| entry.uses > 0) { USED } else { 0 };
            let code = keys[..one.keys].to_vec();
            found.push(Found { text: one.text, keys: one.keys, cuts: one.cuts, source, flags, code });
        }
        Ok(found)
    }

    /// The keys of the complete characters, and one full code of the character that the last keys begin. The table keeps its keys, so the
    /// part after the typed keys is what the user can still type.
    fn begun_code(&mut self, host: &mut impl Host, one: &Candidate, keys: &[u16]) -> Result<Word> {
        let (Some(&last), started) = (one.cuts.last(), one.cuts.len()) else { return Ok(keys[..one.keys].to_vec()) };
        let characters: Vec<_> = quick::characters(&one.text).take(started).collect();
        let Some(full) = characters.last().and_then(|character| self.search.begun_code(last, character)).map(<[u16]>::to_vec) else {
            let one = Candidate { text: characters.concat(), kind: one.kind, keys: one.keys, cuts: one.cuts.clone() };
            return self.code(host, &one, &keys[..one.keys]);
        };
        let front = one.keys - last;
        let before = Candidate { text: characters[..started - 1].concat(), kind: one.kind, keys: front, cuts: one.cuts[..started - 1].to_vec() };
        let mut code = if front > 0 { self.code(host, &before, &keys[..front])? } else { Word::new() };
        code.extend(full);
        Ok(code)
    }

    fn found(&mut self, host: &mut impl Host, one: Candidate, keys: &[u16]) -> Result<Found> {
        let row = self.files.row(&one.text)?;
        let (model, learned) = (row.base > -100.0, row.uses != 0 || row.order != 0);
        if matches!(one.kind, Kind::Predicted | Kind::Begun) {
            let source = if model { MODEL } else { 0 } | if learned { LEARNED } else { 0 };
            let source = if source == 0 { BUILT } else { source };
            let loose = one.kind == Kind::Begun && self.loose(&one.text)?;
            let flags = UNFINISHED | if row.uses > 0 { USED } else { 0 } | if loose { LOOSE } else { 0 };
            let code = self.begun_code(host, &one, keys)?;
            return Ok(Found { text: one.text, keys: one.keys, cuts: one.cuts, source, flags, code });
        }
        let part = self.code(host, &one, &keys[..one.keys])?;
        let code = if self.options.phonetic { codes::bare(&part) } else { part.clone() };
        let rows = self.cache.rows.get(&code).map_or(&[][..], |rows| rows);
        // Without tones, only the table gives an unfinished code.
        let begun = one.kind == Kind::Completed && !self.options.phonetic;
        let near = if begun { self.cache.near.get(keys).map(|near| &near.0) } else { None };
        let longer = near.into_iter().flatten().find(|(row, _)| row.word == one.text && row.code.len() > keys.len());
        let full = longer.map_or_else(|| part.clone(), |(row, _)| row.code.clone());
        let rows = rows.iter().chain(near.into_iter().flatten());
        let mut same = rows.filter(|(row, _)| row.word == one.text).peekable();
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
            Kind::Joined if self.loose(&one.text)? => LOOSE,
            // The apps write the typed keys for this flag. Signs alone must not replace a number.
            Kind::Joined if !model && !learned && !self.options.phonetic && digits(&keys[..one.keys]) && only_signs_join(&one.text) => LOOSE,
            _ => 0,
        };
        let flags = if used { USED } else { 0 } | kind;
        Ok(Found { text: one.text, keys: one.keys, cuts: one.cuts, source, flags, code: full })
    }

    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.search.size()
    }

    /// The memory of the search is for one input. The rows of the table stay for the next input.
    pub fn end_input(&mut self) {
        self.before = Word::new();
        self.search.next_input();
        self.plain = Search::new(if self.options.phonetic { PHONETIC_BONUS } else { 0.0 });
        self.files.end();
        self.cache.limit();
    }
}

mod known;
mod rows_only;
mod shares;
pub mod table;
#[cfg(test)]
mod tests;
