//! The texts that can follow a committed text. docs/DESIGN_NEXT_WORD.md describes the order.
use crate::entry::{Entry, Result};
use crate::phrases::ideograph;
use crate::selection::Dictionary;
use std::collections::{HashMap, HashSet};

/// The number of Chinese characters at the end of the text that the search uses
pub const CONTEXT: usize = 8;
/// The number of characters of the longest text in a pair
pub const LONGEST: usize = 64;

/// The kinds of a result. The values are bits and a part of the C interfaces.
pub const LEARNED: i32 = 1;
pub const OWN: i32 = 2;
pub const COMPLETION: i32 = 4;
pub const FOLLOWING: i32 = 8;

/// The mark of an added phrase in `ngram`
const ADDED: i32 = -1;

/// A pair of the host. `before` is the number of characters of its first text.
pub struct Pair {
    pub word: Vec<u16>,
    pub before: usize,
    pub uses: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Next {
    pub text: Vec<u16>,
    /// The number of committed characters that this text continues
    pub before: usize,
    pub kind: i32,
}

/// All that is known about one text after one end of the committed text
#[derive(Default)]
struct Known {
    kind: i32,
    uses: i32,
    /// The uses as a next word only
    next_uses: i32,
    /// The place in the list of the host
    pair: Option<usize>,
    order: i32,
    /// The share of all words that start with this end, and the score in the model
    completion: Option<(f64, f64)>,
    following: Option<(f64, f64)>,
}

/// The committed word and one end of the text
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The user committed exactly this end as a word.
    Word,
    /// The end starts inside the committed word.
    Inside,
    /// The end is longer, or the user committed one character.
    Other,
}

/// The place of a result. The smallest one comes first.
struct Place {
    group: u8,
    step: u8,
    number: i64,
    value: f64,
    base: f64,
}

#[cfg_attr(not(test), allow(dead_code))]
impl Known {
    fn add(&mut self, kind: i32, entry: Entry) {
        self.kind |= kind;
        self.uses = self.uses.max(entry.uses);
        if kind == FOLLOWING {
            self.next_uses = self.next_uses.max(entry.uses);
        }
        self.order = if self.order == 0 { entry.order } else { self.order };
    }

    fn place(&self, part: Part) -> Place {
        let of = |part: Option<(f64, f64)>| part.unwrap_or((0.0, -100.0));
        let ((a, a_base), (b, b_base)) = (of(self.completion), of(self.following));
        let (value, base) = (a.max(b), a_base.max(b_base));
        let place = |group, step, number| Place { group, step, number, value, base };
        // The user finished the word, so the last characters of it seldom start another word. Such a completion comes after all
        // other results. A use of the completion gives the next word no better place.
        let (uses, order, late) = match (part, self.kind & FOLLOWING != 0) {
            (Part::Inside, true) => (self.next_uses, 0, 0),
            (Part::Inside, false) => (self.uses, self.order, 3),
            _ => (self.uses, self.order, 0),
        };
        let place = |group: u8, step, number| place(group + late, step, number);
        match (uses, self.pair, order) {
            (1.., ..) => place(0, 0, -i64::from(uses)),
            (_, Some(pair), _) => place(1, 0, pair as i64),
            (_, _, order @ 1..) => place(1, 1, i64::from(order)),
            (_, _, ..=-1) => place(1, 2, 0),
            _ if part == Part::Other => place(2, 0, 0),
            _ if self.following.is_some() => Place { value: b, base: b_base, ..place(2, 0, 0) },
            _ => place(2, 1, 0),
        }
    }

    fn kind(&self) -> i32 {
        let own = self.pair.is_some() && self.uses <= 0 || self.order != 0;
        self.kind | if self.uses > 0 { LEARNED } else { 0 } | if own { OWN } else { 0 }
    }
}

/// The Chinese characters at the end of a text, at most `CONTEXT`. Each item starts one character later.
fn ends(text: &[u16]) -> Vec<&[u16]> {
    let mut found = Vec::new();
    let mut start = text.len();
    while found.len() < CONTEXT {
        let Some(ch) = char::decode_utf16(text[..start].iter().rev().take(2).rev().copied()).last() else { break };
        let Some(ch) = ch.ok().filter(|&ch| ideograph(ch)) else { break };
        start -= ch.len_utf16();
        found.push(&text[start..]);
    }
    found.reverse();
    found
}

