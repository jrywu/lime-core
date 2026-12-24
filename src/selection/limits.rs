//! The start and the end of a sentence, see `Limits`.
use super::*;

const COMMA: &str = "，";

/// Two readings with the choices 甲乙 and 丙丁. Without the start and the end, 甲丙 is the best text.
fn model(limits: &[(&str, &str, f64)]) -> Words {
    let mut words = Words::new(&[("甲", -3.0), ("乙", -3.3), ("丙", -3.0), ("丁", -3.3)]);
    words.0.extend(limits.iter().map(|&(context, word, base)| ((wide(context), wide(word)), base)));
    words
}
const RATES: [(&str, &str, f64); 2] = [("$$", "$", -1.0), ("$$", "^", -1.0)];

/// The best text of 注音 units. A comma is a mark, and the other units have the characters as choices.
fn best(db: &mut Words, before: &str, units: &[&str]) -> String {
    let words: Vec<Vec<Word>> = units.iter().map(|u| u.chars().map(|c| wide(&c.to_string())).collect()).collect();
    let units: Vec<_> = words
        .iter()
        .zip(units)
        .map(|(w, text)| Unit {
            words: w.iter().map(Vec::as_slice).collect(),
            value: &w[0],
            punctuation: *text == COMMA,
            ..Default::default()
        })
        .collect();
    // One unit for each key, as in the use.
    let mut graph = Graph { sentence: true, ..Graph::default() };
    for end in 1..=units.len() {
        graph.build(db, &wide(before), &units[..end], true).unwrap();
    }
    text(&graph, &words)
}

fn text(graph: &Graph, words: &[Vec<Word>]) -> String {
    let mut found = graph.choices();
    found.sort_by_key(|c| c.position);
    found.iter().map(|c| String::from_utf16(&words[c.position][c.selected as usize]).unwrap()).collect()
}

#[test]
fn a_model_without_the_rates_keeps_the_old_rules() {
    let rows = [("^^", "乙", -1.0), ("$$", "丁", -0.1)];
    assert_eq!(best(&mut model(&rows), "", &["甲乙", "丙丁", COMMA]), "甲丙，");
    // Without evidence, the first character of the table stays.
    assert_eq!(best(&mut model(&rows), "", &["乙甲"]), "乙");
}

#[test]
fn a_word_that_starts_sentences_is_first() {
    let mut db = model(&[&RATES[..], &[("^^", "乙", -1.0)]].concat());
    assert_eq!(best(&mut db, "", &["甲乙", "丙丁"]), "乙丙");
    assert_eq!(best(&mut db, "", &["丙丁", COMMA, "甲乙"]), "丙，乙");
    // Text is before the units, so they do not start a sentence.
    assert_eq!(best(&mut db, "戊", &["甲乙", "丙丁"]), "甲丙");
}

#[test]
fn a_word_ends_a_sentence_only_before_a_mark() {
    let mut db = model(&[&RATES[..], &[("$$", "丁", -0.1)]].concat());
    assert_eq!(best(&mut db, "", &["甲乙", "丙丁"]), "甲丙");
    assert_eq!(best(&mut db, "", &["甲乙", "丙丁", COMMA]), "甲丁，");
    assert_eq!(best(&mut db, "", &["甲乙", "丙丁", COMMA, "丙丁"]), "甲丁，丙");
}

#[test]
fn the_best_score_is_first_without_evidence() {
    assert_eq!(best(&mut model(&RATES), "", &["乙甲"]), "甲");
}

