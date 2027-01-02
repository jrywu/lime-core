//! The order of known phrases in a list of 連打, see docs/DESIGN_LD_UNFINISHED.md, section 4. It only changes places.

use crate::codes::{self, Word};
use super::Files;
use crate::continuous::{Candidate, Kind, Search};
use crate::entry::Result;
use crate::rank::base;
use crate::sqlite::Connection;
use std::collections::{HashMap, HashSet};

const YI: u16 = 0x4e00; // 一
const BU: u16 = 0x4e0d; // 不

/// A reading is the syllables of a text, as the context `@...` of its row in `ngram` has them.
type Reading = Vec<Word>;

/// The readings of the model that the lists asked for. They depend on the data only.
#[derive(Default)]
pub(super) struct Readings {
    version: [i32; 2],
    /// For each character, the first syllables without tones of the readings that start with it. The model has no readings of
    /// single characters. This list stays for the session, because it needs one read of all readings.
    heads: Option<HashMap<Word, Vec<Word>>>,
    /// The readings of a text under one first syllable without tone
    found: HashMap<(Word, Word), Vec<Reading>>,
}

fn syllables(context: &[u16]) -> Reading {
    context[1..].split(|&key| key == u16::from(b' ')).map(<[u16]>::to_vec).collect()
}

fn characters(text: &[u16]) -> Vec<Word> {
    char::decode_utf16(text.iter().copied()).map(|one| one.unwrap_or('\0').encode_utf16(&mut [0; 2]).to_vec()).collect()
}

/// Is it a text of several characters, and does each of them have a typed key? A row without `cuts` has its code as a whole.
pub(super) fn typed(one: &Candidate) -> bool {
    let count = characters(&one.text).len();
    count > 1 && (one.cuts.is_empty() || one.cuts.len() == count)
}

/// The tone key of a code. A first tone has none.
fn tone(code: &[u16]) -> Option<u8> {
    code.iter().rev().find_map(|&key| u8::try_from(key).ok().filter(|key| b"3467".contains(key)))
}

/// Do the typed keys of each character fit this reading? `started`: the last character
/// with keys can have only the start of its code. It can also have it if its keys have no tone and no Space: a table can have
/// such a start as a code of its own, for example `b` for 入.
fn fits(reading: &Reading, characters: &[Word], cuts: &[usize], keys: &[u16], started: bool) -> bool {
    let mut at = 0;
    reading.len() == characters.len()
        && cuts.iter().enumerate().all(|(place, &size)| {
            let Some(typed) = keys.get(at..at + size) else { return false };
            at += size;
            let (own, bare) = (codes::bare(&reading[place]), codes::bare(typed));
            let open = started || tone(typed).is_none() && typed.last() != Some(&u16::from(b' '));
            let same = own == bare || open && place + 1 == cuts.len() && own.starts_with(&bare);
            // A neutral tone fits each tone, and 一 and 不 have their spoken tones, see spoken.rs.
            let spoken = matches!(characters[place][..], [YI] | [BU]);
            same && (spoken || tone(typed).is_none_or(|typed| typed == b'7' || matches!(tone(&reading[place]), Some(b'7')) || tone(&reading[place]) == Some(typed)))
        })
}

impl Readings {
    fn under(&mut self, db: &mut Connection, text: &[u16], head: &[u16]) -> Result<Vec<Reading>> {
        let key = (text.to_vec(), head.to_vec());
        if let Some(found) = self.found.get(&key) {
            return Ok(found.clone());
        }
        let from = [&[u16::from(b'@')], head].concat();
        // All tone keys and Space are before `8`.
        let to = [&from[..], &[u16::from(b'8')]].concat();
        let sql = c"SELECT context FROM ngram WHERE context>=?1 AND context<?2 AND word=?3 AND basescore IS NOT NULL";
        let mut rows = db.query(sql, &[&from, &to, text])?;
        let mut found = Vec::new();
        while rows.next()? {
            let reading = syllables(&rows.text(0)?);
            if codes::bare(&reading[0]) == head {
                found.push(reading);
            }
        }
        drop(rows);
        self.found.insert(key, found.clone());
        Ok(found)
    }

