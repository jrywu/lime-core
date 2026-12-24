//! The score of each character for an import of a table, from the language model in the database of the host. `lime_files.h` describes it.
//!
//! scripts/build_hanconvert_text.py has the same rules R1, R2, and R3 for the file of LIME 6. Change both together. The
//! library has no scores of its own.
//!
//! Safety: the host keeps the text alive until the call returns, and it uses the scores only before `lime_scores_close`.
use super::{TO_SIMPLIFIED, TO_TRADITIONAL};
use crate::failure::{Code, Result, fail};
use crate::ffi::{FileResult, Utf8};
use crate::phrases_ffi::run;
use crate::sqlite::Connection;
use std::collections::HashMap;

/// The score of the character with the largest amount is `LOWEST + SCALE`.
const LOWEST: i32 = 20;
const SCALE: f64 = 310_645.0;
const MOST_COMMON: char = '的';

/// Only the scores above 0. Nothing changes them after the open, so each thread can read them.
pub struct Scores(HashMap<char, i32>);

impl Scores {
    fn open(database: &str) -> Result<Self> {
        let mut amounts: HashMap<char, f64> = HashMap::new();
        let mut db = Connection::open(database, true)?;
        db.execute(c"PRAGMA busy_timeout=1000", &[])?;
        let query = db.query(c"SELECT word,basescore FROM ngram WHERE context='' AND basescore IS NOT NULL", &[]);
        // SQLite has the general error 1 for a file without the table.
        let mut words = query.or_else(|error| if error == 1 { fail(Code::OtherSchema, "ngram") } else { Err(error.into()) })?;
        while words.next()? {
            let probability = 10f64.powf(words.base(1));
            // R1: a character that occurs two times in a word counts two times.
            for character in char::decode_utf16(words.text(0)?).flatten() {
                *amounts.entry(character).or_default() += probability;
            }
        }
        let highest = match amounts.get(&MOST_COMMON) {
            Some(&highest) if highest.is_normal() => highest,
            _ => return fail(Code::OtherSchema, "ngram"),
        };
        // R2. Python rounds a half to the even number too.
        let score = |amount: f64| match (SCALE * amount / highest).round_ties_even() as i32 {
            _ if amount == 0.0 => 0,
            value => LOWEST.saturating_add(value),
        };
        let mut scores: HashMap<char, i32> = amounts.into_iter().map(|(character, amount)| (character, score(amount))).collect();
        // R3: a character that the model does not have stays below all others. The largest score of its partners counts.
        let mut partners: HashMap<char, i32> = HashMap::new();
        for &(key, result) in TO_SIMPLIFIED.iter().chain(&TO_TRADITIONAL) {
            for (character, partner) in [(key, result), (result, key)] {
                if let (None, Some(&score)) = (scores.get(&character), scores.get(&partner)) {
                    let largest = partners.entry(character).or_default();
                    *largest = score.max(*largest);
                }
            }
        }
        scores.extend(partners.into_iter().filter_map(|(character, score)| {
            Some((character, (2 + score.checked_ilog2()? as i32).min(LOWEST - 1)))
        }));
        Ok(Self(scores))
    }

    fn get(&self, character: char) -> i32 {
        self.0.get(&character).copied().unwrap_or(0)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_scores_open(database: Utf8, output: *mut *mut Scores) -> FileResult {
    run(|| {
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
    run(|| {
        if score.is_null() {
            return fail(Code::Argument, "score");
        }
        unsafe { score.write(0) };
        let mut characters = unsafe { character.read() }.unwrap_or("").chars();
        let (Some(scores), Some(character), None) = (unsafe { scores.as_ref() }, characters.next(), characters.next()) else {
            return fail(Code::Argument, "character");
        };
        unsafe { score.write(scores.get(character)) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_scores_close(scores: *mut Scores) -> FileResult {
    run(|| {
        if !scores.is_null() {
            drop(unsafe { Box::from_raw(scores) });
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests;
