//! Measurements with a complete model. scripts/evaluate_ld_core.py makes the data and runs them.
use super::*;
use crate::continuous::{CHARACTERS_FIRST, PHRASES_FIRST};
use crate::selection::{Graph, Unit};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

struct Counter;
static USED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
use std::sync::atomic::Ordering::Relaxed;
unsafe impl std::alloc::GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        USED.fetch_add(layout.size(), Relaxed);
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, data: *mut u8, layout: std::alloc::Layout) {
        USED.fetch_sub(layout.size(), Relaxed);
        unsafe { std::alloc::System.dealloc(data, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

/// One input of the prototype: input method, form of the keys, group, text, codes, results.
struct Sample {
    im: String,
    form: String,
    group: String,
    text: String,
    codes: Vec<String>,
    found: Vec<String>,
}

fn folder() -> PathBuf {
    PathBuf::from(std::env::var("LIME_LD_DATA").expect("Run scripts/evaluate_ld_core.py."))
}
fn samples() -> Vec<Sample> {
    let text = std::fs::read_to_string(folder().join("dump.tsv")).unwrap();
    let line = |line: &str| {
        let mut parts = line.split('\t').map(String::from);
        let mut next = || parts.next().unwrap();
        Sample {
            im: next(),
            form: next(),
            group: next(),
            text: next(),
            codes: next().split('|').map(String::from).collect(),
            found: next().split(',').map(String::from).collect(),
        }
    };
    text.lines().map(line).collect()
}

struct Engine {
    model: Model,
    info: Info,
    phonetic: bool,
}
impl Engine {
    fn open(file: &str, im: &str) -> Self {
        let model = Model::open(folder().join(file).to_str().unwrap(), "", true, false).unwrap();
        let info = Info::open(&model, im).unwrap();
        Self { model, info, phonetic: im == "phonetic" }
    }
    fn search(&self) -> Search {
        Search::new(if self.phonetic { 0.75 } else { 0.0 })
    }
    fn update(&mut self, search: &mut Search, keys: &str) {
        self.model.begin().unwrap();
        let version = self.model.version().unwrap();
        let model = RefCell::new(&mut self.model);
        let table = Mapping { model: &model, info: &self.info };
        let keys = wide(keys);
        if self.phonetic {
            search.update(&mut Shared(&model), &mut Phonetic(table), &version, &keys).unwrap();
        } else {
            search.update(&mut Shared(&model), &mut Plain(table), &version, &keys).unwrap();
        }
        self.model.end().unwrap();
    }
    fn run(&mut self, keys: &str) -> Search {
        let mut search = self.search();
        self.update(&mut search, keys);
        search
    }
}

#[derive(Default)]
struct Ranks(Vec<usize>);
impl Ranks {
    fn share(&self, limit: usize) -> f64 {
        100.0 * self.0.iter().filter(|&&r| r > 0 && r <= limit).count() as f64 / self.0.len().max(1) as f64
    }
    fn text(&self) -> String {
        format!("{:.1}% / {:.1}% / {:.1}%", self.share(1), self.share(5), self.share(10))
    }
}
fn place<'a>(mut list: impl Iterator<Item = &'a str>, text: &str) -> usize {
    list.position(|t| t == text).map_or(0, |i| i + 1)
}
fn middle(mut values: Vec<f64>) -> String {
    values.sort_by(f64::total_cmp);
    let at = |part: f64| values[((values.len() - 1) as f64 * part) as usize];
    format!("{:.2} / {:.2} / {:.2}", at(0.5), at(0.95), at(1.0))
}

/// Run each form on its own thread. Each thread has its own connection.
fn each_form<T: Send>(file: &str, work: impl Fn(&mut Engine, Vec<&Sample>) -> T + Sync) -> Vec<(String, T)> {
    let samples = samples();
    let mut forms: BTreeMap<(&str, &str), Vec<&Sample>> = BTreeMap::new();
    for sample in &samples {
        forms.entry((&sample.im, &sample.form)).or_default().push(sample);
    }
    std::thread::scope(|scope| {
        let work = &work;
        let tasks: Vec<_> = forms
            .into_iter()
            .map(|((im, form), list)| (format!("{im}, {form}"), scope.spawn(move || work(&mut Engine::open(file, im), list))))
            .collect();
        tasks.into_iter().map(|(name, task)| (name, task.join().unwrap())).collect()
    })
}
const GROUPS: [&str; 4] = ["model", "prebuilt", "outside", "sentences"];

#[test]
#[ignore = "needs the data of scripts/evaluate_ld_core.py"]
fn compare() {
    println!("| Input | Group | Inputs | Prototype: first / 5 / 10 | Engine: first / 5 / 10 | Same first result | Same first ten |");
    println!("|---|---|---|---|---|---|---|");
    for (name, rows) in each_form("lime.db", |engine, list| {
        let mut rows = BTreeMap::new();
        for sample in list {
            let search = engine.run(&sample.codes.concat());
            let found: Vec<_> = search.results().1.map(|(text, _)| String::from_utf16(text).unwrap()).collect();
            let row: &mut (Ranks, Ranks, usize, usize, Vec<String>) = rows.entry(sample.group.clone()).or_default();
            let old = place(sample.found.iter().map(String::as_str), &sample.text);
            let new = place(found.iter().map(String::as_str), &sample.text);
            row.0.0.push(old);
            row.1.0.push(new);
            row.2 += usize::from(found.first() == sample.found.first());
            row.3 += usize::from(found.iter().take(10).eq(sample.found.iter().take(10)));
            if old != new && row.4.len() < 6 {
                row.4.push(format!("{} {} {old}→{new}", sample.text, sample.codes.concat()));
            }
        }
        rows
    }) {
        for group in GROUPS {
            let Some((old, new, first, ten, changes)) = rows.get(group) else { continue };
            println!("| {name} | {group} | {} | {} | {} | {first} | {ten} |", old.0.len(), old.text(), new.text());
            if !changes.is_empty() {
                println!("- {name}, {group}, other places: {}", changes.join(", "));
            }
        }
    }
}

/// Pick the longest result that is the start of the wanted text, until no text remains.
/// The result is the number of keys, picks, and steps to more results with six visible results.
fn taps(engine: &mut Engine, sample: &Sample, order: (usize, usize)) -> usize {
    let mut keys = sample.codes.concat();
    let mut rest = sample.text.clone();
    let mut taps = keys.len();
    while !rest.is_empty() {
        let list = engine.run(&keys).list(order.0, order.1);
        let texts: Vec<_> = list.iter().map(|c| String::from_utf16(&c.text).unwrap()).collect();
        let hit = (0..list.len()).filter(|&i| rest.starts_with(&texts[i]) && list[i].kind != Kind::Contrary);
        let Some(i) = hit.max_by_key(|&i| (texts[i].len(), usize::MAX - i)) else { return taps + 200 };
        taps += 1 + (i / 6).min(1 + i / 40);
        rest = rest[texts[i].len()..].to_string();
        keys = keys[list[i].keys..].to_string();
    }
    taps
}

#[test]
#[ignore = "needs the data of scripts/evaluate_ld_core.py"]
fn places() {
    for file in ["lime.db", "complete.db"] {
        let mut engine = Engine::open(file, "phonetic");
        for keys in ["56j4", "56j4w", "su3cl3", "sucl", "a8a87", "vu0", "wu0fu", "wu0fucpcl"] {
            let list = engine.run(keys).candidates();
            let text = |c: &crate::continuous::Candidate| format!("{}{}", String::from_utf16_lossy(&c.text), c.keys);
            println!("- {file} {keys}: {} ({} results)", list.iter().take(12).map(text).collect::<Vec<_>>().join(" "), list.len());
        }
    }
    let orders = [("3 and 5", (PHRASES_FIRST, CHARACTERS_FIRST)), ("10 and 5", (10, 5)), ("all phrases", (1000, 1000))];
    println!("| Table | Input | Group | Place: first / 5 / 10, {} | Taps for each character: {} |", orders.map(|o| o.0).join("; "), orders.map(|o| o.0).join("; "));
    println!("|---|---|---|---|---|");
    for file in ["lime.db", "complete.db"] {
        for (name, rows) in each_form(file, |engine, list| {
            let mut rows: BTreeMap<String, ([Ranks; 3], [usize; 3], usize)> = BTreeMap::new();
            for (number, sample) in list.into_iter().enumerate() {
                let row = rows.entry(sample.group.clone()).or_default();
                let search = engine.run(&sample.codes.concat());
                for (i, (_, order)) in orders.iter().enumerate() {
                    let texts: Vec<_> = search.list(order.0, order.1).iter().map(|c| String::from_utf16(&c.text).unwrap()).collect();
                    row.0[i].0.push(place(texts.iter().map(String::as_str), &sample.text));
                    if number % 2 == 0 {
                        row.1[i] += taps(engine, sample, *order);
                    }
                }
                row.2 += if number % 2 == 0 { sample.codes.len() } else { 0 };
            }
            rows
        }) {
            if file == "complete.db" && !name.starts_with("phonetic") {
                continue;
            }
            for group in GROUPS {
                let Some((ranks, taps, characters)) = rows.get(group) else { continue };
                let ranks: Vec<_> = ranks.iter().map(Ranks::text).collect();
                let taps: Vec<_> = taps.iter().map(|t| format!("{:.2}", *t as f64 / *characters as f64)).collect();
                println!("| {file} | {name} | {group} | {} | {} |", ranks.join("; "), taps.join("; "));
            }
        }
    }
}

/// The private memory of this process in bytes.
fn process_memory() -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(process: *mut std::ffi::c_void, counters: *mut usize, size: u32) -> i32;
    }
    // PROCESS_MEMORY_COUNTERS_EX: two 32-bit numbers and then nine sizes. The last one is PrivateUsage.
    let mut counters = [0usize; 10];
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), counters.as_mut_ptr(), size_of_val(&counters) as u32) };
    counters[9]
}

