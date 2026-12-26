// Throwaway prototype for the search in docs/DESIGN_LD_QP.md, section 3. This is measurement code. It is not engine code.
// run_ld_qp_prototype.py exports the text files, compiles this file, and starts it.
// The score formulas repeat src/selection.rs. The search over key ranges is new.
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counter;
static USED: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        USED.fetch_add(l.size(), Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        USED.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
fn mb(bytes: usize) -> f64 {
    bytes as f64 / 1048576.0
}

#[derive(Default)]
struct Node {
    next: HashMap<char, u32>,
    word: Option<f64>,
}
struct Model {
    trie: Vec<Node>,
    words: Vec<(String, f64)>,
    single: HashMap<char, f64>,
    pairs: HashMap<String, Vec<(String, f64)>>,
}
struct Table {
    chars: BTreeMap<String, Vec<char>>,
    codes: HashMap<char, Vec<String>>,
    longest: usize,
    patterns: bool,
}
// Keys that end a syllable: four tones, Space for the first tone, and a separator.
const ENDS: [char; 6] = ['3', '4', '6', '7', ' ', '\''];
#[derive(Clone)]
struct Path {
    text: Rc<str>,
    first: usize,
    last: Rc<str>,
    score: f64,
}
struct Following {
    fallback: f64,
    next: HashMap<String, f64>,
}
const PATHS: usize = 30;
const SINGLES: usize = 40;

fn read(name: &str) -> Vec<Vec<String>> {
    std::fs::read_to_string(name).unwrap().lines().map(|l| l.split('\t').map(String::from).collect()).collect()
}
fn bare(code: &str) -> String {
    code.chars().filter(|c| !"3467 ".contains(*c)).collect()
}

impl Model {
    fn load() -> Self {
        let mut m = Model { trie: vec![Node::default()], words: vec![], single: HashMap::new(), pairs: HashMap::new() };
        for r in read("words.tsv") {
            let base: f64 = r[1].parse().unwrap();
            let mut chars = r[0].chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                m.single.insert(c, base);
                continue;
            }
            m.put(&r[0], base);
            m.words.push((r[0].clone(), base));
        }
        for r in read("pairs.tsv") {
            m.pairs.entry(r[0].clone()).or_default().push((r[1].clone(), r[2].parse().unwrap()));
        }
        m
    }
    fn put(&mut self, word: &str, base: f64) -> Option<f64> {
        let mut at = 0;
        for c in word.chars() {
            let fresh = self.trie.len() as u32;
            let next = *self.trie[at].next.entry(c).or_insert(fresh);
            if next == fresh {
                self.trie.push(Node::default());
            }
            at = next as usize;
        }
        self.trie[at].word.replace(base)
    }
    fn unset(&mut self, word: &str, old: Option<f64>) {
        let mut at = 0;
        for c in word.chars() {
            at = self.trie[at].next[&c] as usize;
        }
        self.trie[at].word = old;
    }
    fn following(&self, word: &str) -> Following {
        let mut mass = 0.0;
        let mut next = HashMap::new();
        for key in [word.to_string(), format!("~{word}")] {
            for (w, base) in self.pairs.get(&key).into_iter().flatten() {
                if !key.starts_with('~') {
                    mass += 10f64.powf(*base);
                }
                let e = next.entry(w.clone()).or_insert(*base);
                *e = e.max(*base);
            }
        }
        Following { fallback: (1.0 - mass).max(0.001).log10(), next }
    }
}

impl Table {
    fn load(name: &str, toneless: bool, model: &Model) -> Self {
        let mut t = Table { chars: BTreeMap::new(), codes: HashMap::new(), longest: 0, patterns: false };
        for r in read(name) {
            let code = if toneless { bare(&r[0]) } else { r[0].clone() };
            let c = r[1].chars().next().unwrap();
            let codes = t.codes.entry(c).or_default();
            if !code.is_empty() && !codes.contains(&code) {
                codes.push(code.clone());
                t.longest = t.longest.max(code.len());
                t.chars.entry(code).or_default().push(c);
            }
        }
        for list in t.chars.values_mut() {
            list.sort_by(|a, b| {
                let s = |c| model.single.get(c).copied().unwrap_or(-10.0);
                s(b).total_cmp(&s(a))
            });
        }
        t
    }
    // A missing tone matches every tone. A typed tone must match, and it ends the syllable.
    fn mixed(syllables: bool, model: &Model) -> Self {
        let mut t = Table { chars: BTreeMap::new(), codes: HashMap::new(), longest: 0, patterns: true };
        for r in read("phonetic.tsv") {
            let c = r[1].chars().next().unwrap();
            let body = bare(&r[0]);
            // The rows for symbols and tone marks are no syllables.
            if body.is_empty() || syllables && !(c >= '\u{3400}' && c != '\u{ff0c}' && c < '\u{fb00}' || c >= '\u{20000}') {
                continue;
            }
            let tone = r[0][body.len()..].to_string();
            let marked = format!("{body}{}", if tone.is_empty() { " " } else { &tone });
            for code in [body.clone(), marked, format!("{body}'")] {
                let list = t.chars.entry(code.clone()).or_default();
                if !list.contains(&c) {
                    list.push(c);
                }
                t.longest = t.longest.max(code.len());
            }
            t.codes.entry(c).or_default().push(r[0].clone());
        }
        for list in t.chars.values_mut() {
            list.sort_by(|a, b| {
                let s = |c| model.single.get(c).copied().unwrap_or(-10.0);
                s(b).total_cmp(&s(a))
            });
        }
        t
    }
    fn divisions(&self, input: &str) -> f64 {
        let mut n = vec![0.0; input.len() + 1];
        n[0] = 1.0;
        for i in 0..input.len() {
            for j in i + 1..=input.len().min(i + self.longest) {
                if n[i] > 0.0 && self.chars.contains_key(&input[i..j]) {
                    n[j] += n[i];
                }
            }
        }
        n[input.len()]
    }
}

