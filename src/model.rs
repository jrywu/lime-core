//! DIME v3 model storage. The host selects the profile, seed, and access policy.
#[cfg(test)]
pub(crate) use crate::common::{ANY_GENERATION, OUTDATED};
pub(crate) use crate::common::{current, generation, set_generation};
pub use crate::entry::{Entry, Rows};
pub(crate) use crate::entry::FORGET_ANY;
use crate::next::{self, Next};
use crate::selection::Dictionary;
use crate::{cj, phrases};
use crate::sqlite::{Connection, Result, Statement};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(test)]
pub(crate) mod tests;

impl Entry {
    fn read(stmt: &Statement<'_>, index: i32) -> Self {
        Self {
            base: stmt.base(index),
            uses: stmt.int(index + 1),
            order: stmt.int(index + 2),
        }
    }
}

pub struct Model {
    pub db: Connection,
    pub valid: bool,
    pub(crate) read_only: bool,
    /// The folder with the database. It contains the maintenance lock.
    pub(crate) folder: PathBuf,
    /// The generation of the last read. A restore and a table import change it.
    pub(crate) generation: i32,
    version: i32,
    pub(crate) cache: Cache,
    /// A read transaction is open. Without it, a different connection can change the rows between two scans.
    reading: bool,
}

/// The rows that the graph read, and the phrases that the user removed. A change of the data clears all of them.
#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<(Vec<u16>, Vec<u16>), Entry>,
    /// The results of `scan`. A key reads most contexts of the keys before it again.
    scans: HashMap<(Vec<u16>, Vec<u16>), Rows>,
    /// The number of rows in `scans`
    scanned: usize,
    blocked: Option<HashSet<Vec<u16>>>,
    /// The phrases that the user added. Only the next words need them.
    added: Option<HashSet<Vec<u16>>>,
}

impl Cache {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// `scans` has no more rows than this. They use about 2 MB. An empty result counts as one row but uses more
/// memory, so the maximum is about 5 MB, when all results are empty.
const SCANNED: usize = 30_000;

/// Give the file a new name. If the new name exists, this call fails and changes nothing.
#[cfg(windows)]
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Give the file a new name. If the new name exists, this call fails and changes nothing.
#[cfg(target_vendor = "apple")]
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::ffi::{CString, c_char};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
    }
    const RENAME_EXCL: u32 = 4;
    let (from, to) = (CString::new(from.as_os_str().as_bytes())?, CString::new(to.as_os_str().as_bytes())?);
    if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Give the file a new name. If the new name exists, this call fails and changes nothing. Android does not permit the hard
/// link, so there it always fails. LIME makes its database itself.
#[cfg(not(any(windows, target_vendor = "apple")))]
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

// Publish only a complete copy. The copy of a different process that was first stays.
pub(crate) fn initialize(profile: &Path, seed: &Path) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut source = File::open(seed)?;
    if let Some(parent) = profile.parent() {
        fs::create_dir_all(parent)?;
    }
    let (tmp, mut output) = loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = profile.with_extension(format!("db.{}.{}", std::process::id(), n));
        match File::create_new(&path) {
            Ok(file) => break (path, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let copied = std::io::copy(&mut source, &mut output);
    drop(output);
    let renamed = copied.map(|_| rename_new(&tmp, profile));
    if !matches!(renamed, Ok(Ok(()))) {
        let _ = fs::remove_file(&tmp);
    }
    match renamed? {
        Err(_) if profile.exists() => Ok(()),
        result => result,
    }
}

// The mark -3 is an added phrase that a newer correction replaced. The host sees such a row as a row without a
// mark, and does not see it at all without a score. The host never sees a row with the mark -2 or with a mark of a
// later version.
const EXACT: &std::ffi::CStr =
    c"SELECT basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context=? AND word=?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3)";
const FOLLOWING: &std::ffi::CStr =
    c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context=?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3 AND (userscore>0 OR basescore IS NOT NULL))";
