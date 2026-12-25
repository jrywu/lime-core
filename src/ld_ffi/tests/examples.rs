//! The examples of LIME, and measurements with real files. scripts/evaluate_lime_ld.py makes the data and runs them.
//! The real files and their rows are not in the repository.
use super::*;
use crate::sqlite::Connection;
use serde_json::Value;
use std::path::PathBuf;
use std::time::Instant;

fn folder() -> PathBuf {
    PathBuf::from(std::env::var("LIME_LD_EXAMPLES").expect("Run scripts/evaluate_lime_ld.py."))
}
fn file(name: &str) -> String {
    folder().join(name).to_str().unwrap().to_string()
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// LIME with its own connection to its table
struct Lime {
    db: Connection,
    table: String,
    calls: usize,
    codes: usize,
    most_codes: usize,
    rows: usize,
    most_rows: usize,
    seconds: f64,
}

unsafe extern "C" fn read_table(context: *mut c_void, column: i32, codes: *const Utf8, count: usize, answer: *mut Answer) -> i32 {
    let begin = Instant::now();
    let lime = unsafe { &mut *context.cast::<Lime>() };
    let codes = unsafe { std::slice::from_raw_parts(codes, count) };
    let column = if column == 0 { "code" } else { "code3r" };
    let sql = format!(
        "SELECT coalesce(code,''),word,coalesce(score,0) FROM {} WHERE {column}=? AND word<>''
        ORDER BY (score>0 OR basescore>0) AND length(word)=1 DESC,score DESC,basescore DESC,_id",
        lime.table
    );
    let mut statement = lime.db.once(&std::ffi::CString::new(sql).unwrap()).unwrap();
    let mut found = 0;
    for (asked, code) in codes.iter().enumerate() {
        statement.start(&[&wide(code.text("").unwrap())]).unwrap();
        while statement.next().unwrap() {
            let text = |column| String::from_utf16(&statement.text(column).unwrap()).unwrap();
            let (code, word) = (text(0), text(1));
            let row = HostRowView { asked, code: Utf8::view(&code), word: Utf8::view(&word), used: statement.int(2) };
            assert_eq!(unsafe { lime_ld_rows(answer, &row, 1) }, OK);
            found += 1;
        }
    }
    lime.calls += 1;
    lime.codes += count;
    lime.most_codes = lime.most_codes.max(count);
    lime.rows += found;
    lime.most_rows = lime.most_rows.max(found);
    lime.seconds += begin.elapsed().as_secs_f64();
    0
}

/// A copy of the model that a test can change
fn copy() -> (Fixture, String) {
    let folder = Fixture::new();
    let path = folder.path("lime.db");
    std::fs::copy(file("model.db"), &path).unwrap();
    (folder, path)
}

impl Lime {
    fn open(path: &str, table: &str) -> Box<Self> {
        let db = Connection::open(path, false).unwrap();
        Box::new(Self { db, table: table.into(), calls: 0, codes: 0, most_codes: 0, rows: 0, most_rows: 0, seconds: 0.0 })
    }

    fn session(&mut self, database: &str, keyboard: i32, build: bool) -> Handle {
        let longest = |column| {
            let sql = format!("SELECT coalesce(max(length({column})),1) FROM {} WHERE length(word)=1", self.table);
            crate::common::count(&self.db, &sql).unwrap()
        };
        let options = Options {
            database: Utf8::view(database),
            phonetic: (self.table == "phonetic").into(),
            keyboard,
            build: build.into(),
            longest_code: longest("code"),
            longest_code3r: longest("code3r"),
            read: Some(read_table),
            context: (self as *mut Self).cast(),
            quick: std::env::var("LIME_LD_QUICK").is_ok_and(|value| value == "1").into(),
            near: 0,
        };
        open_session(&options).unwrap()
    }
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().map_or(vec![], |list| list.iter().map(|v| v.as_str().unwrap().to_string()).collect())
}
fn numbers(value: &Value) -> Vec<(String, usize)> {
    value.as_object().map_or(vec![], |map| map.iter().map(|(k, v)| (k.clone(), v.as_u64().unwrap() as usize)).collect())
}

/// Compare one list with the results of the step. Return the differences.
fn compare(step: &Value, list: &[One], other: &dyn Fn(&str) -> Vec<One>) -> Vec<String> {
    let place = |word: &str| list.iter().position(|one| one.text == word).map(|i| i + 1);
    let start = |n: usize| list.iter().take(n).map(|one| one.text.as_str()).collect::<Vec<_>>().join(" ");
    let mut bad = Vec::new();
    let first = strings(&step["first"]);
    if !first.iter().map(Some).eq(list.iter().take(first.len()).map(|one| Some(&one.text))) {
        bad.push(format!("first {} | {}", first.join(" "), start(first.len() + 3)));
    }
    for word in strings(&step["contains"]).iter().filter(|word| place(word).is_none()) {
        bad.push(format!("contains {word} | {}", start(6)));
    }
    for word in strings(&step["absent"]).iter().filter(|word| place(word).is_some()) {
        bad.push(format!("absent {word} | place {:?}", place(word)));
    }
    for (word, last) in numbers(&step["within"]) {
        if place(&word).is_none_or(|p| p > last) {
            bad.push(format!("within {word} {last} | place {:?}", place(&word)));
        }
    }
    if let Some(last) = step["character"].as_u64() {
        let found = list.iter().position(|one| one.text.chars().count() == 1).map(|i| i + 1);
        if found.is_none_or(|p| p as u64 > last) {
            bad.push(format!("character {last} | place {found:?}: {}", start(6)));
        }
    }
    for (word, later) in step["after"].as_object().into_iter().flatten() {
        let here = place(word);
        if here.is_none() {
            bad.push(format!("after {word} | {word} is not in the list"));
        }
        for other in strings(later).iter().filter(|other| here.is_some() && place(other).is_some_and(|p| Some(p) < here)) {
            bad.push(format!("after {word} {other} | places {here:?} {:?}", place(other)));
        }
    }
    let texts = |list: &[One]| list.iter().map(|one| one.text.clone()).collect::<Vec<_>>();
    for (field, wanted) in [("same", true), ("differs", false)] {
        if let Some(keys) = step[field].as_str() {
            let second = other(keys);
            if (texts(list) == texts(&second)) != wanted {
                let i = list.iter().zip(&second).position(|(a, b)| a.text != b.text).unwrap_or(list.len().min(second.len()));
                bad.push(format!("{field} {keys} | the lists differ from place {} of {} and {}", i + 1, list.len(), second.len()));
            }
        }
    }
    for (word, keys) in numbers(&step["taken"]) {
        let found = list.iter().find(|one| one.text == word).map(|one| one.keys as usize);
        if found != Some(keys) {
            bad.push(format!("taken {word} {keys} | {found:?}"));
        }
    }
    bad
}

/// The test does the work of a later session: it keeps the text of the picks, and it writes a complete phrase into the
/// learning file at the end of the input. LIME then finds the phrase again.
#[derive(Default)]
struct Field {
    text: String,
    keys: String,
    phrase: String,
    learned: std::collections::BTreeMap<String, i64>,
}

impl Field {
    fn end(&mut self, learning: &str, table: &Connection, name: &str, ld: Handle) {
        if self.keys.is_empty() && self.phrase.chars().count() > 1 {
            let db = open_file(learning);
            sql(&db, &format!("INSERT INTO ngram(context,word,userscore) VALUES('','{}',1)
                ON CONFLICT(context,word) DO UPDATE SET userscore=userscore+1", self.phrase)).unwrap();
            // LIME also counts the use in its own row, and tells it.
            sql(table, &format!("UPDATE {name} SET score=score+1 WHERE word='{}'", self.phrase)).unwrap();
            assert_eq!(unsafe { lime_ld_table_changed(ld.0, 7, 6) }, OK);
            *self.learned.entry(self.phrase.clone()).or_default() += 1;
        }
        self.phrase.clear();
        self.keys.clear();
    }
}

#[test]
#[ignore = "needs the data of scripts/evaluate_lime_ld.py"]
fn cases() {
    let data: Value = serde_json::from_str(&std::fs::read_to_string(file("ldqp_examples.json")).unwrap()).unwrap();
    let (mut good, mut differences, mut inputs) = (0, 0, 0);
    println!("| Case | Step | Input | LIME | lime-core |");
    println!("|---|---|---|---|---|");
    for case in data["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let keyboard = match case["keyboard"].as_str() {
            None => 0,
            Some("eten") => 1,
            Some(_) => {
                println!("| {id} | | | no 連打 for this keyboard | not run |");
                continue;
            }
        };
        let (_folder, database) = copy();
        let temp = Fixture::new();
        let state = &data["data"][case["data"].as_str().unwrap()];
        let table = state["table"].as_str().unwrap();
        let path = temp.path("table.db");
        match state["file"].as_str() {
            Some(name) => {
                let name = name.rsplit('/').next().unwrap().replace(".zip", ".db");
                std::fs::copy(file(&name), &path).unwrap();
            }
            None => {
                let db = Connection::create(&path).unwrap();
                sql(&db, &format!("CREATE TABLE {table}(_id INTEGER PRIMARY KEY, code, code3r, word, score, basescore)")).unwrap();
            }
        }
        let mut lime = Lime::open(&path, table);
        for row in state["rows"].as_array().into_iter().chain(case["rows"].as_array()).flatten() {
            let (code, word) = (row[0].as_str().unwrap(), row[1].as_str().unwrap());
            let bare: String = code.chars().filter(|key| table != "phonetic" || !"3467 ".contains(*key)).collect();
            sql(&lime.db, &format!("DELETE FROM {table} WHERE code='{code}' AND word='{word}'")).unwrap();
            sql(&lime.db, &format!("INSERT INTO {table}(code,code3r,word,score,basescore) VALUES('{code}','{bare}','{word}',{},{})", row[2], row[3])).unwrap();
            // The converter writes a phrase with uses into the learning file. A phrase has one row there.
            if word.chars().count() > 1 && row[2].as_i64() > Some(0) {
                sql(&open_file(&database), &format!("INSERT OR REPLACE INTO ngram(context,word,userscore) VALUES('','{word}',{})", row[2])).unwrap();
            }
        }
        let table_file = Connection::open(&path, false).unwrap();
        let ld = lime.session(&database, keyboard, case["smart"].as_bool().unwrap());
        let mut field = Field::default();
        let mut failed = false;
        let mut report = |step: usize, keys: &str, bad: Vec<String>| {
            for line in bad {
                failed = true;
                let (left, right) = line.split_once(" | ").unwrap();
                println!("| {id} | {step} | `{keys}` | {left} | {right} |");
            }
        };
        for (number, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let number = number + 1;
            if step["each"].is_array() {
                for keys in strings(&step["each"]) {
                    // `each` does not give the incremental search. Compare it with the search for each key.
                    let mut live = Vec::new();
                    for end in 1..=keys.len() {
                        live = ld.search(&keys[..end]).unwrap();
                    }
                    assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
                    assert_eq!(ld.search(&keys).unwrap(), live);
                    inputs += 1;
                    report(number, &keys, compare(step, &live, &|other| ld.search(other).unwrap()));
                }
                field = Field { learned: field.learned, ..Field::default() };
                continue;
            }
            if let Some(keys) = step["keys"].as_str() {
                for key in keys.chars() {
                    field.keys.push(key);
                    ld.search(&field.keys).unwrap();
                }
            } else if let Some(word) = step["pick"].as_str() {
                let list = ld.search(&field.keys).unwrap();
                let Some(one) = list.iter().find(|one| one.text == word) else {
                    report(number, &field.keys, vec![format!("pick {word} | {word} is not in the list")]);
                    break;
                };
                field.keys = field.keys[one.keys as usize..].to_string();
                field.text.push_str(word);
                field.phrase.push_str(word);
            } else if let Some(count) = step["erase"].as_u64() {
                for _ in 0..count {
                    field.keys.pop();
                }
                if field.keys.is_empty() {
                    field.phrase.clear();
                }
            } else {
                field.end(&database, &table_file, table, ld);
                field.text.clear();
            }
            inputs += 1;
            if let Some(text) = step["text"].as_str() {
                let found = format!("{}{}", field.text, field.keys);
                if found != text {
                    report(number, &field.keys, vec![format!("text {text} | {found}")]);
                }
            }
            // After a pick without a rest, LIME shows related words. This is no part of the search.
            if !field.keys.is_empty() {
                let list = ld.search(&field.keys).unwrap();
                report(number, &field.keys, compare(step, &list, &|other| ld.search(other).unwrap()));
            }
            if step["pick"].is_string() && field.keys.is_empty() {
                field.end(&database, &table_file, table, ld);
            }
        }
        ld.close();
        if failed { differences += 1 } else { good += 1 }
    }
    println!("\n{inputs} inputs. {good} cases are equal, and {differences} cases have a difference.");
}

/// The phrases that the model does not have
#[test]
#[ignore = "needs the data of scripts/evaluate_lime_ld.py"]
fn missing() {
    let text = std::fs::read_to_string(file("missing_keys.tsv")).unwrap();
    println!("| Table | Keys | The table has the phrase | Phrases | Place 1 | Places 1 to 5 | Places 1 to 10 | In the list | Not in the list |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for name in ["phoneticcomplete.db", "phonetic.db"] {
        let (_folder, database) = copy();
        let mut lime = Lime::open(&file(name), "phonetic");
        let mut known = std::collections::HashSet::new();
        let mut stmt = lime.db.once(c"SELECT word FROM phonetic WHERE length(word)>1").unwrap();
        while stmt.next().unwrap() {
            known.insert(String::from_utf16(&stmt.text(0).unwrap()).unwrap());
        }
        drop(stmt);
        let ld = lime.session(&database, 0, true);
        for (column, form) in [(1, "no tones"), (2, "all tones")] {
            for has in [true, false] {
                let (mut places, mut examples) = (Vec::new(), Vec::new());
                for line in text.lines() {
                    let parts: Vec<&str> = line.split('\t').collect();
                    if known.contains(parts[0]) != has {
                        continue;
                    }
                    let place = ld.texts(parts[column]).iter().position(|text| text == parts[0]).map_or(usize::MAX, |i| i + 1);
                    if place > 1 && examples.len() < 12 {
                        examples.push(format!("{} {} ({})", parts[0], parts[column], ld.texts(parts[column])[0]));
                    }
                    places.push(place);
                }
                let within = |limit: usize| places.iter().filter(|&&p| p <= limit).count();
                let all = within(usize::MAX - 1);
                println!("| {name} | {form} | {} | {} | {} | {} | {} | {all} | {} |", if has { "yes" } else { "no" },
                    places.len(), within(1), within(5), within(10), places.len() - all);
                if !has {
                    println!("\nNot first: {}\n", examples.join(", "));
                }
            }
        }
        ld.close();
    }
}

/// The private memory of this process in bytes
/// The place of a frequent character with other keys after it, and of a phrase from parts that ends with it.
#[test]
#[ignore = "needs the data of scripts/evaluate_lime_ld.py"]
fn characters() {
    let text = std::fs::read_to_string(file("character_keys.tsv")).unwrap();
    println!("| Table | Group | Inputs | Place 1 | 1 to 4 | 1 to 6 | 1 to 8 | In the list | Average place, 50 at most |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for name in ["phoneticcomplete.db", "phonetic.db"] {
        let (_folder, database) = copy();
        let mut lime = Lime::open(&file(name), "phonetic");
        let ld = lime.session(&database, 0, true);
        // The place of each input, and how often the texts have it
        let mut groups: std::collections::BTreeMap<&str, Vec<(usize, usize)>> = Default::default();
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let place = ld.texts(parts[2]).iter().position(|text| text == parts[1]).map_or(usize::MAX, |i| i + 1);
            groups.entry(parts[0]).or_default().push((place, parts[3].parse().unwrap()));
        }
        for (group, places) in groups {
            let within = |limit: usize| places.iter().filter(|(p, _)| *p <= limit).map(|(_, count)| count).sum::<usize>();
            let all = within(usize::MAX);
            let sum: usize = places.iter().map(|&(place, count)| place.min(50) * count).sum();
            println!("| {name} | {group} | {all} | {} | {} | {} | {} | {} | {:.2} |", within(1), within(4), within(6), within(8),
                within(usize::MAX - 1), sum as f64 / all as f64);
        }
        ld.close();
    }
}

fn process_memory() -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut usize, size: u32) -> i32;
    }
    // PROCESS_MEMORY_COUNTERS_EX: two 32-bit numbers and then nine sizes. The last one is PrivateUsage.
    let mut counters = [0usize; if cfg!(target_pointer_width = "64") { 10 } else { 11 }];
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), counters.as_mut_ptr(), size_of_val(&counters) as u32) };
    // The last size has the place 9 on 64-bit Windows and 10 on 32-bit Windows.
    counters[if cfg!(target_pointer_width = "64") { 9 } else { 10 }]
}

