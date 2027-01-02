//! The learning of LIME: the phrases of the user in `ngram` of `lime.db`, and the exchange between the two files on iOS.
//! A row of `ngram` belongs to the user if it has a use or a mark. All other rows are the model. The functions here read
//! only rows of the user, and they never change or delete a `basescore`.
//! docs/DESIGN_LD_QP.md, section 5, has the rules.
//!
//! On iOS, the keyboard and the app have one learning file each. The keyboard saves each change two times in one
//! transaction: in `ngram`, and as an entry in `learn_waiting`. `transfer` brings the entries to the app one time each.
//! `take` merges a copy of the file of the app into the file of the keyboard. The new tables are only in these two files.
//!
//! Both files have the time of the last decision about each phrase in `phrase_time`. A waiting addition or removal has no
//! time of its own. Its time is in this table of the keyboard. If more entries wait for one phrase, only the last one counts.
use crate::common::{self, attach, count, exists, run, uri};
use crate::converter;
use crate::forget::{self, Markers, Move, Taken};
use crate::pairs;
use crate::phrases::{self, BLOCKED, State, blocked, clear_marks};
use crate::sqlite::{Connection, Result};
use crate::uses::{self, Switches};
use std::collections::HashMap;
use std::ffi::CString;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The number of rows in one transaction of `transfer` and `take`
pub const PART: usize = 500;
/// `apply` joins the entries if more than this number wait.
const LONGEST_LIST: i32 = 10_000;
/// The app keeps the last number of this many runs. For the runs that it forgets, it keeps only the time of the last one, see `Taken`.
const RUNS: i32 = 2_000;
/// The three limits. The random test uses small ones.
fn limits() -> (usize, i32, i32) {
    #[cfg(test)]
    if let Some(limits) = tests::small_limits() {
        return limits;
    }
    (PART, LONGEST_LIST, RUNS)
}

/// The code of SQLite for a file that another connection changes. A second call is safe.
const BUSY: i32 = 5;
/// The code of SQLite for a number or a text over the limit (SQLITE_TOOBIG)
const TOO_LARGE: i32 = 18;
/// The generation of the app in an entry of a keyboard that has no app yet
const NO_APP: i32 = -1;

const KEYBOARD_TABLES: [&str; 5] = [
    CORE,
    "CREATE TABLE IF NOT EXISTS main.learn_waiting(number INTEGER PRIMARY KEY, run TEXT NOT NULL, kind INTEGER NOT NULL,
    context TEXT NOT NULL, word TEXT NOT NULL, uses INTEGER NOT NULL, revision INTEGER NOT NULL, generation INTEGER NOT NULL)",
    "CREATE INDEX IF NOT EXISTS main.learn_waiting_word ON learn_waiting(word)",
    // The changes of the user that the app has already, with the revision of the app after them. An older copy does not know them.
    "CREATE TABLE IF NOT EXISTS main.learn_decided(word TEXT PRIMARY KEY, revision INTEGER NOT NULL)",
    // The same for the phrases with a smaller count after `uses::reject`. The larger count of an older copy is from before it.
    "CREATE TABLE IF NOT EXISTS main.learn_rejected(word TEXT PRIMARY KEY, revision INTEGER NOT NULL)",
];
const APP_TABLES: [&str; 4] = [
    CORE,
    "CREATE TABLE IF NOT EXISTS main.learn_taken(run TEXT PRIMARY KEY, number INTEGER NOT NULL, place INTEGER NOT NULL)",
    "CREATE TABLE IF NOT EXISTS main.learn_changed(word TEXT PRIMARY KEY, revision INTEGER NOT NULL)",
    // The keyboards that sent all of their rows, or the last row that they sent
    "CREATE TABLE IF NOT EXISTS main.learn_files(name TEXT PRIMARY KEY, context TEXT NOT NULL, word TEXT NOT NULL, complete INTEGER NOT NULL)",
];
const CORE: &str = "CREATE TABLE IF NOT EXISTS main.lime_core(key TEXT PRIMARY KEY, value TEXT)";

/// The keys in `lime_core`
const NAME: &str = "learning_name";
const COUNTER: &str = "learning_counter";
/// The generation and the revision of the app that the keyboard saw last
const APP: &str = "learning_app";
/// The name of the file of the app with this generation and this revision
const APP_NAME: &str = "learning_app_name";
/// The name of the file that the app lost. Its last copy can still be on the disk.
const LOST: &str = "learning_app_lost";
/// The app can have all entries up to this number.
const SENT: &str = "learning_sent";
/// The run and the number of the last entry that the app has
const DONE: &str = "learning_done";
/// A number for the last change of a pair decision that the app does not have. It is missing if the app has all of them.
const PAIRS: &str = "learning_pairs";
/// The time of the first decision about a pair in the keyboard that the app does not have. 0: each decision can be such a one.
const PAIRS_SINCE: &str = "learning_pairs_since";
/// The value of `PAIRS` at the first part of the decisions, and the last pair that the app has. No key: the next part is the first one.
const PAIRS_PLACE: [&str; 3] = ["learning_pairs_part", "learning_pairs_first", "learning_pairs_second"];
/// The state of this file: a number that each change of the learning in the app increases, and a random text, `<number>-<text>`. So two
/// copies with different learning are never equal for the keyboard, and it knows the older one.
const STATE: &str = "learning_state";
/// The last run that wrote an entry, see `file_run`. After a transfer, only its time stays.
const RUN_TIME: &str = "learning_run_time";
/// The number of entries after the last join
const JOINED: &str = "learning_joined";
/// The number of the last change of the user in the app, or of the last transfer with such a change
const REVISION: &str = "learning_revision";
/// The last time that the user emptied the list of the pairs, see `Cleared`. The app writes it, and the keyboard keeps the one that
/// it followed.
const CLEARED: &str = "learning_pairs_cleared";
/// The copy that the last complete `take` used
const TAKEN: &str = "learning_taken";
/// The generation and the number of the state in this copy, and the name of its file, see `LastCopy`
const TAKEN_STATE: &str = "learning_taken_state";
/// The present `take`: the copy, the mode, and the part. The place has its own keys.
const TAKING: [&str; 3] = ["learning_taking", "learning_taking_context", "learning_taking_word"];

/// The tests stop the work at each of these places.
fn step(_name: &str) -> Result<()> {
    #[cfg(test)]
    tests::step(_name)?;
    Ok(())
}

/// The side of a file on iOS. Android has one file and needs no entries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    One,
    Keyboard,
    App,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Use = 1,
    Add,
    Remove,
    /// The user did not want this phrase, see `uses::reject`.
    Reject,
}

impl Kind {
    fn of(number: i32) -> Option<Self> {
        [Self::Use, Self::Add, Self::Remove, Self::Reject].into_iter().find(|kind| *kind as i32 == number)
    }
}

struct Entry {
    number: i32,
    run: Vec<u16>,
    /// None is a kind of a later version.
    kind: Option<Kind>,
    context: Vec<u16>,
    word: Vec<u16>,
    uses: i32,
    revision: i32,
    generation: i32,
    /// The time of the last decision about this phrase in the keyboard. 0: unknown, or a use.
    time: i32,
    /// No later addition or removal of this phrase waits, so the time belongs to this entry.
    last: bool,
}

/// A row of `ngram` without its base score
struct Row {
    context: Vec<u16>,
    word: Vec<u16>,
    uses: i32,
    /// 0 is no mark and no import order.
    order: i32,
    /// The time of the mark. 0: unknown, or no mark.
    time: i32,
}

fn wide(text: impl ToString) -> Vec<u16> {
    text.to_string().encode_utf16().collect()
}

/// A random name. `RandomState` gets its keys from the system.
fn random() -> String {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    hasher.write_u32(std::process::id());
    format!("{:016x}", hasher.finish())
}

/// The number of this process. A restored phone has old entries of an old run, so a new entry never looks like an old one.
fn this_run() -> String {
    #[cfg(test)]
    if let Some(run) = tests::pretended_run() {
        return run;
    }
    static RUN: OnceLock<String> = OnceLock::new();
    RUN.get_or_init(random).clone()
}

/// Open a live file. A write of another connection gives the error "busy" soon. A deleted text leaves nothing in the file.
fn open(path: &str) -> Result<Connection> {
    let mut db = Connection::open(path, false)?;
    common::erase_deleted(&mut db)?;
    db.execute(c"PRAGMA busy_timeout=100", &[])?;
    db.execute(c"PRAGMA temp_store=MEMORY", &[])?;
    Ok(db)
}

fn prepare(db: &Connection, tables: &[&str]) -> Result<()> {
    tables.iter().try_for_each(|sql| run(db, sql))
}

