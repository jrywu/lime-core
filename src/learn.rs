//! The learning of LIME: the phrases of the user in `learning.db`, and the exchange between the two files on iOS.
//! docs/LIME_CORE_LD_QP.md, sections 15.2 and 15.3, has the rules.
//!
//! On iOS, the keyboard and the app have one learning file each. The keyboard saves each change two times in one
//! transaction: in `ngram`, and as an entry in `learn_waiting`. `transfer` brings the entries to the app one time each.
//! `take` merges a copy of the file of the app into the file of the keyboard. The new tables are only in these two files.
use crate::common::{self, attach, count, exists, run, uri};
use crate::phrases::{self, State};
use crate::sqlite::{Connection, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The number of rows in one transaction of `transfer` and `take`
pub const PART: usize = 500;
/// `apply` joins the entries if more than this number wait.
const LONGEST_LIST: i32 = 10_000;
/// The app keeps the last number of this many runs. An entry of a forgotten run counts, so it is not lost.
const RUNS: i32 = 2_000;
/// The mark of a phrase that the user removed
const BLOCKED: i32 = -2;
/// The generation of the app in an entry of a keyboard that has no app yet
const NO_APP: i32 = -1;

const KEYBOARD_TABLES: [&str; 3] = [
    CORE,
    "CREATE TABLE IF NOT EXISTS main.learn_waiting(number INTEGER PRIMARY KEY, run TEXT NOT NULL, kind INTEGER NOT NULL,
    context TEXT NOT NULL, word TEXT NOT NULL, uses INTEGER NOT NULL, revision INTEGER NOT NULL, generation INTEGER NOT NULL)",
    "CREATE INDEX IF NOT EXISTS main.learn_waiting_word ON learn_waiting(word)",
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
/// The app can have all entries up to this number.
const SENT: &str = "learning_sent";
/// The number of entries after the last join
const JOINED: &str = "learning_joined";
/// The number of the last change of the user in the app
const REVISION: &str = "learning_revision";
/// The copy that the last complete `take` used
const TAKEN: &str = "learning_taken";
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
}

