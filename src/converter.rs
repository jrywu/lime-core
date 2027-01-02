//! The converter for old LIME learning: scores of phrase rows and `related` pairs become learned rows
//! of `ngram`. It never changes the LIME rows.
//!
//! The score of a row also gives its place in the list of its code. This number gets a row with the context `@#table/code` and the
//! full name of the table, for example `@#cj/ab`. It is the old score, so the order of a list stays the same. DIME 2.0 keeps such
//! rows and no search there reads them. DIME itself uses one letter (`@#c/ab`) for the corrections of 智慧選字.
//!
//! The rules use the largest score of a phrase, because one use can raise several rows. Thus a second
//! run changes no count. It would bring back a phrase that the user deleted, so an identity in `lime_core` and
//! `metadata` prevents it. For words that come into the tables later, `lime_core` also has the scores at the last run. See
//! `State`.
use crate::chinese::PHRASE;
use crate::common::{self, TABLES};
use crate::merge;
use crate::ngram::reserved;
use crate::own_folder::random;
use crate::pairs;
use crate::sqlite::{Connection, Result};
use crate::uses;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::CString;

/// The version of the rules. The identity contains it as information. A new version does not start the
/// converter again, because a second run brings back deleted phrases. Version 1 left out phrases of five and more characters.
const RULES: i32 = 2;
/// The model uses the same limit for its own learning.
pub const LIMIT: i32 = 1_000_000;
/// The only supplied phrases with a score in the packages of LIME: code, word, and score. They are in
/// `scj.limedb`, which a user can import into each table.
const SUPPLIED: [(&str, &str, i32); 2] = [("zxaa", "2000", 500), ("zxqe", "2000", 500)];

/// The numbers for the report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub phrases: usize,
    pub pairs: usize,
    /// Rows with one character
    pub characters: usize,
    /// Rows with more characters than `chinese::PHRASE`. No search can use them.
    pub long: usize,
    /// Rows that start with a reserved sign.
    pub signs: usize,
    /// Pairs that the user made or moved up and never used. They are in `pair_decision`.
    pub own: usize,
    /// Supplied pairs that the user deleted. See `Deleted`.
    pub deleted: usize,
}

impl Counts {
    /// The numbers for the report
    pub fn words(&self) -> String {
        let Self { phrases, pairs, characters, long, signs, own, deleted } = self;
        let more = |name: &str, count: usize| if count == 0 { String::new() } else { format!(" {name}={count}") };
        let (own, deleted) = (more("own-pairs", *own), more("deleted-pairs", *deleted));
        format!("phrases={phrases} pairs={pairs} characters={characters} long={long} signs={signs}{own}{deleted}")
    }
}

/// The context and the word.
type Key = (Vec<u16>, Vec<u16>);

/// Learned rows with the largest score of each phrase and each pair.
#[derive(Default)]
pub struct Learning {
    rows: HashMap<Key, i32>,
    /// The places in the lists, with the context of `uses::order`. A larger score than in `ngram` always counts, so they need no state,
    /// but they have a base, see `places_key`. The reports do not count them.
    places: HashMap<Key, i32>,
    /// The two texts of the pairs that the user made or moved up and never used. `rows` has a pair in the form of `pairs::row`.
    own: HashSet<Key>,
    skipped: Counts,
}