/// The last characters of a text. Empty if the text is shorter or no correct UTF-16.
pub fn end(text: &[u16], characters: usize) -> &[u16] {
    let mut start = text.len();
    for ch in char::decode_utf16(text.iter().copied()).collect::<Vec<_>>().into_iter().rev().take(characters) {
        let Ok(ch) = ch else { return &[] };
        start -= ch.len_utf16();
    }
    if char::decode_utf16(text[start..].iter().copied()).count() == characters { &text[start..] } else { &[] }
}

/// The last commit, if it can be the first text of a pair without a Chinese character at its end, for example 3C. `last` is its
/// number of characters. The model has no word after it, so only the user knows such a pair.
pub fn commit(text: &[u16], last: usize) -> Option<&[u16]> {
    let sizes: Vec<_> = char::decode_utf16(text.iter().copied()).map(|ch| ch.map_or(1, char::len_utf16)).collect();
    let first = &text[sizes[..sizes.len().checked_sub(last)?].iter().sum()..];
    other(first).then_some(first)
}

/// Can this be a first text that does not end with a Chinese character? `ngram` uses some signs at the start for other data.
pub fn other(first: &[u16]) -> bool {
    let Ok(chars) = char::decode_utf16(first.iter().copied()).collect::<std::result::Result<Vec<_>, _>>() else { return false };
    (1..=LONGEST).contains(&chars.len())
        && chars.last().is_some_and(|&ch| !ideograph(ch))
        && !chars.iter().any(|ch| ch.is_control())
        && !crate::ngram::reserved(first)
        && !crate::ngram::boundary(first)
}

/// A mark that divides or encloses the words of a text: the marks of 標點符號 in each form, for example half width, full width, or
/// vertical, and the ones of Western texts. A sign such as %, +, °, ※, or $ is no such mark.
fn punctuation(ch: char) -> bool {
    matches!(ch, '!' | '"' | '\'' | '(' | ')' | ',' | '-' | '.' | ':' | ';' | '?' | '[' | ']' | '_' | '{' | '}' | '~' | '¡' | '«' | '·' | '»' | '¿'
        | '\u{2010}'..='\u{201f}' | '\u{2024}'..='\u{2027}' | '‹' | '›' | '‼' | '‽' | '⁇'..='⁉'
        | '、' | '。' | '〈'..='】' | '〔'..='〟' | '〰' | '・' | '\u{fe10}'..='\u{fe19}' | '\u{fe30}'..='\u{fe44}' | '\u{fe47}'..='\u{fe4f}' | '\u{fe50}'..='\u{fe5e}'
        | '！' | '＂' | '＇' | '（' | '）' | '，' | '－' | '．' | '：' | '；' | '？' | '［' | '］' | '＿' | '｛' | '｝' | '～' | '｟'..='･')
}

/// A space, or a character that has no form of its own, for example U+200B
fn space(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
}

/// Is this text a word that the learning of pairs can count? A text of punctuation and spaces only is no word. It starts and ends no
/// pair. Each other text of a list is one, for example OK, 3C, 1234, %, or an emoji.
pub fn is_word(text: &[u16]) -> bool {
    let Ok(chars) = char::decode_utf16(text.iter().copied()).collect::<std::result::Result<Vec<_>, _>>() else { return false };
    chars.len() <= LONGEST && !chars.iter().all(|&ch| punctuation(ch) || space(ch)) && is_text(text)
}

/// The program shows each text that the user used or added, with each character and each meaning. Only the internal data of `ngram` is
/// no text: a correction of 智慧選字 and the other rows with a reserved sign, and a wrong row with a control character.
fn is_text(word: &[u16]) -> bool {
    !crate::ngram::reserved(word) && char::decode_utf16(word.iter().copied()).all(|ch| ch.is_ok_and(|ch| !ch.is_control()))
}

/// The model or the user knows this row. The model can have marks for the start and the end of a sentence. The user can also commit the
/// signs of such a mark, and then they are a text.
fn useful(word: &[u16], entry: &Entry) -> bool {
    is_text(word) && (entry.order != 0 || entry.uses > 0 || entry.base > -100.0 && !crate::ngram::boundary(word))
}