impl Kind {
    fn of(number: i32) -> Option<Self> {
        [Self::Use, Self::Add, Self::Remove].into_iter().find(|kind| *kind as i32 == number)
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
}

/// A row of `ngram` without its base score
struct Row {
    context: Vec<u16>,
    word: Vec<u16>,
    uses: i32,
    /// 0 is no mark and no import order.
    order: i32,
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

/// Open a live file. A write of another connection gives the error "busy" soon.
fn open(path: &str) -> Result<Connection> {
    let db = Connection::open(path, false)?;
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

/// Two to four Chinese characters. The automatic learning keeps no other text.
pub fn learnable(text: &[u16]) -> bool {
    let mut count = 0;
    char::decode_utf16(text.iter().copied()).all(|ch| {
        count += 1;
        ch.is_ok_and(phrases::ideograph)
    }) && (2..=4).contains(&count)
}

fn blocked(db: &mut Connection, word: &[u16]) -> Result<bool> {
    db.query(c"SELECT 1 FROM main.ngram WHERE customorder=-2 AND substr(context,1,1)='@' AND word=?", &[word])?.next()
}

fn add_uses(db: &mut Connection, context: &[u16], word: &[u16], uses: i32) -> Result<()> {
    db.query(
        c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,min(CAST(? AS INTEGER),1000000))
        ON CONFLICT(context,word) DO UPDATE SET userscore=min(userscore+excluded.userscore,1000000)",
        &[context, word, &wide(uses)],
    )?
    .finish()
}

/// Remove the marks of the user from all rows of this word. `only` 0: each mark.
fn clear_marks(db: &mut Connection, word: &[u16], only: i32) -> Result<()> {
    let only = wide(only);
    db.query(
        c"DELETE FROM main.ngram WHERE customorder IS NOT NULL AND substr(context,1,1)='@' AND word=?1 AND basescore IS NULL
        AND userscore=0 AND CAST(?2 AS INTEGER) IN (0,customorder)",
        &[word, &only],
    )?
    .finish()?;
    db.query(
        c"UPDATE main.ngram SET customorder=NULL WHERE customorder IS NOT NULL AND substr(context,1,1)='@' AND word=?1
        AND CAST(?2 AS INTEGER) IN (0,customorder)",
        &[word, &only],
    )?
    .finish()
}

fn mark(db: &mut Connection, context: &[u16], word: &[u16], order: i32) -> Result<()> {
    db.query(
        c"INSERT INTO main.ngram(context,word,customorder) VALUES(?,?,CAST(? AS INTEGER))
        ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder",
        &[context, word, &wide(order)],
    )?
    .finish()
}

/// The change of the user in the file: an added phrase is not blocked, and a removed phrase has no other mark.
fn set_mark(db: &mut Connection, kind: Kind, context: &[u16], word: &[u16]) -> Result<()> {
    if kind == Kind::Add {
        clear_marks(db, word, BLOCKED)?;
        mark(db, context, word, phrases::ADDED)
    } else {
        clear_marks(db, word, 0)?;
        mark(db, context, word, BLOCKED)
    }
}

/// Keep a change for the file of the app. The number and the entry are in one transaction, so two processes never use
/// the same number.
fn wait(db: &mut Connection, kind: Kind, context: &[u16], word: &[u16], uses: i32) -> Result<()> {
    let number = wide(get_number(db, COUNTER)? + 1);
    let (generation, revision) = seen(db)?;
    db.query(
        c"INSERT INTO main.learn_waiting(number,run,kind,context,word,uses,revision,generation)
        VALUES(CAST(? AS INTEGER),?,CAST(? AS INTEGER),?,?,CAST(? AS INTEGER),CAST(? AS INTEGER),CAST(? AS INTEGER))",
        &[&number, &wide(this_run()), &wide(kind as i32), context, word, &wide(uses), &wide(revision), &wide(generation)],
    )?
    .finish()?;
    set(db, COUNTER, &number)
}

/// One use of a phrase
#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    pub word: Vec<u16>,
    /// The generation of the learning file at this time
    pub generation: i32,
    /// The table or the model has the phrase, or nobody asked.
    pub known: bool,
}

/// Write the uses in one transaction. Return false if all of them are from before a restore or a reset. `model` tells
/// which phrases the model knows.
pub fn apply(path: &str, uses: &[Use], waiting: bool, mut model: impl FnMut(&[u16]) -> Result<bool>) -> Result<bool> {
    let mut db = open(path)?;
    let mut present = false;
    db.write(|db| {
        if waiting {
            prepare(db, &KEYBOARD_TABLES)?;
        }
        let generation = common::generation(db)?;
        for one in uses.iter().filter(|one| one.generation == generation) {
            present = true;
            if blocked(db, &one.word)? || !one.known && !is_known(db, &one.word)? && !model(&one.word)? {
                continue;
            }
            add_uses(db, &[], &one.word, 1)?;
            if waiting {
                wait(db, Kind::Use, &[], &one.word, 1)?;
            }
        }
        if waiting {
            join(db)?;
        }
        step("apply")
    })?;
    step("applied")?;
    Ok(present || uses.is_empty())
}

/// The learning file has the phrase: a use, an import, or a mark of the user.
fn is_known(db: &mut Connection, word: &[u16]) -> Result<bool> {
    let row = db.query(c"SELECT 1 FROM main.ngram WHERE context='' AND word=? AND (userscore>0 OR customorder>0 OR basescore IS NOT NULL)", &[word])?.next()?;
    Ok(row || db.query(c"SELECT 1 FROM main.ngram WHERE customorder<0 AND substr(context,1,1)='@' AND word=?", &[word])?.next()?)
}

/// If too many entries wait, join the uses of each phrase. Uses before an addition or a removal of the same phrase stay
/// separate from the uses after it. All entries get new numbers of this run in the same order. The entries that the app can
/// have already keep their numbers.
fn join(db: &mut Connection) -> Result<()> {
    let waiting = count(db, "SELECT count(*) FROM main.learn_waiting")?;
    // With many different phrases, the list stays long. Do not join it again for each word.
    if waiting <= LONGEST_LIST.max(get_number(db, JOINED)?.saturating_mul(2)) {
        return Ok(());
    }
    let sent = get_number(db, SENT)?;
    run(db, "DROP TABLE IF EXISTS temp.joined")?;
    run(
        db,
        &format!(
            "CREATE TEMP TABLE joined AS SELECT kind,context,word,min(sum(uses),1000000) AS uses,revision,generation,max(number) AS place
            FROM (SELECT *,CASE kind WHEN 1 THEN coalesce((SELECT max(b.number) FROM main.learn_waiting AS b
                WHERE b.word=w.word AND b.kind<>1 AND b.number<w.number),0) ELSE -number END AS part
                FROM main.learn_waiting AS w WHERE number>{sent})
            GROUP BY word,generation,part"
        ),
    )?;
    run(db, &format!("DELETE FROM main.learn_waiting WHERE number>{sent}"))?;
    let counter = get_number(db, COUNTER)?;
    db.execute(
        c"INSERT INTO main.learn_waiting(number,run,kind,context,word,uses,revision,generation)
        SELECT CAST(?1 AS INTEGER)+row_number() OVER (ORDER BY place),?2,kind,context,word,uses,revision,generation FROM temp.joined",
        &[&wide(counter), &wide(this_run())],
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
            if before == State::None && blocked(db, self.word)? {
                before = State::Reserved;
            }
            let kind = if self.block { Kind::Remove } else { Kind::Add };
            set_mark(db, kind, self.context, self.word)?;
            let used = self.count_use && before != State::Added;
            if used {
                add_uses(db, &[], self.word, 1)?;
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
                    let revision = wide(get_number(db, REVISION)? + 1);
                    set(db, REVISION, &revision)?;
                    db.query(
                        c"INSERT OR REPLACE INTO main.learn_changed(word,revision) VALUES(?,CAST(? AS INTEGER))",
                        &[self.word, &revision],
                    )?
                    .finish()?;
                }
            }
            step("change")
        })?;
        Ok(before)
    }
}

