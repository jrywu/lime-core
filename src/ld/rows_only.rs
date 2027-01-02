//! The list of a session with `rows_only`: only rows of the table, in the order of the table. It does no 連打 search, and it
//! takes nothing from the model, the learning, or 快拼.
use super::{Found, Host, HostRow, MORE_NEAR, Result, Session, Source, TABLE, UNFINISHED, USED, Word};
use crate::codes::{self, Codes, Column, Dual, Phonetic, Plain};
use crate::continuous::{Candidate, Kind, LONGEST_INPUT, NEAR_FIRST};
use crate::search::Match;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// LIME 6 looks in the column `code` for a shorter form of the keys if a tone is in their middle, or if they end with a tone and
/// are more than four. If they end with a tone and are at most four, it looks for the start before the tone.
#[derive(Default)]
pub(super) struct WithoutTones {
    /// The codes of the first rule, without tones and Space
    codes: Vec<Word>,
    /// The rows of these codes, then of longer codes, and then of their starts, the longest one first
    rows: Vec<HostRow>,
    /// The rows of the start before a last tone
    before_tone: Vec<HostRow>,
}

/// The longest start that LIME 6 looks for
const LONGEST_START: usize = 5;
/// The most codes that the meanings of the keys of 許氏 and 倚天26 give at one time
const MOST_MEANINGS: usize = 256;

/// The place of the first tone after the first key. A tone as the first key does not count, as in LIME 6.
fn first_tone(keys: &[u16]) -> Option<usize> {
    (1..keys.len()).find(|&place| codes::tone(keys[place]))
}

fn without_tones(keys: &[u16]) -> Option<Word> {
    let first = first_tone(keys)?;
    let applies = keys.len() > 4 || first + 1 < keys.len();
    let code = codes::bare(keys);
    (applies && !code.is_empty()).then_some(code)
}

/// The start before a last tone, for at most four keys
fn before_last_tone(keys: &[u16]) -> Option<Word> {
    first_tone(keys).filter(|&place| keys.len() <= 4 && place + 1 == keys.len()).map(|place| keys[..place].to_vec())
}

impl Session {
    /// The keys of the table that the typed keys can be, each with the longest start of its code without tones that the table
    /// has. The two differ only with 許氏 and 倚天26. There, a meaning stays after the table has no code for all of it, because
    /// LIME 6 also has the rows of its starts.
    fn meant(&self, host: &mut impl Host, keys: &[u16]) -> Result<Vec<(Word, Word)>> {
        if !self.options.keyboard.dual() {
            return Ok(vec![(keys.to_vec(), codes::bare(keys))]);
        }
        let mut found = vec![(Word::new(), Word::new())];
        for &key in keys {
            let mut next: Vec<(Word, Word)> = Vec::new();
            let (mut whole, mut ended) = (0, HashSet::new());
            for (front, known) in &found {
                let complete = *known == codes::bare(front);
                for meaning in self.options.keyboard.meanings(key) {
                    let one = [&front[..], &[meaning]].concat();
                    let code = codes::bare(&one);
                    if complete && (code.is_empty() || host.has_code(&code)?) {
                        if whole < MOST_MEANINGS {
                            whole += 1;
                            next.push((one, code));
                        }
                    } else if ended.insert((known.clone(), first_tone(&one))) {
                        // The later keys of such meanings give the same starts.
                        next.push((one, known.clone()));
                    }
                }
            }
            found = next;
        }
        Ok(found)
    }