#[cfg(test)]
thread_local! {
    /// How many times this thread read the scores of all tables, and how many times the ones of `related`
    pub static READS: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// The number of Unicode characters, or None for text that `ngram` cannot hold.
fn characters(text: &[u16]) -> Option<usize> {
    let mut count = 0;
    for ch in char::decode_utf16(text.iter().copied()) {
        if ch.ok()? == '\0' {
            return None;
        }
        count += 1;
    }
    Some(count)
}

impl Learning {
    fn raise(&mut self, context: &[u16], word: &[u16], score: i32) {
        let value = self.rows.entry((context.to_vec(), word.to_vec())).or_default();
        *value = score.min(LIMIT).max(*value);
    }

    /// Add a row of a table.
    pub fn row(&mut self, table: &str, code: &[u16], word: &[u16], score: i32) {
        let same = |text: &str, found: &[u16]| text.encode_utf16().eq(found.iter().copied());
        let supplied = SUPPLIED.iter().find(|(c, w, _)| same(c, code) && same(w, word));
        let score = score.saturating_sub(supplied.map_or(0, |s| s.2));
        if score <= 0 {
            return;
        }
        // The place in the list of this code. Each list keeps its own numbers, so no order changes.
        if characters(word).is_some_and(|count| count > 0) && characters(code).is_some_and(|count| count > 0) {
            let value = self.places.entry((uses::order(table, code), word.to_vec())).or_default();
            *value = score.min(LIMIT).max(*value);
        }
        match characters(word) {
            None | Some(0) => {}
            Some(1) => self.skipped.characters += 1,
            Some(count) if !PHRASE.contains(&count) => self.skipped.long += 1,
            Some(_) if reserved(word) => self.skipped.signs += 1,
            Some(_) => self.raise(&[], word, score),
        }
    }

    /// Add a row of `related`.
    pub fn pair(&mut self, first: &[u16], second: &[u16], score: i32) {
        if score <= 0 || [first, second].into_iter().any(|text| matches!(characters(text), None | Some(0))) {
            return;
        }
        // The next words after 3C店 are the ones after 店.
        let first = pairs::first(first);
        if pairs::valid(first, second) {
            let (context, word) = pairs::row(first, second);
            self.raise(&context, &word, score);
        }
    }

    /// Read the learning of a LIME database. The scores from before the last reset do not count. See `forget`.
    pub fn read(db: &Connection) -> Result<Self> {
        let mut result = Self::read_all(db)?;
        if let Some(base) = State::read_key(db, BASE)? {
            result.own.retain(|key| base.score(key).is_none());
            result.rows.retain(|key, score| {
                *score -= base.score(key).unwrap_or(0);
                *score > 0
            });
        }
        // The key has the context, so the base of a table fits only its own places.
        for table in TABLES {
            if let Some(base) = State::read_key(db, &places_key(table))? {
                result.places.retain(|key, score| {
                    *score -= base.score(key).unwrap_or(0);
                    *score > 0
                });
            }
        }
        Ok(result)
    }

    /// Read all scores. The number of columns is different on Android and iOS.
    fn read_all(db: &Connection) -> Result<Self> {
        let mut result = Self::default();
        result.read_tables(db)?;
        result.read_related(db)?;
        Ok(result)
    }

    fn read_tables(&mut self, db: &Connection) -> Result<()> {
        #[cfg(test)]
        READS.set(READS.get() + 1);
        for table in TABLES {
            // `<table>_user` is an old copy of learned rows. It counts only if its table has no rows.
            let user = format!("{table}_user");
            let name = if common::filled(db, "main", table)? { table } else { &user };
            self.read_table(db, "main", name, table)?;
        }
        Ok(())
    }

    fn read_related(&mut self, db: &Connection) -> Result<()> {
        #[cfg(test)]
        READS.set(READS.get() + 1);
        if let Some([score, _]) = common::pair_scores(db, "main")? {
            let sql = format!(
                "SELECT pword,cword,min({score},1000000) FROM main.related
                WHERE typeof({score})='integer' AND {score}>0 AND typeof(pword)='text' AND typeof(cword)='text'{}",
                common::live(db, "main", "related")?
            );
            let sql = CString::new(sql).map_err(|_| 1)?;
            let mut stmt = db.once(&sql)?;
            while stmt.next()? {
                self.pair(&stmt.text(0)?, &stmt.text(1)?, stmt.int(2));
            }
            drop(stmt);
            for pair in merge::pairs::of_user(db)? {
                // The same first text as in `pair`. Otherwise a used pair looks like one without a use.
                let first = pairs::first(&pair.0);
                let (context, word) = pairs::row(first, &pair.1);
                if pairs::valid(first, &pair.1) && !self.rows.contains_key(&(context.into(), word.into())) {
                    self.own.insert((first.into(), pair.1));
                }
            }
        }
        Ok(())
    }

    /// Read the scores of `table` in the database `schema`. The rows get the name `name`.
    fn read_table(&mut self, db: &Connection, schema: &str, table: &str, name: &str) -> Result<()> {
        if common::columns(db, schema, table, &["code", "word", "score"])?.len() < 3 {
            return Ok(());
        }
        // The limit is above LIMIT, so the subtraction of a supplied score stays correct.
        let sql = format!(
            "SELECT coalesce(code,''),word,min(score,2000000) FROM {schema}.[{table}]
            WHERE typeof(score)='integer' AND score>0 AND typeof(word)='text'{}",
            common::live(db, schema, table)?
        );
        let sql = CString::new(sql).map_err(|_| 1)?;
        let mut stmt = db.once(&sql)?;
        while stmt.next()? {
            self.row(name, &stmt.text(0)?, &stmt.text(1)?, stmt.int(2));
        }
        Ok(())
    }

    /// Write the rows into `ngram`, and the pairs without a use into `pair_decision`. The caller owns the transaction. `basescore` and `customorder` stay.
    /// Return the numbers of new and of changed rows.
    pub fn write(&self, db: &mut Connection) -> Result<(i32, i32)> {
        let numbers = |db: &Connection| -> Result<[i32; 2]> {
            Ok([db.number(c"SELECT count(*) FROM main.ngram")?, db.number(c"SELECT total_changes()")?])
        };
        let before = numbers(db)?;
        write_rows(db, &self.rows)?;
        let after = numbers(db)?;
        write_rows(db, &self.places)?;
        pairs::keep(db, self.own.iter())?;
        let added = after[0] - before[0];
        Ok((added, after[1] - before[1] - added))
    }

    /// The number of rows with a larger score than in `ngram`. Released LIME learned them after the
    /// conversion, or the user deleted them in `ngram`.
    pub fn behind(&self, db: &mut Connection) -> Result<i32> {
        let mut result = 0;
        for (key, score) in &self.rows {
            result += i32::from(is_behind(db, key, *score)?);
        }
        Ok(result)
    }

    /// Keep only the rows with a larger score than in `ngram`.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn keep_behind(&mut self, db: &mut Connection) -> Result<()> {
        let mut rows = HashMap::new();
        for (key, score) in self.rows.drain() {
            if is_behind(db, &key, score)? {
                rows.insert(key, score);
            }
        }
        self.rows = rows;
        Ok(())
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn len(&self) -> i32 {
        self.rows.len() as i32
    }

    pub fn counts(&self) -> Counts {
        let phrases = self.rows.keys().filter(|(context, _)| context.is_empty()).count();
        Counts { phrases, pairs: self.rows.len() - phrases, own: self.own.len(), ..self.skipped }
    }
}

/// Give each row at least this count.
fn write_rows(db: &mut Connection, rows: &HashMap<Key, i32>) -> Result<()> {
    for ((context, word), score) in rows {
        let score: Vec<_> = score.to_string().encode_utf16().collect();
        db.query(
            c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,CAST(? AS INTEGER))
            ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore WHERE excluded.userscore>userscore",
            &[context, word, &score],
        )?
        .finish()?;
    }
    Ok(())
}

