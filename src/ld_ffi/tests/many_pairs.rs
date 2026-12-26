//! The time of each function with many pairs of the user in a copy of the common `lime.db`. docs/ONE_LEARNING_RULE.md, section 12,
//! has the results.
//!
//! On this PC: set LIME_PAIRS_SEED to a common `lime.db`, and run the ignored test `how_fast_are_many_pairs` with all features.
//!
//! On a phone, a test build of LIME can do a short measurement:
//! 1. Copy `lime.db` to a test file. Never use the live file, because the statements add wrong pairs.
//! 2. Measure the calls of step 4 with this file.
//! 3. Add about 96,000 pairs with these statements. With `%2` in place of `%10`, there are about five times as many.
//!    ```sql
//!    CREATE TEMP TABLE w AS SELECT word FROM ngram WHERE context='' AND basescore IS NOT NULL
//!      AND length(word)<=4 AND word>='一' ORDER BY basescore DESC LIMIT 1000;
//!    INSERT OR IGNORE INTO ngram(context,word,userscore)
//!      SELECT a.word,b.word,1 FROM w AS a,w AS b WHERE (a.rowid+b.rowid)%10=0;
//!    ```
//! 4. Measure each call 50 times, and write down the median and the largest time: `lime_ld_search` for the keys `su3cl3`, key by
//!    key; `lime_next_words` after 的 and after 今天; `lime_learn_batch`, `lime_learn_pair` and `lime_learn_apply` for one pair. On
//!    iOS, also measure `lime_learn_transfer` and `lime_learn_take` one time until `more` is 0, and the longest single call.
//! 5. Compare the two results. The number of pairs is no problem if a search is less than 5 ms slower and if no key waits for
//!    `lime_learn_apply`.
//! 6. Delete the test file.
use super::*;
use crate::common::count;
use crate::learn_ffi::tests::{learn_pair, take_copy, transfer};
use crate::model::Model;
use crate::next_ffi::tests::next_words;
use crate::selection::{Graph, Unit};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

fn ms(work: impl FnOnce()) -> f64 {
    let begin = Instant::now();
    work();
    begin.elapsed().as_secs_f64() * 1e3
}