    pub(super) fn load_without_tones(&mut self, host: &mut impl Host, keys: &[u16]) -> Result<()> {
        self.without_tones = WithoutTones::default();
        if !self.options.phonetic || keys.len() > LONGEST_INPUT {
            return Ok(());
        }
        let meant = self.meant(host, keys)?;
        let (mut codes, mut fronts) = (Vec::new(), Vec::new());
        let mut starts: [Vec<Word>; LONGEST_START] = Default::default();
        for (keys, known) in &meant {
            if let Some(code) = without_tones(keys) {
                for (size, list) in (1..code.len()).zip(&mut starts) {
                    list.extend(known.get(..size).map(<[u16]>::to_vec));
                }
                if *known == code && !codes.contains(&code) {
                    codes.push(code);
                }
            } else if keys.last().is_some_and(|&key| codes::tone(key)) {
                // A replaced tone can leave only one tone, so the condition on the counted keys comes later.
                let code = codes::bare(keys);
                if !code.is_empty() && !fronts.contains(&code) {
                    fronts.push(code);
                }
            }
        }
        // 許氏 and 倚天26 have no replaced tones, so the condition can come here.
        if self.options.keyboard.dual() {
            fronts = meant.iter().filter_map(|(keys, _)| before_last_tone(keys)).collect();
            fronts.dedup();
        }
        let before_tone = if fronts.is_empty() { Vec::new() } else { host.rows_of_codes(&fronts)? };
        let mut rows = Vec::new();
        if !codes.is_empty() {
            rows = host.rows_of_codes(&codes)?;
            let longer = host.longer_without_tones(&keys.to_vec(), &codes)?;
            rows.extend(longer.into_iter().filter(|one| codes.iter().any(|code| one.row.code.len() > code.len() && one.row.code.starts_with(code))));
        }
        for mut list in starts.into_iter().rev() {
            list.sort_unstable();
            list.dedup();
            if !list.is_empty() {
                rows.extend(host.rows_of_codes(&list)?);
            }
        }
        self.without_tones = WithoutTones { codes, rows, before_tone };
        Ok(())
    }

    /// Add rows that take all keys.
    fn add_whole(&mut self, list: &mut List, rows: Vec<HostRow>, keys: usize) {
        for HostRow { row, used, .. } in rows {
            if row.word.is_empty() || self.files.model.blocked(&row.word) {
                continue;
            }
            let codes = &self.without_tones.codes;
            let longer = !codes.is_empty() && codes.iter().all(|code| row.code.len() > code.len());
            let cuts = if codes::one_character(&row.word) { vec![keys] } else { Vec::new() };
            let flags = if longer { UNFINISHED } else { 0 } | if used { USED } else { 0 };
            list.add(Found { text: row.word, keys, cuts, source: TABLE, flags, code: row.code });
        }
    }

    /// The codes that the rows of all starts of the keys need. One request gets them before the read of the database starts.
    pub(super) fn load_starts(&mut self, host: &mut impl Host, column: Column, keys: &[u16]) -> Result<()> {
        let phonetic = self.options.phonetic;
        let mut starts: Vec<Word> = (1..=keys.len()).map(|end| if phonetic { codes::bare(&keys[..end]) } else { keys[..end].to_vec() }).collect();
        starts.retain(|code| !code.is_empty());
        starts.dedup();
        self.cache.load(host, column, starts)
    }