const BLOCKED: &std::ffi::CStr = c"SELECT word FROM ngram WHERE customorder=-2 AND substr(context,1,1)='@'";
const ADDED: &std::ffi::CStr = c"SELECT word FROM ngram WHERE (customorder=-1 OR customorder>0) AND substr(context,1,1)='@'";
const RANGE: &std::ffi::CStr =
    c"SELECT word,basescore,userscore,nullif(customorder,-3) FROM ngram WHERE context='' AND word>? AND word<?
    AND (customorder IS NULL OR customorder>=-1 OR customorder=-3 AND (userscore>0 OR basescore IS NOT NULL))";
/// The keys `-#e/xx` of a two-key code. The word is a pattern. FORGET_ANY accepts each character.
pub(crate) const FORGET: [u16; 4] = [b'-' as u16, b'#' as u16, b'e' as u16, b'/' as u16];
/// The keys `!#e/xx` of a phrase that the user replaced in the two-key mode. The row keeps the number
/// of shared uses at that time. The two-key mode ignores this number of uses.
pub(crate) const REPLACED: [u16; 4] = [b'!' as u16, b'#' as u16, b'e' as u16, b'/' as u16];

/// Remove the learned words of these keys that are different from the selection of the user. The row of a phrase
/// that the user added stays with the mark -3, so the selection wins and the list still has the phrase.
fn forget(db: &mut Connection, keys: &[u16], pattern: &[u16]) -> Result<()> {
    for prefix in [b'@', b'*', b'+'].map(u16::from) {
        let context = [&[prefix], keys].concat();
        let mut words = Vec::new();
        {
            let mut stmt = db.query(c"SELECT word FROM ngram WHERE context=? AND basescore IS NULL", &[&context])?;
            while stmt.next()? {
                words.push(stmt.text(0)?);
            }
        }
        for word in words.iter().filter(|word| !matches(pattern, word)) {
            db.query(c"DELETE FROM ngram WHERE context=? AND word=? AND customorder IS NULL", &[&context, word])?.finish()?;
            // A mark of a later version stays.
            db.query(
                c"UPDATE ngram SET userscore=0,customorder=CASE WHEN customorder>0 OR customorder=-1 THEN -3 ELSE customorder END
                WHERE context=? AND word=?",
                &[&context, word],
            )?
            .finish()?;
        }
    }
    Ok(())
}

/// Upgrade the model of version 1 or 2 with the attached database `seed`. The caller owns the
/// transaction and knows that the seed has the current model tables.
pub(crate) fn upgrade(db: &mut Connection) -> Result<()> {
    db.execute(c"INSERT INTO main.ngram(context,word,basescore)
        SELECT context,word,basescore FROM seed.ngram WHERE context LIKE '@%' OR context LIKE '~%'
        ON CONFLICT(context,word) DO UPDATE SET basescore=excluded.basescore", &[])?;
    db.execute(c"UPDATE main.metadata SET value='3' WHERE key='model'", &[])?;
    db.execute(c"PRAGMA main.user_version=3", &[])
}

fn matches(pattern: &[u16], word: &[u16]) -> bool {
    let characters = |text| char::decode_utf16::<Vec<u16>>(text).map(|c| c.unwrap_or('\u{fffd}'));
    let wanted: Vec<_> = characters(pattern.to_vec()).collect();
    let found: Vec<_> = characters(word.to_vec()).collect();
    let any = char::from(FORGET_ANY as u8);
    wanted.len() == found.len() && wanted.iter().zip(&found).all(|(w, f)| *w == any || w == f)
}

fn upper(head: &[u16]) -> Vec<u16> {
    [head, &[0xdbff, 0xdfff]].concat()
}

/// The words of the model together with the phrases that the user added. The mark of such a phrase is in the row with its keys.
struct Phrases<'a>(&'a mut Model);

