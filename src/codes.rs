//! The part of the 連打 search that depends on the input method: the characters for one piece of
//! the keys, and the rows of the table for the full keys. Everything else is in continuous.rs.
use crate::entry::Result;
use crate::selection::single;

pub type Word = Vec<u16>;

/// A row of the table of an input method.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub code: Word,
    pub word: Word,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Column {
    Code,
    /// The code without tones.
    Code3r,
    /// The longer codes that start with a code, and the shorter codes that it starts with. For a table without tones.
    Near,
}

/// The table of an input method. The rows come in the order of the table.
pub trait Table {
    /// The number of keys of the longest code of one character in this column.
    fn longest(&self, column: Column) -> usize;
    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>>;
}

/// The codes of the table that the search for these keys reads, in one list. A host can then read them
/// together. An idle key can make one more code necessary, so the list is not always complete.
/// The list also has the codes for `Search::complete`.
pub fn wanted(phonetic: bool, longest: usize, keys: &[u16]) -> Vec<Word> {
    let mut seen = std::collections::HashSet::new();
    let mut codes = Vec::new();
    let mut add = |code: Word| {
        if !code.is_empty() && seen.insert(code.clone()) {
            codes.push(code);
        }
    };
    for end in 1..=keys.len() {
        for start in (0..end).rev() {
            let part = &keys[start..end];
            let code = if phonetic { bare(part) } else { part.to_vec() };
            // A tone divides two pieces. Space can be a key without an effect.
            let divided = phonetic && part[..part.len() - 1].iter().any(|&key| tone(key) && key != SPACE);
            if divided || code.len() > longest {
                break;
            }
            add(code);
        }
        add(if phonetic { bare(&keys[..end]) } else { keys[..end].to_vec() });
    }
    if phonetic {
        for start in (1..keys.len()).rev().take(LONGEST_SYLLABLE - 1) {
            // An earlier syllable must end here.
            let before = &keys[..start];
            let ends = |size: usize| before.len() >= size && syllables().any(|code| code.encode_utf16().eq(before[before.len() - size..].iter().copied()));
            if tone(before[start - 1]) || (1..=LONGEST_SYLLABLE).any(ends) {
                // The syllable, and the phrase with this syllable as its end
                for code in longer(&keys[start..]) {
                    add([bare(before), code.clone()].concat());
                    add(code);
                }
            }
        }
    }
    codes
}

/// The number of keys of the longest syllable without its tone
const LONGEST_SYLLABLE: usize = 3;
/// The syllables of Chinese without their tones, with the keys of the standard keyboard. A phrase can have an
/// unfinished last syllable. The search then asks the table for each syllable that starts with these keys.
const SYLLABLES: &str = ", - . / 0 1/ 10 18 19 1; 1i 1j 1l 1o 1p 1u 1u, 1u/ 1u0 1ul 1up 2. 2/ 20 28 29 2; 2j 2j/ 2j0 2ji \
    2jo 2jp 2k 2l 2o 2p 2u 2u, 2u. 2u/ 2u0 2ul 5 5. 5/ 50 58 59 5; 5j 5j/ 5j0 5j8 5j9 5j; 5ji 5jo \
    5jp 5k 5l 5o 5p 8 9 ; a. a/ a0 a8 a9 a; ai aj ak al ao ap au au, au. au/ au0 aul aup b b. b/ b0 \
    b; bj bj/ bj0 bji bjo bjp bk bl bp c. c/ c0 c8 c9 c; cj cj/ cj0 cj8 cj9 cj; cji cjo cjp ck cl \
    co cp d. d/ d0 d8 d9 d; dj dj/ dj0 dj8 dj9 dj; dji djo djp dk dl dp e. e/ e0 e8 e9 e; ej ej/ \
    ej0 ej8 ej9 ej; eji ejo ejp ek el eo ep fm fm, fm/ fm0 fmp fu fu, fu. fu/ fu0 fu8 fu; ful fup g \
    g. g/ g0 g8 g9 g; gj gj0 gj8 gj9 gj; gji gjo gjp gk gl go gp h h. h/ h0 h8 h9 h; hj hj/ hj0 hji \
    hjo hjp hk hl hp i j j/ j0 j8 j9 j; ji jo jp k l m m, m/ m0 mp n n. n/ n0 n8 n9 n; nj nj/ nj0 \
    nji njo njp nk nl no np o p q. q/ q0 q8 q9 q; qi qj ql qo qp qu qu, qu/ qu0 qu8 qul qup rm rm, \
    rm/ rm0 rmp ru ru, ru. ru/ ru0 ru8 ru; rul rup s. s/ s0 s8 s9 s; sj sj/ sj0 sji sjo sjp sk sl \
    sm sm, so sp su su, su. su/ su0 su; sul sup t t. t/ t0 t8 t9 t; tj tj/ tj0 tj8 tj9 tj; tji tjo \
    tjp tk tl tp u u, u. u/ u0 u8 u9 u; ui ul up vm vm, vm/ vm0 vmp vu vu, vu. vu/ vu0 vu8 vu; vul \
    vup w. w/ w0 w8 w9 w; wj wj/ wj0 wji wjo wjp wk wl wu wu, wu/ wu0 wul x. x/ x0 x8 x9 x; xi xj \
    xj/ xj0 xji xjp xk xl xm xm, xm0 xo xu xu, xu. xu/ xu0 xu8 xu; xul xup y y. y/ y0 y8 y9 y; yj \
    yj/ yj0 yji yjo yjp yk yl yo yp z. z/ z0 z8 z; zi zj zo zp zul";