    /// The order: the rows of all keys, then the rows of longer and shorter codes if the host wants them, and then the rows that
    /// take only the first keys, the longest start first. The other keys stay typed. 注音 has only longer codes in the second
    /// part. A text that the user removed is in no part.
    pub(super) fn table_only(&mut self, host: &mut impl Host, keys: &[u16]) -> Result<Vec<Found>> {
        let used = &keys[..keys.len().min(LONGEST_INPUT)];
        let keyboard = self.options.keyboard;
        let source = Source { cache: &mut self.cache, host: &mut *host, shares: None };
        let (counted, starts) = if self.options.phonetic && keyboard.dual() {
            starts(&mut Dual { table: source, keyboard }, used)?
        } else if self.options.phonetic {
            starts(&mut Phonetic(source), used)?
        } else {
            starts(&mut Plain(source), used)?
        };
        let mut starts = starts;
        let ranked = !self.options.phonetic && self.order_as_lime(host, used, &mut starts)?;
        let dual = match self.options.phonetic && keyboard.dual() && used.len() == keys.len() {
            true => host.lime_dual(keyboard, used)?,
            false => None,
        };
        // The order of LIME 6 applies to the complete list, so the limit comes after it.
        let most = if dual.is_some() { usize::MAX } else { self.most };
        let mut list = List { found: Vec::new(), seen: HashSet::new(), most };
        // 許氏 and 倚天26 have no replaced tones, so `counted` is the typed keys.
        let before_tone = self.options.keyboard.dual() || before_last_tone(&counted).is_some();
        // With sort, the rows of all keys without a tone have the order of LIME 6, as the other rows of a code.
        let lime = match self.options.phonetic && !keyboard.dual() && !used.iter().any(|&key| codes::tone(key)) {
            true => host.lime_order(used)?,
            false => Vec::new(),
        };
        let mut starts = starts.into_iter().peekable();
        while let Some((end, mut words)) = starts.next_if(|(end, _)| *end == used.len()) {
            if !lime.is_empty() {
                words.sort_by_key(|word| lime.iter().position(|one| one.row.word == *word).unwrap_or(usize::MAX));
            }
            self.add_rows(host, &mut list, keys, end, words)?;
        }
        let later = if used.len() < keys.len() {
            Vec::new()
        } else if self.options.phonetic && !self.without_tones.codes.is_empty() && host.removes_tones() {
            // The one request for longer codes is the one without tones.
            Vec::new()
        } else if self.options.phonetic {
            let meanings = |&key: &u16| if keyboard.dual() { keyboard.meanings(key).to_vec() } else { vec![key] };
            let meanings: Vec<Word> = counted.iter().map(meanings).collect();
            self.near_rows(host, &mut list, keys, &counted, Some(&meanings), false)?
        } else {
            // The ranked starts have the shorter codes, so only the longer ones come from here.
            self.near_rows(host, &mut list, keys, keys, None, ranked)?
        };
        let order = match self.options.phonetic && !keyboard.dual() {
            true => self.shorter_order(host, &counted)?,
            false => None,
        };
        let rows = std::mem::take(&mut self.without_tones.before_tone);
        if let Some(order) = order {
            let mut shorter: Vec<Shorter> = Vec::new();
            if before_tone {
                shorter.extend(rows.into_iter().map(Shorter::Whole));
            }
            shorter.extend(starts.flat_map(|(end, words)| words.into_iter().map(move |word| Shorter::Start(end, word))));
            // As in LIME 6, the rows of the keys without tones and of longer codes come before all shorter codes.
            let size = self.without_tones.codes.first().map_or(0, Vec::len);
            let (whole, short): (Vec<_>, Vec<_>) =
                std::mem::take(&mut self.without_tones.rows).into_iter().partition(|one| one.row.code.len() >= size);
            self.add_whole(&mut list, whole, keys.len());
            shorter.extend(short.into_iter().map(Shorter::Whole));
            let mut places = HashMap::new();
            for (place, word) in order.into_iter().enumerate() {
                places.entry(word).or_insert(place);
            }
            // Stable: a row that LIME 6 does not have stays after the others, in its old order.
            shorter.sort_by_cached_key(|one| places.get(one.word()).copied().unwrap_or(usize::MAX));
            for one in shorter {
                match one {
                    Shorter::Start(end, word) => self.add_rows(host, &mut list, keys, end, vec![word])?,
                    Shorter::Whole(row) => self.add_whole(&mut list, vec![row], keys.len()),
                }
            }
            for one in later {
                list.add(one);
            }
        } else {
            if before_tone {
                self.add_whole(&mut list, rows, keys.len());
            }
            for (end, words) in starts {
                self.add_rows(host, &mut list, keys, end, words)?;
            }
            for one in later {
                list.add(one);
            }
            let rows = std::mem::take(&mut self.without_tones.rows);
            self.add_whole(&mut list, rows, keys.len());
        }
        let mut found = list.found;
        if let Some(order) = dual {
            found = self.as_lime_dual(keys, order, found);
        }
        if self.options.phonetic && !keyboard.dual() && used.len() == keys.len() && host.has_near() {
            found = self.first_syllable_near_top(host, keys, &counted, found)?;
        }
        Ok(found)
    }

    /// The words of the shorter codes in the order of LIME 6, which has them as one list. With a tone, LIME 6 compares them with
    /// `code`, and the code is the one without tones if the first rule of `WithoutTones` applies.
    fn shorter_order(&mut self, host: &mut impl Host, keys: &[u16]) -> Result<Option<Vec<Word>>> {
        let toned = first_tone(keys).is_some();
        let mut code = without_tones(keys).unwrap_or_else(|| keys.to_vec());
        while code.last() == Some(&codes::SPACE) {
            code.pop();
        }
        let codes: Vec<Word> = (1..code.len().min(LONGEST_START + 1)).map(|size| code[..size].to_vec()).collect();
        if codes.is_empty() {
            return Ok(None);
        }
        host.lime_shorter(&codes, toned)
    }