/// The first waiting entries in the order of their numbers
fn entries(db: &mut Connection) -> Result<Vec<Entry>> {
    let mut stmt = db.query(
        c"SELECT number,run,kind,context,word,uses,revision,generation FROM main.learn_waiting ORDER BY number LIMIT CAST(? AS INTEGER)",
        &[&wide(PART)],
    )?;
    let mut result = Vec::new();
    while stmt.next()? {
        result.push(Entry {
            number: stmt.int(0),
            run: stmt.text(1)?,
            kind: Kind::of(stmt.int(2)),
            context: stmt.text(3)?,
            word: stmt.text(4)?,
            uses: stmt.int(5),
            revision: stmt.int(6),
            generation: stmt.int(7),
        });
    }
    Ok(result)
}

/// The rows after this place in the order of their keys
fn rows(db: &mut Connection, schema: &str, after: &[Vec<u16>; 2]) -> Result<Vec<Row>> {
    let sql = match schema {
        "main" => c"SELECT context,word,userscore,coalesce(customorder,0) FROM main.ngram WHERE (context,word)>(?,?)
            ORDER BY context,word LIMIT CAST(? AS INTEGER)",
        _ => c"SELECT context,word,userscore,coalesce(customorder,0) FROM app.ngram WHERE (context,word)>(?,?)
            ORDER BY context,word LIMIT CAST(? AS INTEGER)",
    };
    let mut stmt = db.query(sql, &[&after[0], &after[1], &wide(PART)])?;
    let mut result = Vec::new();
    while stmt.next()? {
        result.push(Row { context: stmt.text(0)?, word: stmt.text(1)?, uses: stmt.int(2), order: stmt.int(3) });
    }
    Ok(result)
}

/// The app has a mark for this word, or the user changed it in the app.
fn has_mark(db: &mut Connection, word: &[u16]) -> Result<bool> {
    let changed = db.query(c"SELECT 1 FROM main.learn_changed WHERE word=?", &[word])?.next()?;
    Ok(changed || db.query(c"SELECT 1 FROM main.ngram WHERE customorder IS NOT NULL AND substr(context,1,1)='@' AND word=?", &[word])?.next()?)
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
    db.execute(c"UPDATE main.learn_waiting SET generation=CAST(? AS INTEGER) WHERE generation=-1", &[&wide(generation)])
}