    fn heads(&mut self, db: &mut Connection, character: &[u16]) -> Result<Vec<Word>> {
        if self.heads.is_none() {
            let sql = c"SELECT context,word FROM ngram WHERE context>='@' AND context<'A' AND basescore IS NOT NULL";
            let mut rows = db.query(sql, &[])?;
            let mut heads: HashMap<Word, Vec<Word>> = HashMap::new();
            while rows.next()? {
                let head = codes::bare(&syllables(&rows.text(0)?)[0]);
                let Some(first) = characters(&rows.text(1)?).into_iter().next() else { continue };
                let list = heads.entry(first).or_default();
                if !list.contains(&head) {
                    list.push(head);
                }
            }
            self.heads = Some(heads);
        }
        Ok(self.heads.as_ref().and_then(|heads| heads.get(character)).cloned().unwrap_or_default())
    }

    /// Does the text fit the keys only through a reading that is not its own one in the model? A text without a reading does not.
    fn other(&mut self, db: &mut Connection, version: [i32; 2], one: &Candidate, keys: &[u16]) -> Result<bool> {
        if self.version != version {
            (self.version, self.found) = (version, HashMap::new());
        }
        let characters = characters(&one.text);
        let Some(first) = one.cuts.first().and_then(|&size| keys.get(..size)) else { return Ok(false) };
        let typed = codes::bare(first);
        let started = matches!(one.kind, Kind::Completed | Kind::Predicted);
        let fit = |readings: &[Reading]| readings.iter().any(|reading| fits(reading, &characters, &one.cuts, keys, started));
        let near = self.under(db, &one.text, &typed)?;
        if fit(&near) {
            return Ok(false);
        }
        // The own reading of the first character can be another syllable.
        let mut known = !near.is_empty();
        for head in self.heads(db, &characters[0])? {
            if head != typed {
                let far = self.under(db, &one.text, &head)?;
                if fit(&far) {
                    return Ok(false);
                }
                known |= !far.is_empty();
            }
        }
        Ok(known)
    }
}

/// `ranked` is in the order of its ranks. If there are phrases with complete codes, rank 0, and ones with a started last code,
/// rank 1, the score after the text before the input alone gives the order of both. The complete code comes first if two scores
/// are equal. The rows of the table keep their order: a row counts with the best score of itself and of the rows after it.
/// A text that is known only as a pair has no score as one word. It follows the sorted phrases. Without both groups, nothing
/// moves, so such a text keeps its place among the predictions.
fn by_score(ranked: &mut Vec<((u8, u8), usize, Candidate)>, other: u8, files: &mut Files, search: &Search) -> Result<()> {
    let start = ranked.partition_point(|(rank, ..)| *rank < (other, 0));
    let middle = ranked.partition_point(|(rank, ..)| *rank < (other, 1));
    let end = ranked.partition_point(|(rank, ..)| *rank < (other, 2));
    let pair = |one: &Candidate| one.kind == Kind::Begun;
    if start == middle || ranked[middle..end].iter().all(|(.., one)| pair(one)) {
        return Ok(());
    }
    let (pairs, phrases): (Vec<_>, Vec<_>) = ranked.drain(start..end).partition(|(.., one)| pair(one));
    let end = start + phrases.len();
    ranked.splice(start..start, phrases.into_iter().chain(pairs));
    let mut scored = Vec::with_capacity(end - start);
    let mut rows = f64::MIN;
    // Backwards, so that each row knows the scores of the rows after it. The rows are all in rank 0, in their order.
    for one in ranked.drain(start..end).rev() {
        let mut score = search.after_before(&one.2.text, base(files.row(&one.2.text)?));
        if one.2.kind == Kind::Row {
            rows = rows.max(score);
            score = rows;
        }
        scored.push((score, one));
    }
    scored.reverse();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.splice(start..start, scored.into_iter().map(|(_, one)| one));
    Ok(())
}

/// The best text of `complete` moves to the first place if the first result is a phrase with a started last code and its own
/// reading, and that phrase has a lower score. No other result changes its order.
fn pass_started(ranked: &mut Vec<((u8, u8), usize, Candidate)>, complete: &HashMap<Word, f64>, files: &mut Files, search: &Search) -> Result<()> {
    let Some((rank, _, first)) = ranked.first() else { return Ok(()) };
    let Some((text, &score)) = complete.iter().max_by(|a, b| a.1.total_cmp(b.1).then_with(|| b.0.cmp(a.0))) else { return Ok(()) };
    if *rank == (0, 1) && matches!(first.kind, Kind::Completed | Kind::Predicted)
        && search.after_before(&first.text, base(files.row(&first.text)?)) < score
        && let Some(from) = ranked.iter().position(|(.., one)| one.kind == Kind::Joined && one.text == *text)
    {
        let mut moved = ranked.remove(from);
        moved.0 = (0, 1);
        ranked.insert(0, moved);
    }
    Ok(())
}