fn is_behind(db: &mut Connection, (context, word): &Key, score: i32) -> Result<bool> {
    let mut stmt = db.query(c"SELECT userscore FROM main.ngram WHERE context=? AND word=?", &[context, word])?;
    Ok(!stmt.next()? || stmt.int(0) < score)
}

fn read_identity(db: &Connection, table: &str) -> Result<Option<Vec<u16>>> {
    if !common::exists(db, "main", table)? {
        return Ok(None);
    }
    let sql = format!("SELECT value FROM main.{table} WHERE key='lime_learning' AND value IS NOT NULL");
    let sql = CString::new(sql).map_err(|_| 1)?;
    let mut stmt = db.once(&sql)?;
    Ok(if stmt.next()? { Some(stmt.text(0)?) } else { None })
}

/// The learning of the tables is in `ngram`: the file has version 106, or a test version converted it. A restore of another
/// file of tables then changes only one of the two values.
pub fn converted(db: &Connection) -> Result<bool> {
    converted_into(db, db)
}

/// The same for a package of a test version, which has the learning in a second file
pub fn converted_into(lime: &Connection, learning: &Connection) -> Result<bool> {
    if lime.number(c"PRAGMA main.user_version")? >= common::VERSION {
        return Ok(true);
    }
    let found = read_identity(lime, LIME_TABLE)?;
    Ok(found.is_some() && found == read_identity(learning, "metadata")?)
}

/// The identity of the conversion in a database with `ngram`.
pub fn identity(db: &Connection) -> Result<String> {
    Ok(read_identity(db, "metadata")?.map_or(String::new(), |t| String::from_utf16_lossy(&t)))
}

fn new_identity() -> Vec<u16> {
    format!("{RULES}-{:016x}{:016x}", random(), random()).encode_utf16().collect()
}

/// The table for the identity in `lime.db`. Released LIME ignores it.
const LIME_TABLE: &str = "lime_core";

/// Convert the learning of a LIME installation one time, in one transaction. Another connection can use the database. The
/// read comes before the lock. A score that LIME writes after it is new for the next `update`.
/// Return None if there is nothing to convert. DIME does not use this function.
///
/// This is the upgrade of a LIME file to version 106, which the transaction writes last. A file below 105 waits, because LIME
/// raises it to 105 first. A file that a test version converted takes only the scores that grew. A file of 106 only gets a
/// missing column or table again.
pub fn convert(db: &mut Connection) -> Result<Option<(Counts, i32, i32)>> {
    crate::first_model::forget_missing(db)?;
    let version = db.number(c"PRAGMA main.user_version")?;
    if version < common::TABLES_VERSION {
        return Ok(None);
    }
    if version >= common::VERSION {
        common::complete_open(db)?;
        return Ok(None);
    }
    if converted(db)? {
        let found = grown(db, true)?;
        return Ok(Some((Counts::default(), found.added, found.changed)));
    }
    let rows = Learning::read(db)?;
    let mut state = State::default();
    state.raise(&rows);
    let deleted = Deleted::find(db)?;
    let hidden = deleted.pairs(db)?;
    let mut written = (0, 0);
    db.write(|db| {
        common::add_ngram(db)?;
        common::complete(db)?;
        written = rows.write(db)?;
        pairs::hide(db, hidden.iter())?;
        state.write(db)?;
        deleted.0.write_key(db, DELETED)?;
        crate::learn::changed(db)?;
        stamp(db)?;
        #[cfg(test)]
        tests::step("converted");
        Ok(())
    })?;
    Ok(Some((Counts { deleted: deleted.0.0.len(), ..rows.counts() }, written.0, written.1)))
}

/// The last write of the upgrade
fn stamp(db: &mut Connection) -> Result<()> {
    db.execute(c"PRAGMA main.user_version=106", &[])
}

