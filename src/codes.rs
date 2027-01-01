//! The part of the 連打 search that depends on the input method: the characters for one piece of
//! the keys, and the rows of the table for the full keys. Everything else is in continuous.rs.
use crate::continuous::Quick;
use crate::entry::Result;
use crate::keys::Keyboard;
use crate::search::{Choice, Match, Piece};
use crate::selection::single;
use crate::spoken::Tones;
use std::rc::Rc;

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
    /// The code without tones, and all codes of the request are one list. For a keyboard whose keys have two meanings.
    Readings,
    /// The characters whose code starts with a code and is longer, for a table without tones. The result has all of them.
    Begun,
}

/// The table of an input method. The rows come in the order of the table.
pub trait Table {
    /// The number of keys of the longest code of one character in this column.
    fn longest(&self, column: Column) -> usize;
    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>>;
    /// The rows for these codes without tones, as one list in the order of the table.
    fn readings(&mut self, codes: &[Word]) -> Result<Vec<Row>> {
        let rows = codes.iter().map(|code| self.rows(Column::Code3r, code)).collect::<Result<Vec<_>>>()?;
        Ok(rows.concat())
    }
    /// All characters whose code starts with this one and is longer. It is only for a table without tones.
    fn begun(&mut self, _code: &[u16]) -> Result<Rc<Vec<Row>>> {
        Ok(Rc::default())
    }
    /// The part of the uses of this character that has the reading of this row. It is 1 if the table does not tell it.
    fn share(&self, _row: &Row) -> f64 {
        1.0
    }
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

fn is_syllable(keys: &[u16]) -> bool {
    static ALL: std::sync::OnceLock<std::collections::HashSet<Word>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| syllables().map(|code| code.encode_utf16().collect()).collect()).contains(keys)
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
    /// The characters whose code starts with these keys and is longer, each one time. The active table decides alone.
    fn begun(&mut self, keys: &[u16]) -> Result<Begun>;
    /// The characters for one piece, each one time, in the order of the table.
    fn piece(&mut self, keys: &[u16]) -> Result<Vec<Choice>>;
    /// The rows for these keys as one code. A row can be a character, a symbol, or a phrase.
    /// A phrase row is `Contrary` if the code does not show that the typed tones are correct.
    /// The search then compares its characters with the pieces.
    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>>;
    /// The words that a lookup of the table has and that `direct` does not trust or does not give: the rows whose code has
    /// the typed tones, for example a phrase, and the rows whose code is a tone only. Only a list of the rows of the table uses them.
    fn written(&mut self, _keys: &[u16]) -> Result<Vec<Word>> {
        Ok(Vec::new())
    }
}

/// Keep each word one time, at the first place of its best match. A row with another tone can come before the row with the typed
/// tone, and its place says nothing about the typed one.
/// The last values are the share of the reading and its code. The readings of one word with the best match add their shares and tones. An equal
/// row, for example after an import, is the same reading, so it counts one time.
fn best(rows: impl Iterator<Item = (Word, Match, f64, Word)>) -> Vec<(Word, Match, f64, Tones)> {
    let mut found: Vec<(Word, Match, f64, Tones)> = Vec::new();
    let mut best: std::collections::HashMap<Word, usize> = std::collections::HashMap::new();
    // For each place in `found`, the code of its first row. `others` has the codes of the other rows.
    let mut first: Vec<Word> = Vec::new();
    let mut others = std::collections::HashSet::new();
    for (word, grade, share, code) in rows {
        match best.get(&word) {
            Some(&old) if found[old].1 < grade => {}
            Some(&old) if found[old].1 == grade => {
                let tones = Tones::of(&code);
                if first[old] != code && others.insert((old, code)) {
                    found[old].2 += share;
                    found[old].3.add(tones);
                }
            }
            _ => {
                best.insert(word.clone(), found.len());
                found.push((word, grade, share, Tones::of(&code)));
                first.push(code);
            }
        }
    }
    let mut place = 0;
    found.retain(|one| {
        place += 1;
        best[&one.0] == place - 1
    });
    found
}

/// The same for rows with one character
fn choices(rows: impl Iterator<Item = (Word, Match, f64, Word)>) -> Vec<Choice> {
    let choice = |(place, (word, grade, share, tones)): (u32, (Word, Match, f64, Tones))| Choice { word: word[..].into(), grade, place, share: share.min(1.0).log10(), tones };
    (0..).zip(best(rows)).map(choice).collect()
}