/// A known phrase for all typed keys comes before each other result. The score decides between a phrase with all codes complete and
/// one with a started last code, because an open last syllable can be each syllable that starts with its keys. Then come the other pairs, then the known predictions if no phrase with complete codes takes all keys and `complete` is empty. A phrase that fits only through
/// another reading follows all of these.
/// `complete` has the texts from parts for all keys, with all codes complete and all steps known, and their scores. The best one
/// is first if the first result would be a phrase with a started last code that has a lower score. A phrase that the user picked does not get a later place. All other results keep their
/// order, and a list for one code of a character does not change.
/// `readings`: the keys are 注音 with the standard keys.
pub(super) fn first(
    list: Vec<Candidate>, keys: &[u16], paired: &HashSet<Word>, complete: &HashMap<Word, f64>, files: &mut Files,
    mut readings: Option<&mut Readings>, search: &Search,
) -> Result<(Vec<Candidate>, usize)> {
    let all = keys.len();
    if list.iter().any(|one| one.kind == Kind::Character && one.keys == all) {
        return Ok((list, 0));
    }
    // A word with more characters than the typed ones does not pass a complete result for all keys.
    let full = !complete.is_empty() || list.iter().any(|one| one.keys == all && matches!(one.kind, Kind::Row | Kind::Phrase));
    let mut ranked = Vec::with_capacity(list.len());
    for (place, one) in list.into_iter().enumerate() {
        let rank = match one.kind {
            Kind::Row | Kind::Phrase if one.keys == all => Some(0),
            Kind::Completed => Some(1),
            // A started last code is the same as in `Completed`. A longer word waits if a phrase with complete codes takes all keys.
            Kind::Predicted if typed(&one) => Some(1),
            Kind::Predicted if !full => Some(2),
            // Two parts that the model or the user knows as a pair are a known phrase too.
            Kind::Begun if typed(&one) && paired.contains(&one.text) => Some(1),
            Kind::Begun if !full && paired.contains(&one.text) => Some(2),
            _ => None,
        };
        let rank = match (rank, &mut readings) {
            (Some(rank), Some(readings)) if characters(&one.text).len() > 1 && files.row(&one.text)?.base > -100.0 => {
                (u8::from(readings.other(&mut files.model.db, files.version, &one, keys)?), rank)
            }
            (Some(rank), _) => (0, rank),
            (None, _) => (2, 0),
        };
        ranked.push((rank, place, one));
    }
    ranked.sort_by_key(|(rank, ..)| *rank);
    for other in 0..2 {
        by_score(&mut ranked, other, files, search)?;
    }
    pass_started(&mut ranked, complete, files, search)?;
    // The rows of single characters keep their order among themselves: only phrases and texts change places around them.
    let row = |one: &Candidate| one.kind == Kind::Row && characters(&one.text).len() == 1;
    let slots: Vec<usize> = (0..ranked.len()).filter(|&at| row(&ranked[at].2)).collect();
    let mut rows: Vec<_> = slots.iter().rev().map(|&at| ranked.remove(at)).collect();
    rows.sort_by_key(|(_, place, _)| *place);
    for (at, one) in slots.into_iter().zip(rows) {
        ranked.insert(at, one);
    }
    let count = ranked.iter().filter(|(rank, ..)| rank.0 == 0).count();
    let moved: Vec<_> = ranked.iter().enumerate().filter(|(now, (_, before, _))| now > before).map(|(_, (_, before, one))| (*before, one.text.clone())).collect();
    let mut picked = Vec::new();
    for (before, text) in moved {
        if characters(&text).len() > 1 {
            let entry = files.row(&text)?;
            if entry.uses > 0 || entry.order != 0 {
                picked.push(before);
            }
        }
    }
    picked.sort_unstable();
    for before in picked {
        if let Some(now) = ranked.iter().position(|(_, place, _)| *place == before)
            && now > before
        {
            let one = ranked.remove(now);
            ranked.insert(before, one);
        }
    }
    Ok((ranked.into_iter().map(|(.., one)| one).collect(), count))
}