fn get(db: &mut Connection, key: &str) -> Result<Option<Vec<u16>>> {
    let mut stmt = db.query(c"SELECT value FROM main.lime_core WHERE key=?", &[&wide(key)])?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

fn get_number(db: &mut Connection, key: &str) -> Result<i32> {
    let mut stmt = db.query(c"SELECT CAST(value AS INTEGER) FROM main.lime_core WHERE key=?", &[&wide(key)])?;
    Ok(if stmt.next()? { stmt.int(0) } else { 0 })
}

fn set(db: &mut Connection, key: &str, value: &[u16]) -> Result<()> {
    db.query(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES(?,?)", &[&wide(key), value])?.finish()
}

fn unset(db: &mut Connection, key: &str) -> Result<()> {
    db.query(c"DELETE FROM main.lime_core WHERE key=?", &[&wide(key)])?.finish()
}

/// The name of this file. A new file has none, and a restored copy loses it.
fn name(db: &mut Connection) -> Result<Vec<u16>> {
    if let Some(name) = get(db, NAME)? {
        return Ok(name);
    }
    let name = wide(random());
    set(db, NAME, &name)?;
    Ok(name)
}

/// The run of a new entry: this process, this file, and the time of its first entry, for example `<process><file>-<time>`. A new file
/// starts its numbers at 1 again, also in the same process. A later run of the same file has a later time, also if the clock goes back.
///
/// The app forgets old runs. So a run ends when another process writes an entry, and also at a transfer. A process that lives long then
/// begins a new one, and the app does not take a new use for an old one.
fn file_run(db: &mut Connection) -> Result<Vec<u16>> {
    let start = [wide(this_run()), name(db)?, wide("-")].concat();
    let last = get(db, RUN_TIME)?.unwrap_or_default();
    if last.starts_with(&start) {
        return Ok(last);
    }
    let time = common::seconds().max(time_of_run(&last).saturating_add(1)).min(common::LAST_TIME);
    let run = [start, wide(time)].concat();
    set(db, RUN_TIME, &run)?;
    Ok(run)
}

/// The time at the end of a run. 0: no run
fn time_of_run(run: &[u16]) -> i32 {
    String::from_utf16_lossy(run).rsplit('-').next().and_then(|time| time.parse().ok()).unwrap_or(0)
}

/// The next entry begins a new run.
fn end_run(db: &mut Connection) -> Result<()> {
    let last = get(db, RUN_TIME)?.unwrap_or_default();
    set(db, RUN_TIME, &wide(time_of_run(&last)))
}

/// The learning of this file changed. A file without `lime_core` had no exchange and no conversion yet, and it needs no state.
pub fn changed(db: &mut Connection) -> Result<()> {
    if !exists(db, "main", "lime_core")? {
        return Ok(());
    }
    crate::sync_state::changed(db)?;
    merged(db)
}

/// A merge ran, and it can have changed no learned data. The exchange on iOS needs a new state, and the sync needs none.
pub fn merged(db: &mut Connection) -> Result<()> {
    if !exists(db, "main", "lime_core")? {
        return Ok(());
    }
    let last = number_of_state(get(db, STATE)?);
    set(db, STATE, &wide(format!("{}-{}", last.saturating_add(1), random())))
}

/// The number of a state. A file without a state, or with one of a version before 0.8.7, has 0.
fn number_of_state(state: Option<Vec<u16>>) -> i32 {
    let state = String::from_utf16_lossy(&state.unwrap_or_default());
    state.split_once('-').and_then(|(number, _)| number.parse().ok()).unwrap_or(0)
}

/// The last copy that the keyboard took completely. A file of the app without a name has no exchange yet.
struct LastCopy {
    generation: i32,
    number: i32,
    name: Vec<u16>,
}

impl LastCopy {
    fn parse(text: &[u16]) -> Option<Self> {
        let text = String::from_utf16_lossy(text);
        let mut parts = text.splitn(3, ' ');
        Some(Self { generation: parts.next()?.parse().ok()?, number: parts.next()?.parse().ok()?, name: wide(parts.next()?) })
    }

    fn read(db: &mut Connection) -> Result<Option<Self>> {
        Ok(get(db, TAKEN_STATE)?.and_then(|text| Self::parse(&text)))
    }

    fn write(&self, db: &mut Connection) -> Result<()> {
        set(db, TAKEN_STATE, &[&wide(format!("{} {} ", self.generation, self.number))[..], &self.name].concat())
    }

    /// `other` is from an earlier moment of the same file. A file gets its name one time, so a copy without a name is from before that.
    fn is_after(&self, other: &Self) -> bool {
        self.generation == other.generation && (other.name.is_empty() || other.name == self.name) && other.number < self.number
    }
}

/// A generation that no file had. An error is better than a second state with the same number.
fn after(generation: i32) -> Result<i32> {
    generation.checked_add(1).ok_or(TOO_LARGE)
}

/// The generation and the revision of the app
fn seen(db: &mut Connection) -> Result<(i32, i32)> {
    let text = get(db, APP)?.map_or(String::new(), |text| String::from_utf16_lossy(&text));
    let mut numbers = text.split(' ').map(|number| number.parse().ok());
    Ok(match (numbers.next().flatten(), numbers.next().flatten()) {
        (Some(generation), Some(revision)) => (generation, revision),
        _ => (NO_APP, 0),
    })
}

fn new_generation(db: &mut Connection, value: i32) -> Result<()> {
    db.execute(c"INSERT OR REPLACE INTO main.metadata(key,value) VALUES('generation',?)", &[&wide(value)])
}

fn mark(db: &mut Connection, context: &[u16], word: &[u16], order: i32) -> Result<()> {
    db.query(
        c"INSERT INTO main.ngram(context,word,customorder) VALUES(?,?,CAST(? AS INTEGER))
        ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder",
        &[context, word, &wide(order)],
    )?
    .finish()
}

/// The change of the user in the file: an added phrase is not blocked, and a removed phrase has no other mark. The caller
/// writes the time.
fn set_mark(db: &mut Connection, kind: Kind, context: &[u16], word: &[u16]) -> Result<()> {
    if kind == Kind::Add {
        phrases::mark(db, context, word)?;
    } else {
        clear_marks(db, word, 0)?;
        mark(db, context, word, BLOCKED)?;
    }
    Ok(())
}

/// The present decision about this phrase: Some(true) is a removal, and Some(false) is an addition.
fn decision(db: &mut Connection, word: &[u16]) -> Result<Option<bool>> {
    let mut stmt = db.query(
        c"SELECT count(*),max(customorder=-2) FROM main.ngram WHERE customorder IS NOT NULL AND substr(context,1,1)='@' AND word=?",
        &[word],
    )?;
    stmt.next()?;
    Ok((stmt.int(0) != 0).then(|| stmt.int(1) != 0))
}

/// The file has the other decision about this phrase, and it is newer than the one with this time. With equal times, the removal
/// wins. A merge of a backup changes no revision, so only the times show it.
fn has_newer(db: &mut Connection, word: &[u16], block: bool, time: i32) -> Result<bool> {
    let there = phrases::time(db, "main", word)?;
    Ok(time > 0 && (there > time || there == time && !block) && decision(db, word)?.is_some_and(|there| there != block))
}

/// Keep the larger time.
fn raise_time(db: &mut Connection, word: &[u16], time: i32) -> Result<()> {
    if time > phrases::time(db, "main", word)? { phrases::set_time(db, word, time) } else { Ok(()) }
}

/// Keep a change for the file of the app. The number and the entry are in one transaction, so two processes never use
/// the same number.
fn wait(db: &mut Connection, kind: Kind, context: &[u16], word: &[u16], uses: i32) -> Result<()> {
    let number = wide(get_number(db, COUNTER)? + 1);
    let (generation, revision) = seen(db)?;
    let this = file_run(db)?;
    db.query(
        c"INSERT INTO main.learn_waiting(number,run,kind,context,word,uses,revision,generation)
        VALUES(CAST(? AS INTEGER),?,CAST(? AS INTEGER),?,?,CAST(? AS INTEGER),CAST(? AS INTEGER),CAST(? AS INTEGER))",
        &[&number, &this, &wide(kind as i32), context, word, &wide(uses), &wide(revision), &wide(generation)],
    )?
    .finish()?;
    set(db, COUNTER, &number)
}

/// One use of a phrase, of a pair, or of a character in the list of a code. `uses::count` has the rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Use {
    /// The first text of a pair, or `uses::order` for a character. It is empty for a phrase. A pair has the form of `pairs::row`.
    pub context: Vec<u16>,
    pub word: Vec<u16>,
    /// The generation of the learning file at this time
    pub generation: i32,
    /// The host found the phrase in its table or in the model. If not, the switch of the phrases decides.
    pub known: bool,
    /// `context` is the picked place, and the word counts in the lists of all its codes. See `uses::count_word`.
    pub all_codes: bool,
    /// The first result that the user did not want. See `uses::reject`.
    pub rejected: Option<Vec<u16>>,
    /// The results that the user picked one after the other for `word`. Each one counts alone if `word` does not count.
    pub parts: Vec<Use>,
}

/// Write the uses in one transaction. Return false if all of them are from before a restore or a reset.
pub fn apply(path: &str, uses: &[Use], waiting: bool, switches: Switches) -> Result<bool> {
    let mut db = open(path)?;
    let mut present = false;
    db.write(|db| {
        if waiting {
            prepare(db, &KEYBOARD_TABLES)?;
        }
        let generation = common::generation(db)?;
        for one in uses.iter().filter(|one| one.generation == generation) {
            present = true;
            if one.all_codes {
                for (context, more) in uses::count_word(db, &one.context, &one.word, switches)? {
                    if waiting {
                        wait(db, Kind::Use, &context, &one.word, more)?;
                    }
                }
                continue;
            }
            let count = |db: &mut Connection, one: &Use| -> Result<bool> {
                let counted = uses::count(db, &one.context, &one.word, one.known, switches)?;
                if waiting && counted {
                    wait(db, Kind::Use, &one.context, &one.word, 1)?;
                }
                Ok(counted)
            };
            let counted = count(db, one)?;
            if !counted {
                for part in &one.parts {
                    count(db, part)?;
                }
            }
            if let Some(rejected) = one.rejected.as_ref().filter(|_| counted && one.context.is_empty()) {
                uses::reject(db, rejected)?;
                if waiting {
                    wait(db, Kind::Reject, &[], rejected, 0)?;
                }
            }
        }
        if waiting {
            join(db)?;
        } else if present {
            changed(db)?;
        }
        step("apply")
    })?;
    step("applied")?;
    Ok(present || uses.is_empty())
}

/// If too many entries wait, join the uses of each phrase. Uses before an addition or a removal of the same phrase stay
/// separate from the uses after it. All entries get new numbers of this run in the same order. The entries that the app can
/// have already keep their numbers.
fn join(db: &mut Connection) -> Result<()> {
    let waiting = count(db, "SELECT count(*) FROM main.learn_waiting")?;
    // With many different phrases, the list stays long. Do not join it again for each word.
    if waiting <= limits().1.max(get_number(db, JOINED)?.saturating_mul(2)) {
        return Ok(());
    }
    let sent = get_number(db, SENT)?;
    run(db, "DROP TABLE IF EXISTS temp.joined")?;
    run(
        db,
        &format!(
            "CREATE TEMP TABLE joined AS SELECT kind,context,word,min(sum(uses),1000000) AS uses,revision,generation,max(number) AS place
            FROM (SELECT *,CASE kind WHEN 1 THEN coalesce(max(CASE WHEN kind<>1 THEN number END) OVER (PARTITION BY word ORDER BY number),0)
                ELSE -number END AS part FROM main.learn_waiting WHERE number>{sent})
            GROUP BY context,word,generation,part,CASE WHEN context='' THEN 0 ELSE revision END"
        ),
    )?;
    run(db, &format!("DELETE FROM main.learn_waiting WHERE number>{sent}"))?;
    let counter = get_number(db, COUNTER)?;
    let this = file_run(db)?;
    db.execute(
        c"INSERT INTO main.learn_waiting(number,run,kind,context,word,uses,revision,generation)
        SELECT CAST(?1 AS INTEGER)+row_number() OVER (ORDER BY place),?2,kind,context,word,uses,revision,generation FROM temp.joined",
        &[&wide(counter), &this],
    )?;
    let joined = count(db, "SELECT count(*) FROM temp.joined")?;
    set(db, COUNTER, &wide(counter + joined))?;
    set(db, JOINED, &wide(count(db, "SELECT count(*) FROM main.learn_waiting")?))?;
    run(db, "DROP TABLE temp.joined")
}

/// A change of the user for one phrase with its keys. Return the state before the change.
pub struct Change<'a> {
    pub context: &'a [u16],
    pub word: &'a [u16],
    pub block: bool,
    pub count_use: bool,
    pub side: Side,
    pub generation: i32,
}