/// The steps of DIME for each key of 注音. DIME adds a mark without a calculation, and then it makes a new graph that skips the
/// text up to the mark (`revise`). A selection or a deletion makes one graph of all units (`reconsider`).
#[test]
fn a_new_calculation_keeps_the_text_after_a_mark() {
    let rows = [&RATES[..], &[("^^", "乙", -1.0), ("甲", "丁", -0.4)]].concat();
    let mut db = model(&rows);
    let mut seed = 7u32;
    for _ in 0..200 {
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let units: Vec<&str> = (0..2 + next(9)).map(|_| ["甲乙", "丙丁", COMMA][next(3) as usize]).collect();
        let whole = best(&mut db, "", &units);
        let mut typed: Vec<char> = Vec::new();
        let words: Vec<Vec<Word>> = units.iter().map(|u| u.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let list: Vec<_> = words
            .iter()
            .zip(&units)
            .map(|(w, u)| Unit { words: w.iter().map(Vec::as_slice).collect(), value: &w[0], punctuation: *u == COMMA, ..Default::default() })
            .collect();
        for end in 1..=units.len() {
            if units[end - 1] == COMMA {
                typed.push('，');
                continue;
            }
            let start = units[..end].iter().rposition(|u| *u == COMMA).map_or(0, |i| i + 1);
            let mut graph = Graph { sentence: true, skipped: start, ..Graph::default() };
            graph.build(&mut db, &[], &list[..end], true).unwrap();
            typed.truncate(start);
            typed.extend(text(&graph, &words).chars());
        }
        assert_eq!(typed.iter().collect::<String>(), whole, "{units:?}");
    }
}

/// The end of a sentence has an effect only in a graph that gets the mark. So DIME must not skip the text before a mark.
#[test]
fn only_a_graph_with_the_mark_knows_the_end() {
    let mut db = model(&[&RATES[..], &[("$$", "丁", -0.1)]].concat());
    assert_eq!(best(&mut db, "", &["甲乙", "丙丁"]), "甲丙");
    // DIME shows the first text also after the mark, until a graph gets all units.
    assert_eq!(best(&mut db, "", &["甲乙", "丙丁", COMMA, "甲乙"]), "甲丁，甲");
}

#[test]
fn an_unknown_text_before_the_units_starts_no_sentence() {
    let mut db = model(&[&RATES[..], &[("^^", "乙", -1.0)]].concat());
    let words = [["甲", "乙"].map(wide), [COMMA, "A"].map(wide)];
    let choice = Unit { words: words[0].iter().map(Vec::as_slice).collect(), value: &words[0][0], ..Default::default() };
    let mark = |i: usize| Unit { words: vec![&words[1][i]], value: &words[1][i], punctuation: i == 0, ..Default::default() };
    let mut last = |sentence, before: &str, units: &[Unit]| {
        let mut graph = Graph { sentence, ..Graph::default() };
        graph.build(&mut db, &wide(before), units, true).unwrap();
        graph.choices().iter().max_by_key(|c| c.position).unwrap().selected
    };
    assert_eq!(last(true, "", std::slice::from_ref(&choice)), 1);
    assert_eq!(last(false, "", std::slice::from_ref(&choice)), 0);
    assert_eq!(last(true, "戊", std::slice::from_ref(&choice)), 0);
    // A mark in the units starts a sentence also if the text before them is unknown. A letter does not.
    let again = || Unit { words: choice.words.clone(), value: choice.value, ..Default::default() };
    assert_eq!(last(false, "", &[mark(0), again()]), 1);
    assert_eq!(last(false, "", &[again(), mark(1), again()]), 0);
}

pub(super) type Table<'a> = HashMap<&'a str, (Word, Vec<Word>, Vec<f64>)>;

pub(super) fn read_table(text: &str, two_key: bool) -> Table<'_> {
    let row = |line| {
        let mut parts = str::split(line, '\t');
        let key = parts.next().unwrap();
        let words = parts.next().unwrap().split(' ').map(wide).collect();
        let scores = parts.next().unwrap_or("").split_whitespace().map(|x| x.parse().unwrap()).collect();
        (key, (wide(&if two_key { format!("#e/{key}") } else { key.into() }), words, scores))
    };
    text.lines().map(row).collect()
}

/// Convert the keys of a file, and write one line for each line. `scripts/check_next_model_core.py` of DIME makes the files
/// and compares the result. LIMITS_CASE has the paths of the model, the table, the keys and the output, and the method
/// `phonetic`, `two-key` or `other`, with `|` between them. A comma follows each line, as in the comparison. The key `，` is
/// a mark in a line. The method `phonetic-dime` uses the steps of DIME: a mark has no calculation, and the next graph skips
/// the text up to the mark. With `-unknown` at the end of the method, the caller does not know if a sentence starts at the
/// first key, as DIME before it gives this value.
#[test]
#[ignore = "needs a model and the files of the comparison"]
fn convert_a_file() {
    let case = std::env::var("LIMITS_CASE").unwrap();
    let [file, table, keys, output, method] = case.split('|').collect::<Vec<_>>()[..] else { panic!("{case}") };
    let table = std::fs::read_to_string(table).unwrap();
    let (method, sentence) = method.strip_suffix("-unknown").map_or((method, true), |method| (method, false));
    let table = read_table(&table, method == "two-key");
    let mark = wide(COMMA);
    let mut model = Model::open(file, "", true, false).unwrap();
    let mut times = Vec::new();
    let mut lines = String::new();
    for line in std::fs::read_to_string(keys).unwrap().lines() {
        let mut units: Vec<_> = line
            .split(' ')
            .map(|key| {
                if key == COMMA {
                    return Unit { words: vec![&mark], value: &mark, punctuation: true, two_key: method == "two-key", ..Default::default() };
                }
                let (key, words, scores) = &table[key];
                let words: Vec<_> = words.iter().map(Vec::as_slice).collect();
                Unit { value: words[0], words, scores, key, two_key: method == "two-key", ..Default::default() }
            })
            .collect();
        let steps = method == "phonetic-dime";
        if method != "other" {
            units.push(Unit { words: vec![&mark], value: &mark, punctuation: true, two_key: method == "two-key", ..Default::default() });
        }
        let mut graph = Graph { sentence, ..Graph::default() };
        for end in 1..=units.len() {
            if steps && units[end - 1].punctuation {
                graph = Graph { sentence, skipped: end, ..Graph::default() };
                continue;
            }
            let start = std::time::Instant::now();
            model.begin().unwrap();
            graph.build(&mut model, &[], &units[..end], method.starts_with("phonetic")).unwrap();
            let found = graph.choices();
            model.end().unwrap();
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            for choice in found {
                let unit = &mut units[choice.position];
                (unit.selected, unit.value) = (choice.selected, unit.words[choice.selected as usize]);
            }
        }
        lines.extend(units.iter().filter(|u| u.value != mark).map(|u| String::from_utf16(u.value).unwrap()));
        lines.push('\n');
    }
    std::fs::write(output, lines).unwrap();
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() - 1) as f64 * share) as usize];
    println!("time keys {} mean {:.3} median {:.3} p95 {:.3} p99 {:.3} max {:.3} ms", times.len(),
        times.iter().sum::<f64>() / times.len() as f64, at(0.5), at(0.95), at(0.99), at(1.0));
}