#[test]
#[ignore = "needs the data of scripts/evaluate_ld_core.py"]
fn time() {
    let samples = samples();
    println!("| Input | Keys | Each key, ms: median / 95% / max | Full input again, ms | First key after start, ms | Memory of one input, KB: median / 95% / max | SQLite and caches, MB |");
    println!("|---|---|---|---|---|---|---|");
    let mut forms: Vec<(&str, &str)> = samples.iter().map(|s| (s.im.as_str(), s.form.as_str())).collect();
    forms.dedup();
    for (im, form) in forms {
        let before = process_memory();
        let mut engine = Engine::open("lime.db", im);
        let begin = Instant::now();
        engine.run(&samples.iter().find(|s| s.im == im).unwrap().codes.concat()[..1]);
        let first = begin.elapsed().as_secs_f64() * 1e3;
        let (mut each, mut full, mut memory) = (vec![], vec![], vec![]);
        for sample in samples.iter().filter(|s| s.im == im && s.form == form).step_by(5) {
            let keys = sample.codes.concat();
            let start = USED.load(Relaxed);
            let mut search = engine.search();
            for end in 1..=keys.len() {
                let begin = Instant::now();
                engine.update(&mut search, &keys[..end]);
                std::hint::black_box(search.candidates());
                each.push(begin.elapsed().as_secs_f64() * 1e3);
            }
            // The cache of the model also grows here, up to 4096 rows.
            let all = USED.load(Relaxed);
            drop(search);
            memory.push((all - USED.load(Relaxed)) as f64 / 1024.0);
            assert!(all > start);
            let begin = Instant::now();
            std::hint::black_box(engine.run(&keys).candidates());
            full.push(begin.elapsed().as_secs_f64() * 1e3);
        }
        println!("| {im}, {form} | {} | {} | {} | {first:.1} | {} | {:.1} |", each.len(), middle(each), middle(full), middle(memory),
            process_memory().saturating_sub(before) as f64 / 1048576.0);
    }
}