impl Change<'_> {
    pub fn write(&self, db: &mut Connection) -> Result<State> {
        let mut before = State::None;
        db.write(|db| {
            common::current(db, self.generation)?;
            before = phrases::state(db, self.context, self.word)?;
            let kind = if self.block { Kind::Remove } else { Kind::Add };
            set_mark(db, kind, self.context, self.word)?;
            phrases::keep_time(db, self.word)?;
            let used = self.count_use && before != State::Added;
            if used {
                uses::add(db, &[], self.word, 1)?;
            }
            match self.side {
                Side::One => {}
                Side::Keyboard => {
                    prepare(db, &KEYBOARD_TABLES)?;
                    wait(db, kind, self.context, self.word, 0)?;
                    if used {
                        wait(db, Kind::Use, &[], self.word, 1)?;
                    }
                    join(db)?;
                }
                Side::App => {
                    prepare(db, &APP_TABLES)?;
                    name(db)?;
                    let revision = wide(get_number(db, REVISION)? + 1);
                    set(db, REVISION, &revision)?;
                    db.query(
                        c"INSERT OR REPLACE INTO main.learn_changed(word,revision) VALUES(?,CAST(? AS INTEGER))",
                        &[self.word, &revision],
                    )?
                    .finish()?;
                }
            }
            if self.side != Side::Keyboard {
                changed(db)?;
            }
            step("change")
        })?;
        Ok(before)
    }
}

/// The user emptied the list of the pairs in the app: the revision of the app after it, the time, and the name of the file. A use of
/// a pair that the keyboard learned with an earlier revision does not count any more.
#[derive(Clone, PartialEq)]
struct Cleared {
    revision: i32,
    time: i32,
    name: Vec<u16>,
}

impl Cleared {
    fn parse(text: Option<Vec<u16>>) -> Option<Self> {
        let text = String::from_utf16_lossy(&text?);
        let mut parts = text.splitn(3, ' ');
        Some(Self { revision: parts.next()?.parse().ok()?, time: parts.next()?.parse().ok()?, name: wide(parts.next()?) })
    }

    fn read(db: &mut Connection) -> Result<Option<Self>> {
        Ok(if exists(db, "main", "lime_core")? { Self::parse(get(db, CLEARED)?) } else { None })
    }

    fn write(&self, db: &mut Connection) -> Result<()> {
        set(db, CLEARED, &[&wide(format!("{} {} ", self.revision, self.time))[..], &self.name].concat())
    }

    /// The keyboard follows the app. Only the uses after it stay, and they still wait. `app` has the moves after it. The caller owns the
    /// transaction.
    fn follow(&self, db: &mut Connection, app: &Markers, same_app: bool) -> Result<()> {
        pairs::clear(db, self.time)?;
        // The copy can be from before a move that a transfer brought already.
        forget::drop_pairs(db, app, if same_app { self.time } else { i32::MAX })?;
        converter::forget_pairs(db)?;
        let mut stmt = db.query(c"SELECT number,context,word,uses,revision FROM main.learn_waiting WHERE kind=1 AND context<>''", &[])?;
        let mut waiting = Vec::new();
        while stmt.next()? {
            waiting.push((stmt.int(0), stmt.text(1)?, stmt.text(2)?, stmt.int(3), stmt.int(4)));
        }
        drop(stmt);
        // The place of a transfer that is not complete can have the texts of a pair.
        drop_place(db)?;
        for (number, context, word, uses, revision) in waiting.iter().filter(|one| pairs::is_context(&one.1)) {
            if *revision < self.revision {
                db.execute(c"DELETE FROM main.learn_waiting WHERE number=CAST(? AS INTEGER)", &[&wide(number)])?;
            } else if !is_removed(db, context, word)? {
                uses::add(db, context, word, *uses)?;
            }
        }
        self.write(db)
    }
}

/// The time of the last empty list. Each later move or decision has a later time.
pub fn cleared_time(db: &mut Connection) -> Result<i32> {
    Ok(Cleared::read(db)?.map_or(0, |last| last.time))
}

/// Empty the list of the pairs of the user. LIME can learn each pair again. Only a pair that the user deleted stays away.
pub fn clear_pairs(path: &str, side: Side, generation: i32) -> Result<()> {
    let mut db = open(path)?;
    db.write(|db| {
        // As in `forget_table`
        if !exists(db, "main", "ngram")? {
            return Err(1);
        }
        common::current(db, generation)?;
        // Later than each decision and each move until now, also if the clock went back
        let last = pairs::last_time(db)?.max(forget::last_move(db)?).max(cleared_time(db)?);
        let time = common::clock().max(last.saturating_add(1)).min(common::LAST_TIME);
        pairs::clear(db, common::LAST_TIME)?;
        forget::drop_pairs(db, &Markers::default(), i32::MAX)?;
        converter::forget_pairs(db)?;
        if side == Side::App {
            prepare(db, &APP_TABLES)?;
            let (name, revision) = (name(db)?, get_number(db, REVISION)? + 1);
            set(db, REVISION, &wide(revision))?;
            // The place of a transfer that is not complete can have the texts of a pair. The next transfer sends these rows again.
            run(db, "DELETE FROM main.learn_files WHERE complete=0")?;
            Cleared { revision, time, name }.write(db)?;
        }
        changed(db)?;
        step("clear pairs")
    })
}

/// The user deleted the pair in this row of `ngram`.
fn is_removed(db: &mut Connection, context: &[u16], word: &[u16]) -> Result<bool> {
    pairs::of_row(context, word).map_or(Ok(false), |(first, second)| pairs::is_removed(db, first, second))
}

/// The app needs the decisions about the pairs from this time on.
fn pairs_wait(db: &mut Connection, since: i32) -> Result<()> {
    let since = since.min(unsent_since(db)?);
    set(db, PAIRS_SINCE, &wide(since))?;
    let next = get_number(db, PAIRS)?.wrapping_add(1).max(1);
    set(db, PAIRS, &wide(next))?;
    drop_place(db)
}

/// The next transfer sends the decisions about the pairs from the first one.
fn drop_place(db: &mut Connection) -> Result<()> {
    PAIRS_PLACE.iter().try_for_each(|key| unset(db, key))
}

/// Each decision in the keyboard from before this time is also in the app, or the app had it and removed it with an empty list.
fn unsent_since(db: &mut Connection) -> Result<i32> {
    if get(db, PAIRS)?.is_none() { Ok(i32::MAX) } else { get_number(db, PAIRS_SINCE) }
}

/// A decision of the user about a pair in the next words. `added`: write it also for a pair without a row.
pub struct PairChange<'a> {
    pub first: &'a [u16],
    pub second: &'a [u16],
    pub removed: bool,
    pub added: bool,
    pub side: Side,
    pub generation: i32,
}

impl PairChange<'_> {
    pub fn write(&self, path: &str) -> Result<()> {
        let mut db = open(path)?;
        db.write(|db| {
            common::current(db, self.generation)?;
            let now = common::clock();
            let changed = pairs::decide(db, self.first, self.second, self.removed, self.removed || self.added)?;
            if changed && self.side == Side::Keyboard {
                prepare(db, &KEYBOARD_TABLES)?;
                pairs_wait(db, now)?;
            } else if changed {
                self::changed(db)?;
            }
            step("pair")
        })
    }
}