/// How often one correction of the user is enough. The user selects the first wrong word of a 注音 line and sends the text.
/// Then the same keys must give the selected characters. LEARN_CASE has the paths of a copy of the model, the table, the keys,
/// and the correct lines, with `|` between them. LEARN_TIMES is the number of corrections, 1 without it.
#[test]
#[ignore = "needs a model and the files of the comparison"]
fn one_correction_is_enough() {
    let case = std::env::var("LEARN_CASE").unwrap();
    let [file, table, keys, truth] = case.split('|').collect::<Vec<_>>()[..] else { panic!("{case}") };
    let table = std::fs::read_to_string(table).unwrap();
    let table = read_table(&table, false);
    let times = std::env::var("LEARN_TIMES").map_or(1, |n| n.parse().unwrap());
    let mark = wide(COMMA);
    let mut model = Model::open(file, "", false, false).unwrap();
    let mut counts: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    let (keys, truth) = (std::fs::read_to_string(keys).unwrap(), std::fs::read_to_string(truth).unwrap());
    for (keys, truth) in keys.lines().zip(truth.lines()) {
        let truth: Vec<Word> = truth.chars().map(|c| wide(&c.to_string())).collect();
        let mut units: Vec<_> = keys
            .split(' ')
            .map(|key| {
                let (key, words, scores) = &table[key];
                let words: Vec<_> = words.iter().map(Vec::as_slice).collect();
                Unit { value: words[0], words, scores, key, ..Default::default() }
            })
            .collect();
        units.push(Unit { words: vec![&mark], value: &mark, punctuation: true, ..Default::default() });
        let mut convert = |model: &mut Model| {
            let mut graph = Graph { sentence: true, ..Graph::default() };
            graph.build(model, &[], &units, true).unwrap();
            for choice in graph.choices() {
                let unit = &mut units[choice.position];
                (unit.selected, unit.value) = (choice.selected, unit.words[choice.selected as usize]);
            }
            let wrong: Vec<_> = (0..truth.len()).filter(|&i| units[i].value != truth[i]).collect();
            (graph, wrong)
        };
        let (graph, wrong) = convert(&mut model);
        let Some(&start) = wrong.first() else { continue };
        let end = (start..truth.len()).find(|i| !wrong.contains(i)).unwrap_or(truth.len());
        for (i, unit) in units[start..end].iter_mut().enumerate() {
            unit.selected = unit.words.iter().position(|w| *w == truth[start + i]).unwrap() as u32;
            (unit.value, unit.locked, unit.span) = (unit.words[unit.selected as usize], true, if i == 0 { end - start } else { 0 });
        }
        let words = corrections(&units, true);
        let pairs = context_choices(&units, true, Some(&graph));
        let rows: Vec<_> = words.iter().map(|w| (&[][..], &w[..])).chain(pairs.iter().map(|(c, w)| (&c[..], &w[..]))).collect();
        for _ in 0..times {
            model.learn(&rows, words.len(), crate::model::ANY_GENERATION).unwrap();
        }
        for unit in &mut units {
            (unit.locked, unit.span) = (false, 0);
        }
        let convert = |model: &mut Model| {
            let mut graph = Graph { sentence: true, ..Graph::default() };
            graph.build(model, &[], &units, true).unwrap();
            let mut found = graph.choices();
            found.sort_by_key(|c| c.position);
            found.iter().take(truth.len()).map(|c| units[c.position].words[c.selected as usize].to_vec()).collect::<Vec<_>>()
        };
        let place = if start == 0 { "start" } else if end == truth.len() { "end" } else { "middle" };
        let count = counts.entry(place).or_default();
        count[0] += 1;
        let text = convert(&mut model);
        if text[start..end] == truth[start..end] {
            count[1] += 1;
        } else {
            let show = |words: &[Word]| String::from_utf16(&words.concat()).unwrap();
            println!("not enough: {} after the correction of {}: {}", show(&truth), show(&truth[start..end]), show(&text));
        }
        for (context, word) in rows {
            model.db.query(c"UPDATE ngram SET userscore=0 WHERE context=? AND word=?", &[context, word]).unwrap().finish().unwrap();
        }
        model.db.execute(c"DELETE FROM ngram WHERE basescore IS NULL", &[]).unwrap();
        // A new connection has no entries of the last line in its cache.
        model = Model::open(file, "", false, false).unwrap();
    }
    println!("learned: wrong lines, enough {counts:?}");
}