/// A file of DIME gets version 106: the present scores of its tables are the base, so that a later `update` takes only new
/// scores. It writes no row of `ngram`, see `forget`. The caller owns the transaction.
pub fn keep_dime_base(db: &mut Connection) -> Result<()> {
    keep_all_as_base(db, false)
}

/// The supplied pairs that the user deleted in LIME 6. The model can have them, and a deleted pair stays away.
///
/// The library has no text of the supplied pairs, only their places in the list. `lime_core` keeps the place of each deleted pair and
/// the number of rows of its list in the form of `State`. The text comes from the model, because only a pair of the model can
/// appear. So this work is necessary again for each new model.
pub struct Deleted(State);

impl Deleted {
    /// Read the places, or find them the first time. The table `related` must not have a later list yet.
    fn find(db: &Connection) -> Result<Self> {
        if let Some(known) = State::read_key(db, DELETED)? {
            return Ok(Self(known));
        }
        let (rows, places) = merge::pairs::deleted_by_user(db)?;
        Ok(Self(State(places.into_iter().map(|place| (place, rows as i32)).collect())))
    }

    /// The deleted pairs that this model has. `model` can be another file.
    pub fn in_model(db: &Connection, model: &Connection) -> Result<Vec<Key>> {
        Self(State::read_key(db, DELETED)?.unwrap_or_default()).pairs(model)
    }

    /// The pairs of the model with these places: a row with a context, or two parts of a phrase. If two pairs fit one place, it is
    /// not certain which one the user deleted, so both stay.
    fn pairs(&self, db: &Connection) -> Result<Vec<Key>> {
        let Some(rows) = self.0.0.values().next().map(|rows| *rows as u64) else { return Ok(Vec::new()) };
        if !common::exists(db, "main", "ngram")? {
            return Ok(Vec::new());
        }
        let mut found: HashMap<u64, HashSet<(String, String)>> = HashMap::new();
        let mut look = |first: &str, second: &str| {
            let place = merge::pairs::place_of(rows, first, second);
            if self.0.0.contains_key(&place) {
                found.entry(place).or_default().insert((first.into(), second.into()));
            }
        };
        // The other contexts start with a sign.
        let mut stmt = db.once(c"SELECT context,word FROM main.ngram WHERE context='' OR context>='\u{3400}'")?;
        let mut number = 0_usize;
        while stmt.next()? {
            number += 1;
            if number % 4096 == 0 {
                crate::progress::again()?;
            }
            let (context, word) = (String::from_utf16_lossy(&stmt.text(0)?), String::from_utf16_lossy(&stmt.text(1)?));
            if context.is_empty() {
                word.char_indices().skip(1).for_each(|(at, _)| look(&word[..at], &word[at..]));
            } else {
                look(&context, &word);
            }
        }
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let single = found.into_values().filter(|pairs| pairs.len() == 1).flatten();
        Ok(single.map(|(first, second)| (wide(&first), wide(&second))).filter(|(first, second)| pairs::valid(first, second)).collect())
    }

    /// Keep the places before an update changes `related`.
    pub fn keep(db: &mut Connection) -> Result<()> {
        if State::read_key(db, DELETED)?.is_some() || !common::filled(db, "main", "related")? {
            return Ok(());
        }
        let deleted = Self::find(db)?;
        db.write(|db| deleted.0.write_key(db, DELETED))
    }

    /// The deleted pairs of a package of LIME 6, or None if the user deleted none. LIME 7 writes a decision for each pair instead.
    pub fn of_package(db: &Connection) -> Result<Option<Self>> {
        let deleted = Self::find(db)?;
        Ok((!deleted.0.0.is_empty()).then_some(deleted))
    }

    /// Hide the deleted pairs of a package. The decisions of LIME 6 have no time, so a present decision stays. A pair stays too if the
    /// user of the target uses it, because a merge must not remove a learned word. Return the number of hidden pairs. The caller owns the
    /// transaction.
    pub fn hide_unused(&self, db: &mut Connection) -> Result<i32> {
        let mut hidden = self.pairs(db)?;
        if hidden.is_empty() {
            return Ok(0);
        }
        let mut added = HashSet::new();
        let mut stmt = db.once(c"SELECT word FROM main.ngram WHERE customorder IS NOT NULL AND customorder NOT IN (-2,-3)")?;
        while stmt.next()? {
            added.insert(stmt.text(0)?);
        }
        drop(stmt);
        let mut used = HashSet::new();
        for (first, second) in &hidden {
            let phrase = [&first[..], second].concat();
            // `@>` has the uses of a typed text after another one.
            let sql = c"SELECT 1 FROM main.ngram WHERE userscore>0 AND (context=?1 AND word=?2 OR context=?4 AND word=?2 OR context='' AND word=?3)";
            let typed = uses::typed_after(first);
            let (context, word) = pairs::row(first, second);
            if added.contains(&phrase) || db.query(sql, &[&context, &word, &phrase, &typed])?.next()? {
                used.insert((first.clone(), second.clone()));
            }
        }
        hidden.retain(|pair| !used.contains(pair));
        pairs::hide(db, hidden.iter())?;
        Ok(hidden.len() as i32)
    }