// `partial` permits an unfinished code at the end. `bonus` is the reading bonus of the phonetic graph.
fn decode(m: &Model, t: &Table, input: &str, partial: bool, bonus: f64) -> Vec<Path> {
    let n = input.len();
    let mut segments: Vec<Vec<(usize, Vec<char>)>> = vec![vec![]; n];
    for i in 0..n {
        for j in i + 1..=n.min(i + t.longest) {
            let code = &input[i..j];
            let mut list = t.chars.get(code).cloned().unwrap_or_default();
            if partial && j == n {
                let mut seen: HashSet<char> = list.iter().copied().collect();
                for (k, v) in t.chars.range(code.to_string()..) {
                    if !k.starts_with(code) {
                        break;
                    }
                    if t.patterns && k.ends_with(ENDS) {
                        continue; // The row without the end key holds the same characters.
                    }
                    list.extend(v.iter().filter(|c| seen.insert(**c)));
                }
            }
            if !list.is_empty() {
                segments[i].push((j, list));
            }
        }
    }
    let mut at: Vec<Vec<Path>> = vec![vec![]; n + 1];
    let mut cache: HashMap<Rc<str>, Rc<Following>> = HashMap::new();
    for i in 0..n {
        if i > 0 && at[i].is_empty() {
            continue;
        }
        let mut edges: Vec<(usize, String, f64)> = vec![];
        for (j, list) in &segments[i] {
            let mut list = list.clone();
            list.sort_by(|a, b| {
                let s = |c| m.single.get(c).copied().unwrap_or(-10.0);
                s(b).total_cmp(&s(a))
            });
            for c in list.iter().take(SINGLES) {
                edges.push((*j, c.to_string(), m.single.get(c).copied().unwrap_or(-10.0)));
            }
        }
        let mut open = vec![(0usize, i, String::new())];
        while let Some((node, p, text)) = open.pop() {
            if p == n {
                continue;
            }
            for (j, list) in &segments[p] {
                let next = &m.trie[node].next;
                let mut step = |c: char, to: u32| {
                    let word = format!("{text}{c}");
                    if let Some(base) = m.trie[to as usize].word {
                        edges.push((*j, word.clone(), base + bonus));
                    }
                    open.push((to as usize, *j, word));
                };
                if next.len() < list.len() {
                    let set: HashSet<char> = list.iter().copied().collect();
                    next.iter().filter(|(c, _)| set.contains(c)).for_each(|(c, to)| step(*c, *to));
                } else {
                    list.iter().filter_map(|c| next.get(c).map(|to| (*c, *to))).for_each(|(c, to)| step(c, to));
                }
            }
        }
        let before = std::mem::take(&mut at[i]);
        let follow: Vec<_> = before
            .iter()
            .map(|p| cache.entry(p.last.clone()).or_insert_with(|| Rc::new(m.following(&p.last))).clone())
            .collect();
        for (j, word, base) in edges {
            let word: Rc<str> = word.into();
            if i == 0 {
                at[j].push(Path { text: word.clone(), first: word.len(), last: word, score: base });
                continue;
            }
            for (p, f) in before.iter().zip(&follow) {
                let mut score = p.score + f.fallback + base;
                if let Some(pair) = f.next.get(&*word) {
                    score = score.max(p.score + pair);
                }
                at[j].push(Path { text: format!("{}{word}", p.text).into(), first: p.first, last: word.clone(), score });
            }
        }
        for list in &mut at[i + 1..] {
            if list.len() > PATHS {
                trim(list);
            }
        }
    }
    let mut last = at.pop().unwrap();
    trim(&mut last);
    last
}
fn trim(list: &mut Vec<Path>) {
    list.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut seen = HashSet::new();
    list.retain(|p| seen.len() < PATHS && seen.insert(p.text.clone()));
}

#[derive(Default)]
struct Ranks(Vec<usize>);
impl Ranks {
    fn text(&self) -> String {
        let share = |k: usize| 100.0 * self.0.iter().filter(|r| **r > 0 && **r <= k).count() as f64 / self.0.len().max(1) as f64;
        format!("n={} first={:.1}% top5={:.1}% top10={:.1}%", self.0.len(), share(1), share(5), share(10))
    }
}
fn middle(mut v: Vec<f64>) -> String {
    v.sort_by(f64::total_cmp);
    let p = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
    format!("median={:.3} p95={:.3} max={:.3}", p(0.5), p(0.95), p(1.0))
}

// Keys of one phrase. Rule "first": the first key of each character.
// Rule "dayi": two characters use the first and last key of each; five or more use the first four characters.
fn keys(codes: &HashMap<char, Vec<String>>, word: &str, rule: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut out = vec![String::new()];
    for (i, c) in chars.iter().enumerate() {
        if rule == "dayi" && i > 3 {
            break;
        }
        let Some(list) = codes.get(c) else { return vec![] };
        let mut parts: Vec<String> = list
            .iter()
            .map(|code| {
                let mut s = code[..1].to_string();
                if rule == "dayi" && chars.len() == 2 && code.len() > 1 {
                    s.push_str(&code[code.len() - 1..]);
                }
                s
            })
            .collect();
        parts.sort();
        parts.dedup();
        out = out.iter().flat_map(|a| parts.iter().map(move |b| format!("{a}{b}"))).take(64).collect();
    }
    out
}

