//! The share of each reading of a character, from the supplied table `phonetic`.
//!
//! The table has the characters of each reading in the order of their use. So the place of a character in two lists tells which of
//! its readings is usual: 的 is the first one of ㄉㄜ˙ and comes late in ㄉㄧˋ. The share is 1 / place, divided by the sum of all readings
//! of the character. 智慧選字 of DIME calculates the same values from the same list.
//!
//! Only the table of the supplier gives shares. The table of LIME 6 has the same score for all readings of a character, and the
//! order of an imported table can have no meaning. docs/DESIGN_ONE_ENGINE.md, section 8.4, has the measurement.
use crate::codes::Row;
use crate::entry::Result;
use crate::reader::{self, Order, Source, State};
use crate::sqlite::Connection;
use std::sync::{Arc, Mutex, PoisonError};

/// The characters with more than one reading: the character, its code, and the share, in the order of the first two
pub struct Shares(Vec<(char, Code, f32)>);

/// A code with its tone. The longest one has four keys.
type Code = [u8; 4];

/// The shares of the last database, with the version of the table. To read them takes a moment, and LIME opens many sessions.
static LAST: Mutex<Option<(Vec<u16>, Arc<Shares>)>> = Mutex::new(None);

fn code(keys: &[u16]) -> Option<Code> {
    let mut code = Code::default();
    if keys.is_empty() || keys.len() > code.len() {
        return None;
    }
    for (place, &key) in code.iter_mut().zip(keys) {
        *place = u8::try_from(key).ok()?;
    }
    Some(code)
}

fn character(word: &[u16]) -> Option<char> {
    let mut found = char::decode_utf16(word.iter().copied());
    let first = found.next()?.ok()?;
    found.next().is_none().then_some(first)
}

impl Shares {
    /// The shares of this database. It is none if the table is not from the supplier or not complete.
    pub fn read(db: &mut Connection) -> Result<Option<Arc<Self>>> {
        let source = Source::new("phonetic", Order::Table, true).ok_or(1)?;
        if reader::state(db, &[source])? != State::Complete {
            return Ok(None);
        }
        let version = reader::info(db, &source, "version")?.unwrap_or_default();
        // Two sessions can read at the same time, so the lock is free during the read.
        let last = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, shares)) = last().as_ref().filter(|one| one.0 == version) {
            return Ok(Some(shares.clone()));
        }
        let mut rows = Vec::new();
        // The rows are nearly always in this order, so the sort here is faster than in SQLite.
        let mut stmt = db.query(c"SELECT code,word,basescore FROM main.phonetic WHERE length(word)=1 ORDER BY _id", &[])?;
        while stmt.next()? {
            if let (Some(word), Some(code)) = (character(&stmt.text(1)?), code(&stmt.text(0)?)) {
                rows.push((stmt.int(2), word, code));
            }
        }
        drop(stmt);
        rows.sort_by_key(|&(score, ..)| std::cmp::Reverse(score));
        let rows = rows.into_iter().map(|(_, word, code)| (word, code)).collect();
        let shares = Arc::new(Self::new(rows));
        *last() = Some((version, shares.clone()));
        Ok(Some(shares))
    }

    /// The rows are in the order of the table.
    fn new(mut rows: Vec<(char, Code)>) -> Self {
        // This sort keeps the order inside a code.
        rows.sort_by_key(|&(_, code)| code);
        let mut found = Vec::with_capacity(rows.len());
        for list in rows.chunk_by(|a, b| a.1 == b.1) {
            let mut words: Vec<char> = Vec::with_capacity(list.len());
            for &(word, code) in list {
                if !words.contains(&word) {
                    words.push(word);
                    found.push((word, code, 1.0 / words.len() as f32));
                }
            }
        }
        found.sort_unstable_by_key(|&(word, code, _)| (word, code));
        let mut shares = Vec::new();
        for readings in found.chunk_by(|a, b| a.0 == b.0).filter(|readings| readings.len() > 1) {
            let sum: f32 = readings.iter().map(|one| one.2).sum();
            shares.extend(readings.iter().map(|&(word, code, value)| (word, code, value / sum)));
        }
        shares.shrink_to_fit();
        Self(shares)
    }

    /// The share of this reading. It is 1 for a character with one reading, and for a reading that the table does not have.
    pub fn get(&self, row: &Row) -> f64 {
        let (Some(word), Some(code)) = (character(&row.word), code(&row.code)) else { return 1.0 };
        let place = self.0.binary_search_by_key(&(word, code), |&(word, code, _)| (word, code));
        place.map_or(1.0, |place| f64::from(self.0[place].2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn a_place_gives_the_share_of_a_reading() {
        let rows = [("2k7", "的"), ("2k7", "得"), ("2u4", "地"), ("2u4", "第"), ("2u4", "的"), ("2k6", "得"), ("2u4", "地"), ("2k7", "地")];
        let shares = Shares::new(rows.iter().map(|(keys, word)| (word.chars().next().unwrap(), code(&wide(keys)).unwrap())).collect());
        let get = |keys, word| shares.get(&Row { code: wide(keys), word: wide(word) });
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        // 的 has the places 1 and 3, and 得 has the places 2 and 1. The second row of 地 for the same code does not count.
        assert!(near(get("2k7", "的"), 0.75) && near(get("2u4", "的"), 0.25));
        assert!(near(get("2k7", "得"), 1.0 / 3.0) && near(get("2k6", "得"), 2.0 / 3.0));
        assert!(near(get("2u4", "地"), 0.75) && near(get("2k7", "地"), 0.25));
        // One reading, an unknown reading, an unknown character, a phrase, and a code of another form
        for (keys, word) in [("2u4", "第"), ("2u6", "的"), ("2u4", "你"), ("2u42k7", "的地"), ("2u42k7", "的"), ("", "的")] {
            assert_eq!(get(keys, word), 1.0);
        }
    }
}