    /// Hide the deleted pairs of a new model. A present decision stays.
    pub fn hide(db: &mut Connection) -> Result<()> {
        let hidden = Self::in_model(db, db)?;
        if hidden.is_empty() { Ok(()) } else { db.write(|db| pairs::hide(db, hidden.iter())) }
    }
}

/// Write the marker of the conversion. The caller owns the transaction, and `lime_core` exists.
fn write_identity(db: &mut Connection) -> Result<()> {
    let identity = new_identity();
    db.execute(c"INSERT OR REPLACE INTO main.metadata(key,value) VALUES('lime_learning',?)", &[&identity])?;
    db.execute(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES('lime_learning',?)", &[&identity])
}

/// A reset removed the learning from `ngram`. The scores in the tables stay, because they also give the order of the words
/// there. Keep the present scores as a base, also for the places in the lists, so that only a later use counts, and mark the file as
/// converted. The base never gets smaller. The caller owns the transaction.
pub fn forget(db: &mut Connection) -> Result<()> {
    keep_all_as_base(db, true)
}

fn keep_all_as_base(db: &mut Connection, reset: bool) -> Result<()> {
    // A reset removed the decisions about the pairs. An upgrade keeps a present list.
    if common::filled(db, "main", "related")? && (reset || State::read_key(db, DELETED)?.is_none()) {
        // The reset removed the decisions about the pairs too.
        State::default().write_key(db, DELETED)?;
    }
    let mut rows = Learning::read_all(db)?;
    // `read_tables` reads the copy of the user only without a row in the table. A later deletion of the table must not bring it back.
    for table in TABLES {
        let user = format!("{table}_user");
        if common::exists(db, "main", &user)? && common::filled(db, "main", table)? {
            rows.read_table(db, "main", &user, table)?;
        }
    }
    let mut places: BTreeMap<String, Vec<(u64, i32)>> = BTreeMap::new();
    for (key, score) in &rows.places {
        if let Some((table, _)) = uses::place(&key.0) {
            places.entry(table).or_default().push((hash(key), *score));
        }
    }
    for (table, scores) in places {
        let mut base = State::read_key(db, &places_key(&table))?.unwrap_or_default();
        base.add(scores.into_iter());
        base.write_key(db, &places_key(&table))?;
    }
    // An upgrade writes the state also without a score. Without a state, `update` takes no new word.
    if reset && rows.rows.is_empty() && rows.own.is_empty() {
        return Ok(());
    }
    let mut base = State::read_key(db, BASE)?.unwrap_or_default();
    for (key, score) in &rows.rows {
        let value = base.0.entry(hash(key)).or_default();
        *value = (*value).max(*score);
    }
    base.write_key(db, BASE)?;
    // The score 0 shows that the row was there, so a pair of the user without a use does not come back.
    let keys = rows.rows.keys().chain(&rows.own);
    State(keys.map(|key| (hash(key), 0)).collect()).write(db)?;
    if !reset || converted(db)? { Ok(()) } else { write_identity(db) }
}

/// The user emptied the list of the pairs. The rows of `related` stay, so their present scores become the base, as in `forget`. A
/// pair without a use has the base 0. The phrases do not change, and a file from before the conversion still needs it. The caller
/// owns the transaction.
pub fn forget_pairs(db: &mut Connection) -> Result<()> {
    let mut rows = Learning::default();
    rows.read_related(db)?;
    keep_as_base(db, &rows, |_| true)
}

/// The same for some phrases and pairs. This reads each table one time for all of them. The caller owns the transaction.
pub fn forget_rows(db: &mut Connection, wanted: &HashSet<Key>) -> Result<()> {
    let mut rows = Learning::default();
    if wanted.iter().any(|(context, _)| context.is_empty()) {
        rows.read_tables(db)?;
    }
    if wanted.iter().any(|(context, _)| !context.is_empty()) {
        rows.read_related(db)?;
    }
    keep_as_base(db, &rows, |key| wanted.contains(key))
}

/// The present scores of these phrases and pairs become the base.
fn keep_as_base(db: &mut Connection, rows: &Learning, wanted: impl Fn(&Key) -> bool) -> Result<()> {
    let found = rows.rows.iter().filter(|(key, _)| wanted(key)).map(|(key, score)| (hash(key), *score));
    let found: Vec<_> = found.chain(rows.own.iter().filter(|key| wanted(key)).map(|key| (hash(key), 0))).collect();
    if found.is_empty() {
        return Ok(());
    }
    let mut base = State::read_key(db, BASE)?.unwrap_or_default();
    base.add(found.iter().copied());
    base.write_key(db, BASE)?;
    // The state has the scores after the subtraction of the base.
    let Some(mut state) = State::read(db)? else { return Ok(()) };
    state.0.extend(found.into_iter().map(|(hash, _)| (hash, 0)));
    state.write(db)
}

/// The key of the scores of a table at the last deletion of its places or at the last reset, in the form of `State`
fn places_key(table: &str) -> String {
    format!("lime_forgotten_scores/{table}")
}

/// The user deleted the places of one table, see `crate::forget`. If the table still has scores, they become the base, so that only
/// a larger score counts later. The phrases have another base (`BASE`), because their count is for all tables. The caller owns the
/// transaction.
pub fn forget_places(db: &mut Connection, table: &str) -> Result<()> {
    let mut rows = Learning::default();
    for source in [table, &format!("{table}_user")] {
        rows.read_table(db, "main", source, table)?;
    }
    // An empty table needs no base. Scores that come later are from an import.
    if rows.places.is_empty() {
        return drop_base(db, table);
    }
    State(rows.places.iter().map(|(place, score)| (hash(place), *score)).collect()).write_key(db, &places_key(table))
}

fn drop_base(db: &Connection, table: &str) -> Result<()> {
    db.execute(c"DELETE FROM main.lime_core WHERE key=?", &[&places_key(table).encode_utf16().collect::<Vec<_>>()])
}

/// The counts of some places of one table changed, see `crate::forget`. Each place has its code and its word. The old scores in the table
/// become the base, so that only a larger one counts later. The base never gets smaller. The caller owns the transaction.
pub fn forget_some_places(db: &mut Connection, table: &str, places: &[Key]) -> Result<()> {
    let mut rows = Learning::default();
    for source in [table, &format!("{table}_user")] {
        if common::columns(db, "main", source, &["code", "word", "score"])?.len() == 3 {
            let sql = format!("SELECT min(max(score),2000000) FROM main.[{source}] WHERE code=? AND word=? AND typeof(score)='integer'");
            let sql = CString::new(sql).map_err(|_| 1)?;
            for (code, word) in places {
                let mut stmt = db.query(&sql, &[code, word])?;
                if stmt.next()? {
                    rows.row(table, code, word, stmt.int(0));
                }
            }
        }
    }
    if rows.places.is_empty() {
        return Ok(());
    }
    let mut base = State::read_key(db, &places_key(table))?.unwrap_or_default();
    base.add(rows.places.iter().map(|(place, score)| (hash(place), *score)));
    base.write_key(db, &places_key(table))
}

/// DIME 2.0 orders a list by the score in the table. So the copy for a package gets the counts of these places as scores, larger or
/// smaller. The other rows of the same codes get their present count too. Otherwise the new number of one row would change the order
/// of rows that the user did not change, because their later uses are only in `ngram`.
///
/// - A row that the user changed, or that had a score, keeps at least 1: DIME and LIME take a word of the user from a package only if it
///   has a score.
/// - A score that is larger than the base has a use that `ngram` does not know yet, see `update`. It counts.
/// - The number is only for the place. For a phrase, the state gets the new score, so no later `update` takes it as uses of the
///   phrase. Without a state, the score of a phrase does not get larger.
///
/// The caller owns the transaction.
pub fn write_scores(db: &mut Connection, places: impl Iterator<Item = Key>) -> Result<()> {
    let mut codes: BTreeMap<(String, Vec<u16>), HashSet<Vec<u16>>> = BTreeMap::new();
    for (context, word) in places {
        if let Some(place) = uses::place(&context) {
            codes.entry(place).or_default().insert(word);
        }
    }
    let old = if converted(db)? { State::read(db)? } else { None };
    let mut state = old.clone();
    for ((table, code), changed) in &codes {
        let base = State::read_key(db, &places_key(table))?.unwrap_or_default();
        let context = uses::order(table, code);
        for source in [table.clone(), format!("{table}_user")] {
            if common::columns(db, "main", &source, &["code", "word", "score"])?.len() < 3 {
                continue;
            }
            let sql = format!(
                "SELECT rowid,word,CASE WHEN typeof(score)='integer' THEN max(0,min(score,2000000)) ELSE 0 END,
                coalesce((SELECT userscore FROM main.ngram WHERE context=?2 AND word=t.word),0) FROM main.[{source}] AS t WHERE code=?1 AND typeof(word)='text'{}",
                common::live(db, "main", &source)?
            );
            let mut stmt = db.query(&CString::new(sql).map_err(|_| 1)?, &[code, &context])?;
            let mut rows = Vec::new();
            while stmt.next()? {
                rows.push((stmt.int(0), stmt.text(1)?, stmt.int(2), stmt.int(3)));
            }
            drop(stmt);
            for (row, word, score, count) in rows {
                let least = i32::from(score > 0 || changed.contains(&word));
                let place = (context.clone(), word);
                let new = count.max(score - base.score(&place).unwrap_or(0)).max(least);
                // The same limit as in `Learning::row`
                if new > score && characters(&place.1).is_some_and(|count| PHRASE.contains(&count)) {
                    let Some(state) = &mut state else { continue };
                    state.add([(hash(&(Vec::new(), place.1)), new)].into_iter());
                }
                if new != score {
                    common::run(db, &format!("UPDATE main.[{source}] SET score={new} WHERE rowid={row}"))?;
                }
            }
        }
    }
    match state {
        Some(state) if Some(&state) != old.as_ref() => state.write(db),
        _ => Ok(()),
    }
}

/// The user merges the package in `schema` on purpose. Its scores count, also after a deletion or a change of a place here. The old
/// scores in the own tables do not. If the package has a base, its scores up to the base do not count here either. `before` is the
/// learning before the merge of the tables. The caller owns the transaction.
pub fn merge_places(db: &mut Connection, before: &Learning, schema: &str) -> Result<()> {
    write_rows(db, &before.places)?;
    for table in TABLES {
        let key = places_key(table);
        let (own, other) = (State::read_key(db, &key)?, State::read_key_in(db, schema, &key)?);
        if own.is_none() && other.is_none() {
            continue;
        }
        let (mut base, other) = (own.unwrap_or_default(), other.unwrap_or_default());
        let mut rows = Learning::default();
        // DIME keeps the table of a LIME user with the start `lime_`.
        for source in [table.to_string(), format!("lime_{table}")] {
            let copy = format!("{source}_user");
            rows.read_table(db, schema, if common::filled(db, schema, &source)? { &source } else { &copy }, table)?;
        }
        // `State::after_merge` writes the places without a base.
        rows.places.retain(|place, score| {
            *score -= other.score(place).unwrap_or(0);
            *score > 0 && base.score(place).is_some()
        });
        write_rows(db, &rows.places)?;
        if !other.0.is_empty() {
            base.add(other.0.into_iter());
            base.write_key(db, &key)?;
        }
    }
    Ok(())
}

/// The scores of the learned rows of the tables at the last run of a function here. A row with a larger score is new.
/// Without this state, a word that the user removed from the learning file looks like a new word.
///
/// `lime_core` has it as text: the version `1:`, and pairs of LEB128 numbers in hexadecimal digits, sorted. The first
/// number is the difference to the hash before, and the second one is the score. It has no word of the user.
#[derive(Clone, Default, PartialEq)]
pub struct State(BTreeMap<u64, i32>);

const STATE: &str = "1:";
/// The key of the present state in `lime_core`
const SCORES: &str = "lime_scores";
/// The key of the scores at the last reset, in the same form
const BASE: &str = "lime_reset";
/// The key of the pairs that the user deleted in LIME 6. See `Deleted`.
const DELETED: &str = "lime_deleted";

fn hash((context, word): &Key) -> u64 {
    let text = |text: &[u16]| String::from_utf16_lossy(text);
    let hash = Sha256::new().chain_update(text(context)).chain_update([0]).chain_update(text(word)).finalize();
    hash[..8].iter().fold(0, |value, byte| value << 8 | u64::from(*byte))
}

impl State {
    /// Return `None` for a database without a state, for example after a conversion by lime-core 0.2.0, and for damaged data.
    pub fn read(lime: &Connection) -> Result<Option<Self>> {
        Self::read_key(lime, SCORES)
    }

    fn read_key(lime: &Connection, key: &str) -> Result<Option<Self>> {
        Self::read_key_in(lime, "main", key)
    }

    fn read_key_in(lime: &Connection, schema: &str, key: &str) -> Result<Option<Self>> {
        if !common::exists(lime, schema, LIME_TABLE)? {
            return Ok(None);
        }
        let sql = format!("SELECT value FROM {schema}.lime_core WHERE key='{key}' AND typeof(value)='text'");
        let sql = CString::new(sql).map_err(|_| 1)?;
        let mut stmt = lime.once(&sql)?;
        Ok(if stmt.next()? { Self::parse(&String::from_utf16_lossy(&stmt.text(0)?)) } else { None })
    }

    fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix(STATE)?.as_bytes();
        let mut data = digits.chunks(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).peekable();
        let (mut result, mut last) = (BTreeMap::new(), 0_u64);
        while data.peek().is_some() {
            let mut next = || {
                let mut value = 0_u64;
                for shift in (0..64).step_by(7) {
                    let byte = data.next()??;
                    value |= u64::from(byte & 127) << shift;
                    if byte < 128 {
                        return Some(value);
                    }
                }
                None
            };
            last = last.checked_add(next()?)?;
            result.insert(last, i32::try_from(next()?).ok()?);
        }
        (digits.len() % 2 == 0).then_some(Self(result))
    }

    fn text(&self) -> String {
        let (mut text, mut last) = (STATE.to_string(), 0);
        for (hash, score) in &self.0 {
            for mut value in [hash - last, *score as u64] {
                while value > 127 {
                    text += &format!("{:02x}", value as u8 | 128);
                    value >>= 7;
                }
                text += &format!("{value:02x}");
            }
            last = *hash;
        }
        text
    }

    /// The caller owns the transaction.
    fn write(&self, lime: &mut Connection) -> Result<()> {
        self.write_key(lime, SCORES)
    }

    fn write_key(&self, lime: &mut Connection, key: &str) -> Result<()> {
        lime.execute(c"CREATE TABLE IF NOT EXISTS main.lime_core(key TEXT PRIMARY KEY, value TEXT)", &[])?;
        let text: Vec<_> = self.text().encode_utf16().collect();
        let key: Vec<_> = key.encode_utf16().collect();
        lime.execute(c"INSERT OR REPLACE INTO main.lime_core(key,value) VALUES(?,?)", &[&key, &text])
    }

    fn score(&self, key: &Key) -> Option<i32> {
        self.0.get(&hash(key)).copied()
    }

    /// Keep the larger score of each row.
    fn add(&mut self, scores: impl Iterator<Item = (u64, i32)>) {
        for (hash, score) in scores {
            let value = self.0.entry(hash).or_default();
            *value = (*value).max(score);
        }
    }

    fn raise(&mut self, rows: &Learning) {
        for (key, score) in &rows.rows {
            let value = self.0.entry(hash(key)).or_default();
            *value = (*value).max(*score);
        }
        // The score 0 is for a pair without a use.
        for key in &rows.own {
            self.0.entry(hash(key)).or_default();
        }
    }

    /// A merge wrote its scores into the tables and also into `ngram`, so they are not new. A row that was
    /// new before the merge stays new. A package of DIME 2.0 can have scores without the places in the lists, so the merge
    /// also writes the places. The caller owns the transaction.
    pub fn after_merge(before: &Learning, lime: &mut Connection) -> Result<()> {
        let mut rows = Learning::read(lime)?;
        write_rows(lime, &rows.places)?;
        let Some(mut state) = Self::read(lime)? else { return Ok(()) };
        rows.rows.retain(|key, _| before.rows.get(key).is_none_or(|score| state.score(key).is_some_and(|old| *score <= old)));
        // The next `update` takes the new pairs without a use.
        rows.own.clear();
        let old = state.clone();
        state.raise(&rows);
        if state == old { Ok(()) } else { state.write(lime) }
    }
}