fn syllables() -> impl Iterator<Item = &'static str> {
    SYLLABLES.split(' ')
}

/// The longer syllables that start with these keys
fn longer(keys: &[u16]) -> Vec<Word> {
    let starts = |code: &&str| code.len() > keys.len() && code.encode_utf16().zip(keys).all(|(a, &b)| a == b);
    syllables().filter(starts).map(|code| code.encode_utf16().collect()).collect()
}

/// The code without its tones
pub fn bare(keys: &[u16]) -> Word {
    keys.iter().copied().filter(|&key| !tone(key)).collect()
}

/// How a character or a row agrees with the typed keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    Exact,
    /// The character is correct only after another character of the same phrase.
    InPhrase,
    /// The keys are correct, but the user typed another tone.
    Contrary,
}

/// An input method.
pub trait Codes {
    fn longest(&self) -> usize;
    /// Can a code start with this key? A result must not end before a key that cannot start a code.
    fn starts(&self, _key: u16) -> bool {
        true
    }
    /// The places of the keys that count. The other keys belong to the next one that counts.
    fn counting(&mut self, keys: &[u16]) -> Result<Vec<usize>> {
        Ok((0..keys.len()).collect())
    }
    /// Has the last of these keys no effect? The answer depends only on these keys, so it stays the same
    /// when other keys follow.
    fn idle(&mut self, _keys: &[u16]) -> Result<bool> {
        Ok(false)
    }
    /// The longer codes of one character that start with these keys. It is empty if the input method does not
    /// complete a code.
    fn longer(&self, _keys: &[u16]) -> Vec<Word> {
        Vec::new()
    }
    /// The characters for one piece, each one time, in the order of the table.
    fn piece(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>>;
    /// The rows for these keys as one code. A row can be a character, a symbol, or a phrase.
    /// A phrase row is `Contrary` if the code does not show that the typed tones are correct.
    /// The search then compares its characters with the pieces.
    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>>;
}

/// Keep each word one time, at the first place of its best match. A row with another tone can come before the row with the typed
/// tone, and its place says nothing about the typed one.
fn distinct(rows: impl Iterator<Item = (Word, Match)>) -> Vec<(Word, Match)> {
    let mut found: Vec<(Word, Match)> = Vec::new();
    let mut best = std::collections::HashMap::new();
    for (word, grade) in rows {
        match best.get(&word) {
            Some(old) if *old <= grade => {}
            _ => {
                best.insert(word.clone(), grade);
                found.push((word, grade));
            }
        }
    }
    found.retain(|(word, grade)| best[word] == *grade);
    found
}

pub fn one_character(word: &[u16]) -> bool {
    char::decode_utf16(word.iter().copied()).count() == 1
}

/// Dayi, Array, Cangjie, and all other tables without tones.
pub struct Plain<T>(pub T);

impl<T: Table> Codes for Plain<T> {
    fn longest(&self) -> usize {
        self.0.longest(Column::Code)
    }

    fn piece(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let rows = self.direct(keys)?;
        Ok(rows.into_iter().filter(|(word, _)| one_character(word)).collect())
    }

    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let rows = self.0.rows(Column::Code, keys)?;
        Ok(distinct(rows.into_iter().map(|row| (row.word, Match::Exact))))
    }
}

/// The phonetic table. `code` has the tones, and `code3r` has no tones. A first tone has no key in
/// `code`, and the user can type Space for it.
pub struct Phonetic<T>(pub T);

pub const SPACE: u16 = b' ' as u16;
const NEUTRAL: u16 = b'7' as u16;

pub fn tone(key: u16) -> bool {
    [b'3', b'4', b'6', b'7', b' '].iter().any(|&t| u16::from(t) == key)
}

/// The sounds and the typed tone. A tone ends a syllable, so another place gives no result.
fn syllable(keys: &[u16]) -> Option<(&[u16], Option<u16>)> {
    let (body, end) = match keys {
        [body @ .., last] if tone(*last) => (body, Some(*last)),
        _ => (keys, None),
    };
    (!body.is_empty() && !body.iter().any(|&key| tone(key))).then_some((body, end))
}