/// Bring one part of the learning of the keyboard to the app. Return true if more is left. The caller makes sure that no
/// other transfer runs. The order of the commits makes each stop safe:
/// 1. The keyboard marks the entries that it sends, so that no join gives them new numbers.
/// 2. The app adds the entries that it does not have, and saves their numbers.
/// 3. The keyboard removes the entries.
pub fn transfer(keyboard: &str, app: &str) -> Result<bool> {
    let (mut keyboard, mut app) = (open(keyboard)?, open(app)?);
    let generation = common::generation(&mut app)?;
    let (mut name, mut old) = (Vec::new(), NO_APP);
    keyboard.write(|db| {
        prepare(db, &KEYBOARD_TABLES)?;
        name = match get(db, NAME)? {
            Some(name) => name,
            None => {
                let name = wide(random());
                set(db, NAME, &name)?;
                name
            }
        };
        old = seen(db)?.0;
        // A restore or a reset of the app came first. The entries are from before it. `take` then brings the new state.
        if old != NO_APP && old != generation {
            db.execute(c"DELETE FROM main.learn_waiting WHERE generation<>CAST(? AS INTEGER)", &[&wide(generation)])?;
            unset(db, SENT)?;
        }
        step("name")
    })?;
    step("named")?;
    if old != NO_APP && old != generation {
        return Ok(false);
    }
    if !send_rows(&mut keyboard, &mut app, &name, generation)? {
        return Ok(true);
    }
    // The mark and the read are one transaction. Otherwise another process can join the entries between them.
    let mut part = Vec::new();
    keyboard.write(|db| {
        if old == NO_APP {
            link(db, generation)?;
        }
        part = entries(db)?;
        if let Some(last) = part.last() {
            set(db, SENT, &wide(last.number))?;
        }
        step("mark")
    })?;
    step("marked")?;
    let Some(last) = part.last().map(|entry| entry.number) else { return Ok(false) };
    app.write(|db| {
        receive(db, &part)?;
        step("receive")
    })?;
    step("received")?;
    let mut left = false;
    keyboard.write(|db| {
        db.execute(c"DELETE FROM main.learn_waiting WHERE number<=CAST(? AS INTEGER)", &[&wide(last)])?;
        unset(db, SENT)?;
        left = db.query(c"SELECT 1 FROM main.learn_waiting LIMIT 1", &[])?.next()?;
        if !left {
            unset(db, JOINED)?;
        }
        step("remove")
    })?;
    step("removed")?;
    Ok(left)
}

