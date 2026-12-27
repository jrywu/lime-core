//! A search that looks at each way to divide the keys, without any limit. It has nothing in common with the real search except the
//! table, the rows of the model, and the rules for one character. The real search must give the same texts, scores, cuts, and codes.
use super::*;
use crate::codes::{Phonetic, Plain};
use crate::rank::rest;
use std::collections::BTreeSet;

struct Random(u64);

impl Random {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 33) as usize % n
    }
}

/// The table with a share for each row
struct Shared {
    table: Fixed,
    shares: bool,
}

impl Table for Shared {
    fn longest(&self, column: Column) -> usize {
        self.table.longest(column)
    }
    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>> {
        self.table.rows(column, code)
    }
    fn begun(&mut self, code: &[u16]) -> Result<Rc<Vec<Row>>> {
        self.table.begun(code)
    }
    fn share(&self, row: &Row) -> f64 {
        // Any value that depends on the row only
        if self.shares { [1.0, 0.5, 0.25][usize::from(row.code.iter().sum::<u16>() + row.word[0]) % 3] } else { 1.0 }
    }
}

/// A dictionary with removed phrases
#[derive(Default)]
struct Model {
    words: Words,
    removed: BTreeSet<Word>,
}

impl Dictionary for Model {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        self.words.lookup(word)
    }
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        self.words.scan(context, head)
    }
    fn blocked(&self, phrase: &[u16]) -> bool {
        self.removed.contains(phrase)
    }
}

/// One word of a way
#[derive(Clone)]
struct Part {
    word: Word,
    /// The number of keys, the deduction, and the tones of each character that has a key
    typed: Vec<(usize, f64, Tones)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    text: String,
    score: f64,
    cuts: Vec<usize>,
}

struct Oracle<'a, C> {
    model: &'a mut Model,
    codes: &'a mut C,
    keys: Word,
    bonus: f64,
    /// The end of the application text as each possible list of words
    before: Vec<Vec<Word>>,
    found: Vec<(bool, f64, f64, Vec<(Word, usize)>)>,
}

fn split(word: &[u16]) -> Vec<Word> {
    crate::quick::characters(word).map(<[u16]>::to_vec).collect()
}