/// Bring one part of the decisions about the pairs to the app. Each row has its own time, so a repeated call changes nothing, and no
/// revision is necessary. `lime_learn_take` brings the decisions of the app back. Return the number of the sent decisions, and true if
/// more wait.
fn send_pairs(keyboard: &mut Connection, app: &mut Connection, generation: i32) -> Result<(usize, bool)> {
    keyboard.execute(c"BEGIN", &[])?;
    let read = (|| -> Result<_> {
        let Some(number) = get(keyboard, PAIRS)? else { return Ok(None) };
        let mut place = [Vec::new(), Vec::new()];
        if get(keyboard, PAIRS_PLACE[0])?.as_ref() == Some(&number) {
            for (text, key) in place.iter_mut().zip(&PAIRS_PLACE[1..]) {
                *text = get(keyboard, key)?.unwrap_or_default();
            }
        }
        // The app has each decision from before this time already.
        let since = unsent_since(keyboard)?;
        let list = pairs::part(keyboard, since, &place, limits().0)?;
        Ok(Some((number, list, Cleared::read(keyboard)?)))
    })();
    keyboard.execute(c"ROLLBACK", &[])?;
    let Some((number, (part, full), followed)) = read? else { return Ok((0, false)) };
    if !part.is_empty() {
        app.write(|db| {
            common::current(db, generation)?;
            match Cleared::read(db)?.filter(|last| Some(last) != followed.as_ref()) {
                // The keyboard does not know yet that the user emptied the list, so it still has added pairs from before. It can also
                // have a deletion that the user took back before that.
                Some(last) => {
                    let part: Vec<_> = part.iter().filter(|one| one.removed || one.time > last.time).cloned().collect();
                    pairs::take(db, &part)?
                }
                None => pairs::take(db, &part)?,
            };
            changed(db)?;
            step("pairs")
        })?;
        step("pairs sent")?;
    }
    let mut left = false;
    keyboard.write(|db| {
        // After a decision during this work, the next call starts again.
        if get(db, PAIRS)?.as_ref() == Some(&number) {
            drop_place(db)?;
            if let Some(last) = part.last().filter(|_| full) {
                for (key, value) in PAIRS_PLACE.iter().zip([&number, &last.first, &last.second]) {
                    set(db, key, value)?;
                }
            } else {
                unset(db, PAIRS)?;
                unset(db, PAIRS_SINCE)?;
            }
        }
        left = get(db, PAIRS)?.is_some();
        step("pairs done")
    })?;
    Ok((part.len(), left))
}

/// The first waiting entries in the order of their numbers
fn entries(db: &mut Connection) -> Result<Vec<Entry>> {
    let mut stmt = db.query(
        c"SELECT number,run,kind,context,word,uses,revision,generation FROM main.learn_waiting ORDER BY number LIMIT CAST(? AS INTEGER)",
        &[&wide(limits().0)],
    )?;
    let (mut result, mut size) = (Vec::new(), 0);
    // The other entries wait for the next part.
    while size < pairs::PART && stmt.next()? {
        let entry = Entry {
            number: stmt.int(0),
            run: stmt.text(1)?,
            kind: Kind::of(stmt.int(2)),
            context: stmt.text(3)?,
            word: stmt.text(4)?,
            uses: stmt.int(5),
            revision: stmt.int(6),
            generation: stmt.int(7),
            time: 0,
            last: false,
        };
        size += entry.context.len() + entry.word.len();
        result.push(entry);
    }
    drop(stmt);
    for entry in result.iter_mut().filter(|entry| matches!(entry.kind, Some(Kind::Add | Kind::Remove))) {
        entry.last = !db.query(
            c"SELECT 1 FROM main.learn_waiting WHERE word=? AND kind IN (2,3) AND number>CAST(? AS INTEGER)",
            &[&entry.word, &wide(entry.number)],
        )?
        .next()?;
        // The file has only the time of the last decision. An earlier one must not have the same time, because a removal would
        // then win against a later addition.
        entry.time = (phrases::time(db, "main", &entry.word)? - i32::from(!entry.last)).max(0);
    }
    Ok(result)
}

/// The rows of the user after this place in the order of their keys, and true if more can follow. A row of the model without a use or a mark stays
/// out.
fn rows(db: &mut Connection, schema: &str, after: &[Vec<u16>; 2]) -> Result<(Vec<Row>, bool)> {
    let sql = match schema {
        "main" => c"SELECT context,word,userscore,coalesce(customorder,0) FROM main.ngram WHERE (context,word)>(?,?)
            AND (userscore<>0 OR customorder IS NOT NULL) ORDER BY context,word LIMIT CAST(? AS INTEGER)",
        _ => c"SELECT context,word,userscore,coalesce(customorder,0) FROM app.ngram WHERE (context,word)>(?,?)
            AND (userscore<>0 OR customorder IS NOT NULL) ORDER BY context,word LIMIT CAST(? AS INTEGER)",
    };
    let mut stmt = db.query(sql, &[&after[0], &after[1], &wide(limits().0)])?;
    let (mut result, mut size) = (Vec::new(), 0);
    while size < pairs::PART && stmt.next()? {
        let row = Row { context: stmt.text(0)?, word: stmt.text(1)?, uses: stmt.int(2), order: stmt.int(3), time: 0 };
        size += row.context.len() + row.word.len();
        result.push(row);
    }
    drop(stmt);
    let more = result.len() == limits().0 || size >= pairs::PART;
    for row in result.iter_mut().filter(|row| is_mark(row)) {
        row.time = phrases::time(db, schema, &row.word)?;
    }
    Ok((result, more))
}

/// The user changed this word in the app.
fn has_change(db: &mut Connection, word: &[u16]) -> Result<bool> {
    db.query(c"SELECT 1 FROM main.learn_changed WHERE word=?", &[word])?.next()
}

fn is_mark(row: &Row) -> bool {
    row.order != 0 && row.context.first() == Some(&u16::from(b'@'))
}

/// Give the row at least this number of uses.
fn raise(db: &mut Connection, row: &Row, uses: i32) -> Result<()> {
    if uses <= 0 {
        return Ok(());
    }
    db.query(
        c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,CAST(? AS INTEGER))
        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore WHERE excluded.userscore>userscore",
        &[&row.context, &row.word, &wide(uses)],
    )?
    .finish()
}

/// The keyboard belongs to an app now. Its entries without an app belong to it too.
fn link(db: &mut Connection, generation: i32) -> Result<()> {
    set(db, APP, &wide(format!("{generation} 0")))?;
    pairs_wait(db, 0)?;
    db.execute(c"UPDATE main.learn_waiting SET generation=CAST(? AS INTEGER) WHERE generation=-1", &[&wide(generation)])
}

/// The name of a file of the app. A file without a change and without an entry has none.
fn app_name(app: &mut Connection) -> Result<Option<Vec<u16>>> {
    if exists(app, "main", "lime_core")? { get(app, NAME) } else { Ok(None) }
}

/// The app has a new file: its generation is smaller, or it has another name. A restore and a reset always give a larger
/// generation. The keyboard keeps its learning and its waiting uses, and the new file gets all of them. The revisions of the
/// lost file say nothing about the new one. The rows have the last state of each phrase, and a change in the new file is newer.
/// A waiting addition or removal goes: a later change in the lost file can have replaced it already. A rejection stays, because the uses
/// from before it wait too.
fn new_app(db: &mut Connection, old: i32, generation: i32) -> Result<()> {
    set(db, APP, &wide(format!("{generation} 0")))?;
    unset(db, DONE)?;
    if let Some(name) = get(db, APP_NAME)? {
        set(db, LOST, &name)?;
    }
    unset(db, APP_NAME)?;
    unset(db, TAKEN_STATE)?;
    pairs_wait(db, 0)?;
    // This file can know the keyboard already, for example an older file of a restored phone. With a new name, it gets all rows.
    unset(db, NAME)?;
    run(db, "DELETE FROM main.learn_decided")?;
    run(db, "DELETE FROM main.learn_rejected")?;
    run(db, "DELETE FROM main.learn_waiting WHERE kind NOT IN (1,4)")?;
    db.execute(
        c"UPDATE main.learn_waiting SET generation=CAST(?1 AS INTEGER),revision=0 WHERE generation=CAST(?2 AS INTEGER)",
        &[&wide(generation), &wide(old)],
    )
}

/// The app had the entry `DONE` and lost it, for example because a restored phone has an older file of the app. The app then
/// gets all rows again. The larger number of uses counts, so nothing counts two times.
fn send_again(keyboard: &mut Connection, app: &mut Connection, name: &[u16]) -> Result<()> {
    let Some(done) = get(keyboard, DONE)?.map(|text| String::from_utf16_lossy(&text)) else { return Ok(()) };
    let Some((last_run, number)) = done.split_once(' ').and_then(|(run, number)| Some((run, number.parse::<i32>().ok()?))) else { return Ok(()) };
    if taken(app, &wide(last_run))? >= number {
        return Ok(());
    }
    // The app comes first. After a stop, this work runs again.
    if exists(app, "main", "learn_files")? {
        app.write(|db| {
            db.query(c"DELETE FROM main.learn_files WHERE name=?", &[name])?.finish()?;
            step("forget")
        })?;
        step("forgotten")?;
    }
    keyboard.write(|db| {
        unset(db, DONE)?;
        pairs_wait(db, 0)?;
        run(db, "DELETE FROM main.learn_decided")?;
        run(db, "DELETE FROM main.learn_rejected")?;
        step("again")
    })
}

/// The same for all runs. `schema` is the file of the app.
fn all_taken(db: &Connection, schema: &str) -> Result<Taken> {
    let mut found = Taken::default();
    if exists(db, schema, "learn_taken")? {
        let sql = CString::new(format!("SELECT run,number FROM {schema}.learn_taken")).map_err(|_| 1)?;
        let mut stmt = db.once(&sql)?;
        while stmt.next()? {
            found.insert(stmt.text(0)?, stmt.int(1));
        }
    }
    Ok(found)
}

/// The number of the last entry of this run that the app has
fn taken(app: &mut Connection, run: &[u16]) -> Result<i32> {
    if !exists(app, "main", "learn_taken")? {
        return Ok(0);
    }
    let mut find = |run: &[u16]| -> Result<Option<i32>> {
        let mut stmt = app.query(c"SELECT number FROM main.learn_taken WHERE run=?", &[run])?;
        Ok(if stmt.next()? { Some(stmt.int(0)) } else { None })
    };
    let mut known = Taken::default();
    for key in [Some(run.to_vec()), forget::file_of(run).map(|(file, _)| file)].into_iter().flatten() {
        if let Some(number) = find(&key)? {
            known.insert(key, number);
        }
    }
    Ok(known.number(run))
}

