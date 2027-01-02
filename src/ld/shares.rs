//! The share of each reading of a character, from the table `phonetic`.
//!
//! The table of DIME has the characters of each reading in the order of their use, and `_id` keeps this order. So the place of a character in two lists tells which of
//! its readings is usual: 的 is the first one of ㄉㄜ˙ and comes late in ㄉㄧˋ. The share is 1 / place, divided by the sum of all readings
//! of the character. 智慧選字 of DIME calculates the same values from the same list.
//!
//! Another table can have an order without this meaning, for example the first table of LIME 6 or an imported one. `FACTS` finds out
//! which order a table has. One edit of the user does not change the answer. The version in `im` and the scores have no effect, because a user or another program can change them.
//! docs/DESIGN_ONE_ENGINE.md, section 3.1, has the measurement.
use crate::codes::Row;
use crate::common;
use crate::entry::Result;
use crate::sqlite::Connection;
use std::sync::{Arc, Mutex, PoisonError};

/// The characters with more than one reading: the character, its code, and the share, in the order of the first two
pub struct Shares(Vec<(char, Code, f32)>);

/// A code with its tone. The longest one has four keys.
type Code = [u8; 4];

/// In the list of each code, the first character is usual, and the second one has another usual reading. In all texts, the second one is
/// the more frequent character. So a table in the order of the frequency of the characters fails, and nearly each other order too.
const FACTS: [(&str, &str, &str); 17] = [
    ("2u4", "地", "的"), ("u.4", "又", "有"), ("m,4", "月", "說"), ("cji4", "或", "和"), ("w94", "太", "大"), ("u4", "意", "一"),
    ("294", "代", "大"), ("cl4", "號", "好"), ("5l", "朝", "著"), ("193", "百", "把"), ("ejo4", "貴", "會"), ("2j/", "東", "和"),
    ("qu", "批", "被"), ("g;3", "賞", "上"), ("zj", "夫", "不"), ("ru;4", "降", "將"), ("1u4", "必", "比"),
];
/// A small table can lack some of these characters. It must have this number of right pairs.
const ENOUGH: usize = 9;
/// An edit of the user can make a pair wrong, so one of this number of pairs can be wrong. An order with another meaning has many more wrong pairs.
const FOR_ONE_WRONG: usize = 8;

/// The content of the last table, and its shares. To read them takes a moment, and LIME opens many sessions. The shares are none for an
/// order with another meaning.
static LAST: Mutex<Option<(Content, Option<Arc<Shares>>)>> = Mutex::new(None);

/// The number of the characters in the table, and a hash of them and their codes in the order of the table
type Content = (u32, u64);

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

/// Give each character of the table with its code to `visit`, in the order of the table.
fn visit(db: &mut Connection, mut visit: impl FnMut(char, Code)) -> Result<()> {
    let live = crate::common::live(db, "main", "phonetic")?;
    let sql = std::ffi::CString::new(format!("SELECT word,code FROM main.phonetic WHERE length(word)=1{live} ORDER BY _id")).map_err(|_| 1)?;
    let mut stmt = db.query(&sql, &[])?;
    while stmt.next()? {
        if let Some(word) = character(stmt.view(0))
            && let Some(code) = code(stmt.view(1))
        {
            visit(word, code);
        }
    }
    Ok(())
}

/// Does the order of the table show the use of the characters? The rows have the order of the codes, and then the order of the table.
fn is_right(rows: &[(char, Code)]) -> bool {
    let (mut right, mut wrong) = (0, 0);
    for (keys, usual, other) in FACTS {
        let keys = code(&keys.encode_utf16().collect::<Vec<_>>());
        let start = rows.partition_point(|&(_, code)| Some(code) < keys);
        let list = rows[start..].iter().take_while(|&&(_, code)| Some(code) == keys).map(|&(word, _)| word);
        let mut both = list.filter(|&word| usual.contains(word) || other.contains(word));
        let Some(first) = both.next() else { continue };
        if both.any(|word| word != first) {
            *(if usual.contains(first) { &mut right } else { &mut wrong }) += 1;
        }
    }
    right >= ENOUGH && wrong * FOR_ONE_WRONG <= right + wrong
}

impl Shares {
    /// The shares of the table, or none if its order does not give them, or if the table is not complete. Each change of a character, a
    /// code, or the order gives another content. The read of the content takes less than half of the time for the shares. Call this
    /// function only after a change of the file.
    pub fn read(db: &mut Connection) -> Result<Option<Arc<Self>>> {
        if !common::exists(db, "main", "phonetic")? || common::is_unfinished(db, "phonetic")? {
            return Ok(None);
        }
        let mut content: Content = (0, 0);
        visit(db, |word, code| {
            // The multiplication moves each bit, and the rotation brings the high bits down. So the order counts.
            let row = u64::from(u32::from(word)) << 32 | u64::from(u32::from_le_bytes(code));
            content = (content.0 + 1, (content.1.rotate_left(23) ^ row).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        })?;
        // Two sessions can read at the same time, so the lock is free during the read.
        let last = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, shares)) = last().as_ref().filter(|one| one.0 == content) {
            return Ok(shares.clone());
        }
        let mut rows = Vec::with_capacity(content.0 as usize);
        visit(db, |word, code| rows.push((word, code)))?;
        // This sort keeps the order inside a code.
        rows.sort_by_key(|&(_, code)| code);
        let shares = is_right(&rows).then(|| Arc::new(Self::new(rows)));
        *last() = Some((content, shares.clone()));
        Ok(shares)
    }

    /// The rows have the order of the codes, and then the order of the table.
    fn new(rows: Vec<(char, Code)>) -> Self {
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
        let rows = [("2k6", "得"), ("2k7", "的"), ("2k7", "得"), ("2k7", "地"), ("2u4", "地"), ("2u4", "第"), ("2u4", "的"), ("2u4", "地")];
        let shares = Shares::new(rows.iter().map(|(keys, word)| (word.chars().next().unwrap(), code(&wide(keys)).unwrap())).collect());
        let get = |keys, word| shares.get(&Row { code: wide(keys), word: wide(word) });
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        // 的 has the places 1 and 3, and 得 has the places 2 and 1. The second row of 地 for the same code does not count.
        assert!(near(get("2k7", "的"), 0.75) && near(get("2u4", "的"), 0.25));
        assert!(near(get("2k7", "得"), 1.0 / 3.0) && near(get("2k6", "得"), 2.0 / 3.0));
        assert!(near(get("2u4", "地"), 0.75) && near(get("2k7", "地"), 0.25));
        assert!(shares.0.iter().all(|one| one.2 > 0.0 && one.2 < 1.0));
        // One reading, an unknown reading, an unknown character, a phrase, and a code of another form
        for (keys, word) in [("2u4", "第"), ("2u6", "的"), ("2u4", "你"), ("2u42k7", "的地"), ("2u42k7", "的"), ("", "的")] {
            assert_eq!(get(keys, word), 1.0);
        }
    }
}