// Two-character QP with three scores. The pair score is "first character + pair", as in LD.
// 0: phrase score. 1: the better score, known phrases only. 2: the better score, and pairs that are no known phrase.
fn pair_quick(m: &Model, t: &Table, name: &str, rule: &str, samples: &[Vec<String>]) {
    let mut score: HashMap<String, (f64, f64)> = HashMap::new();
    for (w, base) in m.words.iter().filter(|x| x.0.chars().count() == 2) {
        score.insert(w.clone(), (*base, -99.0));
    }
    let known = score.len();
    for (context, list) in &m.pairs {
        let head = context.trim_start_matches('~');
        let mut chars = head.chars();
        let (Some(a), None) = (chars.next(), chars.next()) else { continue };
        let Some(first) = m.single.get(&a) else { continue };
        for (w, pair) in list.iter().filter(|x| x.0.chars().count() == 1) {
            if !t.codes.contains_key(&a) || !t.codes.contains_key(&w.chars().next().unwrap()) {
                continue;
            }
            let e = score.entry(format!("{head}{w}")).or_insert((-99.0, -99.0));
            e.1 = e.1.max(first + pair);
        }
    }
    println!("QP pairs {name} {rule}: known phrases={known} with a pair={} pairs that are no known phrase={}",
        score.values().filter(|s| s.0 > -90.0 && s.1 > -90.0).count(), score.len() - known);
    let mut groups: HashMap<String, Vec<(&str, f64, f64)>> = HashMap::new();
    for (w, s) in &score {
        for key in keys(&t.codes, w, rule) {
            groups.entry(key).or_default().push((w, s.0, s.1));
        }
    }
    let order = |key: &str, variant: usize| -> Vec<(&str, f64, bool)> {
        let mut list: Vec<_> = groups[key].iter().filter(|e| variant == 2 || e.1 > -90.0)
            .map(|e| (e.0, if variant == 0 { e.1 } else { e.1.max(e.2) }, e.1 > -90.0)).collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        list
    };
    for set in ["model", "prebuilt", "unscored"] {
        let mut ranks = [Ranks::default(), Ranks::default(), Ranks::default()];
        let (mut foreign, mut places, mut up, mut down, mut lost) = (0, 0, [0; 3], [0; 3], [0; 3]);
        for r in samples.iter().filter(|r| r[0] == set && r[1].chars().count() == 2) {
            let one: HashMap<char, Vec<String>> = r[1].chars().zip(r[2].split(' ')).map(|(c, k)| (c, vec![k.to_string()])).collect();
            let key = keys(&one, &r[1], rule).remove(0);
            let mut before = 0;
            for v in 0..3 {
                let list = order(&key, v);
                let at = list.iter().position(|e| e.0 == r[1]).map_or(0, |i| i + 1);
                ranks[v].0.push(at);
                if v == 0 {
                    before = at;
                } else if at > 0 && before > 0 {
                    up[v] += (at < before) as usize;
                    down[v] += (at > before) as usize;
                    lost[v] += (before <= 10 && at > 10) as usize;
                }
                if v == 2 {
                    places += list.len().min(10);
                    foreign += list.iter().take(10).filter(|e| !e.2).count();
                }
            }
        }
        for (v, r) in ranks.iter().enumerate() {
            let top20 = 100.0 * r.0.iter().filter(|x| **x > 0 && **x <= 20).count() as f64 / r.0.len() as f64;
            println!("QP pairs {name} {rule} {set} score {v}: {} top20={top20:.1}% up={} down={} left the first ten={}", r.text(), up[v], down[v], lost[v]);
        }
        println!("QP pairs {name} {rule} {set} score 2: places 1 to 10 that hold no known phrase={:.1}%", 100.0 * foreign as f64 / places as f64);
    }
    if name == "phonetic" {
        for (key, word) in [("sc", "你好"), ("wf", "天氣")] {
            for v in 0..3 {
                let list = order(key, v);
                println!("{key} score {v}: {word} is {:?} of {}; {}", list.iter().position(|e| e.0 == word).map(|i| i + 1), list.len(),
                    list.iter().take(10).map(|e| format!("{}{} {:.2}", e.0, if e.2 { "" } else { "*" }, e.1)).collect::<Vec<_>>().join(", "));
            }
        }
    }
}