/// 智慧選字 and 二碼模式 with the model before and after the change of the builder.
#[test]
#[ignore = "needs the data of scripts/evaluate_ld_core.py"]
fn selection() {
    let samples = samples();
    let files: Vec<_> = ["before.db", "lime.db"].into_iter().filter(|f| folder().join(f).exists()).collect();
    println!("| Mode | Group | Right characters: {} | Full text right: {} |", files.join(", "), files.join(", "));
    println!("|---|---|---|---|");
    let modes = [("智慧選字, phonetic", "phonetic", "all tones"), ("智慧選字, dayi", "dayi", "full codes"), ("二碼模式, dayi", "dayi", "full codes"), ("智慧選字, array", "array", "full codes")];
    for (mode, im, form) in modes {
        let two_key = mode.starts_with('二');
        for group in GROUPS {
            let list: Vec<_> = samples.iter().filter(|s| s.im == im && s.form == form && s.group == group).collect();
            if list.is_empty() {
                continue;
            }
            let characters: usize = list.iter().map(|s| s.codes.len()).sum();
            let (mut right, mut whole) = (vec![], vec![]);
            for file in &files {
                let mut engine = Engine::open(file, im);
                let (mut hits, mut full) = (0, 0);
                for sample in &list {
                    let codes: Vec<_> = sample.codes.iter().map(|code| wide(code)).collect();
                    let info = &engine.info;
                    let model = RefCell::new(&mut engine.model);
                    let mut table = Mapping { model: &model, info };
                    let words: Vec<Vec<Vec<u16>>> = codes.iter().map(|code| {
                        let short = if two_key { crate::dayi::short_code(code, &[1]) } else { code.clone() };
                        let column = if two_key { Column::Code3r } else { Column::Code };
                        let mut words: Vec<Vec<u16>> = Vec::new();
                        for row in table.rows(column, &short).unwrap() {
                            if !words.contains(&row.word) {
                                words.push(row.word);
                            }
                        }
                        words
                    }).collect();
                    let units: Vec<_> = words.iter().zip(&codes).map(|(words, code)| Unit {
                        words: words.iter().map(|w| &w[..]).collect(),
                        key: if im == "phonetic" { code } else { &[] },
                        value: &words[0],
                        two_key,
                        end: true,
                        ..Default::default()
                    }).collect();
                    let mut graph = Graph::default();
                    graph.build(&mut Shared(&model), &[], &units, im == "phonetic").unwrap();
                    let mut text: Vec<Vec<u16>> = words.iter().map(|w| w[0].clone()).collect();
                    for choice in graph.choices() {
                        text[choice.position] = words[choice.position][choice.selected as usize].clone();
                    }
                    let same = sample.text.chars().zip(&text).filter(|(c, w)| wide(&c.to_string()) == **w).count();
                    hits += same;
                    full += usize::from(same == codes.len());
                }
                right.push(format!("{hits} of {characters}"));
                whole.push(format!("{full} of {}", list.len()));
            }
            println!("| {mode} | {group} | {} | {} |", right.join(", "), whole.join(", "));
        }
    }
}