    /// Put the list of 許氏 or 倚天26 in the order of LIME 6. A row that only LIME 6 has takes all keys, or, without a tone,
    /// the keys of its shorter code. A row that LIME 6 does not have stays after the others.
    fn as_lime_dual(&mut self, keys: &[u16], order: Vec<HostRow>, found: Vec<Found>) -> Vec<Found> {
        let mut own: HashMap<Word, Found> = HashMap::new();
        let mut rest = Vec::new();
        for one in found {
            rest.push(one.text.clone());
            own.insert(one.text.clone(), one);
        }
        let toneless = !keys.iter().any(|&key| codes::tone(key));
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for HostRow { row, used, .. } in order {
            if result.len() >= self.most {
                break;
            }
            if row.word.is_empty() || self.files.model.blocked(&row.word) || !seen.insert(row.word.clone()) {
                continue;
            }
            let one = own.remove(&row.word).unwrap_or_else(|| {
                let size = codes::bare(&row.code).len();
                let end = if toneless && size < keys.len() { size } else { keys.len() };
                let cuts = if codes::one_character(&row.word) { vec![end] } else { Vec::new() };
                let flags = if size > keys.len() { UNFINISHED } else { 0 } | if used { USED } else { 0 };
                Found { text: row.word, keys: end, cuts, source: TABLE, flags, code: row.code }
            });
            result.push(one);
        }
        result.extend(rest.into_iter().filter_map(|word| own.remove(&word)));
        result.truncate(self.most);
        result
    }

    /// LIME 6 with sort does not put the longest shorter code first. It orders the shorter codes by the scores of their rows,
    /// and then by their length, up to `LONGEST_START`. The rows of all keys stay first, and the rows of one code keep their
    /// order. The result is false for a host that has no scores.
    fn order_as_lime(&mut self, host: &mut impl Host, keys: &[u16], starts: &mut [Start]) -> Result<bool> {
        let first = starts.iter().position(|(end, _)| *end < keys.len()).unwrap_or(starts.len());
        let shorter = &mut starts[first..];
        let codes: Vec<&[u16]> = shorter.iter().map(|(end, _)| &keys[..*end]).collect();
        let Some(ranks) = host.ranks(&codes)? else {
            return Ok(false);
        };
        let place = |end: usize| ranks[codes.iter().position(|code| code.len() == end).unwrap_or(0)];
        shorter.sort_by_key(|(end, _)| Reverse((place(*end), if *end <= LONGEST_START { *end } else { 0 })));
        Ok(true)
    }

    fn add_rows(&mut self, host: &mut impl Host, list: &mut List, keys: &[u16], end: usize, words: Vec<Word>) -> Result<()> {
        for word in words {
            if list.full() {
                break;
            }
            if list.seen.contains(&word) || self.files.model.blocked(&word) {
                continue;
            }
            // The number of keys of each character of a phrase is not known without the search.
            let cuts = if codes::one_character(&word) { vec![end] } else { Vec::new() };
            let one = Candidate { text: word, kind: Kind::Row, keys: end, cuts };
            let part = self.code(host, &one, &keys[..end])?;
            let mut code = if self.options.phonetic { codes::bare(&part) } else { part.clone() };
            if code.is_empty() {
                code = part.clone(); // The code of a symbol can be a tone only.
            }
            let used = self.cache.rows.get(&code).is_some_and(|rows| rows.iter().any(|(row, used)| *used && row.word == one.text));
            let flags = if used { USED } else { 0 };
            list.add(Found { text: one.text, keys: end, cuts: one.cuts, source: TABLE, flags, code: part });
        }
        Ok(())
    }