// The boundary between syllables in phonetic LD.
fn boundary(m: &Model) {
    let start = Instant::now();
    let real = Table::mixed(true, m);
    let every = Table::mixed(false, m);
    // Only complete pieces: this shows the result if each boundary is known.
    let mut known_ends = Table::mixed(true, m);
    known_ends.chars.retain(|k, _| k.ends_with('\''));
    let bodies = |t: &Table| t.chars.keys().filter(|k| !k.ends_with(ENDS)).count();
    println!("\n== syllable boundary\npieces without tone: all rows={} real syllables={}", bodies(&every), bodies(&real));
    println!("not a syllable: {:?}", every.chars.keys().filter(|k| !k.ends_with(ENDS) && !real.chars.contains_key(*k)).collect::<Vec<_>>());
    println!("rupwu0wu0fucpcl: all rows={} real syllables={}", every.divisions("rupwu0wu0fucpcl"), real.divisions("rupwu0wu0fucpcl"));
    for input in ["vu0", "vu0'", "vu'0", "vu 0 ", "vu0 "] {
        let list = decode(m, &real, input, false, 0.75);
        println!("{input:?}: {} 西安 is {:?}", list.iter().take(8).map(|p| format!("{} {:.2}", p.text, p.score)).collect::<Vec<_>>().join(", "),
            list.iter().position(|p| &*p.text == "西安").map(|i| i + 1));
    }
    for input in ["s", "su", "suc", "sucl", "su3cl3", "wu0fu"] {
        for partial in [false, true] {
            println!("{input:?} unfinished last code={partial}: {}", decode(m, &real, input, partial, 0.75).iter().take(8).map(|p| format!("{} {:.4}", p.text, p.score)).collect::<Vec<_>>().join(", "));
        }
    }
    let samples: Vec<_> = read("sample_phonetic.tsv").into_iter().filter(|r| r[0] != "unscored").collect();
    let mut seed = 20261222u64;
    let mut coin = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed >> 40 & 1 == 1
    };
    let random: Vec<Vec<bool>> = samples.iter().map(|r| r[2].split(' ').map(|_| coin()).collect()).collect();
    let modes = ["no tone", "last tone", "first tone", "random tones", "all tones", "last tone, Space for tone 1",
        "random tones, Space for tone 1", "all tones, Space for tone 1", "separator after each syllable except the last", "all boundaries known, no tone"];
    for (label, t) in [("all rows", &every), ("real syllables", &real)] {
        for (number, mode) in modes.iter().enumerate() {
            let t = if number == 9 { &known_ends } else { t };
            if number > 0 && label == "all rows" && number != 3 {
                continue;
            }
            let (mut ranks, mut ways, mut time) = ([Ranks::default(), Ranks::default(), Ranks::default()], vec![], vec![]);
            for (i, r) in samples.iter().enumerate() {
                let codes: Vec<&str> = r[2].split(' ').collect();
                let last = codes.len() - 1;
                let mut input = String::new();
                for (k, code) in codes.iter().enumerate() {
                    let body = bare(code);
                    input += &body;
                    let typed = match number { 1 | 5 => k == last, 2 => k == 0, 3 | 6 => random[i][k], 4 | 7 => true, _ => false };
                    if number == 9 || number == 8 && k < last {
                        input.push('\'');
                    }
                    if typed {
                        let tone = &code[body.len()..];
                        input += if tone.is_empty() && number >= 5 { " " } else { tone };
                    }
                }
                ranks[["model", "prebuilt", "outside"].iter().position(|x| *x == r[0]).unwrap()].0.push(decode(m, t, &input, false, 0.75).iter().position(|p| *p.text == *r[1]).map_or(0, |i| i + 1));
                ways.push(t.divisions(&input));
                if i % 25 == 0 {
                    for end in 1..=input.len() {
                        let begin = Instant::now();
                        std::hint::black_box(decode(m, t, &input[..end], true, 0.75));
                        time.push(begin.elapsed().as_secs_f64() * 1e3);
                    }
                }
            }
            println!("{label}, {mode}: model {}; prebuilt {}; outside {}; splits {}; one split={:.1}%; ms {}", ranks[0].text(), ranks[1].text(), ranks[2].text(), middle(ways.clone()),
                100.0 * ways.iter().filter(|w| **w == 1.0).count() as f64 / ways.len() as f64, middle(time));
        }
    }
    // Known phrases with a second split, and known words with the same keys but another boundary.
    let readings: Vec<(String, Vec<String>)> = read("readings.tsv").into_iter().map(|r| (r[0].clone(), r[1].split(' ').map(String::from).collect())).collect();
    for (label, form) in [("no tone", 0), ("tones, tone 1 has no key", 1), ("tones, Space for tone 1", 2)] {
        let typed = |codes: &[String]| -> (String, Vec<usize>) {
            let mut text = String::new();
            let mut ends = vec![];
            for code in codes {
                text += &match form { 0 => bare(code), 1 => code.clone(), _ => if bare(code) == *code { format!("{code} ") } else { code.clone() } };
                ends.push(text.len());
            }
            (text, ends)
        };
        let mut known: HashMap<String, Vec<(Vec<usize>, f64)>> = HashMap::new();
        let mut note = |codes: &[String], base: f64| {
            let (text, ends) = typed(codes);
            known.entry(text).or_default().push((ends, base));
        };
        for (c, codes) in &real.codes {
            if let Some(base) = m.single.get(c) {
                codes.iter().for_each(|code| note(std::slice::from_ref(code), *base));
            }
        }
        for (w, codes) in &readings {
            note(codes, m.words[m.words.binary_search_by(|x| x.0.as_str().cmp(w)).unwrap()].1);
        }
        let mut count: BTreeMap<usize, [usize; 4]> = BTreeMap::new();
        let mut hard = vec![];
        for (w, codes) in &readings {
            let (text, ends) = typed(codes);
            let base = m.words[m.words.binary_search_by(|x| x.0.as_str().cmp(w)).unwrap()].1;
            let second = real.divisions(&text) > 1.0;
            let rivals: Vec<_> = known[&text].iter().filter(|k| k.0 != ends).collect();
            for n in [0, codes.len().min(5)] {
                let e = count.entry(n).or_default();
                e[0] += 1;
                e[1] += second as usize;
                e[2] += !rivals.is_empty() as usize;
                e[3] += rivals.iter().any(|r| r.1 > base) as usize;
            }
            if !rivals.is_empty() {
                hard.push((w, text));
            }
        }
        for (n, e) in count {
            println!("{label}, length {}: readings={} second split={} ({:.1}%) known word with another boundary={} ({:.1}%) with a higher score={}",
                if n == 0 { "all".into() } else if n == 5 { "5 to 8".into() } else { n.to_string() }, e[0], e[1], 100.0 * e[1] as f64 / e[0] as f64, e[2], 100.0 * e[2] as f64 / e[0] as f64, e[3]);
        }
        let step = (hard.len() / 1000).max(1);
        let mut ranks = Ranks::default();
        let mut below = vec![];
        for (w, text) in hard.iter().step_by(step) {
            let at = decode(m, &real, text, false, 0.75).iter().position(|p| *p.text == **w).map_or(0, |i| i + 1);
            ranks.0.push(at);
            if at != 1 && below.len() < 12 {
                below.push(format!("{w} {text} {at}"));
            }
        }
        println!("{label}: phrases that share their keys with a known word of another boundary: {}; examples {below:?}", ranks.text());
    }
    println!("boundary {:.1} s", start.elapsed().as_secs_f64());
}

