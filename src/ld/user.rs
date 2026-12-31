//! A simulated user of 連打. The test measures which picks must teach.
use super::*;
use crate::common::run;
use crate::fixture::Fixture;
use std::collections::BTreeMap;

fn wide(text: &str) -> Word {
    text.encode_utf16().collect()
}

/// The code without tones, with the codes and the characters in the order of the table
struct Table(BTreeMap<Word, Vec<(Word, Word)>>);

impl Host for Table {
    fn read(&mut self, _: Column, codes: &[Word]) -> Result<Vec<HostRow>> {
        let rows = |(asked, code): (usize, &Word)| {
            let found = self.0.get(code).into_iter().flatten();
            found.map(move |(code, word)| HostRow { asked, row: Row { code: code.clone(), word: word.clone() }, used: false }).collect::<Vec<_>>()
        };
        Ok(codes.iter().enumerate().flat_map(rows).collect())
    }
}

/// Type each phrase of a text, 注音 without tones, and pick it. LD_CASE has the paths of the model, the table, and the phrases
/// (keys with tones, a tab, and the text), and the method `phonetic` or `other`, with `|` between them. LD_KIND has words: `off` (no learning), `all` (each pick
/// counts, as LIME does), `changed` (only a pick that is not the first result), `lose` (a wrong first result loses one count),
/// `half` (a wrong first result keeps half of its count, and one stays one), `down` (the same, but one becomes zero), and `slip=N` (each Nth pick that is not the first result takes the next one).
/// `old=N`: the first half of the text is the old learning, where each pick counted N times. Only the second half is measured.
/// `accident`: for each list, the user takes the second result one time by accident, and then the first one again. `first` counts
/// the lists where one correction is enough, `typed` the lists where the accident changed the first result.
/// The script `scripts/simulate_ld_users.py` of DIME makes the files.
#[test]
#[ignore = "needs a model and the files of the simulation"]
fn a_user_types_phrases() {
    let case = std::env::var("LD_CASE").unwrap();
    let [model, table, phrases, method] = case.split('|').collect::<Vec<_>>()[..] else { panic!("{case}") };
    let kind = std::env::var("LD_KIND").unwrap_or_default();
    let has = |name: &str| kind.split(' ').any(|word| word == name);
    let number = |name: &str| kind.split(' ').find_map(|w| w.strip_prefix(name)).map_or(0, |n| n.parse::<usize>().unwrap());
    let (slip, old) = (number("slip="), number("old="));
    let phonetic = method == "phonetic";
    let toneless = |code: &str| if phonetic { code.trim_end_matches(['3', '4', '6', '7', ' ']) } else { code }.to_string();
    let mut rows: BTreeMap<Word, Vec<(Word, Word)>> = BTreeMap::new();
    for line in std::fs::read_to_string(table).unwrap().lines() {
        let mut parts = line.split('\t');
        let code = parts.next().unwrap();
        for word in parts.next().unwrap().split(' ') {
            rows.entry(wide(&toneless(code))).or_default().push((wide(code), wide(word)));
        }
    }
    let longest = rows.keys().map(Vec::len).max().unwrap();
    let mut host = Table(rows);
    let folder = Fixture::new();
    let path = folder.database("learning.db");
    std::fs::remove_file(&path).unwrap();
    // The learning is in the file of the model.
    std::fs::copy(model, &path).unwrap();
    let learning = Connection::open(&path, false).unwrap();
    learning.execute(c"CREATE INDEX IF NOT EXISTS used ON ngram(userscore) WHERE userscore>0", &[]).unwrap();
    learning.execute(c"PRAGMA synchronous=OFF", &[]).unwrap();
    let options = Options { phonetic, keyboard: Keyboard::Standard, build: true, quick: false, more_keys_first: true };
    let mut session = Session::open(&path, options, longest).unwrap();
    let add = |word: &[u16], count: i32| {
        let text = String::from_utf16_lossy(word);
        run(&learning, &format!("INSERT INTO ngram(context,word,userscore) VALUES('','{text}',max({count},0)) ON CONFLICT(context,word)
            DO UPDATE SET userscore=max(userscore+({count}),0)")).unwrap();
    };
    let [mut typed, mut first, mut five, mut built, mut again, mut corrections, mut accidents, mut back] = [0; 8];
    // The phrases that were not first one time, and the wrong picks
    let (mut known, mut wrongly) = (HashSet::new(), HashSet::new());
    let text = std::fs::read_to_string(phrases).unwrap();
    let half = if old > 0 { text.lines().count() / 2 } else { 0 };
    for (line, row) in text.lines().enumerate() {
        let (codes, word) = row.split_once('\t').unwrap();
        let word = wide(word);
        if line < half {
            add(&word, old as i32);
            continue;
        }
        let keys: String = codes.split(' ').map(toneless).collect();
        let list = session.search(&mut host, 1, longest, Stop::default(), &keys).unwrap();
        let list: Vec<Word> = list.into_iter().filter(|one| one.keys == keys.len()).map(|one| one.text).collect();
        if has("accident") {
            if list.len() < 2 || !known.insert(keys.encode_utf16().collect()) || list[..2].iter().any(|text| text.len() < 2) {
                continue;
            }
            let mut again = || {
                let list = session.search(&mut host, 1, longest, Stop::default(), &keys).unwrap();
                list.into_iter().find(|one| one.keys == keys.len()).map(|one| one.text)
            };
            add(&list[1], 1);
            if again().as_ref() != Some(&list[0]) {
                typed += 1;
                add(&list[0], 1);
                if has("down") {
                    add(&list[1], -1);
                }
                first += usize::from(again().as_ref() == Some(&list[0]));
            }
            run(&learning, "DELETE FROM ngram WHERE basescore IS NULL AND userscore>0").unwrap();
            run(&learning, "UPDATE ngram SET userscore=0 WHERE userscore>0").unwrap();
            continue;
        }
        let place = list.iter().position(|text| *text == word);
        typed += 1;
        first += usize::from(place == Some(0));
        five += usize::from(place.is_some_and(|place| place < 5));
        built += usize::from(place.is_none());
        if place != Some(0) {
            again += usize::from(!known.insert(word.clone()));
            back += usize::from(list.first().is_some_and(|text| wrongly.contains(text)));
            corrections += 1;
        }
        if has("off") {
            continue;
        }
        let mut picked = word;
        if place != Some(0) && slip > 0 && corrections % slip == 0
            && let Some(other) = place.and_then(|place| list.get(place + 1))
        {
            picked = other.clone();
            accidents += 1;
            wrongly.insert(picked.clone());
        }
        let count = char::decode_utf16(picked.iter().copied()).count();
        if (has("all") || place != Some(0)) && (2..=4).contains(&count) {
            add(&picked, 1);
        }
        if has("lose") && let Some(wrong) = list.first().filter(|text| **text != picked) {
            add(wrong, -1);
        }
        if has("down") && let Some(wrong) = list.first().filter(|text| **text != picked) {
            run(&learning, &format!("UPDATE ngram SET userscore=userscore/2 WHERE context='' AND word='{}'", String::from_utf16_lossy(wrong))).unwrap();
        }
        if has("half") && let Some(wrong) = list.first().filter(|text| **text != picked) {
            run(&learning, &format!("UPDATE ngram SET userscore=userscore-userscore/2 WHERE context='' AND word='{}'", String::from_utf16_lossy(wrong))).unwrap();
        }
    }
    println!("user typed={typed} first={first} five={five} built={built} again={again} accidents={accidents} back={back}");
}

/// A rare phrase of the model is first. The user picks a phrase that the model does not have, one time by accident. Then one
/// correction is enough in each input method, also after a large old count.
#[test]
#[cfg(feature = "backup")]
fn one_accident_needs_one_correction() {
    use crate::uses::{Switches, count, reject};
    for (phonetic, codes) in [(true, ["su3", "cl3"]), (false, ["ab", "cd"]), (false, ["1a", "2b"])] {
        for old in [0, 1, 300] {
            let folder = Fixture::new();
            let path = folder.database("learning.db");
            let mut db = Connection::open(&path, false).unwrap();
            run(&db, &format!("INSERT INTO ngram(context,word,basescore,userscore) VALUES('','甲乙',-7,{old}),('','甲',-3,0),('','乙',-3,0),
                ('','丙',-3.5,0),('','丁',-3.5,0)")).unwrap();
            let toneless = |code: &str| wide(if phonetic { code.trim_end_matches('3') } else { code });
            let row = |code: &str, words: [&str; 2]| (toneless(code), words.map(|word| (wide(code), wide(word))).to_vec());
            let mut host = Table([row(codes[0], ["甲", "丙"]), row(codes[1], ["乙", "丁"])].into_iter().collect());
            let options = Options { phonetic, keyboard: Keyboard::Standard, build: true, quick: false, more_keys_first: true };
            let mut session = Session::open(&path, options, 3).unwrap();
            let keys = String::from_utf16(&codes.map(toneless).concat()).unwrap();
            let mut first = || {
                let list = session.search(&mut host, 1, 3, Stop::default(), &keys).unwrap();
                list.into_iter().find(|one| one.keys == keys.len()).map(|one| String::from_utf16(&one.text).unwrap()).unwrap()
            };
            assert_eq!(first(), "甲乙", "{codes:?} {old}");
            // The user picked it in two parts.
            count(&mut db, &[], &wide("丙丁"), false, Switches::ON).unwrap();
            if old == 0 {
                assert_eq!(first(), "丙丁", "{codes:?}");
            }
            if first() != "甲乙" {
                count(&mut db, &[], &wide("甲乙"), true, Switches::ON).unwrap();
                reject(&mut db, &wide("丙丁")).unwrap();
            }
            assert_eq!(first(), "甲乙", "{codes:?} {old}");
        }
    }
}