impl Dictionary for Phrases<'_> {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        self.0.lookup(&[], word)
    }

    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        let mut rows = self.0.scan(context, head)?;
        if !context.is_empty() {
            return Ok(rows);
        }
        if self.0.cache.added.is_none() {
            let mut words = HashSet::new();
            let mut stmt = self.0.db.query(ADDED, &[])?;
            while stmt.next()? {
                words.insert(stmt.text(0)?);
            }
            drop(stmt);
            self.0.cache.added = Some(words);
        }
        let added = self.0.cache.added.iter().flatten();
        let mut added: HashSet<_> = added.filter(|word| word.len() > head.len() && word.starts_with(head)).collect();
        for (word, entry) in &mut rows {
            if added.remove(word) && entry.order == 0 {
                entry.order = -1;
            }
        }
        rows.extend(added.into_iter().map(|word| (word.clone(), Entry { order: -1, ..Entry::default() })));
        Ok(rows)
    }

    fn blocked(&self, phrase: &[u16]) -> bool {
        self.0.blocked(phrase)
    }
}

impl Model {
    pub fn open(path: &str, seed: &str, read_only: bool, first_use: bool) -> Result<Self> {
        let file = Path::new(path);
        if path.is_empty() || path.contains('\0') || seed.contains('\0') {
            return Err(14);
        }
        if first_use && !read_only && !file.exists() {
            initialize(file, Path::new(seed)).map_err(|_| 14)?;
        }
        let mut db = Connection::open(path, read_only)?;
        db.execute(c"PRAGMA busy_timeout=30", &[])?;
        if !read_only
            && matches!(db.number(c"PRAGMA user_version")?, 1 | 2)
            && Path::new(seed).is_file()
        {
            // A failed optional upgrade leaves the old model available.
            let seed: Vec<_> = seed.encode_utf16().collect();
            if db.execute(c"ATTACH DATABASE ? AS seed", &[&seed]).is_ok() {
                if crate::common::model_seed(&db) {
                    let _ = db.write(upgrade);
                }
                let _ = db.execute(c"DETACH DATABASE seed", &[]);
            }
        }
        db.query(EXACT, &[&[], &[]])?;
        Ok(Self {
            db,
            valid: true,
            read_only,
            folder: file.parent().unwrap_or(Path::new("")).to_path_buf(),
            generation: 0,
            version: -1,
            cache: Cache::default(),
            reading: false,
        })
    }

    pub fn begin(&mut self) -> Result<()> {
        self.db.execute(c"BEGIN", &[])?;
        let generation = match generation(&mut self.db) {
            Ok(generation) => generation,
            Err(e) => {
                let _ = self.end();
                return Err(e);
            }
        };
        let version = self.db.number(c"PRAGMA data_version").unwrap_or(-1);
        if version < 0
            || version != self.version
            || generation != self.generation
            || self.cache.entries.len() > 4096
        {
            self.cache.clear();
        }
        self.version = version;
        self.generation = generation;
        self.reading = true;
        Ok(())
    }

    pub fn end(&mut self) -> Result<()> {
        self.reading = false;
        self.db.execute(c"ROLLBACK", &[])
    }

    pub fn lookup(&mut self, context: &[u16], word: &[u16]) -> Result<Entry> {
        self.read_blocked()?;
        let key = (context.to_vec(), word.to_vec());
        if let Some(entry) = self.cache.entries.get(&key) {
            return Ok(*entry);
        }
        let mut stmt = self.db.query(EXACT, &[context, word])?;
        let entry = if stmt.next()? {
            Entry::read(&stmt, 0)
        } else {
            Entry::default()
        };
        self.cache.entries.insert(key, entry);
        Ok(entry)
    }