    /// The rows of longer and shorter codes, in the order of the host. The result has the ones after the first `NEAR_FIRST`.
    /// `asked` has the keys for the host. With `meanings`, all rows have a longer code of 注音.
    fn near_rows(&mut self, host: &mut impl Host, list: &mut List, keys: &[u16], asked: &[u16], meanings: Option<&[Word]>, longer: bool) -> Result<Vec<Found>> {
        let mut most = self.most.max(NEAR_FIRST).saturating_add(MORE_NEAR);
        loop {
            self.cache.load_near(host, asked, meanings, most)?;
            let (rows, complete) = self.cache.near.get(asked).map_or((&[][..], true), |(rows, complete)| (rows, *complete));
            let model = &self.files.model;
            // A host can also give the shorter codes. 注音 has them only as rows for a start of the keys.
            let wanted = |code: &[u16]| meanings.is_none() && !longer || code.len() > keys.len();
            let kept = || rows.iter().filter(|(row, _)| wanted(&row.code) && !model.blocked(&row.word));
            if !complete {
                let count = kept().count();
                if count < NEAR_FIRST || count < list.most {
                    most = usize::MAX;
                    continue;
                }
            }
            let mut found = kept().map(|(row, used)| {
                let begun = meanings.is_some() || row.code.len() > keys.len();
                let end = if begun { keys.len() } else { row.code.len() };
                let cuts = if codes::one_character(&row.word) { vec![end] } else { Vec::new() };
                let flags = if begun { UNFINISHED } else { 0 } | if *used { USED } else { 0 };
                let code = if begun { row.code.clone() } else { keys[..end].to_vec() };
                Found { text: row.word.clone(), keys: end, cuts, source: TABLE, flags, code }
            });
            for one in found.by_ref().take(NEAR_FIRST) {
                list.add(one);
            }
            return Ok(found.collect());
        }
    }
}

/// The number of keys of the first syllable of standard keys, with its tone, as `firstSyllable` of LIME 6
fn first_syllable(keys: &[u16]) -> usize {
    let mut end = 0;
    for part in ["1qaz2wsxedcrfv5tgbyhn", "ujm", "8ik,9ol.0p;/-"] {
        if keys.get(end).is_some_and(|&key| part.encode_utf16().any(|one| one == key)) {
            end += 1;
        }
    }
    if end > 0 && keys.get(end).is_some_and(|&key| codes::tone(key)) {
        end += 1;
    }
    end
}

fn characters(word: &[u16]) -> Vec<Word> {
    char::decode_utf16(word.iter().copied()).filter_map(|one| one.ok()).map(|one| one.encode_utf16(&mut [0; 2]).to_vec()).collect()
}

/// Put the characters that start these phrases first, in the order of the phrases. The others keep their order.
fn likely_first<'a>(fronts: &mut [Found], phrases: impl IntoIterator<Item = &'a Found>) {
    let starts: Vec<Word> = phrases.into_iter().filter_map(|one| characters(&one.text).into_iter().next()).collect();
    fronts.sort_by_key(|one| starts.iter().position(|start| *start == one.text).unwrap_or(starts.len()));
}

/// A syllable of the typed keys
struct Syllable {
    /// The place after its last key
    end: usize,
    /// The codes without tones of all syllables up to this one
    plain: Word,
}

/// A number of typed keys, and the words that take them
type Start = (usize, Vec<Word>);

/// A row of a shorter code
enum Shorter {
    /// It takes this number of keys
    Start(usize, Word),
    /// It takes all keys
    Whole(HostRow),
}

impl Shorter {
    fn word(&self) -> &Word {
        match self {
            Self::Start(_, word) => word,
            Self::Whole(one) => &one.row.word,
        }
    }
}

/// The words of each start of the keys that has a row of the typed code, the longest start first. A word with another tone is
/// not a row of the typed code. The number is the number of typed keys that the words take.
/// The first value has the keys that count.
fn starts(codes: &mut impl Codes, keys: &[u16]) -> Result<(Word, Vec<Start>)> {
    // A tone that a later tone replaces does not count, as in the search.
    let counting = codes.counting(keys)?;
    let counted: Word = counting.iter().map(|&key| keys[key]).collect();
    let mut found = Vec::new();
    for end in (1..=counted.len()).rev() {
        // A result does not end before a key that cannot start a code, for example a tone.
        if end < counted.len() && !codes.starts(counted[end]) {
            continue;
        }
        let mut last = end;
        while last > 0 && codes.idle(&counted[..last])? {
            last -= 1;
        }
        if last == 0 {
            continue;
        }
        let written = codes.written(&counted[..last])?;
        let trusted: HashSet<&Word> = written.iter().collect();
        let words = codes.direct(&counted[..last])?.into_iter().filter(|(word, grade)| *grade == Match::Exact || trusted.contains(word));
        let mut words: Vec<Word> = words.map(|(word, _)| word).collect();
        drop(trusted);
        words.extend(written); // The list has each word one time.
        found.push((counting[end - 1] + 1, words));
    }
    Ok((counted, found))
}