/// Bring one part of the learning of the keyboard to the app. Return true if more is left. The caller makes sure that no
/// other transfer runs. The order of the commits makes each stop safe:
/// 1. The keyboard marks the entries that it sends, so that no join gives them new numbers.
/// 2. The app adds the entries that it does not have, and saves their numbers.
/// 3. The keyboard removes the entries.
pub fn transfer(keyboard: &str, app: &str) -> Result<bool> {
    let (mut keyboard, mut app) = (open(keyboard)?, open(app)?);
    let generation = common::generation(&mut app)?;
    let there = app_name(&mut app)?;
    let (last, state) = if exists(&app, "main", "lime_core")? { (get_number(&mut app, REVISION)?, get(&mut app, STATE)?) } else { (0, None) };
    let present = LastCopy { generation, number: number_of_state(state), name: there.clone().unwrap_or_default() };
    let cleared = Cleared::read(&mut app)?;
    let theirs = forget::markers(&app, "main")?;
    let there_taken = all_taken(&app, "main")?;
    // A move of a pair comes with its two decisions. Otherwise the keyboard still counts the old pair, and the app does not.
    let mut moved = Vec::new();
    for (first, second) in forget::newer_pairs(&theirs, &forget::markers(&keyboard, "main")?) {
        let Some((first, second)) = pairs::of_row(&first, &second) else { continue };
        let found = pairs::find_state(&mut app, first, second)?;
        moved.extend(found.map(|(removed, restored, time)| pairs::Decision { first: first.into(), second: second.into(), removed, restored, time }));
    }
    let mut own = theirs.clone();
    let (mut name, mut old, mut waits) = (Vec::new(), NO_APP, false);
    keyboard.write(|db| {
        prepare(db, &KEYBOARD_TABLES)?;
        // The lost file is back, so its copies count again.
        if there.is_some() && get(db, LOST)? == there {
            unset(db, LOST)?;
        }
        let revision;
        (old, revision) = seen(db)?;
        let known = get(db, APP_NAME)?;
        if old > generation || old == generation && known.is_some() && known != there {
            new_app(db, old, generation)?;
            old = generation;
        } else if old == generation && revision > last {
            // The same file, but an older state of it, for example on a restored phone
            set(db, APP, &wide(format!("{generation} {last}")))?;
            db.execute(c"UPDATE main.learn_waiting SET revision=min(revision,CAST(? AS INTEGER))", &[&wide(last)])?;
            // This state does not know a later empty list of the pairs. Its pairs count again, and it gets the pairs of the keyboard.
            match &cleared {
                Some(cleared) => cleared.write(db)?,
                None => unset(db, CLEARED)?,
            }
        }
        // The app has an older state of its file again, so the next copy counts, although it is older than the last one.
        if LastCopy::read(db)?.is_some_and(|last| last.is_after(&present)) {
            unset(db, TAKEN_STATE)?;
        }
        name = self::name(db)?;
        // The keyboard follows a restore or a reset, and it still has rows from before. `take` must finish first.
        waits = get(db, TAKING[0])?.is_some_and(|text| String::from_utf16_lossy(&text).contains(" reset "));
        // A restore or a reset of the app came first. The entries are from before it. `take` then brings the new state.
        if old != NO_APP && old != generation {
            db.execute(c"DELETE FROM main.learn_waiting WHERE generation<>CAST(? AS INTEGER)", &[&wide(generation)])?;
            unset(db, SENT)?;
        } else {
            forget::follow(db, &theirs, &there_taken)?;
            pairs::take(db, &moved)?;
            own = forget::markers(db, "main")?;
            // The keyboard follows an empty list of the pairs only with `take`. Until then, the app must not get the old moves again.
            if cleared.is_some() && Cleared::read(db)? != cleared {
                own = std::mem::take(&mut own).without_old_pairs(&theirs);
            }
        }
        step("name")
    })?;
    step("named")?;
    if waits || old != NO_APP && old != generation {
        return Ok(false);
    }
    if own != theirs {
        app.write(|db| {
            common::current(db, generation)?;
            prepare(db, &[CORE])?;
            same_markers(db, &theirs)?;
            forget::follow(db, &own, &there_taken)?;
            changed(db)?;
            step("follow")
        })?;
        step("followed")?;
    }
    send_again(&mut keyboard, &mut app, &name)?;
    if !send_rows(&mut keyboard, &mut app, &name, generation, &own)? {
        return Ok(true);
    }
    // The mark and the read are one transaction. Otherwise another process can join the entries between them.
    let (mut part, mut pairs_left) = (Vec::new(), false);
    let there = app_name(&mut app)?;
    keyboard.write(|db| {
        if old == NO_APP {
            link(db, generation)?;
        }
        if let Some(name) = &there {
            set(db, APP_NAME, name)?;
        }
        pairs_left = get(db, PAIRS)?.is_some();
        part = entries(db)?;
        if let Some(last) = part.last() {
            set(db, SENT, &wide(last.number))?;
            end_run(db)?;
        }
        step("mark")
    })?;
    step("marked")?;
    if pairs_left {
        // The decisions come first, so the app does not count a use of a pair that the user deleted.
        let (sent, more) = send_pairs(&mut keyboard, &mut app, generation)?;
        if more || sent > 0 && !part.is_empty() {
            return Ok(true);
        }
    }
    let Some(last) = part.last() else { return Ok(false) };
    let (mut revision, mut decided, mut rejected) = (0, Vec::new(), Vec::new());
    app.write(|db| {
        same_markers(db, &own)?;
        (revision, [decided, rejected]) = receive(db, &part)?;
        changed(db)?;
        step("receive")
    })?;
    step("received")?;
    let mut left = false;
    keyboard.write(|db| {
        db.execute(c"DELETE FROM main.learn_waiting WHERE number<=CAST(? AS INTEGER)", &[&wide(last.number)])?;
        unset(db, SENT)?;
        set(db, DONE, &[&last.run[..], &wide(format!(" {}", last.number))].concat())?;
        let (known, before) = seen(db)?;
        if known == generation {
            // A copy from before this transfer does not have these changes of the user.
            for word in &decided {
                db.query(c"INSERT OR REPLACE INTO main.learn_decided(word,revision) VALUES(?,CAST(? AS INTEGER))", &[word, &wide(revision)])?.finish()?;
            }
            for word in &rejected {
                db.query(c"INSERT OR REPLACE INTO main.learn_rejected(word,revision) VALUES(?,CAST(? AS INTEGER))", &[word, &wide(revision)])?.finish()?;
            }
            // The next change of the user is later than all changes that the app has now.
            set(db, APP, &wide(format!("{generation} {}", revision.max(before))))?;
        }
        left = db.query(c"SELECT 1 FROM main.learn_waiting LIMIT 1", &[])?.next()?;
        if !left {
            unset(db, JOINED)?;
        }
        step("remove")
    })?;
    step("removed")?;
    Ok(left)
}

/// If the user deletes the places of a table or corrects a record in the app during a transfer, the rows of the keyboard are from
/// before it. The transfer then stops as for a busy file, and the next one begins with the new marker.
fn same_markers(db: &Connection, own: &Markers) -> Result<()> {
    if forget::markers(db, "main")? == *own { Ok(()) } else { Err(BUSY) }
}

/// Send all learned rows one time to an app that does not know this keyboard. Return true if they are complete.
fn send_rows(keyboard: &mut Connection, app: &mut Connection, name: &[u16], generation: i32, own: &Markers) -> Result<bool> {
    let mut place = [Vec::new(), Vec::new()];
    if exists(app, "main", "learn_files")? {
        let mut stmt = app.query(c"SELECT context,word,complete FROM main.learn_files WHERE name=?", &[name])?;
        if stmt.next()? {
            if stmt.int(2) != 0 {
                return Ok(true);
            }
            place = [stmt.text(0)?, stmt.text(1)?];
        }
    }
    // The uses and the entries are from the same moment. The uses that wait come later as entries.
    keyboard.execute(c"BEGIN", &[])?;
    let read = (|| -> Result<(Vec<Row>, bool, Option<Cleared>)> {
        let (mut part, more) = rows(keyboard, "main", &place)?;
        for row in &mut part {
            row.uses = forget::before_waiting(keyboard, &row.context, &row.word, row.uses)?;
            if is_mark(row) && keyboard.query(c"SELECT 1 FROM main.learn_waiting WHERE word=? AND kind IN (2,3)", &[&row.word])?.next()? {
                row.order = 0;
            }
        }
        Ok((part, !more, Cleared::read(keyboard)?))
    })();
    keyboard.execute(c"ROLLBACK", &[])?;
    let (part, complete, followed) = read?;
    app.write(|db| {
        common::current(db, generation)?;
        same_markers(db, own)?;
        prepare(db, &APP_TABLES)?;
        self::name(db)?;
        // The keyboard still has the pairs from before the user emptied the list in the app.
        let old_pairs = Cleared::read(db)?.is_some_and(|last| Some(last) != followed);
        for row in &part {
            if row.context.is_empty() && blocked(db, &row.word)? || old_pairs && pairs::is_context(&row.context) {
                continue;
            }
            raise(db, row, row.uses)?;
            if !is_mark(row) {
                continue;
            }
            // The later decision wins if both times are known. Without a time, a change of the user in the new file stays, but a
            // decision from a backup does not.
            let there = decision(db, &row.word)?;
            let (changed, time) = (has_change(db, &row.word)?, phrases::time(db, "main", &row.word)?);
            // With equal times, the removal wins.
            let wins = row.time > time || row.time == time && row.order == BLOCKED;
            let older = there.is_some_and(|there| there != (row.order == BLOCKED)) && wins;
            if there.is_none() && !changed || older && (time > 0 || !changed) {
                clear_marks(db, &row.word, 0)?;
                mark(db, &row.context, &row.word, row.order)?;
                phrases::set_time(db, &row.word, row.time)?;
            } else if there == Some(row.order == BLOCKED) {
                // One phrase can have the keys of more than one table.
                if row.order != BLOCKED && !changed {
                    mark(db, &row.context, &row.word, row.order)?;
                }
                raise_time(db, &row.word, row.time)?;
            }
        }
        // A complete list needs no place.
        let none = Vec::new();
        let last = part.last().filter(|_| !complete).map_or([&none, &none], |row| [&row.context, &row.word]);
        db.query(
            c"INSERT OR REPLACE INTO main.learn_files(name,context,word,complete) VALUES(?,?,?,CAST(? AS INTEGER))",
            &[name, last[0], last[1], &wide(i32::from(complete))],
        )?
        .finish()?;
        changed(db)?;
        step("rows")
    })?;
    step("rows sent")?;
    Ok(complete)
}