fn probability(entry: &Entry) -> f64 {
    if entry.base > -100.0 { 10f64.powf(entry.base) } else { 0.0 }
}

pub mod weighed;

/// The order of LIME. DIME uses `weighed::find`.
///
/// Find at most `limit` texts after `text`. `last` is the number of characters in the last commit, or 0.
#[cfg_attr(not(test), allow(dead_code))]
pub fn find(db: &mut impl Dictionary, text: &[u16], last: usize, pairs: &[Pair], limit: usize) -> Result<Vec<Next>> {
    let mut ends = ends(text);
    // Without a Chinese character at the end, exactly the last commit counts, and only for the pairs of the user.
    let pairs_only = ends.is_empty();
    if pairs_only {
        ends.extend(commit(text, last));
    }
    let mut places = Vec::new();
    // The texts that the user deleted after each end
    let mut deleted: Vec<HashSet<Vec<u16>>> = Vec::new();
    for (i, end) in ends.iter().enumerate() {
        let before = if pairs_only { last } else { ends.len() - i };
        let mut known: HashMap<Vec<u16>, Known> = HashMap::new();
        for (place, pair) in pairs.iter().enumerate().filter(|(_, pair)| pair.before == before) {
            let one = known.entry(pair.word.clone()).or_default();
            one.add(FOLLOWING, Entry { uses: pair.uses, ..Entry::default() });
            one.pair = one.pair.or(Some(place));
        }
        let (gone, added): (Vec<_>, Vec<_>) = db.decisions(end)?.into_iter().partition(|(_, removed)| *removed);
        deleted.push(gone.into_iter().map(|(word, _)| word).collect());
        // A pair that the user added and never used. It is no word of the model, so it can have other signs.
        for (word, _) in added {
            known.entry(word).or_default().add(FOLLOWING, Entry { order: ADDED, ..Entry::default() });
        }
        let whole = probability(&db.lookup(end)?);
        let words = if pairs_only { Vec::new() } else { db.scan(&[], end)? };
        // Add the small numbers first. The sum then does not depend on the order of the rows.
        let mut parts: Vec<f64> = words.iter().map(|(_, entry)| probability(entry)).chain([whole]).collect();
        parts.sort_by(f64::total_cmp);
        let all = parts.iter().sum::<f64>().max(f64::MIN_POSITIVE);
        for (word, entry) in words.iter().filter(|(word, entry)| useful(word, entry)) {
            let one = known.entry(word[end.len()..].to_vec()).or_default();
            one.add(COMPLETION, *entry);
            if entry.base > -100.0 {
                one.completion = Some((probability(entry) / all, entry.base));
            }
        }
        for (word, entry) in db.scan(end, &[])?.iter().filter(|(word, entry)| useful(word, entry)) {
            let one = known.entry(word.clone()).or_default();
            one.add(FOLLOWING, *entry);
            if entry.base > -100.0 {
                one.following = Some((whole / all * probability(entry), entry.base));
            }
        }
        let part = match last {
            0 | 1 => Part::Other,
            _ if before == last => Part::Word,
            _ if before < last => Part::Inside,
            _ => Part::Other,
        };
        places.extend(known.into_iter().map(|(word, known)| (known.place(part), i, word, known.kind())));
    }
    places.sort_by(|(a, i, a_word, _), (b, j, b_word, _)| {
        (a.group, i, a.step, a.number)
            .cmp(&(b.group, j, b.step, b.number))
            .then(b.value.total_cmp(&a.value))
            .then(b.base.total_cmp(&a.base))
            .then_with(|| a_word.cmp(b_word))
    });
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for (_, i, word, kind) in places {
        if found.len() == limit {
            break;
        }
        if db.blocked(&word) || ends.iter().any(|end| db.blocked(&[end, word.as_slice()].concat())) {
            continue;
        }
        // A deleted pair counts for its end of the text and for the shorter ends. A longer end can still give the text.
        if deleted[..=i].iter().any(|words| words.contains(&word)) {
            continue;
        }
        if seen.insert(word.clone()) {
            found.push(Next { text: word, before: if pairs_only { last } else { ends.len() - i }, kind });
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