impl<C: Codes> Oracle<'_, C> {
    fn known(&mut self, word: &[u16]) -> bool {
        let entry = self.model.lookup(word).unwrap();
        (entry.base > -100.0 || entry.personal()) && !self.model.blocked(word)
    }

    /// Each way from this position: a character, or a known phrase
    fn go(&mut self, at: usize, way: &mut Vec<Part>) {
        if at == self.keys.len() {
            self.add(way, false);
            return;
        }
        let words: Vec<Word> = self.model.words.0.keys().filter(|(context, word)| context.is_empty() && count(word) > 1).map(|key| key.1.clone()).collect();
        let words: Vec<Word> = words.into_iter().filter(|word| self.known(word) && count(word) <= LONGEST_PHRASE).collect();
        for end in at + 1..=self.keys.len() {
            for one in self.codes.piece(&self.keys[at..end].to_vec()).unwrap().into_iter().filter(|one| one.grade == Match::Exact) {
                let part = Part { word: one.word.to_vec(), typed: vec![(end - at, one.share, one.tones)] };
                way.push(part.clone());
                self.go(end, way);
                way.pop();
                for word in words.iter().filter(|word| word.starts_with(&one.word)) {
                    self.phrase(end, way, Part { word: word.clone(), ..part.clone() });
                }
            }
        }
        // The last keys start a character. The first character of the input needs its full code.
        if at > 0 && self.codes.starts(*self.keys.last().unwrap()) {
            for one in self.codes.begun(&self.keys[at..].to_vec()).unwrap().piece.list() {
                way.push(Part { word: one.word.to_vec(), typed: vec![(self.keys.len() - at, one.share, one.tones)] });
                self.add(way, true);
                way.pop();
            }
        }
    }

    /// The next characters of a phrase
    fn phrase(&mut self, at: usize, way: &mut Vec<Part>, part: Part) {
        let characters = split(&part.word);
        let more = |keys: usize, one: &Choice| {
            let mut part = part.clone();
            part.typed.push((keys, one.share, one.tones));
            part
        };
        let Some(next) = characters.get(part.typed.len()) else {
            way.push(part);
            self.go(at, way);
            way.pop();
            return;
        };
        if at == self.keys.len() {
            way.push(part);
            self.add(way, true);
            way.pop();
            return;
        }
        for end in at + 1..=self.keys.len() {
            let piece = self.codes.piece(&self.keys[at..end].to_vec()).unwrap();
            for one in piece.iter().filter(|one| *one.word == next[..] && one.grade != Match::Contrary) {
                self.phrase(end, way, more(end - at, one));
            }
        }
        if self.codes.starts(*self.keys.last().unwrap()) {
            for one in self.codes.begun(&self.keys[at..].to_vec()).unwrap().piece.list().iter().filter(|one| *one.word == next[..]) {
                way.push(more(self.keys.len() - at, one));
                self.add(way, true);
                way.pop();
            }
        }
    }

    /// The deductions for the readings of a word, for the word alone and for a pair. `next` is the next word. A rare reading counts two
    /// times, except for one character alone.
    fn deduction(&mut self, part: &Part, before: Option<&Word>, next: Option<&Part>) -> (f64, f64) {
        let entry = self.model.lookup(&part.word).unwrap();
        let characters = split(&part.word);
        if entry.personal() || characters.len() == 1 && entry.base <= -100.0 {
            return (0.0, 0.0);
        }
        let mut sum = (0.0, 0.0);
        for (i, &(_, share, tones)) in part.typed.iter().enumerate() {
            let front = if characters.len() == 1 { before.cloned().unwrap_or_default() } else { characters[..i].concat() };
            let last = Last::new(&front, &characters[i], tones);
            let after = match part.typed.get(i + 1) {
                Some(one) => Some((characters[i + 1..].concat(), one.2)),
                None if i + 1 == characters.len() => next.map(|next| (next.word.clone(), next.typed[0].2)),
                None => None,
            };
            if !after.is_some_and(|(text, tones)| last.is_spoken(&text, tones)) {
                sum.0 += if characters.len() == 1 { share } else { deduction(share) };
                sum.1 += deduction(share);
            }
        }
        sum
    }

    fn step(&mut self, before: Option<&Word>, word: &[u16], alone: f64, reading: f64) -> f64 {
        let Some(before) = before else { return exact(alone) };
        let rows = |model: &mut Model, context: &[u16]| model.scan(context, &[]).unwrap();
        let own = rows(self.model, before);
        let mut best = exact(alone) + exact(rest(&own));
        let texts = if count(before) == 1 { rows(self.model, &[&wide("~"), &before[..]].concat()) } else { Vec::new() };
        for (_, entry) in own.into_iter().chain(texts).filter(|(one, entry)| one == word && base(*entry) > UNKNOWN) {
            best = best.max(exact(score(entry)) + if entry.uses != 0 { 0.0 } else { exact(reading) });
        }
        best
    }

    fn add(&mut self, way: &[Part], future: bool) {
        let fronts = self.before.clone();
        let mut of_front = Vec::new();
        for front in &fronts {
            let mut sum = 0.0;
            for (i, word) in front.iter().enumerate() {
                let alone = base(self.model.lookup(word).unwrap());
                sum += self.step(i.checked_sub(1).map(|i| &front[i]), word, alone, 0.0);
            }
            of_front.push(sum);
        }
        let highest = of_front.iter().copied().fold(f64::MIN, f64::max);
        let mut best = f64::MIN;
        for (front, start) in fronts.iter().zip(of_front) {
            let mut sum = start - highest;
            for (i, part) in way.iter().enumerate() {
                let before = if i > 0 { Some(way[i - 1].word.clone()) } else { front.last().cloned() };
                let reading = self.deduction(part, before.as_ref(), way.get(i + 1));
                let more = if count(&part.word) > 1 { self.bonus } else { 0.0 };
                let alone = base(self.model.lookup(&part.word).unwrap()) + more;
                sum += self.step(before.as_ref(), &part.word, alone + reading.0, reading.1);
            }
            best = best.max(sum);
        }
        let first = base(self.model.lookup(character(&way[0].word)).unwrap());
        let mut end = 0;
        let mut order = Vec::new();
        for part in way {
            for (i, one) in split(&part.word).into_iter().enumerate() {
                let keys = part.typed.get(i).map(|one| one.0);
                end += keys.unwrap_or(0);
                order.push((one, if keys.is_some() { end } else { usize::MAX }));
            }
        }
        self.found.push((future, best, first, order));
    }

    fn lines(&mut self, future: bool) -> Vec<Line> {
        let mut found: Vec<_> = self.found.iter().filter(|one| one.0 == future).cloned().collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)).then_with(|| a.3.cmp(&b.3)));
        let mut seen = HashSet::new();
        found.retain(|one| {
            let text: Word = one.3.iter().flat_map(|one| one.0.clone()).collect();
            seen.insert(text)
        });
        let line = |(_, score, _, order): (bool, f64, f64, Vec<(Word, usize)>)| {
            let mut before = 0;
            let ends = order.iter().map(|one| one.1).filter(|&end| end != usize::MAX);
            let cuts = ends.map(|end| end - std::mem::replace(&mut before, end)).collect();
            Line { text: order.iter().map(|one| plain(&one.0)).collect(), score, cuts }
        };
        found.into_iter().map(line).collect()
    }
}