/// Add the entries that the app does not have. The caller owns the transaction. Return the revision of the app after it, the
/// words whose addition or removal the app has now, and the phrases with a smaller count after `uses::reject`.
fn receive<'a>(db: &mut Connection, part: &'a [Entry]) -> Result<(i32, [Vec<&'a [u16]>; 2])> {
    prepare(db, &APP_TABLES)?;
    name(db)?;
    let generation = common::generation(db)?;
    let cleared = Cleared::read(db)?.map_or(0, |last| last.revision);
    let mut last: HashMap<&[u16], i32> = HashMap::new();
    let (mut changed, mut decided, mut rejected) = (false, Vec::new(), Vec::new());
    for entry in part {
        let taken = match last.get(&entry.run[..]) {
            Some(&number) => number,
            None => taken(db, &entry.run)?,
        };
        last.insert(&entry.run, taken.max(entry.number));
        if entry.generation != generation {
            continue;
        }
        // The app can have this entry from a transfer that stopped.
        let new = entry.number > taken;
        match entry.kind {
            // The user emptied the list of the pairs after this use.
            Some(Kind::Use) if entry.revision < cleared && pairs::is_context(&entry.context) => {}
            Some(Kind::Use) if new => {
                let removed = if entry.context.is_empty() { blocked(db, &entry.word)? } else { is_removed(db, &entry.context, &entry.word)? };
                if !removed {
                    uses::add(db, &entry.context, &entry.word, entry.uses)?;
                }
            }
            // The keyboard already has the smaller count, also after a stop. The uses and the rejections come in their order.
            Some(Kind::Reject) => {
                rejected.push(&entry.word[..]);
                if new {
                    uses::reject(db, &entry.word)?;
                    changed = true;
                }
            }
            Some(kind @ (Kind::Add | Kind::Remove)) => {
                // The later decision of the user wins. If a time is not known, a change in the app that the keyboard did not see is newer.
                let newer = if entry.time > 0 && phrases::time(db, "main", &entry.word)? > 0 {
                    false
                } else {
                    let sql = c"SELECT 1 FROM main.learn_changed WHERE word=? AND revision>CAST(? AS INTEGER)";
                    db.query(sql, &[&entry.word, &wide(entry.revision)])?.next()?
                };
                let newer = newer || has_newer(db, &entry.word, kind == Kind::Remove, entry.time)?;
                if !newer {
                    decided.push(&entry.word[..]);
                    if new {
                        set_mark(db, kind, &entry.context, &entry.word)?;
                        raise_time(db, &entry.word, entry.time)?;
                        changed = true;
                    }
                } else if entry.last && decision(db, &entry.word)? == Some(kind == Kind::Remove) {
                    // The user made the same decision on both sides.
                    raise_time(db, &entry.word, entry.time)?;
                }
            }
            _ => {}
        }
    }
    let revision = get_number(db, REVISION)? + i32::from(changed);
    if changed {
        set(db, REVISION, &wide(revision))?;
    }
    // A forgotten run stays forgotten.
    for (run, number) in last.into_iter().filter(|one| one.1 < i32::MAX) {
        db.query(
            c"INSERT OR REPLACE INTO main.learn_taken(run,number,place)
            VALUES(?,CAST(? AS INTEGER),(SELECT coalesce(max(place),0)+1 FROM main.learn_taken))",
            &[run, &wide(number)],
        )?
        .finish()?;
    }
    forget_runs(db)?;
    Ok((revision, [decided, rejected]))
}

/// Forget the oldest runs, and keep the time of the last one for each file of a keyboard. A key of this kind starts with `*`, see
/// `Taken`. The number of the files is small.
fn forget_runs(db: &mut Connection) -> Result<()> {
    let old = format!("substr(run,1,1)<>'*' AND run NOT IN (SELECT run FROM main.learn_taken WHERE substr(run,1,1)<>'*' ORDER BY place DESC LIMIT {})", limits().2);
    let mut files: HashMap<Vec<u16>, i32> = HashMap::new();
    let mut stmt = db.once(&CString::new(format!("SELECT run FROM main.learn_taken WHERE {old}")).map_err(|_| 1)?)?;
    while stmt.next()? {
        if let Some((file, time)) = forget::file_of(&stmt.text(0)?) {
            let last = files.entry(file).or_default();
            *last = time.max(*last);
        }
    }
    drop(stmt);
    for (file, time) in files {
        db.query(
            c"INSERT INTO main.learn_taken(run,number,place) VALUES(?,CAST(? AS INTEGER),0)
            ON CONFLICT(run) DO UPDATE SET number=max(number,excluded.number)",
            &[&file, &wide(time)],
        )?
        .finish()?;
    }
    run(db, &format!("DELETE FROM main.learn_taken WHERE {old}"))
}

/// The size of a copy and the time of its last write. `take` also uses `STATE` of the copy. These two are for a change that no function of
/// this library made. An equal copy with another time only repeats a merge that changes nothing. A hash of the file would read the
/// complete model.
fn identity(path: &str) -> Result<String> {
    let file = std::fs::metadata(path).ok().filter(|file| file.is_file()).ok_or(14)?;
    let time = file.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_nanos());
    Ok(format!("{}-{time}", file.len()))
}