fn middle(values: &mut [f64]) -> String {
    values.sort_by(f64::total_cmp);
    let at = |share: f64| values[((values.len() - 1) as f64 * share) as usize];
    format!("{:.2} / {:.2} / {:.2}", at(0.5), at(0.95), at(1.0))
}

#[test]
#[ignore = "needs the data of scripts/evaluate_lime_ld.py"]
fn time() {
    let text = std::fs::read_to_string(file("sentences.tsv")).unwrap();
    println!("| Table and keys | Keys | Each key, ms: median / 95% / max | The part of the callback | First key, ms | A new search for all keys, ms | Requests, codes, and rows for each key | Most codes and rows in one request | Memory, MB: after the first key / at the end |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for (name, table, column, form) in [
        ("phoneticcomplete.db", "phonetic", 1, "no tones"), ("phoneticcomplete.db", "phonetic", 2, "all tones"),
        ("phonetic.db", "phonetic", 1, "no tones"), ("cj.db", "cj", 3, "codes"),
    ] {
        let (_folder, database) = copy();
        let mut lime = Lime::open(&file(name), table);
        // Read the table one time, so that its memory is not in the numbers of lime-core.
        let _ = lime.db.number(c"SELECT count(*) FROM sqlite_master");
        let before = process_memory();
        let ld = lime.session(&database, 0, true);
        let begin = Instant::now();
        ld.search("a").unwrap();
        let first = begin.elapsed().as_secs_f64() * 1e3;
        let small = process_memory().saturating_sub(before);
        (lime.calls, lime.codes, lime.most_codes, lime.rows, lime.most_rows, lime.seconds) = (0, 0, 0, 0, 0, 0.0);
        let (mut each, mut full) = (Vec::new(), Vec::new());
        let mut most = 0;
        for line in text.lines() {
            let keys = line.split('\t').nth(column).unwrap();
            for end in 1..=keys.len() {
                let begin = Instant::now();
                ld.search(&keys[..end]).unwrap();
                each.push(begin.elapsed().as_secs_f64() * 1e3);
            }
            most = most.max(process_memory().saturating_sub(before));
            assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
            let begin = Instant::now();
            ld.search(keys).unwrap();
            full.push(begin.elapsed().as_secs_f64() * 1e3);
            // LIME learned after this input, so all rows are new for the next one.
            assert_eq!(unsafe { lime_ld_table_changed(ld.0, 7, 6) }, OK);
            assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
        }
        let count = each.len();
        let share = |n: usize| n as f64 / count as f64;
        let total: f64 = each.iter().sum();
        println!("| {name}, {form} | {count} | {} | {:.0}% | {first:.1} | {} | {:.2}, {:.1}, {:.0} | {} and {} | {:.1} / {:.1} |",
            middle(&mut each), 100_000.0 * lime.seconds / total, middle(&mut full), share(lime.calls), share(lime.codes), share(lime.rows),
            lime.most_codes, lime.most_rows, small as f64 / 1048576.0, most as f64 / 1048576.0);
        ld.close();
    }
}