// Taps on a touch keyboard. A result after the first visible part costs one swipe for each further part,
// or one tap for the expanded list with 40 places and one swipe for each further 40.
const VISIBLE: [usize; 3] = [4, 6, 10];
fn reach(rank: usize, visible: usize) -> usize {
    ((rank - 1) / visible).min(1 + (rank - 1) / 40)
}
#[derive(Default, Clone, Copy)]
struct Taps {
    keys: usize,
    picks: usize,
    extra: [usize; 3],
}
impl Taps {
    fn pick(&mut self, rank: usize) {
        self.picks += 1;
        VISIBLE.iter().enumerate().for_each(|(i, v)| self.extra[i] += reach(rank, *v));
    }
    fn add(&mut self, o: Taps) {
        self.keys += o.keys;
        self.picks += o.picks;
        (0..3).for_each(|i| self.extra[i] += o.extra[i]);
    }
    fn text(&self, chars: usize) -> String {
        let n = chars as f64;
        format!("keys={:.2} picks={:.2} taps per character: {}", self.keys as f64 / n, self.picks as f64 / n,
            (0..3).map(|i| format!("{} visible={:.2}", VISIBLE[i], (self.keys + self.picks + self.extra[i]) as f64 / n)).collect::<Vec<_>>().join(" "))
    }
}
// Pick the longest result that is the start of the wanted text, then decode the rest again, as LD does.
// List: 10 results for the full input, the first words of all paths, then the single characters of the first code.
fn picks(m: &Model, t: &Table, inputs: &[String], word: &str, bonus: f64) -> Taps {
    let chars: Vec<char> = word.chars().collect();
    let mut taps = Taps { keys: inputs.iter().map(String::len).sum(), ..Taps::default() };
    let mut at = 0;
    while at < chars.len() {
        let paths = decode(m, t, &inputs[at..].concat(), false, bonus);
        let mut list: Vec<String> = paths.iter().take(10).map(|p| p.text.to_string()).collect();
        for p in &paths {
            let head = &p.text[..p.first];
            if !list.iter().any(|x| x == head) {
                list.push(head.to_string());
            }
        }
        for c in t.chars.get(&inputs[at]).into_iter().flatten() {
            if !list.contains(&c.to_string()) {
                list.push(c.to_string());
            }
        }
        let rest: String = chars[at..].iter().collect();
        let hit = list.iter().enumerate().filter(|(_, x)| rest.starts_with(x.as_str())).max_by_key(|(i, x)| (x.chars().count(), usize::MAX - i));
        let Some((i, x)) = hit else { taps.pick(200); at += 1; continue };
        taps.pick(i + 1);
        at += x.chars().count();
    }
    taps
}
fn taps(m: &Model) {
    let start = Instant::now();
    for (im, rule) in [("phonetic", "first"), ("dayi", "dayi")] {
        println!("\n== taps {im}");
        let phonetic = im == "phonetic";
        let bonus = if phonetic { 0.75 } else { 0.0 };
        let t = if phonetic { Table::mixed(true, m) } else { Table::load("dayi.tsv", false, m) };
        // Codes of all phrases without tones, for completion.
        let mut plain: HashMap<char, Vec<String>> = HashMap::new();
        for (c, list) in &t.codes {
            let e = plain.entry(*c).or_default();
            list.iter().map(|k| if phonetic { bare(k) } else { k.clone() }).for_each(|k| if !e.contains(&k) { e.push(k) });
        }
        let mut full: Vec<(String, f64, u32)> = vec![];
        let mut quick: HashMap<String, Vec<(f64, u32)>> = HashMap::new();
        for (i, (w, base)) in m.words.iter().enumerate().filter(|x| x.1.0.chars().count() <= 8) {
            let mut out = vec![String::new()];
            for c in w.chars() {
                let list = plain.get(&c).map_or(&[][..], |v| v);
                out = out.iter().flat_map(|a| list.iter().map(move |b| format!("{a}{b}"))).take(64).collect();
            }
            full.extend(out.into_iter().map(|k| (k, base + bonus, i as u32)));
            keys(&t.codes, w, rule).into_iter().for_each(|k| quick.entry(k).or_default().push((*base, i as u32)));
        }
        full.sort_by(|a, b| a.0.cmp(&b.0));
        let mut pair: HashMap<String, f64> = HashMap::new();
        for (context, list) in &m.pairs {
            let head = context.trim_start_matches('~');
            let mut chars = head.chars();
            if let (Some(a), None) = (chars.next(), chars.next()) && let Some(first) = m.single.get(&a) {
                for (w, p) in list {
                    let e = pair.entry(format!("{head}{w}")).or_insert(-99.0);
                    *e = e.max(first + p);
                }
            }
        }
        // The place of a phrase in the QP list. Score 1 also uses the pair score for two characters.
        let quick_rank = |word: &str, codes: &[String], score: usize, learned: bool| -> (usize, usize) {
            let one: HashMap<char, Vec<String>> = word.chars().zip(codes).map(|(c, k)| (c, vec![k.clone()])).collect();
            let key = keys(&one, word, rule).remove(0);
            let two = word.chars().count() == 2;
            let value = |w: &str, base: f64| {
                let v = if score == 1 && two { base.max(pair.get(w).copied().unwrap_or(-99.0)) } else { base };
                if learned && w == word { v + 31f64.log10() } else { v }
            };
            let list = quick.get(&key).map_or(&[][..], |v| v);
            let Some(own) = list.iter().find(|e| m.words[e.1 as usize].0 == word).map(|e| value(word, e.0)) else {
                return (key.len(), if learned { 1 + list.iter().filter(|e| value(&m.words[e.1 as usize].0, e.0) > -6.0 + 31f64.log10()).count() } else { 0 });
            };
            (key.len(), 1 + list.iter().filter(|e| { let w = &m.words[e.1 as usize].0; let v = value(w, e.0); v > own || v == own && w.as_str() < word }).count())
        };
        let forms = |codes: &[&str], mode: usize| -> Vec<String> {
            codes.iter().map(|c| {
                if !phonetic { return c.to_string(); }
                let tone = &c[bare(c).len()..];
                match mode { 0 => bare(c), 1 => c.to_string(), _ => format!("{}{}", bare(c), if tone.is_empty() { " " } else { tone }) }
            }).collect()
        };
        // The best LD form for one word, or QP. A QP miss costs one tap to clear and then LD without tones.
        let quick_taps = |word: &str, codes: &[&str], score: usize, learned: bool| -> Taps {
            let own: Vec<String> = codes.iter().map(|c| c.to_string()).collect();
            let (n, rank) = quick_rank(word, &own, score, learned);
            let mut taps = Taps { keys: n, ..Taps::default() };
            if rank == 0 {
                taps.keys += 1;
                taps.add(picks(m, &t, &forms(codes, 0), word, bonus));
            } else {
                taps.pick(rank);
            }
            taps
        };
        let samples: Vec<_> = read(&format!("sample_{im}.tsv")).into_iter().filter(|r| r[0] != "unscored").step_by(2).collect();
        for set in ["model", "prebuilt", "outside", "sentences"] {
            let list: Vec<(Vec<String>, Vec<String>)> = if set == "sentences" {
                read(&format!("sentences_{im}.tsv")).iter().map(|r| (r[0].split('/').map(String::from).collect(), r[1].split(' ').map(String::from).collect())).collect()
            } else {
                samples.iter().filter(|r| r[0] == set).map(|r| (vec![r[1].clone()], r[2].split(' ').map(String::from).collect())).collect()
            };
            let mut sum = [Taps::default(); 8];
            let (mut chars, mut two, mut two_chars) = (0, [Taps::default(); 3], 0);
            // Completion: for each visible count and kind, phrases seen early, keys saved, and total taps.
            let mut early = [[[0usize; 3]; 3]; 3];
            for (words, codes) in &list {
                let text = words.concat();
                let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
                chars += codes.len();
                // 0: one character at a time, no tone. 1: end key for each code. 2: LD with tones. 3: LD without tones.
                for (i, c) in text.chars().enumerate() {
                    sum[0].add(picks(m, &t, &forms(&codes[i..=i], 0), &c.to_string(), bonus));
                }
                let mut ended = picks(m, &t, &forms(&codes, 2), &text, bonus);
                if !phonetic {
                    ended.keys += codes.len(); // Space after each code.
                }
                sum[1].add(ended);
                sum[2].add(picks(m, &t, &forms(&codes, 1), &text, bonus));
                let plain = picks(m, &t, &forms(&codes, 0), &text, bonus);
                sum[3].add(plain);
                // 4: QP by word. 5: with the pair score. 6 and 7: the same after one learned use.
                for (k, (score, learned)) in [(0, false), (1, false), (0, true), (1, true)].into_iter().enumerate() {
                    let mut at = 0;
                    for w in words {
                        let n = w.chars().count();
                        let part = &codes[at..at + n];
                        at += n;
                        let one = if n == 1 { picks(m, &t, &forms(part, 0), w, bonus) } else { quick_taps(w, part, score, learned) };
                        sum[4 + k].add(one);
                        if n == 2 && set != "sentences" && k < 2 {
                            two[k].add(one);
                            two_chars += if k == 0 { 2 } else { 0 };
                        }
                    }
                }
                if set == "sentences" {
                    continue;
                }
                let input = forms(&codes, 0).concat();
                let mut seen = [[0usize; 3]; 3];
                for end in 1..=input.len() {
                    let typed = &input[..end];
                    let paths = decode(m, &t, typed, true, bonus);
                    let own = paths.iter().position(|p| *p.text == *text).map(|i| i + 1);
                    let from = full.partition_point(|e| e.0.as_str() < typed);
                    let mut best = -99.0f64;
                    let mut above = paths.iter().map(|p| (p.text.to_string(), p.score)).collect::<HashMap<_, _>>();
                    for e in full[from..].iter().take_while(|e| e.0.starts_with(typed)) {
                        let w = &m.words[e.2 as usize].0;
                        if *w == text {
                            best = best.max(e.1);
                        }
                        if e.1 > -5.5 {
                            let v = above.entry(w.clone()).or_insert(-99.0);
                            *v = v.max(e.1);
                        }
                    }
                    best = best.max(above.get(&text).copied().unwrap_or(-99.0));
                    let count = |score: f64| (score > -90.0).then(|| 1 + above.iter().filter(|(w, v)| **w != text && **v > score).count());
                    // Below -5.5 the list has more phrases than this count, so do not use such a place.
                    let whole = count(best).filter(|_| best > -5.5 || own.is_some());
                    let learned = count(best.max(-6.0) + 31f64.log10());
                    for (kind, rank) in [own, whole, learned].into_iter().enumerate() {
                        for (v, visible) in VISIBLE.iter().enumerate() {
                            if seen[kind][v] == 0 && rank.is_some_and(|r| r <= *visible) {
                                seen[kind][v] = end;
                            }
                        }
                    }
                }
                for kind in 0..3 {
                    for v in 0..3 {
                        let k = seen[kind][v];
                        let normal = plain.keys + plain.picks + plain.extra[v];
                        let cost = if k > 0 { k + 1 } else { normal };
                        early[kind][v][0] += (k > 0 && k < input.len()) as usize;
                        early[kind][v][1] += normal.saturating_sub(cost);
                        early[kind][v][2] += cost.min(normal);
                    }
                }
            }
            println!("-- {set}: {} texts, {chars} characters", list.len());
            for (name, s) in ["one character at a time, no tone", "end key for each code", "LD with tones", "LD without tones", "QP by word",
                "QP by word, pair score", "QP by word, after one learned use", "QP by word, pair score, after one learned use"].iter().zip(&sum) {
                println!("{name}: {}", s.text(chars));
            }
            if two_chars > 0 {
                println!("two-character QP, phrase score: {}", two[0].text(two_chars));
                println!("two-character QP, pair score: {}", two[1].text(two_chars));
                for (kind, name) in ["unfinished last code", "unfinished phrase", "unfinished phrase after one learned use"].iter().enumerate() {
                    println!("completion, {name}: {}", (0..3).map(|v| format!("{} visible: early={:.1}% saved taps for each phrase={:.2} taps per character={:.2}", VISIBLE[v],
                        100.0 * early[kind][v][0] as f64 / list.len() as f64, early[kind][v][1] as f64 / list.len() as f64, early[kind][v][2] as f64 / chars as f64)).collect::<Vec<_>>().join("; "));
                }
            }
        }
    }
    println!("taps {:.1} s", start.elapsed().as_secs_f64());
}