/// The same without shares
fn distinct(rows: impl Iterator<Item = (Word, Match)>) -> Vec<(Word, Match)> {
    best(rows.map(|(word, grade)| (word, grade, 1.0, Word::new()))).into_iter().map(|(word, grade, ..)| (word, grade)).collect()
}

/// The characters whose code starts with some keys and is longer, each one time and with its shortest code
#[derive(Default)]
pub struct Begun {
    pub piece: Piece,
    /// All codes as one text, and the end of each one. A list for one key can have thousands of characters.
    codes: Word,
    ends: Vec<u32>,
}

impl Begun {
    /// With `tones`, the readings of a character add their shares and tones. Each reading counts, because the user has not typed a tone.
    fn new(table: &impl Table, rows: &[Row], tones: bool) -> Self {
        struct One<'a> {
            first: &'a Row,
            shortest: &'a Row,
            share: f64,
            tones: Tones,
        }
        let mut found: Vec<One> = Vec::with_capacity(rows.len());
        let mut places: std::collections::HashMap<&[u16], usize, Quick> = std::collections::HashMap::with_capacity_and_hasher(rows.len(), Quick::default());
        // An equal row is the same reading. Few characters have more than one row.
        let mut others = std::collections::HashSet::new();
        for row in rows.iter().filter(|row| one_character(&row.word)) {
            let (share, tone) = if tones { (table.share(row), Tones::of(&row.code)) } else { (1.0, Tones::default()) };
            let place = *places.entry(&row.word).or_insert(found.len());
            let Some(one) = found.get_mut(place) else {
                found.push(One { first: row, shortest: row, share, tones: tone });
                continue;
            };
            if one.first.code != row.code && others.insert((place, &row.code)) {
                one.share += share;
                one.tones.add(tone);
            }
            if (row.code.len(), &row.code) < (one.shortest.code.len(), &one.shortest.code) {
                one.shortest = row;
            }
        }
        let (mut codes, mut ends) = (Word::new(), Vec::with_capacity(found.len()));
        for one in &found {
            codes.extend(&one.shortest.code);
            ends.push(codes.len() as u32);
        }
        codes.shrink_to_fit();
        let choice = |(place, one): (u32, &One)| Choice {
            word: one.first.word[..].into(),
            grade: Match::Exact,
            place,
            share: if one.share < 1.0 { one.share.log10() } else { 0.0 },
            tones: one.tones,
        };
        Self { piece: Piece::new((0..).zip(&found).map(choice).collect()), codes, ends }
    }

    /// The shortest code of a character
    pub fn code(&self, word: &[u16]) -> Option<&[u16]> {
        let place = self.piece.get(word)?.place as usize;
        let start = place.checked_sub(1).map_or(0, |before| self.ends[before] as usize);
        Some(&self.codes[start..self.ends[place] as usize])
    }
}