/// Send all learned rows one time to an app that does not know this keyboard. Return true if they are complete.
fn send_rows(keyboard: &mut Connection, app: &mut Connection, name: &[u16], generation: i32) -> Result<bool> {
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
    let read = (|| -> Result<Vec<Row>> {
        let mut part = rows(keyboard, "main", &place)?;
        for row in part.iter_mut().filter(|row| row.context.is_empty() || is_mark(row)) {
            let mut stmt = keyboard.query(
                c"SELECT total(uses),total(kind<>1) FROM main.learn_waiting WHERE word=?", &[&row.word])?;
            stmt.next()?;
            if row.context.is_empty() {
                row.uses -= stmt.int(0);
            } else if stmt.int(1) != 0 {
                row.order = 0;
            }
        }
        Ok(part)
    })();
    keyboard.execute(c"ROLLBACK", &[])?;
    let part = read?;
    let complete = part.len() < PART;
    app.write(|db| {
        common::current(db, generation)?;
        prepare(db, &APP_TABLES)?;
        for row in &part {
            if row.context.is_empty() && blocked(db, &row.word)? {
                continue;
            }
            raise(db, row, row.uses)?;
            if is_mark(row) && !has_mark(db, &row.word)? {
                mark(db, &row.context, &row.word, row.order)?;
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
        step("rows")
    })?;
    step("rows sent")?;
    Ok(complete)
}

/// Add the entries that the app does not have. The caller owns the transaction.
fn receive(db: &mut Connection, part: &[Entry]) -> Result<()> {
    prepare(db, &APP_TABLES)?;
    let generation = common::generation(db)?;
    let mut last: HashMap<&[u16], i32> = HashMap::new();
    for entry in part {
        let taken = match last.get(&entry.run[..]) {
            Some(&number) => number,
            None => {
                let mut stmt = db.query(c"SELECT number FROM main.learn_taken WHERE run=?", &[&entry.run])?;
                if stmt.next()? { stmt.int(0) } else { 0 }
            }
        };
        last.insert(&entry.run, taken.max(entry.number));
        if entry.number <= taken || entry.generation != generation {
            continue;
        }
        match entry.kind {
            Some(Kind::Use) if !blocked(db, &entry.word)? => add_uses(db, &[], &entry.word, entry.uses)?,
            Some(kind @ (Kind::Add | Kind::Remove)) => {
                let mut stmt = db.query(
                    c"SELECT 1 FROM main.learn_changed WHERE word=? AND revision>CAST(? AS INTEGER)",
                    &[&entry.word, &wide(entry.revision)],
                )?;
                // A later change of the user in the app is newer.
                let newer = stmt.next()?;
                drop(stmt);
                if !newer {
                    set_mark(db, kind, &entry.context, &entry.word)?;
                }
            }
            _ => {}
        }
    }
    for (run, number) in last {
        db.query(
            c"INSERT OR REPLACE INTO main.learn_taken(run,number,place)
            VALUES(?,CAST(? AS INTEGER),(SELECT coalesce(max(place),0)+1 FROM main.learn_taken))",
            &[run, &wide(number)],
        )?
        .finish()?;
    }
    run(db, &format!("DELETE FROM main.learn_taken WHERE run NOT IN (SELECT run FROM main.learn_taken ORDER BY place DESC LIMIT {RUNS})"))
}

/// The content of a file as a number
fn fingerprint(path: &str) -> Result<Vec<u16>> {
    let mut hash = Sha256::new();
    let mut file = File::open(path).map_err(|_| 14)?;
    let mut buffer = vec![0; 65536];
    loop {
        match file.read(&mut buffer).map_err(|_| 10)? {
            0 => break,
            size => hash.update(&buffer[..size]),
        }
    }
    let hash = hash.finalize();
    Ok(wide(hash[..16].iter().map(|byte| format!("{byte:02x}")).collect::<String>()))
}

/// Merge one part of a copy of the file of the app into the file of the keyboard. Return true if more is left.
///
/// The keyboard keeps the larger number of its uses and of the uses in the copy with the entries that the copy does not
/// have. After a restore or a reset of the app, the keyboard has only the second number.
pub fn take(snapshot: &str, keyboard: &str) -> Result<bool> {
    if !Path::new(snapshot).is_file() {
        return Err(14);
    }
    let id = fingerprint(snapshot)?;
    let mut db = open(keyboard)?;
    attach(&db, "app", &(uri(snapshot) + "?mode=ro&immutable=1"))?;
    // An app without an entry or a change does not have these tables.
    for (table, columns) in [("learn_taken", "run,number"), ("learn_changed", "word,revision")] {
        let source = if exists(&db, "app", table)? { format!("SELECT {columns} FROM app.{table}") } else { "SELECT '',0 WHERE 0".into() };
        run(&db, &format!("CREATE TEMP VIEW the_{table}({columns}) AS {source}"))?;
    }
    let number = |db: &Connection, sql: &str| match count(db, sql) {
        Err(1) => Ok(0), // The table or the row does not exist.
        result => result,
    };
    let generation = number(&db, "SELECT max(0,CAST(value AS INTEGER)) FROM app.metadata WHERE key='generation'")?;
    let revision = number(&db, &format!("SELECT CAST(value AS INTEGER) FROM app.lime_core WHERE key='{REVISION}'"))?;
    let mut more = false;
    db.write(|db| {
        prepare(db, &KEYBOARD_TABLES)?;
        let (old, old_revision) = seen(db)?;
        let before = get(db, TAKING[0])?.map_or(String::new(), |text| String::from_utf16_lossy(&text));
        if before.is_empty() && old == generation && get(db, TAKEN)?.as_ref() == Some(&id) {
            return Ok(());
        }
        let other = old != NO_APP && old != generation;
        if other {
            // The new generation comes first. An entry that the user learns during this work belongs to it and stays.
            db.execute(c"DELETE FROM main.learn_waiting WHERE generation<>CAST(? AS INTEGER)", &[&wide(generation)])?;
            unset(db, SENT)?;
            let own = common::generation(db)?;
            new_generation(db, own.saturating_add(1))?;
            set(db, APP, &wide(format!("{generation} 0")))?;
        } else if old == NO_APP {
            link(db, generation)?;
        }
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
        let part = rows(db, if second { "main" } else { "app" }, &place)?;
        for row in &part {
            if second { drop_old(db, row)? } else { merge(db, row, reset)? }
        }
        let full = part.len() == PART;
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
            set(db, APP, &wide(format!("{generation} {}", if other || reset { revision } else { revision.max(old_revision) })))?;
            set(db, TAKEN, &id)?;
        }
        step("take")
    })?;
    step("taken")?;
    Ok(more)
}

/// The waiting uses of this phrase that the copy does not have
fn pending(db: &mut Connection, word: &[u16]) -> Result<i32> {
    let mut stmt = db.query(
        c"SELECT min(total(w.uses),1000000) FROM main.learn_waiting AS w LEFT JOIN temp.the_learn_taken AS t ON t.run=w.run
        WHERE w.word=? AND w.kind=1 AND w.number>coalesce(t.number,0)",
        &[word],
    )?;
    stmt.next()?;
    Ok(stmt.int(0))
}

/// The keyboard has a change of the user for this phrase that the app will accept.
fn waits(db: &mut Connection, word: &[u16]) -> Result<bool> {
    db.query(
        c"SELECT 1 FROM main.learn_waiting AS w LEFT JOIN temp.the_learn_taken AS t ON t.run=w.run
        LEFT JOIN temp.the_learn_changed AS c ON c.word=w.word
        WHERE w.word=? AND w.kind<>1 AND w.number>coalesce(t.number,0) AND w.revision>=coalesce(c.revision,0)",
        &[word],
    )?
    .next()
}

/// Bring one row of the copy into the file of the keyboard.
fn merge(db: &mut Connection, row: &Row, reset: bool) -> Result<()> {
    let uses = if row.context.is_empty() { row.uses.saturating_add(pending(db, &row.word)?).min(1_000_000) } else { row.uses };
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
        if !same && !waits(db, &row.word)? {
            clear_marks(db, &row.word, if row.order == BLOCKED { 0 } else { BLOCKED })?;
            mark(db, &row.context, &row.word, row.order)?;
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
fn drop_old(db: &mut Connection, row: &Row) -> Result<()> {
    let mut stmt = db.query(c"SELECT customorder FROM app.ngram WHERE context=? AND word=?", &[&row.context, &row.word])?;
    let (there, order) = if stmt.next()? { (true, stmt.int(0)) } else { (false, 0) };
    drop(stmt);
    if !there {
        let uses = if row.context.is_empty() { pending(db, &row.word)? } else { 0 };
        db.query(
            c"UPDATE main.ngram SET userscore=CAST(? AS INTEGER) WHERE context=? AND word=?",
            &[&wide(uses), &row.context, &row.word],
        )?
        .finish()?;
    }
    if row.order != 0 && order == 0 && !(is_mark(row) && waits(db, &row.word)?) {
        db.query(c"UPDATE main.ngram SET customorder=NULL WHERE context=? AND word=?", &[&row.context, &row.word])?.finish()?;
    }
    db.query(
        c"DELETE FROM main.ngram WHERE context=? AND word=? AND userscore=0 AND customorder IS NULL AND basescore IS NULL",
        &[&row.context, &row.word],
    )?
    .finish()
}

/// Remove all learning. The generation shows that older entries, batches, and copies are invalid.
pub fn reset(path: &str) -> Result<()> {
    let mut db = open(path)?;
    common::erase_deleted(&mut db)?;
    db.write(|db| {
        run(db, "DELETE FROM main.ngram")?;
        // These tables have words of the user. No entry from before the reset needs them.
        for table in ["learn_changed", "learn_files"] {
            if exists(db, "main", table)? {
                run(db, &format!("DELETE FROM main.{table}"))?;
            }
        }
        restart(db, 0)?;
        step("reset")
    })
}

/// Prepare a restored copy before it takes the place of the live file.
pub fn restored(copy: &str, live: &str) -> Result<()> {
    // Without a readable live file, the clock gives a number that no earlier file has.
    let clock = || SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()).saturating_sub(1_577_836_800).clamp(1, 1 << 30) as i32;
    let last = Connection::open(live, true).and_then(|mut db| common::generation(&mut db)).unwrap_or_else(|_| clock());
    let mut db = open(copy)?;
    db.write(|db| {
        restart(db, last)?;
        step("restored")
    })
}

/// A new generation after this one, a new name, and no waiting entries. The numbers go on.
fn restart(db: &mut Connection, last: i32) -> Result<()> {
    let own = common::generation(db)?;
    new_generation(db, own.max(last).saturating_add(1))?;
    if exists(db, "main", "learn_waiting")? {
        run(db, "DELETE FROM main.learn_waiting")?;
    }
    if exists(db, "main", "lime_core")? {
        for key in [NAME, SENT, JOINED, APP, TAKEN].into_iter().chain(TAKING) {
            unset(db, key)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