/// Each division of a text into known words and characters
fn divisions(model: &mut Model, text: &[u16]) -> Vec<Vec<Word>> {
    if text.is_empty() {
        return vec![Vec::new()];
    }
    let characters = split(text);
    let mut found = Vec::new();
    for size in 1..=characters.len() {
        let word = characters[..size].concat();
        let entry = model.lookup(&word).unwrap();
        if size == 1 || (entry.base > -100.0 || entry.personal()) && !model.blocked(&word) {
            found.extend(divisions(model, &characters[size..].concat()).into_iter().map(|rest| [vec![word.clone()], rest].concat()));
        }
    }
    found
}

fn lines(search: &mut Search, position: usize, most: usize) -> Vec<Line> {
    let mut found = Vec::new();
    while found.len() < most
        && let Some(text) = search.text(position, ALL, found.len())
    {
        found.push(Line { text: plain(text.text()), score: text.score, cuts: text.cuts() });
    }
    found
}

/// Compare the search with the oracle for one input, and return the number of texts and of predictions.
fn compare<C: Codes>(model: &mut Model, codes: &mut C, live: &mut Search, keys: &str, before: &[u16]) -> (usize, usize) {
    let divided = divisions(model, before);
    let before = if before.is_empty() { Vec::new() } else { divided };
    let mut oracle = Oracle { model, codes, keys: wide(keys), bonus: 0.75, before: if before.is_empty() { vec![Vec::new()] } else { before }, found: Vec::new() };
    oracle.go(0, &mut Vec::new());
    let (complete, future) = (oracle.lines(false), oracle.lines(true));
    let end = keys.len();
    // One search goes on from K to K. It stays for the next keys too.
    live.update(model, codes, &[], &wide(keys)).unwrap();
    live.predict(model, codes).unwrap();
    for most in [1, 5, 10, 50, 210, usize::MAX] {
        for (position, expected) in [(end, &complete), (FUTURE, &future)] {
            let found = lines(live, position, most);
            let expected = &expected[..expected.len().min(most)];
            assert_eq!(found.len(), expected.len(), "{keys} {most}");
            for (place, (found, expected)) in found.iter().zip(expected).enumerate() {
                assert_eq!(found, expected, "{keys} {most} {place} {}", position == FUTURE);
            }
        }
    }
    // The list for K is the start of the complete list. Each text is there one time, and no removed one.
    let list = |search: &mut Search, model: &Model, most: usize| {
        let seen = search.candidates().into_iter().map(|one| one.text).collect();
        let predicted = search.predicted_first(model, false, &seen);
        let mut list = search.candidates_with(&predicted, false);
        search.more(model, false, &mut list, most);
        list.truncate(most);
        list
    };
    let whole = list(live, model, 1_000_000);
    let texts: HashSet<_> = whole.iter().map(|one| one.text.clone()).collect();
    assert_eq!(texts.len(), whole.len());
    for text in complete.iter().chain(&future).map(|line| wide(&line.text)) {
        assert_eq!(texts.contains(&text), !model.blocked(&text) || count(&text) == 1, "{keys} {}", plain(&text));
    }
    for most in [1, 5, 10, 50, 210] {
        let mut new = Search::new(0.75);
        new.set_before(&live.before.clone());
        new.update(model, codes, &[], &wide(keys)).unwrap();
        new.predict(model, codes).unwrap();
        assert_eq!(list(&mut new, model, most), whole[..whole.len().min(most)], "{keys} {most}");
    }
    // The order of the results from before the predictions stays.
    let old = live.candidates();
    let mut rest = whole.iter();
    assert!(old.iter().all(|one| rest.any(|other| other == one)), "{keys}");
    for one in whole.iter().filter(|one| one.kind.unfinished()) {
        assert_eq!((one.keys, one.cuts.iter().sum::<usize>()), (end, end));
    }
    (complete.len(), future.len())
}

const CHARACTERS: [&str; 9] = ["去", "哪", "裡", "土", "一", "𠮷", "口", "不", "台"];