/// The median, the value that 95% do not exceed, and the largest one
fn three(mut times: Vec<f64>) -> String {
    times.sort_by(f64::total_cmp);
    format!("{:.2} / {:.2} / {:.2}", times[times.len() / 2], times[times.len() * 95 / 100], times[times.len() - 1])
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

struct Random(u64);

impl Random {
    /// A number below 1
    fn part(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }
    /// A place in the list. As in a text, the first words are the most frequent ones (the law of Zipf).
    fn word(&mut self, count: usize) -> usize {
        ((count as f64).powf(self.part()) as usize - 1).min(count - 1)
    }
}

/// LIME_PAIRS_SEED is the common database. LIME_PAIRS has the numbers of pairs, for example `0,20000,100000,500000`.
#[test]
#[ignore = "needs the common database"]
fn how_fast_are_many_pairs() {
    let seed = std::env::var("LIME_PAIRS_SEED").expect("LIME_PAIRS_SEED");
    let sizes = std::env::var("LIME_PAIRS").unwrap_or("0,20000,100000,500000".into());
    for size in sizes.split(',').map(|size| size.parse::<usize>().unwrap()) {
        let folder = Fixture::new();
        let [app, keyboard] = ["app.db", "keyboard.db"].map(|name| folder.path(name));
        for path in [&app, &keyboard] {
            std::fs::copy(&seed, path).unwrap();
        }
        let mut db = open_file(&keyboard);
        let words: Vec<String> = {
            let mut stmt = db.once(c"SELECT word FROM ngram WHERE context='' AND basescore IS NOT NULL AND length(word)<=4 AND word>='\u{4e00}'
                AND word<'\u{a000}' ORDER BY basescore DESC,word LIMIT 60000").unwrap();
            let mut words = Vec::new();
            while stmt.next().unwrap() {
                words.push(String::from_utf16(&stmt.text(0).unwrap()).unwrap());
            }
            words
        };
        let mut random = Random(88_172_645_463_325_252);
        let before = std::fs::metadata(&keyboard).unwrap().len();
        let mut after: HashMap<usize, usize> = HashMap::new();
        db.write(|db| {
            let mut stmt = db.once(c"INSERT INTO ngram(context,word,userscore) VALUES(?,?,1) ON CONFLICT DO NOTHING")?;
            let mut seen = HashSet::new();
            while seen.len() < size {
                let pair = (random.word(words.len()), random.word(words.len()));
                if seen.insert(pair) {
                    stmt.again(&[&wide(&words[pair.0]), &wide(&words[pair.1])])?;
                    *after.entry(pair.0).or_default() += 1;
                }
            }
            Ok(())
        })
        .unwrap();
        let pairs = count(&db, "SELECT count(*) FROM ngram WHERE userscore=1 AND basescore IS NULL").unwrap();
        // The first word with the most pairs
        let most = after.iter().max_by_key(|(_, count)| **count).map_or(0, |(word, _)| *word);
        // Real keys and characters for phrases of the model
        let codes: HashMap<String, String> = {
            let mut stmt = db.once(c"SELECT word,code FROM phonetic WHERE length(word)=1 ORDER BY _id DESC").unwrap();
            let mut codes = HashMap::new();
            while stmt.next().unwrap() {
                codes.insert(String::from_utf16_lossy(&stmt.text(0).unwrap()), String::from_utf16_lossy(&stmt.text(1).unwrap()));
            }
            codes
        };
        drop(db);
        let size_of_file = std::fs::metadata(&keyboard).unwrap().len();
        println!("\n== {size} pairs; {pairs} are not in the model; most after one word: {} ({})", after.get(&most).unwrap_or(&0), words[most]);
        println!("file: {:.1} MB, {:.1} MB more", size_of_file as f64 / 1e6, (size_of_file - before) as f64 / 1e6);

        // Sentences of frequent words
        let sentences: Vec<Vec<String>> = (0..40)
            .map(|_| {
                let mut chars = Vec::new();
                while chars.len() < 12 {
                    chars.extend(words[random.word(words.len())].chars().map(String::from).filter(|ch| codes.contains_key(ch)));
                }
                chars
            })
            .collect();

        // The next words. The first result has the time to open the file.
        println!("next word, with open: {}", three((0..100).map(|i| ms(|| { next_words(&keyboard, &words[i * 7]); })).collect()));
        println!("next word after the word with the most pairs, with open: {:.2}", ms(|| { next_words(&keyboard, &words[most]); }));

        // 連打, one search for each key
        let options = TableOptions { database: Utf8::view(&keyboard), table: Utf8::view("phonetic"), keyboard: 0, build: 1, quick: 0, sort: 1, near: 1 };
        let mut ld = std::ptr::dangling_mut();
        assert_eq!(unsafe { lime_ld_open_table(&options, &mut ld) }, OK);
        let ld = Handle(ld);
        let mut first = 0.0;
        let mut times = Vec::new();
        for sentence in &sentences {
            let keys: String = sentence[..4].iter().map(|ch| codes[ch].as_str()).collect();
            for end in 1..=keys.len() {
                let time = ms(|| { ld.search(&keys[..end]).unwrap(); });
                if first == 0.0 { first = time } else { times.push(time) }
            }
            assert_eq!(unsafe { lime_ld_end_input(ld.0) }, OK);
        }
        ld.close();
        println!("continuous input, each key: {}; the first one: {first:.2}", three(times));

        // 智慧選字, one graph for each new character
        let mut model = Model::open(&keyboard, "", false, false).unwrap();
        let mut stmt = model.db.once(c"SELECT word FROM phonetic WHERE code=? AND length(word)=1 ORDER BY _id").unwrap();
        let choices: HashMap<&String, Vec<Vec<u16>>> = sentences.iter().flatten().map(|ch| {
            stmt.start(&[&wide(&codes[ch])]).unwrap();
            let mut found = Vec::new();
            while stmt.next().unwrap() {
                found.push(stmt.text(0).unwrap());
            }
            (ch, found)
        }).collect();
        drop(stmt);
        let mut times = Vec::new();
        for sentence in &sentences {
            let units: Vec<Unit> = sentence.iter().map(|ch| Unit { words: choices[ch].iter().map(Vec::as_slice).collect(), value: &choices[ch][0], ..Default::default() }).collect();
            let mut graph = Graph::default();
            graph.sentence = true;
            for end in 1..=units.len() {
                times.push(ms(|| {
                    model.begin().unwrap();
                    graph.build(&mut model, &[], &units[..end], true).unwrap();
                    model.end().unwrap();
                }));
            }
        }
        drop(model);
        println!("selection in the graph, each character: {}", three(times));

        // One use, as after each committed word. The keyboard also keeps it for the app.
        let mut use_one = |known: bool| {
            let (a, b) = (random.word(words.len()), if known { 0 } else { random.word(words.len()) });
            ms(|| learn_pair(&keyboard, &words[a], &words[b], true))
        };
        println!("save one use: {}", three((0..200).map(|i| use_one(i % 2 == 0)).collect()));

        println!("transfer of all to a new app: {:.0}", ms(|| transfer(&keyboard, &app)));
        learn_pair(&keyboard, &words[5], &words[9], true);
        println!("transfer of one use: {:.1}", ms(|| transfer(&keyboard, &app)));
        let copy = folder.path("copy.db");
        println!("a copy of the app: {:.0}", ms(|| crate::common::run(&open_file(&app), &format!("VACUUM INTO '{copy}'")).unwrap()));
        println!("copy and take, nothing new: {:.0}", ms(|| take_copy(&folder, &app, &keyboard)));
        let mut parts = Vec::new();
        let mut more = true;
        // Each call is one part, so the keyboard can stop between two calls.
        crate::common::run(&open_file(&app), "UPDATE ngram SET userscore=userscore+1 WHERE userscore=1 AND basescore IS NULL").unwrap();
        std::fs::remove_file(&copy).unwrap();
        crate::common::run(&open_file(&app), &format!("VACUUM INTO '{copy}'")).unwrap();
        while more {
            parts.push(ms(|| more = crate::learn::take(&copy, &keyboard).unwrap()));
        }
        println!("take, all pairs changed: {:.0} in {} parts; each part {}", parts.iter().sum::<f64>(), parts.len(), three(parts.clone()));
        println!("list of the pairs: {:.0}", ms(|| { crate::pairs::list(&mut open_file(&app)).unwrap(); }));
        println!("empty the list: {:.0}", ms(|| crate::learn::clear_pairs(&app, crate::learn::Side::App, -1).unwrap()));
    }
}