/// The places of phrases for their short code, in the complete list
#[test]
#[ignore = "needs the data of scripts/evaluate_lime_ld.py"]
fn short() {
    let text = std::fs::read_to_string(file("short_keys.tsv")).unwrap();
    const PLACES: [usize; 7] = [1, 3, 5, 10, 20, 50, 100];
    // The database can have many phrases of the user.
    let phrases: i32 = std::env::var("LIME_LD_LEARNED").map_or(0, |text| text.parse().unwrap());
    let mut times = Vec::new();
    println!("| Table | Group | Phrases | {} | In the list |", PLACES.map(|n| format!("1 to {n}")).join(" | "));
    println!("|---|---|---{}|---|", "|---".repeat(PLACES.len()));
    for name in ["phonetic.db", "phoneticcomplete.db"] {
        let (_folder, database) = copy();
        let db = open_file(&database);
        sql(&db, &format!("UPDATE ngram SET userscore=1 WHERE context='' AND word IN (SELECT word FROM ngram WHERE context=''
            AND length(word) BETWEEN 2 AND 4 ORDER BY basescore DESC LIMIT {phrases})")).unwrap();
        drop(db);
        let mut lime = Lime::open(&file(name), "phonetic");
        let _ = lime.db.number(c"SELECT count(*) FROM sqlite_master");
        let memory = process_memory();
        let ld = lime.session(&database, 0, true);
        let (mut each, mut first) = (Vec::new(), 0.0);
        let mut groups: std::collections::BTreeMap<&str, (usize, [usize; 8])> = Default::default();
        let mut last = (String::new(), std::collections::HashMap::new());
        for line in text.lines() {
            let parts: Vec<_> = line.split('\t').collect();
            let [group, word, keys, count] = parts[..] else { panic!("{line}") };
            if last.0 != keys {
                let begin = Instant::now();
                let list = ld.search(keys).unwrap();
                let time = begin.elapsed().as_secs_f64() * 1e3;
                if each.is_empty() { first = time }
                each.push(time);
                last = (keys.to_string(), list.into_iter().enumerate().map(|(place, one)| (one.text, place)).collect());
                assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
            }
            let count: usize = count.parse().unwrap();
            let found = groups.entry(group).or_default();
            found.0 += count;
            if let Some(&place) = last.1.get(word) {
                for (i, _) in PLACES.iter().enumerate().filter(|(_, n)| place < **n) {
                    found.1[i] += count;
                }
                found.1[7] += count;
            }
        }
        let memory = process_memory().saturating_sub(memory) as f64 / 1048576.0;
        times.push(format!("| {name} | {} | {first:.1} | {} | {memory:.1} |", each.len(), middle(&mut each)));
        ld.close();
        for (group, (all, places)) in groups {
            let show = |n: usize| format!("{n} ({:.1}%)", 100.0 * n as f64 / all as f64);
            println!("| {name} | {group} | {all} | {} |", places.map(show).join(" | "));
        }
    }
    println!("\n{phrases} learned phrases\n");
    println!("| Table | Short codes | First search, ms | Each search, ms: median / 95% / max | Memory at the end, MB |\n|---|---|---|---|---|");
    println!("{}", times.join("\n"));
}

/// Print the start of the list for the inputs in LIME_LD_KEYS, with a comma between two inputs.
#[test]
#[ignore = "needs the data of scripts/evaluate_lime_ld.py"]
fn show() {
    let (_folder, database) = copy();
    let mut lime = Lime::open(&file("phoneticcomplete.db"), "phonetic");
    let ld = lime.session(&database, 0, true);
    for keys in std::env::var("LIME_LD_KEYS").unwrap().split(',') {
        let list = ld.search(keys).unwrap();
        let text = |one: &One| format!("{}{}/{}", one.text, one.keys, one.source);
        println!("`{keys}`: {}", list.iter().take(16).map(text).collect::<Vec<_>>().join(" "));
    }
    ld.close();
}