/// Merge one part of a copy of the file of the app into the file of the keyboard. Return true if more is left.
///
/// The keyboard keeps the larger number of its uses and of the uses in the copy with the entries that the copy does not
/// have. After a restore or a reset of the app, the keyboard has only the second number.
pub fn take(snapshot: &str, keyboard: &str) -> Result<bool> {
    let id = identity(snapshot)?;
    let mut db = open(keyboard)?;
    attach(&db, "app", &(uri(snapshot) + "?mode=ro&immutable=1"))?;
    // An app without a change does not have this table.
    let source = if exists(&db, "app", "learn_changed")? { "SELECT word,revision FROM app.learn_changed" } else { "SELECT '',0 WHERE 0" };
    run(&db, &format!("CREATE TEMP VIEW the_learn_changed(word,revision) AS {source}"))?;
    let number = |db: &Connection, sql: &str| match count(db, sql) {
        Err(1) => Ok(0), // The table or the row does not exist.
        result => result,
    };
    let generation = number(&db, "SELECT max(0,CAST(value AS INTEGER)) FROM app.metadata WHERE key='generation'")?;
    let revision = number(&db, &format!("SELECT CAST(value AS INTEGER) FROM app.lime_core WHERE key='{REVISION}'"))?;
    let there = value_in_copy(&db, NAME)?;
    let mut theirs = forget::markers(&db, "app")?;
    let there_taken = all_taken(&db, "app")?;
    let cleared = Cleared::parse(value_in_copy(&db, CLEARED)?);
    let state = value_in_copy(&db, STATE)?;
    let copy = LastCopy { generation, number: number_of_state(state.clone()), name: there.clone().unwrap_or_default() };
    // `TAKING` has the identity as its first word.
    let state: String = String::from_utf16_lossy(&state.unwrap_or_default()).split(' ').collect();
    let id = wide(format!("{generation}-{revision}-{state}-{id}"));
    let mut more = false;
    db.write(|db| {
        prepare(db, &KEYBOARD_TABLES)?;
        let (old, old_revision) = seen(db)?;
        // An old copy, or a copy of a new file. `transfer` sees the difference and brings the learning to a new file. After
        // that, the last copy of the lost file is old too, also with a larger generation.
        if old > generation || there.is_some() && get(db, LOST)? == there {
            return Ok(());
        }
        // This copy is older than the last one of the same file. It knows nothing new, and it can have a count or a decision from before a
        // change that the keyboard has already.
        if LastCopy::read(db)?.is_some_and(|last| last.is_after(&copy)) {
            return Ok(());
        }
        let before = get(db, TAKING[0])?.map_or(String::new(), |text| String::from_utf16_lossy(&text));
        if before.is_empty() && old == generation && get(db, TAKEN)?.as_ref() == Some(&id) {
            return Ok(());
        }
        let other = old != NO_APP && old != generation;
        // The copy is from before the user emptied the list of the pairs, and the keyboard followed that already. A file of the app
        // has no name before its first exchange or change. The empty list gives it one, so a copy without a name is older.
        let followed = Cleared::read(db)?;
        let old_pairs = !other && followed.as_ref().is_some_and(|last| there.as_ref().is_none_or(|name| *name == last.name) && revision < last.revision);
        if old_pairs {
            theirs = std::mem::take(&mut theirs).without_pairs();
        }
        if other {
            // The new generation comes first. An entry that the user learns during this work belongs to it and stays.
            db.execute(c"DELETE FROM main.learn_waiting WHERE generation<>CAST(? AS INTEGER)", &[&wide(generation)])?;
            unset(db, SENT)?;
            let own = common::generation(db)?;
            new_generation(db, after(own)?)?;
            unset(db, DONE)?;
            run(db, "DELETE FROM main.learn_decided")?;
            run(db, "DELETE FROM main.learn_rejected")?;
            // The generation of a reset or of a restore is its time. A later decision stays.
            if exists(db, "main", pairs::TABLE)? {
                db.execute(c"DELETE FROM main.pair_decision WHERE time<=CAST(? AS INTEGER)", &[&wide(generation)])?;
            }
            // The tables of the keyboard have the uses from before it.
            converter::forget(db)?;
            forget::replace(db, &theirs)?;
        } else {
            if old == NO_APP {
                link(db, generation)?;
            }
            forget::follow(db, &theirs, &there_taken)?;
        }
        if let Some(cleared) = cleared.as_ref().filter(|last| !old_pairs && Some(*last) != followed.as_ref()) {
            let same_app = old == generation && get(db, APP_NAME)? == there;
            // With the decisions first, a waiting use of a pair that the app deleted does not count.
            pairs::merge(db, "app")?;
            cleared.follow(db, &theirs, same_app)?;
            // The empty list also removed each decision that brought a deleted pair back. A later decision can be missing in this copy.
            if same_app {
                let before = unsent_since(db)?.min(cleared.time.saturating_add(1));
                pairs::drop_missing(db, "app", before)?;
            }
        }
        let own = forget::markers(db, "main")?;
        let newer = forget::newer_pairs(&own, &theirs);
        let known = if old == generation { get(db, APP_NAME)? } else { None };
        // `transfer` did not see this new file of the app yet. The revisions of the two files
        // cannot be compared, so each change of the user in this keyboard stays.
        let foreign = known.is_some() && there.is_some() && known != there;
        let revision = if foreign { -1 } else { revision };
        if known.is_none() {
            match &there {
                Some(name) => set(db, APP_NAME, name)?,
                None => unset(db, APP_NAME)?,
            }
        }
        // A change of the user from now on is later than all changes in the copy.
        let seen = if other || old == NO_APP { revision } else { revision.max(old_revision) };
        set(db, APP, &wide(format!("{generation} {seen}")))?;
        let mut parts = before.split(' ');
        let same = parts.next().is_some_and(|text| wide(text) == id) && !other;
        let reset = other || parts.next() == Some("reset");
        let mut second = same && parts.next() == Some("own");
        let mut place = [Vec::new(), Vec::new()];
        if same {
            for (value, key) in place.iter_mut().zip(&TAKING[1..]) {
                *value = get(db, key)?.unwrap_or_default();
            }
        }
        if !same && !old_pairs {
            pairs::merge(db, "app")?;
        }
        let (mut part, full) = rows(db, if second { "main" } else { "app" }, &place)?;
        for row in part.iter_mut().filter(|row| !old_pairs || !pairs::is_context(&row.context)) {
            // The copy is from before a deletion or a change of this place by the user, so its uses say nothing. A mark is a decision
            // about a phrase, and it still counts.
            if forget::is_old(&row.context, &row.word, &theirs, &own) || newer.contains(&(row.context.clone(), row.word.clone())) {
                if !is_mark(row) {
                    continue;
                }
                row.uses = 0;
            }
            // The copy has the count from before the rejection.
            if row.context.is_empty() && rejected(db, &row.word, revision)? {
                row.uses = 0;
            }
            if second { drop_old(db, row, &there_taken)? } else { merge(db, row, reset, revision, &there_taken)? }
        }
        let last = part.into_iter().last().map(|row| [row.context, row.word]).unwrap_or(place);
        // After a restore, a second part removes the rows that the copy does not have.
        more = full || reset && !second;
        if more {
            let next = if full { last } else { [Vec::new(), Vec::new()] };
            second |= !full;
            let mode = [if reset { "reset" } else { "merge" }, if second { "own" } else { "app" }];
            set(db, TAKING[0], &[&id[..], &wide(format!(" {} {}", mode[0], mode[1]))].concat())?;
            for (value, key) in next.iter().zip(&TAKING[1..]) {
                set(db, key, value)?;
            }
        } else {
            for key in TAKING {
                unset(db, key)?;
            }
            db.execute(c"DELETE FROM main.learn_decided WHERE revision<=CAST(? AS INTEGER)", &[&wide(revision)])?;
            db.execute(c"DELETE FROM main.learn_rejected WHERE revision<=CAST(? AS INTEGER)", &[&wide(revision)])?;
            set(db, TAKEN, &id)?;
            copy.write(db)?;
        }
        step("take")
    })?;
    step("taken")?;
    Ok(more)
}

/// The value of a key in the copy of the app
fn value_in_copy(db: &Connection, key: &str) -> Result<Option<Vec<u16>>> {
    if !exists(db, "app", "lime_core")? {
        return Ok(None);
    }
    let sql = CString::new(format!("SELECT value FROM app.lime_core WHERE key='{key}'")).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

/// The keyboard has a change of the user for this phrase that the app will accept, with the rule of `receive`. A copy with the revision
/// -1 is from another file.
fn waits(db: &mut Connection, word: &[u16], revision: i32, taken: &Taken) -> Result<bool> {
    let mut last = None;
    let mut stmt = db.query(c"SELECT run,number,revision FROM main.learn_waiting WHERE word=? AND kind IN (2,3)", &[word])?;
    while stmt.next()? {
        if stmt.int(1) > taken.number(&stmt.text(0)?) {
            last = last.max(Some(stmt.int(2)));
        }
    }
    drop(stmt);
    let Some(last) = last else { return Ok(false) };
    if revision < 0 {
        return Ok(true);
    }
    let (own, there) = (phrases::time(db, "main", word)?, phrases::time(db, "app", word)?);
    if own > 0 && there > 0 {
        // With equal times, the removal wins.
        let sql = c"SELECT 1 FROM app.ngram WHERE word=? AND customorder=-2 AND substr(context,1,1)='@'";
        return Ok(own > there || own == there && !db.query(sql, &[word])?.next()?);
    }
    let mut stmt = db.query(c"SELECT revision FROM temp.the_learn_changed WHERE word=?", &[word])?;
    Ok(last >= if stmt.next()? { stmt.int(0) } else { 0 })
}

/// The app has a rejection of the user in the keyboard for this phrase, but a copy with this revision is from before it.
fn rejected(db: &mut Connection, word: &[u16], revision: i32) -> Result<bool> {
    db.query(c"SELECT 1 FROM main.learn_rejected WHERE word=? AND revision>CAST(? AS INTEGER)", &[word, &wide(revision)])?.next()
}

/// The app has a change of the user in the keyboard for this phrase, but a copy with this revision is from before it.
fn decided(db: &mut Connection, word: &[u16], revision: i32) -> Result<bool> {
    db.query(c"SELECT 1 FROM main.learn_decided WHERE word=? AND revision>CAST(? AS INTEGER)", &[word, &wide(revision)])?.next()
}

/// Bring one row of the copy with this revision into the file of the keyboard.
fn merge(db: &mut Connection, row: &Row, reset: bool, revision: i32, taken: &Taken) -> Result<()> {
    let uses = forget::with_waiting(db, &row.context, &row.word, taken, row.uses)?;
    if reset {
        db.query(c"UPDATE main.ngram SET userscore=0 WHERE context=? AND word=?", &[&row.context, &row.word])?.finish()?;
    }
    raise(db, row, uses)?;
    if is_mark(row) {
        let mut stmt = db.query(
            c"SELECT 1 FROM main.ngram WHERE context=? AND word=? AND customorder=CAST(? AS INTEGER)",
            &[&row.context, &row.word, &wide(row.order)],
        )?;
        let same = stmt.next()?;
        drop(stmt);
        if same && !reset {
            raise_time(db, &row.word, row.time)?;
        } else if !waits(db, &row.word, revision, taken)? && !decided(db, &row.word, revision)? {
            // `transfer` did not see this new file of the app yet. It compares the times later.
            if revision < 0 {
                let time = phrases::time(db, "main", &row.word)?;
                if time > row.time || time == row.time && row.order != BLOCKED && blocked(db, &row.word)? {
                    return Ok(());
                }
            }
            // The decision that waits here lost. Its entry would get the time of the decision of the app.
            if decision(db, &row.word)?.is_some_and(|own| own != (row.order == BLOCKED)) {
                db.query(c"DELETE FROM main.learn_waiting WHERE word=? AND kind IN (2,3)", &[&row.word])?.finish()?;
            }
            clear_marks(db, &row.word, if row.order == BLOCKED { 0 } else { BLOCKED })?;
            mark(db, &row.context, &row.word, row.order)?;
            phrases::set_time(db, &row.word, row.time)?;
        }
    } else if row.order > 0 {
        // The order of an imported phrase. An own number of the keyboard stays.
        db.query(
            c"INSERT INTO main.ngram(context,word,customorder) VALUES(?,?,CAST(? AS INTEGER))
            ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder WHERE customorder IS NULL",
            &[&row.context, &row.word, &wide(row.order)],
        )?
        .finish()?;
    }
    Ok(())
}

/// After a restore or a reset of the app: remove what the copy does not have, except the new changes of the user.
fn drop_old(db: &mut Connection, row: &Row, taken: &Taken) -> Result<()> {
    // A row of the model without data of the user says nothing.
    let mut stmt = db.query(
        c"SELECT customorder FROM app.ngram WHERE context=? AND word=? AND (userscore<>0 OR customorder IS NOT NULL)",
        &[&row.context, &row.word],
    )?;
    let (there, order) = if stmt.next()? { (true, stmt.int(0)) } else { (false, 0) };
    drop(stmt);
    if !there {
        let uses = forget::with_waiting(db, &row.context, &row.word, taken, 0)?;
        db.query(
            c"UPDATE main.ngram SET userscore=CAST(? AS INTEGER) WHERE context=? AND word=?",
            &[&wide(uses), &row.context, &row.word],
        )?
        .finish()?;
    }
    if row.order != 0 && order == 0 && !(is_mark(row) && waits(db, &row.word, 0, taken)?) {
        db.query(c"UPDATE main.ngram SET customorder=NULL WHERE context=? AND word=?", &[&row.context, &row.word])?.finish()?;
    }
    db.query(
        c"DELETE FROM main.ngram WHERE context=? AND word=? AND userscore=0 AND customorder IS NULL AND basescore IS NULL",
        &[&row.context, &row.word],
    )?
    .finish()?;
    // The text of a phrase without a mark does not stay in the table of the times.
    if is_mark(row) && decision(db, &row.word)?.is_none() { phrases::set_time(db, &row.word, 0) } else { Ok(()) }
}

/// Remove all learning: the uses of the phrases, the pairs, and the places in the lists of the codes, the added and the removed phrases,
/// the imported lists, and the decisions about the pairs. The rows of the model stay. The generation shows that older entries, batches,
/// and copies are invalid.
pub fn reset(path: &str) -> Result<()> {
    let mut db = open(path)?;
    db.write(|db| {
        run(db, "DELETE FROM main.ngram WHERE basescore IS NULL")?;
        run(db, "UPDATE main.ngram SET userscore=0,customorder=NULL WHERE userscore<>0 OR customorder IS NOT NULL")?;
        // These tables have words of the user. No entry from before the reset needs them.
        for table in ["learn_changed", "learn_files", "learn_decided", "learn_rejected", phrases::TIMES, pairs::TABLE] {
            if exists(db, "main", table)? {
                run(db, &format!("DELETE FROM main.{table}"))?;
            }
        }
        restart(db, 0)?;
        forget::drop_changes(db)?;
        converter::forget(db)?;
        step("reset")
    })
}

/// Delete the learned places of one table. The other learning stays, and also the generation.
pub fn forget_table(path: &str, table: &str) -> Result<()> {
    let mut db = open(path)?;
    db.write(|db| {
        // A file without the learning tables has nothing to delete, and the host must convert it first.
        if !exists(db, "main", "ngram")? {
            return Err(1);
        }
        prepare(db, &[CORE])?;
        forget::forget(db, table)?;
        changed(db)?;
        step("forget table")
    })
}

/// The user corrected a record of a table or a pair. The two texts are the code and the word, or the texts of the pair.
pub struct Correction<'a> {
    /// The table, or `None` for a pair
    pub table: Option<&'a str>,
    pub old: [&'a [u16]; 2],
    pub new: [&'a [u16]; 2],
    pub generation: i32,
}

impl Correction<'_> {
    /// Move the uses of the old texts to the new ones, see src/forget.rs.
    pub fn write(&self, path: &str) -> Result<()> {
        let mut db = open(path)?;
        db.write(|db| {
            // As in `forget_table`
            if !exists(db, "main", "ngram")? {
                return Err(1);
            }
            common::current(db, self.generation)?;
            if self.old == self.new {
                return Ok(());
            }
            prepare(db, &[CORE])?;
            match self.table {
                Some(table) => self.record(db, table)?,
                None => self.pair(db)?,
            }
            changed(db)?;
            step("move")
        })
    }

    fn record(&self, db: &mut Connection, table: &str) -> Result<()> {
        let [old, new] = [self.old, self.new].map(|[code, word]| (uses::order(table, code), word.to_vec()));
        forget::transfer(db, &old, &new)?;
        step("place moved")?;
        // Without this, 連打 still offers the wrong word. A word that a source has is a word of its own.
        if old.1 != new.1 && !has_source(db, &old.1)? {
            forget::transfer(db, &(Vec::new(), old.1), &(Vec::new(), new.1))?;
        }
        Ok(())
    }

    /// The decisions about the two pairs reach the other file as each decision does, and there the larger count wins. The move brings
    /// the waiting uses to the new pair.
    fn pair(&self, db: &mut Connection) -> Result<()> {
        let ([first, second], [new_first, new_second]) = (self.old, self.new);
        let [old, new] = [self.old, self.new].map(|[first, second]| pairs::row(first, second)).map(|(context, word)| (context.to_vec(), word.to_vec()));
        let one = Move { old, new };
        forget::keep_move(db, &one.old, &one.new)?;
        forget::move_waiting(db, &one)?;
        let (old, new) = ([&one.old.0[..], &one.old.1], &one.new);
        let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &old)?;
        let uses = if stmt.next()? { stmt.int(0) } else { 0 };
        drop(stmt);
        if uses > 0 {
            uses::add(db, &new.0, &new.1, uses)?;
            db.execute(c"UPDATE main.ngram SET userscore=0 WHERE context=? AND word=?", &old)?;
            let empty = c"DELETE FROM main.ngram WHERE context=? AND word=? AND userscore=0 AND customorder IS NULL AND basescore IS NULL";
            db.execute(empty, &old)?;
        }
        step("pair moved")?;
        if converter::converted(db)? {
            // The host can keep the old score in the corrected row of `related`.
            forget::keep_bases(db, [new.clone()])?;
        }
        pairs::decide(db, first, second, true, true)?;
        pairs::decide(db, new_first, new_second, false, true)?;
        Ok(())
    }
}