fn random_model(random: &mut Random) -> Model {
    let mut model = Model::default();
    let word = |random: &mut Random, size: usize| -> Word { (0..size).flat_map(|_| wide(CHARACTERS[random.next(CHARACTERS.len())])).collect() };
    // Quarters, so that many scores are equal
    let entry = |random: &mut Random| Entry {
        base: if random.next(6) == 0 { -100.0 } else { -0.25 * (4 + random.next(24)) as f64 },
        uses: [0, 0, 0, 0, 1, 3][random.next(6)],
        order: if random.next(12) == 0 { -1 } else { 0 },
    };
    for one in CHARACTERS {
        if random.next(4) > 0 {
            model.words.0.insert((vec![], wide(one)), entry(random));
        }
    }
    for _ in 0..random.next(14) {
        let size = 2 + random.next(3);
        let word = word(random, size);
        model.words.0.insert((vec![], word.clone()), entry(random));
        if random.next(8) == 0 {
            model.removed.insert(word);
        }
    }
    for _ in 0..random.next(24) {
        let (size, next) = (1 + random.next(2), 1 + random.next(2));
        let context = word(random, size);
        let context = if size == 1 && random.next(3) == 0 { [wide("~"), context].concat() } else { context };
        let word = word(random, next);
        model.words.0.insert((context, word), entry(random));
    }
    model
}

/// Run the comparison for random tables, models, and inputs. The user also goes back and types other keys.
fn random_inputs(seed: u64, rounds: usize, phonetic: bool) -> (usize, usize) {
    let mut random = Random(seed);
    let (mut complete, mut future) = (0, 0);
    let codes: &[&str] = if phonetic {
        &["su3", "su6", "sul4", "s83", "s8", "u", "u4", "u6", "u04", "vu", "vu0", "0", "fm4", "fm04", "fu4", "8", "l3", "ul4"]
    } else {
        &["a", "b", "c", "ab", "ac", "ba", "bb", "ca", "abc", "abb", "bca", "aab", "caca"]
    };
    let parts: &[&str] = if phonetic { &["s", "u", "3", "4", "6", "8", "0", "v", "fm", "l", "vu", "su"] } else { &["a", "b", "c"] };
    for _ in 0..rounds {
        let mut rows = Vec::new();
        for one in CHARACTERS {
            // A character can have several codes.
            for _ in 0..1 + random.next(3) {
                rows.push((wide(codes[random.next(codes.len())]), wide(one)));
            }
        }
        for i in (1..rows.len()).rev() {
            rows.swap(i, random.next(i + 1));
        }
        let mut table = Shared { table: Fixed(rows), shares: phonetic };
        let mut model = random_model(&mut random);
        let before: Word = (0..random.next(4)).flat_map(|_| wide(CHARACTERS[random.next(CHARACTERS.len())])).collect();
        let mut live = Search::new(0.75);
        live.set_first_depth(1 + random.next(3));
        live.set_before(&before);
        let mut keys = String::new();
        for _ in 0..12 {
            if random.next(4) == 0 {
                keys.truncate(random.next(keys.len() + 1));
            } else if keys.len() < 6 {
                keys += parts[random.next(parts.len())];
            }
            let (a, b) = if phonetic {
                // A tone without an effect has its own tests.
                let mut codes = Phonetic(&mut table);
                let mut probe = Search::new(0.75);
                probe.update(&mut model, &mut codes, &[], &wide(&keys)).unwrap();
                if keys.is_empty() || probe.replaced() || (0..keys.len()).any(|key| probe.idle(key)) {
                    continue;
                }
                compare(&mut model, &mut codes, &mut live, &keys, &before)
            } else if keys.is_empty() {
                continue;
            } else {
                compare(&mut model, &mut Plain(&mut table), &mut live, &keys, &before)
            };
            (complete, future) = (complete + a, future + b);
        }
    }
    (complete, future)
}

impl<T: Table> Table for &mut T {
    fn longest(&self, column: Column) -> usize {
        (**self).longest(column)
    }
    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>> {
        (**self).rows(column, code)
    }
    fn begun(&mut self, code: &[u16]) -> Result<Rc<Vec<Row>>> {
        (**self).begun(code)
    }
    fn share(&self, row: &Row) -> f64 {
        (**self).share(row)
    }
}

#[test]
fn a_table_without_tones_gives_all_results() {
    let (complete, future) = random_inputs(20_261_228, 150, false);
    assert!(complete > 20_000 && future > 20_000, "{complete} {future}");
}

#[test]
fn a_table_with_tones_gives_all_results() {
    let (complete, future) = random_inputs(20_261_229, 1_000, true);
    assert!(complete > 5_000 && future > 5_000, "{complete} {future}");
}