impl Session {
    /// The two rules of LIME 6 (`withFrontCharacters`) that keep the characters of the first syllable near the top. They only
    /// move rows. The characters that start the first phrases go first (`likelyFirst`), also without sort. A host with its
    /// own rows has no such rule.
    fn first_syllable_near_top(&mut self, host: &mut impl Host, keys: &[u16], counted: &[u16], mut rows: Vec<Found>) -> Result<Vec<Found>> {
        let mut typed = counted;
        // A Space after a tone says nothing.
        while let [before @ .., codes::SPACE] = typed && before.last().is_some_and(|&key| codes::tone(key)) {
            typed = before;
        }
        let front = first_syllable(typed);
        if front == 0 || front >= typed.len() {
            return Ok(rows);
        }
        let front = &typed[..front];
        let toned = front.len() > 1 && codes::tone(front[front.len() - 1]);
        let code: Word = front.iter().copied().filter(|&key| key != codes::SPACE).collect();
        let column = if toned { Column::Code } else { Column::Code3r };
        let mut fronts = host.read(column, std::slice::from_ref(&code))?;
        if !toned {
            let lime = host.lime_order(&code)?;
            fronts.sort_by_key(|one| lime.iter().position(|other| other.row == one.row).unwrap_or(usize::MAX));
        }
        let mut seen = HashSet::new();
        fronts.retain(|one| {
            codes::one_character(&one.row.word) && !self.files.model.blocked(&one.row.word) && seen.insert(one.row.word.clone())
        });
        let taken = front.len();
        let fronts = fronts.into_iter().map(|one| {
            let flags = if one.used { USED } else { 0 };
            Found { text: one.row.word, keys: taken, cuts: vec![taken], source: TABLE, flags, code: one.row.code }
        });
        let mut fronts: Vec<Found> = fronts.collect();
        let (phrases, count) = self.toned_phrases(host, typed)?;
        if fronts.is_empty() && count == 0 {
            return Ok(rows);
        }
        let mut result = Vec::new();
        if count > 0 {
            let leading = phrases.iter().take(3).take_while(|one| characters(&one.text).len() <= count).count();
            if host.lime_front() {
                likely_first(&mut fronts, &phrases[..leading]);
            }
            let mut phrases = phrases.into_iter();
            result.extend(phrases.by_ref().take(leading));
            let visible = fronts.len().min(5);
            let mut fronts = fronts.into_iter();
            result.extend(fronts.by_ref().take(visible));
            result.extend(phrases);
            result.extend(fronts);
            let known: HashSet<Word> = result.iter().map(|one| one.text.clone()).collect();
            result.extend(rows.into_iter().filter(|one| !known.contains(&one.text)));
        } else {
            if host.lime_front() {
                likely_first(&mut fronts, rows.iter().take(3).filter(|one| characters(&one.text).len() > 1));
            }
            let length = self.without_tones.codes.first().map_or(typed.len(), Vec::len);
            let single = |one: &Found| characters(&one.text).len() == 1;
            let known: HashSet<Word> = fronts.iter().map(|one| one.text.clone()).collect();
            let (mut first, mut others) = (Vec::new(), Vec::new());
            for (place, one) in rows.iter().enumerate().filter(|(_, one)| single(one) && !known.contains(&one.text)) {
                if place < 3 && one.code.len() >= length { first.push(one.clone()) } else { others.push(one.clone()) }
            }
            let top = fronts.first().map(|one| one.text.clone());
            let visible: Vec<Found> = fronts.iter().take(5).cloned().collect();
            first.extend(fronts);
            first.extend(others);
            // The places of the single characters are filled again.
            let mut next = first.into_iter();
            for one in rows.drain(..) {
                if !single(&one) {
                    result.push(one);
                } else if let Some(other) = next.next() {
                    result.push(other);
                }
            }
            result.extend(next);
            // A lone initial has only its symbol, such as ㄋ. It needs no better place.
            if let Some(top) = top.filter(|top| top.first().is_some_and(|&unit| unit > 0x312f))
                && result.iter().position(|one| one.text == top).is_some_and(|place| place > 3)
            {
                result.retain(|one| !visible.iter().any(|other| other.text == one.text));
                let at = result.len().min(3);
                result.splice(at..at, visible);
            }
        }
        let mut seen = HashSet::new();
        result.retain(|one| seen.insert(one.text.clone()));
        result.truncate(self.most);
        debug_assert!(result.iter().all(|one| one.keys <= keys.len()));
        Ok(result)
    }

