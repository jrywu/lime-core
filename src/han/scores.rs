//! The score of each character for an import of a table and for the order of a wildcard search, from the language model in the
//! database of the host. `lime_files.h` describes it.
//!
//! scripts/build_hanconvert_text.py has the same rules R1, R2, and R3 for the file of LIME 6. Change both together. The
//! library has no scores of its own.
//!
//! Safety: the host keeps the text alive until the call returns, and it uses the scores only before `lime_scores_close`.
use super::{TO_SIMPLIFIED, TO_TRADITIONAL};
#[cfg(feature = "backup")]
use crate::failure::{Code, fail};
use crate::ffi::{ARGUMENT, FileResult, INTERNAL, Utf8};
use crate::sqlite::{Result, Statement};
use std::collections::HashMap;
use std::ffi::CStr;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The score of the character with the largest amount is `LOWEST + SCALE`.
const LOWEST: i32 = 20;
const SCALE: f64 = 310_645.0;
const MOST_COMMON: char = '的';
/// The score of a text with several characters in a list. LIME gives it the same score in an import.
const SEVERAL: i32 = 1;
pub(crate) const WORDS: &CStr = c"SELECT word,basescore FROM ngram WHERE context='' AND basescore IS NOT NULL";

/// `amount` decides between two rare characters with the same score. It is 0 for a character that the model does not have.
#[derive(Clone, Copy, Default)]
struct Score {
    score: i32,
    amount: f64,
}

/// Only the scores above 0. Nothing changes them after the open, so each thread can read them.
pub struct Scores(HashMap<char, Score>);

impl Scores {
    /// Read the rows of `WORDS`. The result is None if they do not have 的.
    pub(crate) fn read(mut words: Statement) -> Result<Option<Self>> {
        let mut amounts: HashMap<char, f64> = HashMap::new();
        while words.next()? {
            let probability = 10f64.powf(words.base(1));
            // R1: a character that occurs two times in a word counts two times.
            for character in char::decode_utf16(words.units(0)?.iter().copied()).flatten() {
                *amounts.entry(character).or_default() += probability;
            }
        }
        let highest = match amounts.get(&MOST_COMMON) {
            Some(&highest) if highest.is_normal() => highest,
            _ => return Ok(None),
        };
        // R2. Python rounds a half to the even number too.
        let score = |amount: f64| match (SCALE * amount / highest).round_ties_even() as i32 {
            _ if amount == 0.0 => 0,
            value => LOWEST.saturating_add(value),
        };
        let mut scores: HashMap<char, Score> =
            amounts.into_iter().map(|(character, amount)| (character, Score { score: score(amount), amount })).collect();
        // R3: a character that the model does not have stays below all others. The largest score of its partners counts.
        let mut partners: HashMap<char, i32> = HashMap::new();
        for &(key, result) in TO_SIMPLIFIED.iter().chain(&TO_TRADITIONAL) {
            for (character, partner) in [(key, result), (result, key)] {
                if let (None, Some(partner)) = (scores.get(&character), scores.get(&partner)) {
                    let largest = partners.entry(character).or_default();
                    *largest = partner.score.max(*largest);
                }
            }
        }
        scores.extend(partners.into_iter().filter_map(|(character, score)| {
            Some((character, Score { score: (2 + score.checked_ilog2()? as i32).min(LOWEST - 1), amount: 0.0 }))
        }));
        Ok(Some(Self(scores)))
    }

    #[cfg(feature = "backup")]
    fn open(database: &str) -> crate::failure::Result<Self> {
        let mut db = crate::sqlite::Connection::open(database, true)?;
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        // SQLite has the general error 1 for a file without the table.
        let words = db.query(WORDS, &[]).or_else(|error| if error == 1 { fail(Code::OtherSchema, "ngram") } else { Err(error.into()) })?;
        Self::read(words)?.map_or_else(|| fail(Code::OtherSchema, "ngram"), Ok)
    }

    fn get(&self, character: char) -> Score {
        self.0.get(&character).copied().unwrap_or_default()
    }

    fn of_text(&self, text: &str) -> Score {
        let mut characters = text.chars();
        match (characters.next(), characters.next()) {
            (Some(character), None) => self.get(character),
            (Some(_), Some(_)) => Score { score: SEVERAL, amount: 0.0 },
            _ => Score::default(),
        }
    }

    /// The places of the texts, the most common text first. Texts with equal scores keep their order.
    fn order<'a>(&self, texts: impl Iterator<Item = &'a str>) -> Vec<usize> {
        let mut places: Vec<_> = texts.map(|text| self.of_text(text)).enumerate().collect();
        places.sort_by(|(_, a), (_, b)| b.score.cmp(&a.score).then(b.amount.total_cmp(&a.amount)));
        places.into_iter().map(|(place, _)| place).collect()
    }
}

/// None is a wrong argument.
fn guard(work: impl FnOnce() -> Option<()>) -> FileResult {
    let code = match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Some(())) => 0,
        Ok(None) => ARGUMENT,
        Err(_) => INTERNAL,
    };
    FileResult { code, sqlite: 0 }
}

#[cfg(feature = "backup")]
#[unsafe(no_mangle)]
unsafe extern "C" fn lime_scores_open(database: Utf8, output: *mut *mut Scores) -> FileResult {
    crate::phrases_ffi::run(|| {
        if output.is_null() {
            return fail(Code::Argument, "scores");
        }
        unsafe { output.write(std::ptr::null_mut()) };
        let scores = Scores::open(database.text("database")?)?;
        unsafe { output.write(Box::into_raw(Box::new(scores))) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_scores_get(scores: *const Scores, character: Utf8, score: *mut i32) -> FileResult {
    guard(|| {
        if score.is_null() {
            return None;
        }
        unsafe { score.write(0) };
        let mut characters = unsafe { character.read() }.unwrap_or("").chars();
        let (Some(scores), Some(character), None) = (unsafe { scores.as_ref() }, characters.next(), characters.next()) else {
            return None;
        };
        unsafe { score.write(scores.get(character).score) };
        Some(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_scores_order(scores: *const Scores, texts: *const Utf8, count: usize, order: *mut usize) -> FileResult {
    guard(|| {
        let scores = unsafe { scores.as_ref() }?;
        if count == 0 {
            return Some(());
        }
        if texts.is_null() || order.is_null() || count > isize::MAX as usize / size_of::<Utf8>() {
            return None;
        }
        let texts = unsafe { std::slice::from_raw_parts(texts, count) };
        // A text that is not correct UTF-8 counts as an unknown character.
        let places = scores.order(texts.iter().map(|text| unsafe { text.read() }.unwrap_or("")));
        unsafe { std::ptr::copy_nonoverlapping(places.as_ptr(), order, count) };
        Some(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_scores_close(scores: *mut Scores) -> FileResult {
    guard(|| {
        if !scores.is_null() {
            drop(unsafe { Box::from_raw(scores) });
        }
        Some(())
    })
}

#[cfg(all(test, feature = "backup"))]
mod tests;