/// The words with the mark of a blocked phrase or of a replaced phrase
fn removed(db: &Connection) -> Result<HashSet<Vec<u16>>> {
    let mut words = HashSet::new();
    let mut stmt = db.once(c"SELECT word FROM main.ngram WHERE context>='@' AND context<'A' AND customorder IN (-2,-3)")?;
    while stmt.next()? {
        words.insert(stmt.text(0)?);
    }
    Ok(words)
}

/// The numbers of an update: new rows, changed rows, and rows that are only in the tables
pub struct Update {
    pub added: i32,
    pub changed: i32,
    pub left: i32,
}

/// Take the words that came into the tables after the conversion. The database must be converted. `ngram` gets the larger
/// score, because one use can be in both places. A word that the user removed stays out:
/// - A word of the state without a use in `ngram` was there before.
/// - A word can have a mark, or a row without a use. A row with an import order or a base score says nothing.
///
/// Without a state, no missing word is certain, so all of them stay out.
pub fn update(db: &mut Connection) -> Result<Update> {
    grown(db, false)
}

/// `update`. With `upgrade`, the same transaction also raises the file to version 106.
fn grown(db: &mut Connection, upgrade: bool) -> Result<Update> {
    let (rows, state) = (Learning::read(db)?, State::read(db)?);
    let mut next = state.clone().unwrap_or_default();
    next.raise(&rows);
    let removed = removed(db)?;
    let mut new = Learning::default();
    for (key, score) in &rows.rows {
        // A pair without a use has the score 0. Its first use is new.
        let before = state.as_ref().and_then(|state| state.score(key)).filter(|score| *score > 0);
        if before.is_some_and(|before| *score <= before) || key.0.is_empty() && removed.contains(&key.1) {
            continue;
        }
        let mut stmt = db.query(
            c"SELECT userscore,customorder>0 OR basescore IS NOT NULL FROM main.ngram WHERE context=? AND word=?",
            &[&key.0, &key.1],
        )?;
        let take = match stmt.next()?.then(|| (stmt.int(0), stmt.int(1) != 0)) {
            Some((uses, _)) if uses > 0 => uses < *score,
            Some((_, other)) => other && before.is_none() && state.is_some(),
            None => before.is_none() && state.is_some(),
        };
        if take {
            new.rows.insert(key.clone(), *score);
        }
    }
    if let Some(state) = &state {
        new.own = rows.own.iter().filter(|key| state.score(key).is_none()).cloned().collect();
    }
    for (key, score) in &rows.places {
        if is_behind(db, key, *score)? {
            new.places.insert(key.clone(), *score);
        }
    }
    let mut written = (0, 0);
    if upgrade || !new.rows.is_empty() || !new.places.is_empty() || state.as_ref() != Some(&next) {
        db.write(|db| {
            if upgrade {
                common::add_ngram(db)?;
                common::complete(db)?;
            }
            written = new.write(db)?;
            next.write(db)?;
            crate::learn::changed(db)?;
            if upgrade { stamp(db) } else { Ok(()) }
        })?;
    }
    Ok(Update { added: written.0, changed: written.1, left: rows.behind(db)? })
}

#[cfg(test)]
mod tests;