// Different ways to save keys: two-key codes for Dayi, short codes for Array.
fn code_sets(m: &Model) {
    let start = Instant::now();
    for set in read("sets.tsv") {
        let t = Table::load(&format!("set{}.tsv", set[0]), false, m);
        println!("\n== {}", set[1]);
        let mut groups: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
        for r in read(&format!("set{}_sample.tsv", set[0])) {
            groups.entry(r[0].clone()).or_default().push(r);
        }
        let bonus = if set[1].starts_with("phonetic") { 0.75 } else { 0.0 };
        for (name, list) in groups {
            let text = name == "sentences" || name == "passage";
            let mut ranks: BTreeMap<usize, Ranks> = BTreeMap::new();
            let (mut sum, mut chars, mut right, mut ways) = (Taps::default(), 0, 0, vec![]);
            for (i, r) in list.iter().enumerate() {
                let codes = &r[2..];
                let input = codes.concat();
                let paths = decode(m, &t, &input, false, bonus);
                let at = paths.iter().position(|p| *p.text == *r[1]).map_or(0, |i| i + 1);
                for n in [0, codes.len()] {
                    if n == 0 || !text {
                        ranks.entry(n).or_default().0.push(at);
                    }
                }
                ways.push(t.divisions(&input));
                if text {
                    // Characters of the first result at the right place. The number of characters can differ.
                    right += paths.first().map_or(0, |p| p.text.chars().zip(r[1].chars()).filter(|(a, b)| a == b).count());
                    chars += codes.len();
                    sum.add(picks(m, &t, codes, &r[1], bonus));
                } else if i % 4 == 0 {
                    chars += codes.len();
                    sum.add(picks(m, &t, codes, &r[1], bonus));
                }
            }
            for (n, r) in &ranks {
                println!("{name} length {}: {}", if *n == 0 { "all".into() } else { n.to_string() }, r.text());
            }
            if text {
                println!("{name}: right characters in the first result={right} of {chars} ({:.1}%)", 100.0 * right as f64 / chars as f64);
            }
            println!("{name}: splits {}; {}", middle(ways), sum.text(chars));
        }
    }
    println!("codes {:.1} s", start.elapsed().as_secs_f64());
}