fn exact(piece: &[Choice]) -> bool {
    piece.iter().any(|one| one.grade == Match::Exact)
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

    fn begun(&mut self, keys: &[u16]) -> Result<Begun> {
        let rows = self.0.begun(keys)?;
        Ok(Begun::new(&self.0, &rows, false))
    }

    fn piece(&mut self, keys: &[u16]) -> Result<Vec<Choice>> {
        let rows = self.0.rows(Column::Code, keys)?.into_iter().filter(|row| one_character(&row.word));
        Ok(choices(rows.map(|row| (row.word, Match::Exact, 1.0, Word::new()))))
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
    fn begun_rows(&mut self, keys: &[u16]) -> Result<Vec<Row>> {
        let rows = longer(keys).iter().map(|code| self.0.rows(Column::Code3r, code)).collect::<Result<Vec<_>>>()?;
        Ok(rows.concat())
    }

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
            if exact(&self.piece(&[&keys[start..], &[tone]].concat())?) {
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
        Ok(start < before.len() && !exact(&self.piece(&keys[start..=before.len()])?))
    }

    fn longer(&self, keys: &[u16]) -> Vec<Word> {
        longer(keys)
    }

    fn begun(&mut self, keys: &[u16]) -> Result<Begun> {
        let rows = self.begun_rows(keys)?;
        Ok(Begun::new(&self.0, &rows, true))
    }

    /// The rows for a single symbol, for example ㄋ, are no syllables. All of them have one key. Some
    /// characters are not in the main blocks of Unicode, for example 〇.
    /// A table can also have rare characters for a consonant alone, for example 㧍 for ㄅ. They are only in the list of this one
    /// key, see `direct`. As a syllable, they would come before the phrases of 快拼, for example 㧍是 before 不是 for `1g`.
    fn piece(&mut self, keys: &[u16]) -> Result<Vec<Choice>> {
        let Some((body, end)) = syllable(keys) else {
            return Ok(Vec::new());
        };
        if body.len() == 1 && !is_syllable(body) {
            return Ok(Vec::new());
        }
        let rows = self.0.rows(Column::Code3r, body)?.into_iter();
        let characters = rows.filter(|row| single(&row.word) || (body.len() > 1 && one_character(&row.word)));
        Ok(choices(characters.map(|row| {
            let (grade, share) = (grade(&row, body, end), self.0.share(&row));
            (row.word, grade, share, row.code)
        })))
    }

    fn written(&mut self, keys: &[u16]) -> Result<Vec<Word>> {
        let typed = |code: &[u16]| code.iter().copied().filter(|&key| key != SPACE).collect::<Word>();
        if bare(keys).is_empty() {
            let code = typed(keys);
            let rows = if code.is_empty() { Vec::new() } else { self.0.rows(Column::Code, &code)? };
            return Ok(rows.into_iter().map(|row| row.word).collect());
        }
        let rows = self.0.rows(Column::Code3r, &bare(keys))?.into_iter();
        Ok(rows.filter(|row| typed(&row.code) == typed(keys)).map(|row| row.word).collect())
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

/// The phonetic table with a keyboard whose keys have two or three meanings. The keys are the typed ones. A syllable shows
/// which meaning is right, and a phrase shows it if two syllables are possible.
pub struct Dual<T> {
    pub table: T,
    pub keyboard: Keyboard,
}

/// The best reading of each character for some typed keys, with its tone
pub type Known = std::collections::HashMap<Word, std::collections::HashMap<Word, (Match, Word)>>;

/// A code without tones, and the tone
type Reading = (Word, Option<u16>);

/// The longest input for a phrase of the table, and the most codes that one request has for it. A row of the table with more
/// keys is no candidate for it, but the search still builds the phrase from its characters.
const LONGEST_DUAL: usize = 16;
const MOST_CODES: usize = 64;

impl<T: Table> Dual<T> {
    /// The syllables that these keys can be. Only the last key can be a tone.
    pub fn readings(&self, keys: &[u16]) -> Vec<Reading> {
        if keys.is_empty() || keys.len() > LONGEST_SYLLABLE + 1 {
            return Vec::new();
        }
        let mut found: Vec<Word> = vec![Word::new()];
        for &key in keys {
            let meanings = self.keyboard.meanings(key);
            found = found.iter().flat_map(|front| meanings.iter().map(move |&key| [&front[..], &[key]].concat())).collect();
        }
        let split = |code: Word| syllable(&code).map(|(body, end)| (body.to_vec(), end));
        found.into_iter().filter_map(split).filter(|(body, _)| is_syllable(body)).collect()
    }

    /// The rows of the syllables that these keys only begin, with each meaning of the keys
    pub fn begun_rows(&mut self, keys: &[u16]) -> Result<Vec<Row>> {
        if keys.is_empty() || keys.len() >= LONGEST_SYLLABLE {
            return Ok(Vec::new());
        }
        let mut found: Vec<Word> = vec![Word::new()];
        for &key in keys {
            let meanings = self.keyboard.meanings(key);
            found = found.iter().flat_map(|front| meanings.iter().map(move |&key| [&front[..], &[key]].concat())).collect();
        }
        let mut codes: Vec<Word> = Vec::new();
        for code in found.iter().filter(|code| !code.iter().any(|&key| tone(key))).flat_map(|code| longer(code)) {
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
        if codes.is_empty() { Ok(Vec::new()) } else { self.table.readings(&codes) }
    }

    /// The rows of these syllables, and how they agree with their tones
    fn graded(&mut self, readings: &[Reading]) -> Result<Vec<(Row, Match)>> {
        let mut codes: Vec<Word> = Vec::new();
        for (body, _) in readings {
            if !codes.contains(body) {
                codes.push(body.clone());
            }
        }
        let rows = if codes.is_empty() { Vec::new() } else { self.table.readings(&codes)? };
        let grades = rows.into_iter().filter_map(|row| {
            let same = readings.iter().filter(|(body, _)| *body == bare(&row.code));
            let grade = same.map(|(body, end)| grade(&row, body, *end)).min()?;
            Some((row, grade))
        });
        Ok(grades.collect())
    }

    /// Do these keys have complete syllables only, each one with its tone?
    fn toned(&mut self, keys: &[u16]) -> Result<Vec<bool>> {
        let mut ends = vec![true];
        for end in 1..=keys.len() {
            let mut complete = false;
            for start in (end.saturating_sub(LONGEST_SYLLABLE + 1)..end).filter(|&start| ends[start]) {
                let toned: Vec<_> = self.readings(&keys[start..end]).into_iter().filter(|(_, tone)| tone.is_some()).collect();
                complete = complete || self.graded(&toned)?.iter().any(|(_, grade)| *grade == Match::Exact);
            }
            ends.push(complete);
        }
        Ok(ends)
    }

    /// The codes of the phrases that all these keys can be, without tones, and if no key was a tone
    fn sequences(&self, keys: &[u16]) -> Vec<(Word, bool)> {
        if keys.len() > LONGEST_DUAL {
            return Vec::new();
        }
        let mut ends: Vec<Vec<(Word, bool)>> = vec![vec![(Word::new(), true)]];
        for end in 1..=keys.len() {
            let mut here: Vec<(Word, bool)> = Vec::new();
            for start in end.saturating_sub(LONGEST_SYLLABLE + 1)..end {
                for (body, tone) in if ends[start].is_empty() { Vec::new() } else { self.readings(&keys[start..end]) } {
                    for (front, plain) in &ends[start] {
                        let one = ([&front[..], &body[..]].concat(), *plain && tone.is_none());
                        if let Some(other) = here.iter_mut().find(|other| other.0 == one.0) {
                            other.1 |= one.1;
                        } else if here.len() < MOST_CODES {
                            here.push(one);
                        }
                    }
                }
            }
            ends.push(here);
        }
        ends.pop().unwrap()
    }

    /// Can these typed keys give this code of the table, with its tones?
    fn spelled(&self, code: &[u16], keys: &[u16]) -> bool {
        if keys.is_empty() {
            return code.iter().all(|&key| key == SPACE);
        }
        let code = &code[code.iter().take_while(|&&key| key == SPACE).count()..];
        (1..=keys.len().min(LONGEST_SYLLABLE + 1)).any(|end| {
            self.readings(&keys[..end]).into_iter().any(|(mut one, tone)| {
                one.extend(tone.filter(|&tone| tone != SPACE));
                code.strip_prefix(&one[..]).is_some_and(|rest| self.spelled(rest, &keys[end..]))
            })
        })
    }

    /// The best reading of each character for these keys
    fn known(&mut self, keys: &[u16]) -> Result<std::collections::HashMap<Word, (Match, Word)>> {
        let mut found = std::collections::HashMap::new();
        for reading in self.readings(keys) {
            let rows = self.graded(std::slice::from_ref(&reading))?;
            let code: Word = reading.0.into_iter().chain(reading.1).collect();
            for (row, grade) in rows.into_iter().filter(|(row, _)| one_character(&row.word)) {
                let best = found.entry(row.word).or_insert_with(|| (grade, code.clone()));
                if grade < best.0 {
                    *best = (grade, code.clone());
                }
            }
        }
        Ok(found)
    }

    /// The standard keys for these typed keys of a result, with the tones. It is none if the table has another reading.
    pub fn code(&mut self, known: &mut Known, word: &[u16], keys: &[u16], cuts: &[usize]) -> Result<Option<Word>> {
        let units = |word: &[u16]| char::decode_utf16(word.iter().copied()).map(|c| c.map_or(1, char::len_utf16)).collect::<Vec<_>>();
        let sizes = units(word);
        if sizes.len() == cuts.len() && cuts.iter().sum::<usize>() == keys.len() {
            let (mut code, mut key, mut at) = (Word::new(), 0, 0);
            for (size, cut) in sizes.iter().zip(cuts) {
                let (character, part) = (&word[at..at + size], &keys[key..key + cut]);
                if !known.contains_key(part) {
                    known.insert(part.to_vec(), self.known(part)?);
                }
                let Some((_, one)) = known[part].get(character) else { break };
                code.extend(one);
                (key, at) = (key + cut, at + size);
            }
            if at == word.len() {
                return Ok(Some(code));
            }
        }
        // A symbol, or a phrase of the table whose characters have other codes
        let codes: Vec<Word> = match keys {
            [key] => self.keyboard.meanings(*key).into_iter().map(|key| vec![key]).collect(),
            _ => self.sequences(keys).into_iter().map(|one| one.0).collect(),
        };
        for code in codes {
            if self.table.rows(Column::Code3r, &code)?.iter().any(|row| row.word == word) {
                return Ok(Some(code));
            }
        }
        Ok(None)
    }
}

impl<T: Table> Codes for Dual<T> {
    fn longest(&self) -> usize {
        LONGEST_SYLLABLE + 1
    }

    fn starts(&self, key: u16) -> bool {
        key != SPACE
    }

    fn begun(&mut self, keys: &[u16]) -> Result<Begun> {
        let rows = self.begun_rows(keys)?;
        Ok(Begun::new(&self.table, &rows, true))
    }

    /// Space is the first tone of the syllable before it if each earlier syllable has a tone, as in `Phonetic`.
    fn idle(&mut self, keys: &[u16]) -> Result<bool> {
        let Some((&SPACE, before)) = keys.split_last() else {
            return Ok(false);
        };
        if before.last().is_none_or(|&key| key == SPACE) {
            return Ok(true);
        }
        let ends = self.toned(before)?;
        for start in (before.len().saturating_sub(LONGEST_SYLLABLE)..before.len()).filter(|&start| ends[start]) {
            if exact(&self.piece(&keys[start..])?) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn piece(&mut self, keys: &[u16]) -> Result<Vec<Choice>> {
        let readings = self.readings(keys);
        let rows = self.graded(&readings)?.into_iter();
        let characters = rows.filter(|(row, _)| single(&row.word) || (bare(&row.code).len() > 1 && one_character(&row.word)));
        Ok(choices(characters.map(|(row, grade)| {
            let share = self.table.share(&row);
            (row.word, grade, share, row.code)
        })))
    }

    fn written(&mut self, keys: &[u16]) -> Result<Vec<Word>> {
        let mut found = Vec::new();
        if let [key] = keys {
            for key in self.keyboard.meanings(*key).into_iter().filter(|&key| tone(key) && key != SPACE) {
                found.extend(self.table.rows(Column::Code, &[key])?.into_iter().map(|row| row.word));
            }
        }
        let codes: Vec<Word> = self.sequences(keys).into_iter().map(|one| one.0).collect();
        if !codes.is_empty() {
            let rows = self.table.readings(&codes)?.into_iter();
            found.extend(rows.filter(|row| self.spelled(&row.code, keys)).map(|row| row.word));
        }
        Ok(found)
    }

    fn direct(&mut self, keys: &[u16]) -> Result<Vec<(Word, Match)>> {
        if let [key] = keys {
            // The first meaning comes first, and it can be a symbol.
            let mut found = Vec::new();
            for key in self.keyboard.meanings(*key).into_iter().filter(|&key| !tone(key)) {
                found.extend(self.table.rows(Column::Code3r, &[key])?.into_iter().map(|row| (row.word, Match::Exact)));
            }
            return Ok(distinct(found.into_iter()));
        }
        let characters = self.graded(&self.readings(keys))?.into_iter().filter(|(row, _)| one_character(&row.word));
        let mut found: Vec<_> = characters.map(|(row, grade)| (row.word, grade)).collect();
        let sequences = self.sequences(keys);
        if !sequences.is_empty() {
            let codes: Vec<Word> = sequences.iter().map(|one| one.0.clone()).collect();
            let rows = self.table.readings(&codes)?.into_iter().filter(|row| !one_character(&row.word));
            found.extend(rows.map(|row| {
                let plain = sequences.iter().any(|(code, plain)| *plain && *code == bare(&row.code));
                (row.word, if plain { Match::Exact } else { Match::Contrary })
            }));
        }
        Ok(distinct(found.into_iter()))
    }
}