fn grade(row: &Row, body: &[u16], typed: Option<u16>) -> Match {
    match typed {
        None => Match::Exact,
        Some(SPACE) if row.code == body => Match::Exact,
        Some(end) if row.code.split_last() == Some((&end, body)) => Match::Exact,
        // Many characters lose their tone after the first syllable of a phrase.
        Some(NEUTRAL) => Match::InPhrase,
        Some(_) => Match::Contrary,
    }
}

impl<T: Table> Phonetic<T> {
    /// Can these keys end with a syllable that has a character with this tone? `keys` has no tone. The keys before the
    /// syllable must be complete syllables, as in the search.
    fn takes(&mut self, keys: &[u16], tone: u16) -> Result<bool> {
        // A longer part is no syllable. Without this limit, each part asks the host.
        let longest = self.0.longest(Column::Code3r);
        let mut ends = vec![true];
        for end in 1..keys.len() {
            let mut complete = false;
            for start in (end.saturating_sub(longest)..end).filter(|&start| ends[start]) {
                complete = complete || !self.piece(&keys[start..end])?.is_empty();
            }
            ends.push(complete);
        }
        for start in (keys.len().saturating_sub(longest)..keys.len()).filter(|&start| ends[start]) {
            if self.piece(&[&keys[start..], &[tone]].concat())?.iter().any(|(_, grade)| *grade == Match::Exact) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl<T: Table> Codes for Phonetic<T> {
    fn longest(&self) -> usize {
        self.0.longest(Column::Code3r) + 1
    }

    fn starts(&self, key: u16) -> bool {
        !tone(key)
    }

    /// If the user types several tones after a syllable, the last one counts. The table must have a character of the
    /// syllable with this tone. Otherwise all keys count as typed, and `idle` decides. The owner decided this rule.
    /// A Space directly after the syllable is its first tone. A later Space is no tone.
    fn counting(&mut self, keys: &[u16]) -> Result<Vec<usize>> {
        let mut counting = Vec::with_capacity(keys.len());
        let mut start = 0;
        while start < keys.len() {
            let body = start + keys[start..].iter().take_while(|&&key| !tone(key)).count();
            let end = body + keys[body..].iter().take_while(|&&key| tone(key)).count();
            counting.extend(start..body);
            let last = keys[body..end].iter().rposition(|&key| key != SPACE).map_or(body, |place| body + place);
            // Without a key between the syllable and the last tone, nothing changes.
            let replaced = last > body && self.takes(&keys[start..body], keys[last])?;
            counting.extend(if replaced { last } else { body }..end);
            start = end;
        }
        Ok(counting)
    }

    /// Space is the first tone of the syllable before it only if the user typed the tone or Space of each
    /// earlier syllable. Otherwise the user types no tones, and Space must not remove the results.
    /// This is the rule of LIME.
    /// Space is also idle if no character of the last syllable has the first tone.
    fn idle(&mut self, keys: &[u16]) -> Result<bool> {
        let Some((&SPACE, before)) = keys.split_last() else {
            return Ok(false);
        };
        // Another Space has no other effect than the first one.
        let before = &before[..before.iter().rposition(|&key| key != SPACE).map_or(0, |place| place + 1)];
        // A Space after a typed tone has no effect, also if no character of the syllable has this tone.
        if before.last().is_some_and(|&key| tone(key)) {
            return Ok(true);
        }
        for part in before.split(|&key| tone(key)).filter(|part| !part.is_empty()) {
            // More than one syllable without a tone between them.
            if self.piece(part)?.is_empty() {
                return Ok(true);
            }
        }
        // Without a last syllable, the search decides.
        let start = before.iter().rposition(|&key| tone(key)).map_or(0, |place| place + 1);
        Ok(start < before.len() && !self.piece(&keys[start..=before.len()])?.iter().any(|(_, grade)| *grade == Match::Exact))
    }

    fn longer(&self, keys: &[u16]) -> Vec<Word> {
        longer(keys)
    }

    /// The rows for a single symbol, for example ㄋ, are no syllables. All of them have one key. Some
    /// characters are not in the main blocks of Unicode, for example 〇.
    fn piece(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let Some((body, end)) = syllable(keys) else {
            return Ok(Vec::new());
        };
        let rows = self.0.rows(Column::Code3r, body)?.into_iter();
        let characters = rows.filter(|row| single(&row.word) || (body.len() > 1 && one_character(&row.word)));
        Ok(distinct(characters.map(|row| {
            let grade = grade(&row, body, end);
            (row.word, grade)
        })))
    }

    /// The code of a phrase has no tones.
    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        let bare = bare(keys);
        if bare.is_empty() {
            return Ok(Vec::new());
        }
        let typed = syllable(keys);
        let rows = self.0.rows(Column::Code3r, &bare)?.into_iter();
        Ok(distinct(rows.filter_map(|row| {
            let grade = match (one_character(&row.word), typed) {
                (true, Some((body, end))) => grade(&row, body, end),
                (true, None) => return None,
                (false, _) if bare == keys => Match::Exact,
                (false, _) => Match::Contrary,
            };
            Some((row.word, grade))
        })))
    }
}