    fn read_blocked(&mut self) -> Result<()> {
        if self.cache.blocked.is_none() {
            let mut words = HashSet::new();
            let mut stmt = self.db.query(BLOCKED, &[])?;
            while stmt.next()? {
                let word = stmt.text(0)?;
                // A single character is no phrase.
                if !crate::selection::single(&word) {
                    words.insert(word);
                }
            }
            self.cache.blocked = Some(words);
        }
        Ok(())
    }

    /// The user removed this phrase. The answer belongs to the last `lookup` or `scan`.
    pub fn blocked(&self, phrase: &[u16]) -> bool {
        self.cache.blocked.as_ref().is_some_and(|words| words.contains(phrase))
    }

    pub fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        self.read_blocked()?;
        if !self.reading {
            return self.read_rows(context, head);
        }
        let key = (context.to_vec(), head.to_vec());
        if let Some(rows) = self.cache.scans.get(&key) {
            return Ok(rows.clone());
        }
        let rows = self.read_rows(context, head)?;
        // A result without rows counts too.
        let count = rows.len() + 1;
        if self.cache.scanned + count > SCANNED {
            self.cache.scans.clear();
            self.cache.scanned = 0;
        }
        if count <= SCANNED {
            self.cache.scanned += count;
            self.cache.scans.insert(key, rows.clone());
        }
        Ok(rows)
    }

    fn read_rows(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        let mut stmt = if context.is_empty() {
            self.db.query(RANGE, &[head, &upper(head)])?
        } else {
            self.db.query(FOLLOWING, &[context])?
        };
        let mut rows = Vec::new();
        while stmt.next()? {
            rows.push((stmt.text(0)?, Entry::read(&stmt, 1)));
        }
        Ok(rows)
    }

    /// The texts that can follow `text`, in the order of docs/DESIGN_NEXT_WORD.md
    pub fn next(&mut self, text: &[u16], last: usize, limit: usize) -> Result<Vec<Next>> {
        // Without a transaction of the host, one call still sees one state of the data.
        let start = !self.reading;
        if start {
            self.begin()?;
        }
        let found = next::find(&mut Phrases(self), text, last, &[], limit);
        if start {
            self.end()?;
        }
        found
    }

    /// `expected` is the generation that the user saw, or `ANY_GENERATION`.
    pub fn add(&mut self, reading: &[u16], word: &[u16], expected: i32) -> Result<()> {
        if self.read_only {
            return Err(8);
        }
        self.db.write(|db| {
            current(db, expected)?;
            phrases::add(db, reading, word).map(drop)
        })?;
        self.cache.clear();
        Ok(())
    }

    /// Add or remove a phrase of the user. Return the state before the change.
    pub fn change_phrase(
        &mut self,
        phrase: &phrases::Phrase,
        change: phrases::Change,
        options: i32,
        expected: i32,
    ) -> Result<phrases::State> {
        if self.read_only {
            return Err(8);
        }
        self.cache.clear();
        phrase.change(&mut self.db, change, options, expected)
    }

    /// `expected` is the generation that the user saw, or `ANY_GENERATION`.
    pub fn learn(
        &mut self,
        changes: &[(&[u16], &[u16])],
        word_count: usize,
        expected: i32,
    ) -> Result<()> {
        if self.read_only || changes.is_empty() || word_count > changes.len() {
            return Err(1);
        }
        self.db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        self.cache.clear();
        self.db.write(|db| {
            current(db, expected)?;
            for (i, &(context, word)) in changes.iter().enumerate() {
                if word.is_empty() {
                    return Err(1);
                }
                if i >= word_count && context.starts_with(&cj::PICK) {
                    cj::pick(db, &context[cj::PICK.len()..], word)?;
                    continue;
                }
                if i >= word_count && context.starts_with(&FORGET) {
                    forget(db, &context[1..], word)?;
                    continue;
                }
                if i >= word_count && context.starts_with(&REPLACED) {
                    db.query(
                        c"INSERT INTO ngram(context,word,userscore)
                        SELECT ?,word,userscore FROM ngram WHERE context='' AND word=? AND userscore>0
                        ON CONFLICT(context,word) DO UPDATE SET userscore=excluded.userscore",
                        &[context, word],
                    )?
                    .finish()?;
                    continue;
                }
                if i >= word_count
                    && (context.starts_with(&[b'@' as u16]) || word.starts_with(&[b'@' as u16]))
                {
                    // Only a correction replaces earlier choices for this reading.
                    let prefix = &word[..word
                        .iter()
                        .rposition(|&ch| ch == b':' as u16)
                        .map_or(0, |i| i + 1)];
                    db.query(
                        c"UPDATE ngram SET userscore=0 WHERE context=? AND word<>?
                        AND userscore>0 AND substr(word,1,length(?))=?",
                        &[context, word, prefix, prefix],
                    )?
                    .finish()?;
                }
                db.query(
                    c"INSERT INTO ngram(context,word,userscore) VALUES(?,?,1)
                    ON CONFLICT(context,word) DO UPDATE SET userscore=min(userscore+1,1000000)",
                    &[context, word],
                )?
                .finish()?;
            }
            Ok(())
        })
    }

    pub fn sync(&mut self, head: &[u16], suffixes: &[&[u16]]) -> Result<()> {
        if self.read_only {
            return Ok(());
        }
        let end = upper(head);
        let bounds = &[head, end.as_slice()];
        let words: Vec<_> = suffixes.iter().map(|s| [head, *s].concat()).collect();
        {
            let mut stmt = self.db.query(
                c"SELECT word FROM ngram WHERE context='' AND customorder IS NOT NULL
                AND word>? AND word<? ORDER BY customorder",
                bounds,
            )?;
            let mut same = true;
            let mut count = 0;
            while stmt.next()? {
                same &= words.get(count) == Some(&stmt.text(0)?);
                count += 1;
            }
            if same && count == words.len() {
                return Ok(());
            }
        }
        self.cache.clear();
        self.db.write(|db| {
            db.execute(c"UPDATE ngram SET customorder=NULL WHERE context='' AND customorder IS NOT NULL AND word>? AND word<?", bounds)?;
            db.execute(c"DELETE FROM ngram WHERE context='' AND word>? AND word<?
                AND basescore IS NULL AND userscore=0 AND customorder IS NULL", bounds)?;
            for (i, word) in words.iter().enumerate() {
                let order: Vec<_> = (i + 1).to_string().encode_utf16().collect();
                db.query(c"INSERT INTO ngram(context,word,customorder) VALUES('',?,CAST(? AS INTEGER))
                    ON CONFLICT(context,word) DO UPDATE SET customorder=excluded.customorder", &[word, &order])?.finish()?;
            }
            Ok(())
        })
    }

    #[cfg(feature = "model-tests")]
    pub fn clear(&mut self) -> Result<()> {
        if self.read_only {
            return Err(8);
        }
        self.cache.clear();
        self.db.write(|db| {
            db.execute(c"UPDATE ngram SET userscore=0 WHERE userscore<>0", &[])?;
            db.execute(
                c"DELETE FROM ngram WHERE basescore IS NULL AND customorder IS NULL",
                &[],
            )
        })
    }

    #[cfg(feature = "model-tests")]
    pub fn complete(&mut self, head: &[u16]) -> Result<Rows> {
        let mut stmt = self.db.query(c"SELECT word,basescore,userscore,customorder FROM ngram
            WHERE context='' AND word>? AND word<? AND (basescore IS NOT NULL OR customorder IS NOT NULL OR userscore>0)
            ORDER BY userscore DESC,customorder IS NULL,customorder,basescore DESC,word LIMIT 100", &[head, &upper(head)])?;
        let mut rows = Vec::new();
        while stmt.next()? {
            rows.push((stmt.text(0)?[head.len()..].to_vec(), Entry::read(&stmt, 1)));
        }
        Ok(rows)
    }
}