// Write the inputs and the first 30 results, so that another program can compare its results.
fn dump(m: &Model) {
    let mut out = String::new();
    let mut seed = 20261223u64;
    for im in ["phonetic", "dayi", "array"] {
        let modes: &[&str] = if im == "phonetic" { &["no tone", "random tones", "all tones", "all tones and Space"] } else { &["full codes"] };
        let t = if im == "phonetic" { Table::mixed(true, m) } else { Table::load(&format!("{im}.tsv"), false, m) };
        for (number, mode) in modes.iter().enumerate() {
            let mut list: Vec<(String, String, Vec<String>)> = read(&format!("sample_{im}.tsv")).into_iter().filter(|r| r[0] != "unscored")
                .map(|r| (r[0].clone(), r[1].clone(), r[2].split(' ').map(String::from).collect())).collect();
            let sentences = std::path::Path::new(&format!("sentences_{im}.tsv")).exists();
            if sentences {
                list.extend(read(&format!("sentences_{im}.tsv")).into_iter().map(|r| ("sentences".to_string(), r[0].replace('/', ""), r[1].split(' ').map(String::from).collect())));
            }
            for (group, word, codes) in list {
                let typed: Vec<String> = codes.iter().map(|code| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    let body = bare(code);
                    if im != "phonetic" { return code.clone(); }
                    match number { 0 => body, 1 => if seed >> 40 & 1 == 1 { code.clone() } else { body }, 2 => code.clone(), _ => if body == *code { body + " " } else { code.clone() } }
                }).collect();
                let bonus = if im == "phonetic" { 0.75 } else { 0.0 };
                let found: Vec<String> = decode(m, &t, &typed.concat(), false, bonus).iter().map(|p| p.text.to_string()).collect();
                out += &format!("{im}\t{mode}\t{group}\t{word}\t{}\t{}\n", typed.join("|"), found.join(","));
            }
        }
    }
    std::fs::write("dump.tsv", out).unwrap();
}