/// The model or an input table has this word.
fn has_source(db: &mut Connection, word: &[u16]) -> Result<bool> {
    let supplied = db.query(c"SELECT 1 FROM main.ngram WHERE context='' AND word=? AND basescore IS NOT NULL", &[word])?.next()?;
    if supplied || crate::first_model::has_word(db, word)? {
        return Ok(true);
    }
    for table in common::TABLES.into_iter().chain([common::ARRAY40]).chain(common::PLACED) {
        if exists(db, "main", table)? {
            let live = common::live(db, "main", table)?;
            let sql = CString::new(format!("SELECT 1 FROM main.[{table}] WHERE word=?{live} LIMIT 1")).map_err(|_| 1)?;
            if db.query(&sql, &[word])?.next()? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Change the count of one place, as the exchange between the two files does it. Return the count from before. The tests of the
/// exchange use other numbers than a correction gives.
#[cfg(test)]
pub fn change_count(path: &str, table: &str, code: &[u16], word: &[u16], count: i32, generation: i32) -> Result<i32> {
    let mut db = open(path)?;
    let place = (uses::order(table, code), word.to_vec());
    let mut before = 0;
    db.write(|db| {
        if !exists(db, "main", "ngram")? {
            return Err(1);
        }
        common::current(db, generation)?;
        prepare(db, &[CORE])?;
        changed(db)?;
        let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &[&place.0, &place.1])?;
        before = if stmt.next()? { stmt.int(0) } else { 0 };
        drop(stmt);
        forget::change(db, &place, count)
    })?;
    Ok(before)
}

/// The generation of the live file before a restore takes its place. A missing or a damaged file has none, and then the clock gives a
/// larger number than the file had. A file that another program locks, or that this process cannot read, is an error: the restored copy
/// could get the same number, and the old entries would count.
fn last_generation(live: &str) -> Result<i32> {
    if std::fs::metadata(live).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
        return Ok(0);
    }
    let read = Connection::open(live, true).and_then(|mut db| {
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        common::generation(&mut db)
    });
    // SQLITE_CORRUPT and SQLITE_NOTADB
    if read.is_err_and(|error| matches!(error & 255, 11 | 26)) { Ok(0) } else { read }
}

/// Prepare a restored copy before it takes the place of the live file.
pub fn restored(copy: &str, live: &str) -> Result<()> {
    let last = last_generation(live)?;
    let mut db = open(copy)?;
    db.write(|db| {
        restart(db, last)?;
        // The path of a file on another device, or of a file that is not there any more
        crate::first_model::forget(db)?;
        step("restored")
    })
}

/// Make the file of the keyboard from a complete copy of the file of the app. Nothing of the keyboard waits in it, and the app
/// gets the changes from now on. A file that belongs to an app already does not change, so a second call is safe.
pub fn adopt(path: &str) -> Result<()> {
    let mut db = open(path)?;
    db.write(|db| {
        // A file without the learning tables is no copy of an app.
        if !exists(db, "main", "ngram")? {
            return Err(1);
        }
        prepare(db, &KEYBOARD_TABLES)?;
        if get(db, APP)?.is_some() {
            return Ok(());
        }
        let (generation, revision, app) = (common::generation(db)?, get_number(db, REVISION)?, get(db, NAME)?);
        // The lists of the app about its keyboards, and the waiting entries
        for table in ["learn_waiting", "learn_decided", "learn_rejected", "learn_taken", "learn_changed", "learn_files"] {
            if exists(db, "main", table)? {
                run(db, &format!("DELETE FROM main.{table}"))?;
            }
        }
        let keys = [NAME, SENT, JOINED, PAIRS, PAIRS_SINCE, APP_NAME, LOST, REVISION, TAKEN, TAKEN_STATE, DONE, STATE];
        for key in keys.into_iter().chain(PAIRS_PLACE).chain(TAKING) {
            unset(db, key)?;
        }
        name(db)?;
        set(db, APP, &wide(format!("{generation} {revision}")))?;
        if let Some(app) = app {
            set(db, APP_NAME, &app)?;
        }
        step("adopt")
    })
}

/// A new generation after this one, a new name, and no waiting entries. The numbers go on. A generation from the clock is
/// larger than the one of each earlier file, also if this file is gone.
fn restart(db: &mut Connection, last: i32) -> Result<()> {
    let own = common::generation(db)?;
    new_generation(db, after(own.max(last).max(common::clock()))?)?;
    if exists(db, "main", "learn_waiting")? {
        run(db, "DELETE FROM main.learn_waiting")?;
    }
    if exists(db, "main", "lime_core")? {
        let keys = [NAME, SENT, JOINED, PAIRS, PAIRS_SINCE, CLEARED, APP, APP_NAME, LOST, TAKEN, TAKEN_STATE, DONE];
        for key in keys.into_iter().chain(PAIRS_PLACE).chain(TAKING) {
            unset(db, key)?;
        }
        name(db)?;
        changed(db)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