    /// The phrases that match each typed tone, as `tonedPhrases` of LIME 6, and the number of syllables. The number is 0 if
    /// there is no tone to match. Phrase rows have no tones, so each character with a tone needs a row of its own with this
    /// reading. A neutral tone after the first syllable fits each tone.
    fn toned_phrases(&mut self, host: &mut impl Host, typed: &[u16]) -> Result<(Vec<Found>, usize)> {
        let (mut syllables, mut readings, mut plain, mut at) = (Vec::new(), Vec::new(), Word::new(), 0);
        while at < typed.len() {
            let size = first_syllable(&typed[at..]);
            if size == 0 {
                return Ok((Vec::new(), 0));
            }
            let syllable = &typed[at..at + size];
            let tone = syllable[size - 1];
            let toned = size > 1 && codes::tone(tone);
            let bare = if toned { &syllable[..size - 1] } else { syllable };
            plain.extend(bare);
            at += size;
            syllables.push(Syllable { end: at, plain: plain.clone() });
            if toned {
                let neutral = tone == u16::from(b'7') && syllables.len() > 1;
                let (column, code) = match neutral {
                    true => (Column::Code3r, bare.to_vec()),
                    false => (Column::Code, syllable.iter().copied().filter(|&key| key != codes::SPACE).collect()),
                };
                readings.push((syllables.len() - 1, column, code));
            }
        }
        let count = syllables.len();
        if count < 2 || readings.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let mut allowed = Vec::new();
        for (place, column, code) in readings {
            let words: HashSet<Word> = host.read(column, &[code])?.into_iter().map(|one| one.row.word).collect();
            allowed.push((place, words));
        }
        let starts: Vec<Word> = syllables[1..count - 1].iter().map(|one| one.plain.clone()).collect();
        let rows = host.phrases(&plain, &starts, count)?;
        let (mut found, mut seen) = (Vec::new(), HashSet::new());
        for HostRow { row, used, .. } in rows {
            let word = characters(&row.word);
            let code = codes::bare(&row.code);
            let whole = code.starts_with(&plain) && word.len() >= count;
            if !whole && !syllables[1..count - 1].iter().enumerate().any(|(more, one)| code == one.plain && word.len() == more + 2) {
                continue;
            }
            if !allowed.iter().all(|(place, words)| word.get(*place).is_none_or(|one| words.contains(one))) {
                continue;
            }
            if self.files.model.blocked(&row.word) || !seen.insert(row.word.clone()) {
                continue;
            }
            let keys = if whole { typed.len() } else { syllables[word.len() - 1].end };
            let flags = if code.len() > plain.len() { UNFINISHED } else { 0 } | if used { USED } else { 0 };
            found.push(Found { text: row.word, keys, cuts: Vec::new(), source: TABLE, flags, code: row.code });
            if found.len() == NEAR_FIRST {
                break;
            }
        }
        Ok((found, count))
    }
}

struct List {
    found: Vec<Found>,
    seen: HashSet<Word>,
    most: usize,
}

impl List {
    fn full(&self) -> bool {
        self.found.len() >= self.most
    }

    fn add(&mut self, one: Found) {
        if !self.full() && self.seen.insert(one.text.clone()) {
            self.found.push(one);
        }
    }
}