fn main() {
    let start = Instant::now();
    let mut m = Model::load();
    println!("model: {} phrases, {} characters, load {:.0} ms, heap {:.1} MB (prototype layout)",
        m.words.len(), m.single.len(), start.elapsed().as_secs_f64() * 1e3, mb(USED.load(Relaxed)));
    let only = std::env::args().nth(1).unwrap_or_default();
    if only == "dump" {
        return dump(&m);
    }
    if only.is_empty() || only == "boundary" {
        boundary(&m);
    }
    if only.is_empty() || only == "taps" {
        taps(&m);
    }
    if only.is_empty() || only == "codes" {
        code_sets(&m);
    }
    if only == "boundary" || only == "taps" || only == "codes" {
        return;
    }
    for (name, toneless, bonus) in [("phonetic", false, 0.75), ("phonetic", true, 0.75), ("dayi", false, 0.0), ("array", false, 0.0)] {
        let t = Table::load(&format!("{name}.tsv"), toneless, &m);
        let label = format!("{name}{}", if toneless { " without tones" } else { "" });
        let samples = read(&format!("sample_{name}.tsv"));
        println!("\n== {label}");
        let sets: &[&str] = if only == "qp" { &[] } else { &["model", "prebuilt", "outside"] };
        for &set in sets {
            let list: Vec<(&str, Vec<String>)> = samples.iter().filter(|r| r[0] == set)
                .map(|r| (r[1].as_str(), r[2].split(' ').map(|c| if toneless { bare(c) } else { c.to_string() }).collect())).collect();
            let mut ld: BTreeMap<usize, Ranks> = BTreeMap::new();
            let (mut used, mut ways, mut time, mut keysum) = (Ranks::default(), BTreeMap::<usize, Vec<f64>>::new(), vec![], 0);
            for (number, (word, codes)) in list.iter().enumerate() {
                let input = codes.concat();
                let rank = |m: &Model| decode(m, &t, &input, false, bonus).iter().position(|p| &*p.text == *word).map_or(0, |i| i + 1);
                let r = rank(&m);
                let n = word.chars().count();
                ld.entry(n).or_default().0.push(r);
                ld.entry(0).or_default().0.push(r);
                ways.entry(n).or_default().push(t.divisions(&input));
                // One learned use, with the formula of src/selection.rs.
                let base = m.words.binary_search_by(|x| x.0.as_str().cmp(word)).map_or(-6.0, |i| m.words[i].1);
                let old = m.put(word, base + 31f64.log10());
                used.0.push(rank(&m));
                m.unset(word, old);
                if number % 5 > 0 {
                    continue; // Measure the time for each fifth phrase only.
                }
                for end in 1..=input.len() {
                    let begin = Instant::now();
                    std::hint::black_box(decode(&m, &t, &input[..end], true, bonus));
                    time.push(begin.elapsed().as_secs_f64() * 1e3);
                }
                keysum += input.len();
            }
            for (n, r) in &ld {
                println!("LD {set} length {}: {}", if *n == 0 { "all".into() } else { n.to_string() }, r.text());
            }
            println!("LD {set} after one learned use: {}", used.text());
            for (n, w) in ways {
                println!("divisions {set} length {n}: {}", middle(w));
            }
            println!("time per key, ms, with unfinished last code: {} keys={keysum}", middle(time));
            if set == "model" {
                let two: Vec<_> = list.iter().filter(|(w, _)| w.chars().count() == 2).collect();
                let (mut whole, mut front) = (0, Ranks::default());
                for (i, (word, codes)) in two.iter().enumerate() {
                    let (word2, codes2) = two[(i * 7 + 3) % two.len()];
                    let paths = decode(&m, &t, &(codes.concat() + &codes2.concat()), false, bonus);
                    whole += paths.first().is_some_and(|p| *p.text == *format!("{word}{word2}")) as usize;
                    let mut seen = vec![];
                    for p in &paths {
                        let head = &p.text[..p.first];
                        if !seen.contains(&head) {
                            seen.push(head);
                        }
                    }
                    front.0.push(seen.iter().position(|h| h == word).map_or(0, |i| i + 1));
                }
                println!("LD two phrases in one input: complete text first={:.1}%, front phrase {}", 100.0 * whole as f64 / two.len() as f64, front.text());
            }
        }
        if toneless {
            continue; // QP does not use tones.
        }
        for rule in ["first", "dayi"] {
            if (name == "phonetic") && rule == "dayi" {
                continue;
            }
            pair_quick(&m, &t, name, rule, &samples);
            let begin = Instant::now();
            // Packed key, then phrase number. This is a compact layout for the derived index.
            let mut index: Vec<(u64, f32, u32)> = vec![];
            let pack = |k: &str| k.bytes().take(8).fold(0u64, |a, b| a << 8 | b as u64);
            for (i, (w, base)) in m.words.iter().enumerate() {
                if w.chars().count() <= 8 {
                    index.extend(keys(&t.codes, w, rule).iter().map(|k| (pack(k), -*base as f32, i as u32)));
                }
            }
            index.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
            index.shrink_to_fit();
            let mut groups: HashMap<u64, usize> = HashMap::new();
            index.iter().for_each(|e| *groups.entry(e.0).or_default() += 1);
            println!("QP rule {rule}: rows={} codes={} largest={} build={:.0} ms heap={:.1} MB", index.len(), groups.len(),
                groups.values().max().unwrap(), begin.elapsed().as_secs_f64() * 1e3, mb(index.len() * 16));
            for set in ["model", "prebuilt"] {
                let mut ranks: BTreeMap<usize, Ranks> = BTreeMap::new();
                let (mut used, mut before) = (Ranks::default(), vec![]);
                for r in samples.iter().filter(|r| r[0] == set) {
                    let one: HashMap<char, Vec<String>> = r[1].chars().zip(r[2].split(' ')).map(|(c, k)| (c, vec![k.to_string()])).collect();
                    let key = keys(&one, &r[1], rule).remove(0);
                    let from = index.partition_point(|e| e.0 < pack(&key));
                    let group = &index[from..index.partition_point(|e| e.0 <= pack(&key))];
                    let hit = group.iter().position(|e| m.words[e.2 as usize].0 == r[1]);
                    let n = r[1].chars().count();
                    for k in [0, n] {
                        ranks.entry(k).or_default().0.push(hit.map_or(0, |i| i + 1));
                    }
                    let base = hit.map_or(6.0, |i| group[i].1) - 31f32.log10();
                    used.0.push(1 + group.iter().filter(|e| e.1 < base).count());
                    before.push(t.chars.get(&key).map_or(0, |l| l.len()) as f64);
                }
                for (n, r) in &ranks {
                    println!("QP {rule} {set} length {}: {}", if *n == 0 { "all".into() } else { n.to_string() }, r.text());
                }
                println!("QP {rule} {set} after one learned use: {}; characters with the same code: {}", used.text(), middle(before));
            }
        }
    }
    println!("\ntotal {:.1} s", start.elapsed().as_secs_f64());
}
