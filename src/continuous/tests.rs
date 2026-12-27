use super::*;
use crate::codes::{Column, Dual, Phonetic, Plain, Row, Table};
use crate::entry::{Entry, Rows};
use crate::keys::Keyboard;
use std::collections::BTreeMap;

#[path = "oracle.rs"]
mod oracle;

pub(crate) fn wide(text: &str) -> Word {
    text.encode_utf16().collect()
}
fn plain(text: impl AsRef<[u16]>) -> String {
    String::from_utf16(text.as_ref()).unwrap()
}

/// A model in memory. The first text is the context.
#[derive(Clone, Default)]
pub(crate) struct Words(pub BTreeMap<(Word, Word), Entry>);

impl Words {
    fn new(rows: &[(&str, &str, f64)]) -> Self {
        let entry = |base| Entry { base, uses: 0, order: 0 };
        Self(rows.iter().map(|&(context, word, base)| ((wide(context), wide(word)), entry(base))).collect())
    }
}
impl Dictionary for Words {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        Ok(self.0.get(&(vec![], word.to_vec())).copied().unwrap_or_default())
    }
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        let found = self.0.iter().filter(|((c, w), _)| c == context && w.len() > head.len() && w.starts_with(head));
        Ok(found.map(|((_, w), &entry)| (w.clone(), entry)).collect())
    }
}

/// A table in memory, in the order of the table.
pub(crate) struct Fixed(pub Vec<(Word, Word)>);

impl Fixed {
    pub(crate) fn new(rows: &[(&str, &str)]) -> Self {
        Self(rows.iter().map(|&(code, word)| (wide(code), wide(word))).collect())
    }
}
fn bare(code: &[u16]) -> Word {
    code.iter().copied().filter(|key| !wide("3467 ").contains(key)).collect()
}
impl Table for Fixed {
    fn longest(&self, _: Column) -> usize {
        self.0.iter().filter(|(_, word)| count(word) == 1).map(|(code, _)| code.len()).max().unwrap_or(0)
    }
    fn rows(&mut self, column: Column, code: &[u16]) -> Result<Vec<Row>> {
        let same = |row: &&(Word, Word)| if column == Column::Code { row.0 == code } else { bare(&row.0) == code };
        Ok(self.0.iter().filter(same).map(|(code, word)| Row { code: code.clone(), word: word.clone() }).collect())
    }
    fn begun(&mut self, code: &[u16]) -> Result<Rc<Vec<Row>>> {
        let longer = self.0.iter().filter(|(one, word)| one.len() > code.len() && one.starts_with(code) && count(word) == 1);
        Ok(Rc::new(longer.map(|(code, word)| Row { code: code.clone(), word: word.clone() }).collect()))
    }
}

fn phonetic() -> Phonetic<Fixed> {
    Phonetic(Fixed::new(&[
        ("s", "ㄋ"), ("su3", "你"), ("su6", "呢"), ("su3", "妳"), ("su6", "尼"), ("su3", "擬"), ("su4", "泥"),
        ("cl3", "好"), ("cl4", "號"), ("56", "直"), ("56", "職"), ("56", "植"), ("5", "之"), ("5j4", "住"),
        ("j4", "物"), ("j4", "務"), ("j6", "無"), ("a8", "媽"), ("a83", "馬"), ("a87", "嗎"), ("wu0", "天"),
        ("wu06", "田"), ("vu0", "先"), ("vu", "西"), ("0", "安"), ("fu4", "氣"),
        ("5j", "植物"), ("5j", "職務"), ("5j", "殖吾"), ("sucl", "妳好"), ("sucl", "泥好"), ("sc", "你號"),
    ]))
}
fn model() -> Words {
    Words::new(&[
        ("", "你", -2.2), ("", "呢", -3.0), ("", "妳", -3.1), ("", "擬", -4.6), ("", "好", -2.5), ("", "號", -3.5),
        ("", "天", -3.0), ("", "氣", -3.2), ("", "天氣", -4.0), ("", "媽", -3.5), ("", "馬", -3.4), ("", "嗎", -3.0),
        ("", "媽媽", -4.2), ("", "植物", -3.8), ("", "職務", -4.5), ("", "先", -3.1), ("", "西", -3.3), ("", "安", -3.4),
        ("", "西安", -5.2), ("你", "好", -2.3), ("", "你好", -5.7),
    ])
}

pub(crate) fn search(db: &mut impl Dictionary, codes: &mut impl Codes, keys: &str) -> Search {
    let mut search = Search::new(0.75);
    search.update(db, codes, &[], &wide(keys)).unwrap();
    search
}
fn list(keys: &str) -> Vec<Candidate> {
    search(&mut model(), &mut phonetic(), keys).candidates()
}
fn texts(list: &[Candidate]) -> Vec<String> {
    list.iter().map(|c| plain(&c.text)).collect()
}
fn place(list: &[Candidate], text: &str) -> usize {
    texts(list).iter().position(|t| t == text).unwrap_or_else(|| panic!("{text} in {:?}", texts(list)))
}
fn find<'a>(list: &'a [Candidate], text: &str) -> &'a Candidate {
    &list[place(list, text)]
}

#[test]
fn typed_tones_select_the_characters_of_a_phrase() {
    // `5j` is also the code of 住, and 殖 is not in the table.
    let found = list("56j4");
    assert_eq!(texts(&found)[..5], ["植物", "職務", "直", "植", "職"]);
    assert_eq!(find(&found, "植物").kind, Kind::Row);
    // Two known phrases take all keys, so the phrase from parts is behind the characters.
    assert!(place(&found, "植務") > place(&found, "職"));
    assert_eq!(find(&found, "殖吾").kind, Kind::Contrary);
    assert!(place(&found, "殖吾") > place(&found, "植"));
}

#[test]
fn a_row_with_another_tone_is_last() {
    let found = list("su3cl3");
    assert_eq!(texts(&found)[..2], ["妳好", "你好"]);
    // 泥 has the fourth tone. 呢 and 尼 have the second tone.
    for text in ["泥好", "呢", "尼", "泥"] {
        assert_eq!(find(&found, text).kind, Kind::Contrary);
        assert!(place(&found, text) > place(&found, "擬"));
    }
    // Without tones, all of them fit.
    assert!(list("sucl").iter().all(|c| c.kind != Kind::Contrary));
}

#[test]
fn a_pick_uses_the_keys_of_its_characters() {
    let found = list("56j4");
    assert_eq!((find(&found, "植物").keys, &find(&found, "植物").cuts[..]), (4, &[2, 2][..]));
    assert_eq!(find(&found, "植").keys, 2);
    // `w` is no complete syllable.
    let found = list("56j4w");
    assert_eq!(find(&found, "植物").keys, 4);
    assert_eq!(find(&found, "植").keys, 2);
    let found = list("sucl");
    assert_eq!((find(&found, "你好").keys, find(&found, "你").keys), (4, 2));
}

#[test]
fn a_neutral_tone_fits_each_tone_inside_a_phrase() {
    let found = list("a8a87");
    assert_eq!(texts(&found)[0], "媽媽");
    assert_eq!(find(&found, "媽媽").cuts, [2, 3]);
    // 馬 has no neutral tone. It is not in the phrase, so it is not a result for the second syllable.
    assert!(!texts(&found).contains(&"媽馬".to_string()));
    // The first syllable has the neutral tone here. Only 嗎 is exact.
    let found = list("a87");
    assert_eq!(texts(&found)[0], "嗎");
    assert_eq!(find(&found, "媽").kind, Kind::Contrary);
}

#[test]
fn a_space_is_the_first_tone() {
    let found = list("vu 0 ");
    assert_eq!((texts(&found)[0].as_str(), &found[0].cuts[..]), ("西安", &[3, 2][..]));
    assert!(!texts(&found).contains(&"先".to_string()));
    let found = list("wu0 ");
    assert_eq!(find(&found, "天").kind, Kind::Character);
    assert_eq!(find(&found, "田").kind, Kind::Contrary);
    // A tone without a syllable is no code.
    assert!(list("3").is_empty());
}

#[test]
fn an_idle_tone_key_belongs_to_the_character_before_it() {
    let same = |keys: &str, idle: &str, at: usize| {
        let (expected, found) = (list(keys), list(idle));
        assert_eq!(texts(&expected), texts(&found), "{idle}");
        for (a, b) in expected.iter().zip(&found) {
            let more = if a.keys >= at { idle.len() - keys.len() } else { 0 };
            assert_eq!((a.kind, a.keys + more), (b.kind, b.keys), "{idle}: {}", plain(&a.text));
            assert_eq!(b.cuts.iter().sum::<usize>(), if a.cuts.is_empty() { 0 } else { b.keys });
        }
    };
    // A second tone, also between two syllables and more than one time.
    for (keys, idle, at) in [
        ("wu0fu4", "wu0fu4 ", 6), ("wu0fu4", "wu0fu43", 6), ("su3cl3", "su3cl3 ", 6), ("su3cl3", "su3cl37", 6),
        ("su3cl3", "su3 cl3", 3), ("su3cl3", "su37cl3", 3), ("su3cl3", "su3cl3  6", 6), ("vu 0 ", "vu 0  ", 5),
    ] {
        same(keys, idle, at);
    }
    // No character of the table has the syllable 好 or 氣 with this tone.
    same("sucl", "sucl6", 4);
    same("wu0fu", "wu0fu ", 5);
    let found = search(&mut model(), &mut phonetic(), "wu0fu4 ");
    assert_eq!((found.results().0, plain(found.results().1.next().unwrap().0)), (7, "天氣".into()));
    // The tone is not idle if a character has it, also with another division of the keys.
    assert_eq!(find(&list("su6"), "你").kind, Kind::Contrary);
    assert_eq!(find(&list("sucl4"), "你號").kind, Kind::Joined);
    assert_eq!(find(&list("sucl4"), "妳好").kind, Kind::Contrary);
}

/// The rule of the owner: the last tone of a syllable counts. The list is the one of this tone, and the pick takes all keys.
#[test]
fn the_last_of_several_tones_counts() {
    let mut table = phonetic();
    table.0.0.extend([("cl", "蒿"), ("cl6", "豪")].map(|(code, word)| (wide(code), wide(word))));
    let mut run = |keys: &str| completed(&mut model(), &mut table, keys);
    // The typed keys, the same input with one tone, and the number of keys of the syllable in both
    for (typed, one, at, keys) in [
        ("cl63", "cl3", 3, 4), ("cl36", "cl6", 3, 4), ("cl643", "cl3", 3, 5), ("cl3333", "cl3", 3, 6), ("cl3463", "cl3", 3, 6),
        ("cl73", "cl3", 3, 4), ("cl63wu0fu4", "cl3wu0fu4", 3, 4), ("cl63su", "cl3su", 3, 4),
        // Space is the first tone of a syllable without a tone. Between two tones and after them, it is no tone.
        ("cl 3", "cl3", 3, 4), ("cl  3", "cl3", 3, 5), ("cl 63", "cl3", 3, 5), ("cl6 3", "cl3", 3, 5), ("cl63 ", "cl3 ", 3, 4),
        ("cl6 3 ", "cl3 ", 3, 5),
    ] {
        let (found, expected) = (run(typed), run(one));
        assert_eq!(texts(&found), texts(&expected), "{typed}");
        assert_eq!(plain(&character(&found[0].text)), if typed == "cl36" { "豪" } else { "好" });
        for (a, b) in expected.iter().zip(&found) {
            let more = keys - at;
            assert_eq!((a.kind, a.keys + more, a.cuts.len()), (b.kind, b.keys, b.cuts.len()), "{typed}");
            assert_eq!((a.cuts[0] + more, &a.cuts[1..]), (b.cuts[0], &b.cuts[1..]), "{typed}");
        }
    }
    // Each syllable is decided alone, also after syllables without a tone.
    let found = run("su63cl63");
    assert_eq!((texts(&found)[0].as_str(), &found[0].cuts[..]), ("妳好", &[4, 4][..]));
    assert_eq!(texts(&found), texts(&run("su3cl3")));
    assert_eq!((find(&found, "你").keys, find(&run("su3cl63"), "你").keys), (4, 3));
    assert_eq!((texts(&run("sucl63")), texts(&run("sucl 3"))), (texts(&run("sucl3")), texts(&run("sucl3"))));
    // No character has the last tone, so all keys stay as typed.
    for (typed, one) in [("su37", "su3"), ("cl37", "cl3"), ("cl67", "cl6"), ("cl637", "cl6"), ("cl3 ", "cl3"), ("cl 7", "cl "), ("su3cl37", "su3cl3")] {
        let (found, expected) = (run(typed), run(one));
        assert_eq!(texts(&found), texts(&expected), "{typed}");
        assert_eq!(found[0].keys, expected[0].keys + typed.len() - one.len(), "{typed}");
    }
    // LIME confirmed this result. The list goes back from 好 to 豪, because no character has the last tone.
    let texts_of = |list: &[Candidate]| list.first().map(|one| (plain(&one.text), one.keys)).unwrap();
    assert_eq!((texts_of(&run("cl63")), texts_of(&run("cl637"))), (("好".into(), 4), ("豪".into(), 5)));
    // Tones before the first syllable have no effect.
    assert_eq!(texts(&run("63cl3")), texts(&run("cl3")));
    // The keys before the last syllable are no complete syllables. The tone then has no effect, as before.
    assert_eq!(texts(&run("ccl63")), texts(&run("ccl6")));
    // Other tables have no tones.
    let mut other = Plain(Fixed::new(&[("a6", "甲"), ("a3", "乙"), ("3", "丙")]));
    assert_eq!(texts(&search(&mut model(), &mut other, "a63").candidates())[0], "甲丙");
}

/// Each syllable with each two and three tone keys against the list of the last tone. The keys come one by one, with a
/// Backspace after each one, and at once.
#[test]
fn all_combinations_of_tone_keys() {
    let mut table = phonetic();
    table.0.0.extend([("cl", "蒿"), ("cl6", "豪")].map(|(code, word)| (wide(code), wide(word))));
    let rows = table.0.0.clone();
    let bodies: std::collections::BTreeSet<String> =
        rows.iter().filter(|(_, word)| count(word) == 1 && *word != wide("ㄋ")).map(|(code, _)| plain(&bare(code))).collect();
    let tones = ["3", "4", "6", "7", " "];
    let has = |body: &str, tone: &str| rows.iter().any(|(code, word)| count(word) == 1 && plain(code) == format!("{body}{}", tone.trim()));
    let (mut replaced, mut kept) = (0, 0);
    let mut steps = Search::new(0.75);
    for body in &bodies {
        for number in 0..150 {
            let mut typed: Vec<&str> = vec![tones[number % 5], tones[number / 5 % 5]];
            typed.extend((number >= 25).then(|| tones[number / 25 - 1]));
            for (before, after) in [("su3", ""), ("", "su")] {
                let keys = format!("{before}{body}{}{after}", typed.concat());
                let found = completed(&mut model(), &mut table, &keys);
                for end in 1..=keys.len() {
                    for end in [end, end - 1, end] {
                        steps.update(&mut model(), &mut table, &[], &wide(&keys[..end])).unwrap();
                    }
                }
                steps.complete(&mut model(), &mut table).unwrap();
                assert_eq!(steps.candidates(), found, "{keys}");
                // The table decides if the last tone counts. The Spaces after it stay.
                let last = typed.iter().rposition(|tone| *tone != " ").unwrap_or(0);
                if last > 0 && has(body, typed[last]) {
                    let one = format!("{before}{body}{}{after}", typed[last..].concat());
                    let expected = completed(&mut model(), &mut table, &one);
                    assert_eq!(texts(&found), texts(&expected), "{keys}");
                    let from = before.len() + body.len();
                    for (a, b) in expected.iter().zip(&found) {
                        assert_eq!((a.kind, a.keys + if a.keys > from { last } else { 0 }), (b.kind, b.keys), "{keys}: {}", plain(&a.text));
                        assert!(b.cuts.is_empty() || b.cuts.iter().sum::<usize>() == b.keys);
                    }
                    replaced += 1;
                } else {
                    kept += 1;
                }
            }
        }
    }
    assert!(replaced > 900 && kept > 900, "{replaced} {kept}");
}

/// The rule of LIME for Space without a tone before it.
#[test]
fn a_space_at_the_end_is_a_tone_only_after_typed_tones() {
    let mut table = phonetic();
    table.0.0.extend([("cl", "蒿"), ("vu04", "現")].map(|(code, word)| (wide(code), wide(word))));
    let mut run = |keys: &str| search(&mut model(), &mut table, keys).candidates();
    let same = |a: &[Candidate], b: &[Candidate]| {
        assert_eq!(texts(a), texts(b));
        assert!(a.iter().zip(b).all(|(a, b)| a.kind == b.kind));
    };
    // One syllable: the first tone. Without such a character, the list stays.
    let found = run("vu0 ");
    assert_eq!((texts(&found)[0].as_str(), found[0].keys), ("先", 4));
    assert_eq!(find(&found, "現").kind, Kind::Contrary);
    same(&run("su"), &run("su "));
    // Several syllables without tones: Space changes nothing, although 蒿 has the first tone.
    let found = run("sucl ");
    same(&run("sucl"), &found);
    assert_eq!((texts(&found)[0].as_str(), found[0].keys, &found[0].cuts[..]), ("妳好", 5, &[2, 3][..]));
    same(&run("sucl"), &run("sucl  "));
    same(&run("su3a8cl"), &run("su3a8cl "));
    // Each earlier syllable has a tone or Space.
    assert_eq!(texts(&run("su3cl "))[0], "你蒿");
    assert_eq!(texts(&run("vu cl "))[0], "西蒿");
    // Dayi has no tones.
    let mut plain = Plain(Fixed::new(&[("a", "甲"), ("b", "乙"), ("b ", "丙")]));
    assert_eq!(texts(&search(&mut model(), &mut plain, "ab ").candidates())[0], "甲丙");
}

/// The rule of LIME for Space with more keys after it.
#[test]
fn a_space_between_syllables_keeps_its_effect() {
    let mut table = phonetic();
    table.0.0.extend([("cl", "蒿"), ("vu04", "現"), ("a8", "嗎"), ("5", "知")].map(|(code, word)| (wide(code), wide(word))));
    let mut run = |keys: &str| search(&mut model(), &mut table, keys).candidates();
    // The Space belongs to the character before it. `at` is the number of keys before the Space.
    let mut same = |keys: &str, at: usize| {
        let with = format!("{} {}", &keys[..at], &keys[at..]);
        let (expected, found) = (run(keys), run(&with));
        assert_eq!(texts(&expected), texts(&found), "{with}");
        for (a, b) in expected.iter().zip(&found) {
            assert_eq!((a.kind, a.keys + usize::from(a.keys >= at)), (b.kind, b.keys), "{with}: {}", plain(&a.text));
        }
    };
    // 蒿 has the first tone, but the first syllable has no tone. Each next key keeps 你好.
    for keys in ["sucl", "sucla", "sucla8", "sucla87", "sucla8wu0", "sucla8wu0fu4"] {
        same(keys, 4);
    }
    // After a typed tone, Space has no effect.
    for (keys, at) in [("su3cl3", 3), ("sucl3a8", 5), ("wu0fu4su3", 6), ("su3cl", 3)] {
        same(keys, at);
    }
    // No character has the syllable with the first tone.
    same("sucl", 2);
    // The syllable is not complete, or the tone follows the Space.
    same("sucl", 3);
    same("sucl3", 4);
    // 直 and 蒿 have the first tone, and all earlier syllables have a tone or Space.
    let found = run("5 j4");
    assert!(texts(&found).iter().any(|t| t == "知物") && !texts(&found).iter().any(|t| t == "住"));
    // One character with the first tone in the last syllable is enough. The phrase is from parts.
    assert_eq!((texts(&run("su3cl "))[0].as_str(), run("su3cl ")[0].kind), ("你蒿", Kind::Joined));
    let found = run("su3cl a8");
    assert!(texts(&found)[0].starts_with("你蒿"), "{:?}", texts(&found));
    // Without the Space, `vu` and `0` are also one syllable. The Space is a boundary, also for later keys.
    assert!(texts(&run("suvu0")).contains(&"你先".into()));
    for keys in ["suvu 0", "suvu 0cl", "suvu 04"] {
        let found = run(keys);
        let fits = found.iter().filter(|c| c.kind != Kind::Contrary);
        assert!(fits.clone().all(|c| !plain(&c.text).contains(['先', '現'])), "{keys}: {:?}", texts(&found));
        if keys != "suvu 04" {
            assert!(fits.clone().any(|c| plain(&c.text).starts_with("你西安")), "{keys}: {:?}", texts(&found));
        }
    }
    // The boundary is no tone: 西 has the first tone here, and a syllable with another tone also fits.
    let mut other = Phonetic(Fixed::new(&[("su3", "你"), ("vu3", "洗"), ("vu", "西"), ("0", "安"), ("vu0", "先")]));
    assert!(texts(&search(&mut model(), &mut other, "suvu 0").candidates()).contains(&"你洗安".into()));
    // Space before the first syllable has no effect.
    assert_eq!(texts(&run(" sucl")), texts(&run("sucl")));
}

/// Key by key: if Space changes nothing, the list after each next key is the list without the Space.
#[test]
fn a_space_without_effect_has_no_effect_later() {
    let mut table = phonetic();
    table.0.0.extend([("cl", "蒿"), ("vu04", "現")].map(|(code, word)| (wide(code), wide(word))));
    let syllables: HashSet<String> = table.0.0.iter().filter(|(_, w)| count(w) == 1 && *w != wide("ㄋ")).map(|(code, _)| plain(&bare(code))).collect();
    let parts = ["su3", "su", "cl3", "cl", "5", "j4", "j", "a8", "wu0", "0", "vu", "fu"];
    let mut checked = 0;
    for number in 0..parts.len().pow(3) {
        let part = |n: usize| parts[number / parts.len().pow(n as u32) % parts.len()];
        let (first, rest) = (format!("{}{}", part(0), part(1)), part(2));
        // The table shows if Space is a tone or a boundary here.
        let toned = |text: &str| text.ends_with(['3', '4']);
        if !toned(&first) && toned(part(0)) || (0..first.len()).any(|i| syllables.contains(&first[..i]) && syllables.contains(&format!("{}{}", &first[i..], rest.trim_end_matches(['3', '4'])))) {
            continue;
        }
        if syllables.contains(&first) || (1..=2).any(|n| first.len() >= n && (1..=rest.len()).any(|m| syllables.contains(&format!("{}{}", &first[first.len() - n..], &rest[..m])))) {
            continue;
        }
        let (mut with, mut without) = (Search::new(0.75), Search::new(0.75));
        for end in 0..=rest.len() {
            with.update(&mut model(), &mut table, &[], &wide(&format!("{first} {}", &rest[..end]))).unwrap();
            without.update(&mut model(), &mut table, &[], &wide(&format!("{first}{}", &rest[..end]))).unwrap();
            assert_eq!(texts(&with.candidates()), texts(&without.candidates()), "{first} {}", &rest[..end]);
            checked += 1;
        }
    }
    assert!(checked > 500, "{checked}");
}

/// Two faults of LIME: a phrase from parts before a known phrase, and another first entry after Space.
#[test]
fn a_known_phrase_is_before_a_phrase_from_parts() {
    let mut db = Words::new(&[
        ("", "工", -2.0), ("", "公", -3.0), ("", "開", -3.0), ("", "賽", -3.5), ("", "開賽", -3.0), ("", "公開賽", -7.5),
        ("工", "開賽", -0.5),
    ]);
    let rows = [("ej/", "工"), ("ej/", "公"), ("d9", "開"), ("n94", "賽")];
    let mut run = |keys: &str| search(&mut db, &mut Phonetic(Fixed::new(&rows)), keys);
    // The score of the parts is higher.
    assert_eq!(plain(run("ej/d9n94").results().1.next().unwrap().0), "工開賽");
    for keys in ["ej/d9n9", "ej/d9n9 ", "ej/d9n94", "ej/d9n94 ", "ej/ d9 n94"] {
        let found = run(keys).candidates();
        // The first characters are between them.
        assert_eq!(texts(&found)[..3], ["公開賽", "工", "公"], "{keys}");
        let parts = find(&found, "工開賽");
        assert_eq!((found[0].kind, parts.kind, found[0].keys), (Kind::Phrase, Kind::Joined, keys.len()));
    }
}

#[test]
fn a_character_outside_the_main_blocks_can_be_in_a_phrase() {
    let mut table = Phonetic(Fixed::new(&[("xu/6", "〇"), ("xu/6", "零"), ("s", "ㄋ"), ("u6", "一")]));
    let found = search(&mut Words::new(&[("", "一〇", -4.0)]), &mut table, "u6xu/6").candidates();
    assert_eq!(texts(&found)[0], "一〇");
}

/// A table with codes of equal keys has very many divisions.
#[test]
fn a_long_row_needs_little_time() {
    let long = format!("二{}", "一".repeat(39));
    let keys = "a".repeat(40);
    let rows = [("a", "一"), ("aa", "一"), ("aaa", "一"), ("aaaa", "一"), ("aaaaa", "一"), (keys.as_str(), long.as_str())];
    // The row has no exact match with its keys here, so the search looks at all divisions.
    let found = search(&mut model(), &mut Plain(Fixed::new(&rows)), &keys);
    let begin = std::time::Instant::now();
    assert!(find(&found.candidates(), &long).cuts.is_empty());
    assert!(begin.elapsed().as_secs() < 2);
}

#[test]
fn the_length_of_the_input_has_a_limit() {
    let keys = "su3cl3".repeat(100);
    let found = search(&mut model(), &mut phonetic(), &keys);
    assert_eq!(found.keys.len(), LONGEST_INPUT);
    // 200 keys end inside a syllable: 33 phrases and `su`.
    assert_eq!(found.results().0, LONGEST_INPUT);
    // All idle keys belong to one character.
    let found = list(&format!("su3{}", " ".repeat(500)));
    assert_eq!((texts(&found)[0].as_str(), found[0].keys, &found[0].cuts[..]), ("你", LONGEST_INPUT, &[LONGEST_INPUT][..]));
}

#[test]
fn one_code_starts_with_its_characters() {
    let found = list("vu0");
    assert_eq!(texts(&found)[..2], ["先", "西安"]);
    assert_eq!(find(&found, "西").keys, 2);
    // A single symbol is a result alone. It is no part of a longer input.
    assert_eq!(texts(&list("s")), ["ㄋ"]);
    assert!(!texts(&list("scl")).iter().any(|t| t.contains('ㄋ')));
}

#[test]
fn the_characters_of_the_first_syllable_keep_their_places() {
    let mut rows = vec![("su3", "你"), ("su3", "妳"), ("cl3", "好")];
    let words: Vec<String> = (0..60).map(|i| char::from_u32(0x4f00 + i).unwrap().to_string()).collect();
    let phrases: Vec<String> = words.iter().map(|w| format!("{w}好")).collect();
    rows.extend(words.iter().map(|w| ("su3", w.as_str())));
    rows.extend(phrases.iter().map(|w| ("sucl", w.as_str())));
    let found = search(&mut model(), &mut Phonetic(Fixed::new(&rows)), "su3cl3").candidates();
    let kinds: Vec<_> = found.iter().map(|c| count(&c.text)).collect();
    assert_eq!(kinds[..PHRASES_FIRST], [2; PHRASES_FIRST]);
    assert_eq!(kinds[PHRASES_FIRST..PHRASES_FIRST + CHARACTERS_FIRST], [1; CHARACTERS_FIRST]);
    assert_eq!(kinds[PHRASES_FIRST + CHARACTERS_FIRST], 2);
    // All characters stay in the list.
    assert_eq!(found.iter().filter(|c| count(&c.text) == 1).count(), 62);
}

#[test]
fn equal_scores_use_the_front_character_and_then_the_text() {
    let mut db = Words::new(&[
        ("", "甲", -3.0), ("", "乙", -2.0), ("", "丙", -3.0), ("", "丁", -3.0),
        ("", "甲丙", -4.0), ("", "乙丙", -4.0), ("", "乙丁", -4.0),
    ]);
    for rows in [[("a", "甲"), ("a", "乙"), ("b", "丙"), ("b", "丁")], [("b", "丁"), ("b", "丙"), ("a", "乙"), ("a", "甲")]] {
        let found = search(&mut db, &mut Plain(Fixed::new(&rows)), "ab");
        let order: Vec<_> = found.results().1.map(|(text, _)| plain(text)).collect();
        assert_eq!(order[..3], ["乙丁", "乙丙", "甲丙"]);
    }
}

/// The traditional and the simplified form have the same score in the table. 们 also has a row with another tone before all of them.
#[test]
fn equal_characters_keep_the_order_of_the_table() {
    for (keys, characters) in [
        ("g4", ["是", "試", "试"]), ("w8", ["他", "她", "它"]), ("yji4", ["作", "座", "坐"]), ("fu4", ["氣", "棄", "弃"]), ("ap6", ["門", "們", "们"]),
    ] {
        for other_tone in [None, Some(1), Some(2)] {
            let mut rows: Vec<_> = characters.map(|one| (keys, one)).to_vec();
            let other = format!("{}3", keys.trim_end_matches(['4', '6']));
            if let Some(i) = other_tone {
                rows.insert(0, (&other, characters[i]));
            }
            // Space is the first tone.
            let typed = if keys == "w8" { "w8 " } else { keys };
            let found = search(&mut Words::default(), &mut Phonetic(Fixed::new(&rows)), typed);
            assert_eq!(texts(&found.candidates()), characters, "{keys} {other_tone:?}");
        }
    }
}

/// All results of a search, for a comparison.
fn state(search: &Search) -> (Vec<(Word, f64)>, Vec<Candidate>) {
    (search.results().1.map(|(text, score)| (text.to_vec(), score)).collect(), search.candidates())
}

#[test]
fn earlier_keys_do_not_change_the_result() {
    let mut random = 20261223u64;
    let mut next = |n: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random >> 33) as usize % n
    };
    let parts = [" ", "su3", "su", "cl3", "cl", "56", "5", "j4", "j", "a8", "a87", "wu0", "wu", "0", "0 ", "vu", "fu", "s", "7"];
    let mut live = Search::new(0.75);
    let mut keys = String::new();
    for _ in 0..400 {
        if next(3) == 0 {
            keys.truncate(next(keys.len() + 1));
        } else if keys.len() < 20 {
            keys += parts[next(parts.len())];
        }
        live.update(&mut model(), &mut phonetic(), &[], &wide(&keys)).unwrap();
        let mut new = search(&mut model(), &mut phonetic(), &keys);
        assert_eq!(state(&live), state(&new), "{keys}");
        // The search for unfinished codes does not change the later results.
        if next(2) == 0 {
            live.complete(&mut model(), &mut phonetic()).unwrap();
            new.complete(&mut model(), &mut phonetic()).unwrap();
            assert_eq!(state(&live), state(&new), "{keys}");
        }
    }
}

#[test]
fn new_data_starts_the_search_again() {
    let (mut db, mut codes) = (model(), phonetic());
    let mut live = Search::new(0.75);
    live.update(&mut db, &mut codes, &[1], &wide("vu0")).unwrap();
    assert_eq!(texts(&live.candidates())[0], "先");
    assert_eq!(plain(live.results().1.next().unwrap().0), "先");
    db.0.insert((vec![], wide("西安")), Entry { base: -5.2, uses: 9, order: 0 });
    live.update(&mut db, &mut codes, &[2], &wide("vu0")).unwrap();
    assert_eq!(plain(live.results().1.next().unwrap().0), "西安");
}

#[test]
fn an_error_leaves_no_partial_result() {
    struct Broken(usize);
    impl Dictionary for Broken {
        fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
            model().lookup(word)
        }
        fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
            self.0 = self.0.checked_sub(1).ok_or(5)?;
            model().scan(context, head)
        }
    }
    let mut live = Search::new(0.75);
    let keys = wide("sucl");
    let failures = (0..).take_while(|&n| live.update(&mut Broken(n), &mut phonetic(), &[], &keys) == Err(5)).count();
    assert!(failures > 2);
    assert_eq!(state(&live), state(&search(&mut model(), &mut phonetic(), "sucl")));

    // The same for the unfinished codes. The next search is complete again.
    let keys = wide("suc");
    let mut live = Search::new(0.75);
    live.update(&mut model(), &mut phonetic(), &[], &keys).unwrap();
    assert_eq!(live.complete(&mut Broken(0), &mut phonetic()), Err(5));
    assert_eq!(live.candidates(), []);
    live.update(&mut model(), &mut phonetic(), &[], &keys).unwrap();
    assert_eq!(state(&live), state(&search(&mut model(), &mut phonetic(), "suc")));
}

fn completed(db: &mut Words, codes: &mut impl Codes, keys: &str) -> Vec<Candidate> {
    let mut search = search(db, codes, keys);
    search.complete(db, codes).unwrap();
    search.candidates()
}

/// The user typed all syllables of a phrase, but the last one has only its first keys.
#[test]
fn an_unfinished_last_syllable_gives_known_phrases() {
    let mut db = model();
    for (word, base) in [("你好嗎", -6.0), ("你好馬", -6.5), ("天氣好", -6.1), ("好天氣", -5.0)] {
        db.0.insert((vec![], wide(word)), Entry { base, uses: 0, order: 0 });
    }
    let mut run = |keys: &str| completed(&mut db, &mut phonetic(), keys);
    let has = |list: &[Candidate], text: &str| texts(list).contains(&text.to_string());
    let done = |list: &[Candidate]| -> Vec<String> {
        list.iter().filter(|c| c.kind == Kind::Completed).map(|c| plain(&c.text)).collect()
    };
    // It takes all keys. The result without a choice stays.
    let found = run("su3c");
    assert_eq!(texts(&found)[..4], ["你", "你好", "妳", "擬"]);
    assert_eq!((find(&found, "你好").kind, &find(&found, "你好").cuts[..]), (Kind::Completed, &[3, 1][..]));
    // Each part of the last code, with and without the earlier tones, in the order of the score
    for (keys, cuts) in [("su3cl3a", [3, 3, 1]), ("sucla", [2, 2, 1]), ("su3cla", [3, 2, 1])] {
        let found = run(keys);
        assert_eq!(done(&found), ["你好嗎", "你好馬"], "{keys}");
        assert_eq!((find(&found, "你好嗎").keys, &find(&found, "你好嗎").cuts[..]), (keys.len(), &cuts[..]));
        assert_eq!(texts(&found)[0], "妳好");
    }
    for keys in ["wu0fu4c", "wu0 fu4c"] {
        assert_eq!(done(&run(keys)), ["天氣好"], "{keys}");
    }
    // Two syllables are not complete, an earlier tone is wrong, or the last code is complete.
    // A typed tone ends the last syllable, also if no character has it.
    for keys in ["su3c a", "s", "c", "su6c", "su3cl4a", "su3cl3", "su3cl", "wu0fu4", "su3c4", "su3c3", "suc6", "su3c4 ", "su3cl3a7"] {
        assert_eq!(done(&run(keys)), [""; 0], "{keys}");
    }
    // The keys are no start of a syllable with these characters.
    assert!(!has(&run("su3a"), "你好"));
    // Space without an effect keeps the result.
    let found = run("suc ");
    assert_eq!((find(&found, "你好").keys, &find(&found, "你好").cuts[..]), (4, &[2, 2][..]));
    // The next key, and a search without this step, do not show the old results.
    let mut live = search(&mut model(), &mut phonetic(), "su3c");
    assert!(!has(&live.candidates(), "你好"));
    live.complete(&mut model(), &mut phonetic()).unwrap();
    assert!(has(&live.candidates(), "你好") && has(&live.known_candidates(), "你好"));
    live.update(&mut model(), &mut phonetic(), &[], &wide("su3")).unwrap();
    assert!(!has(&live.candidates(), "你好"));
    // The other tables have no such step.
    let mut plain = Plain(Fixed::new(&[("ab", "你"), ("cd", "好")]));
    assert!(!has(&completed(&mut model(), &mut plain, "abc"), "你好"));
}

/// The number of these phrases has a limit. They are behind the known phrases for all keys.
#[test]
fn the_places_of_the_completed_phrases() {
    let words: Vec<String> = (0..9).map(|i| char::from_u32(0x4f00 + i).unwrap().to_string()).collect();
    let mut rows = vec![("su3", "你"), ("cj", "乎")];
    rows.extend(words.iter().map(|word| ("cjo4", word.as_str())));
    let mut db = model();
    for (i, word) in words.iter().enumerate() {
        db.0.insert((vec![], wide(&format!("你{word}"))), Entry { base: -4.0 - i as f64, uses: 0, order: 0 });
    }
    let expected: Vec<_> = words.iter().take(COMPLETED).map(|word| format!("你{word}")).collect();
    let found = completed(&mut db, &mut Phonetic(Fixed::new(&rows)), "su3cj");
    // Two of them are in the first group, because the user typed a tone.
    assert_eq!(texts(&found), [&["你乎".to_string()], &expected[..2], &["你".into()], &expected[2..]].concat());
    // Without a typed tone, all of them follow the characters.
    let found = completed(&mut db, &mut Phonetic(Fixed::new(&rows)), "sucj");
    assert_eq!(texts(&found), [&["你乎".to_string(), "你".into()], &expected[..]].concat());
    // The table has other phrases for exactly these keys.
    rows.extend([("sucj", "甲乎"), ("sucj", "乙乎"), ("sucj", "丙乎"), ("sucj", "丁乎"), ("sucj", "你乎")]);
    let found = completed(&mut db, &mut Phonetic(Fixed::new(&rows)), "sucj");
    assert_eq!(texts(&found)[..6], ["甲乎", "乙乎", "丙乎", "你", "丁乎", "你乎"]);
    assert_eq!(texts(&found)[6..], expected);
}

/// The examples of LIME for the two rules (2026-12-24). The table and the model are written for the test.
#[test]
fn the_first_phrases_decide_the_first_characters() {
    let mut codes = Phonetic(Fixed::new(&[
        ("56", "直"), ("56", "值"), ("56", "執"), ("56", "職"), ("56", "質"), ("56", "植"), ("5", "之"), ("5j4", "住"),
        ("j4", "物"), ("j4", "務"), ("jo4", "位"), ("m06", "園"), ("wu3", "體"), ("m4", "育"), ("cjo4", "會"), ("cj", "呼"),
        ("a8", "嗎"), ("a8", "媽"), ("a87", "嗎"), ("a86", "麻"), ("a84", "罵"), ("vul3", "小"), ("gji", "說"), ("ru8", "家"),
        ("rup", "斤"), ("rup", "金"), ("rup", "今"), ("wu3", "體"), ("wu0", "天"), ("wu", "梯"),
    ]));
    let mut db = Words::new(&[
        ("", "植物", -3.0), ("", "職務", -4.0), ("", "職位", -4.5), ("", "植物園", -5.0), ("", "植物體", -5.5), ("", "體育", -4.0),
        ("", "體育會", -5.0), ("", "媽媽", -4.0), ("", "麻麻", -5.0), ("", "罵罵", -5.5), ("", "小說", -4.0), ("", "小說家", -5.0),
        ("", "金體", -7.0), ("", "今天", -3.0),
    ]);
    for (keys, expected) in [
        ("56j4", &["植物", "職務", "直", "植", "職", "值", "執"][..]),
        ("56j", &["植物", "職務", "職位", "直", "植", "職"]),
        ("56j4m06", &["植物園", "植物", "職務", "直", "植", "職"]),
        ("56j4m", &["植物", "職務", "植物園", "直", "植", "職"]),
        ("wu3m4c", &["體育", "體育會", "體"]),
        ("vul3gjir", &["小說", "小說家", "小"]),
        ("a8a87", &["媽媽", "麻麻", "罵罵", "嗎", "媽", "麻", "罵"]),
        // Without a typed tone, the characters keep the order of the table.
        ("a8a8", &["媽媽", "麻麻", "罵罵", "嗎", "媽", "麻", "罵"]),
        // 今天 needs one more key, and 金體 has all keys.
        ("rup wu", &["金體", "今天"]),
        // One code: the order of the table
        ("56", &["直", "值", "執", "職", "質"]),
    ] {
        // The examples are for the setting without phrases from parts.
        let mut search = search(&mut db, &mut codes, keys);
        search.complete(&mut db, &mut codes).unwrap();
        let found = search.known_candidates();
        assert_eq!(texts(&found)[..expected.len()], *expected, "{keys}: {:?}", texts(&found));
    }
    // The same with phrases from parts. 直物 is one, and it is behind the first characters.
    for (keys, expected) in [("56j4", ["植物", "職務", "直", "植", "職"]), ("56j", ["植物", "職務", "職位", "直", "植"])] {
        let found = completed(&mut db, &mut codes, keys);
        assert_eq!(texts(&found)[..5], expected, "{keys}");
    }
    let found = completed(&mut db, &mut codes, "56j4");
    let from_parts = found.iter().position(|c| c.kind == Kind::Joined).unwrap();
    assert!(from_parts >= 2 + CHARACTERS_FIRST, "{:?}", texts(&found));
    // Without a known phrase for all keys, the best one from parts stays first.
    assert_eq!(completed(&mut db, &mut codes, "56m4")[0].kind, Kind::Joined);
    // A phrase from parts does not decide the characters, but a use of a phrase does.
    let joined = completed(&mut db, &mut codes, "56wu3");
    assert_eq!((joined[0].kind, texts(&joined)[PHRASES_FIRST].as_str()), (Kind::Joined, "直"));
    db.0.insert((vec![], wide("職務")), Entry { base: -4.0, uses: 9, order: 0 });
    let found = completed(&mut db, &mut codes, "56j4");
    assert_eq!(texts(&found)[..2], ["職務", "植物"]);
    // The first character of the table stays first.
    assert_eq!(texts(&found)[2..5], ["直", "職", "植"]);
    // A phrase from parts takes all keys. The unfinished phrase is directly behind it.
    let found = completed(&mut db, &mut codes, "wu3m4cj");
    assert_eq!((texts(&found)[..2].concat(), found[0].kind), ("體育呼體育會".into(), Kind::Joined));
}

/// Only the first syllable is complete. The final rule of LIME (2026-12-24).
#[test]
fn a_phrase_of_the_user_can_be_first_before_its_last_syllable() {
    let characters = [("su3", "你"), ("su3", "妳"), ("su3", "擬"), ("su4", "泥"), ("cjo4", "會"), ("cl3", "好"), ("c96", "孩")];
    let with_phrases = [&characters[..], &[("sucjo", "你會"), ("sucl", "你好"), ("sucl", "妳好")]].concat();
    let mut db = model();
    for (word, base) in [("你會", -3.5), ("你好", -4.0), ("擬好", -4.5), ("妳會", -5.0), ("妳好", -6.0), ("你孩", -7.0)] {
        db.0.insert((vec![], wide(word)), Entry { base, uses: 0, order: 0 });
    }
    let run = |db: &mut Words, rows: &[(&str, &str)], keys: &str| completed(db, &mut Phonetic(Fixed::new(rows)), keys);
    // 妳好 is in the table, so it is in the list before 擬好, although four phrases have a better score.
    let found = run(&mut db, &with_phrases, "su3c");
    assert_eq!(texts(&found)[..7], ["你會", "你好", "妳好", "你", "妳", "擬", "擬好"]);
    // The table has only characters. The first result is a character.
    let found = run(&mut db, &characters, "su3c");
    assert_eq!(texts(&found)[..8], ["你", "你會", "你好", "擬好", "妳", "擬", "妳會", "妳好"]);
    // Without a typed tone, the characters stay together.
    assert_eq!(texts(&run(&mut db, &with_phrases, "suc"))[..4], ["你", "妳", "擬", "泥"]);
    // The user selected 你孩 before, also with a bad score.
    db.0.insert((vec![], wide("你孩")), Entry { base: -9.0, uses: 1, order: 0 });
    let found = run(&mut db, &characters, "su3c");
    assert_eq!(texts(&found)[..5], ["你孩", "你", "你會", "你好", "妳"]);
}

/// 豬 has the keys `5j` and Space. The list first divides the keys into 之 and the rest.
#[test]
fn a_front_syllable_with_a_typed_tone_is_near_the_start() {
    let names: Vec<String> = (0..40).map(|i| char::from_u32(0x4f00 + i).unwrap().to_string()).collect();
    let mut rows: Vec<_> = names.iter().map(|name| ("5", name.as_str())).collect();
    let toned = ["豬", "諸", "珠", "朱", "株", "蛛", "誅"];
    rows.extend(toned.map(|word| ("5j", word)));
    rows.extend([("5j4", "住"), ("5j3", "主"), ("j", "屋"), ("j4", "物"), ("56", "直"), ("cl3", "好")]);
    let mut db = model();
    db.0.insert((vec![], wide(&format!("{}屋直", names[0]))), Entry { base: -2.0, uses: 0, order: 0 });
    for (keys, words) in [("5j 56", &toned[..5]), ("5j 5", &toned[..5]), ("5j456", &["住"]), ("5j356", &["主"])] {
        let found = search(&mut db, &mut Phonetic(Fixed::new(&rows)), keys).candidates();
        let at = place(&found, words[0]);
        assert!(at <= PHRASES_FIRST + CHARACTERS_FIRST, "{keys}: {at}");
        assert_eq!(texts(&found)[at..at + words.len()], *words, "{keys}");
        assert_eq!(find(&found, words[0]).keys, 3);
        // Each character is in the list one time.
        assert_eq!(texts(&found).iter().collect::<HashSet<_>>().len(), found.len());
    }
    // Without a typed tone, the order stays: these characters are far down.
    let found = search(&mut db, &mut Phonetic(Fixed::new(&rows)), "5j56").candidates();
    let near = texts(&found)[0].chars().next().unwrap() == '豬';
    assert!(near || place(&found, "豬") > names.len());
}

/// 說 has no first tone in this table, so Space cannot be its tone.
#[test]
fn a_space_that_no_character_has_changes_nothing() {
    let mut rows = vec![("gji4", "碩"), ("gji4", "朔"), ("g4", "是"), ("ji3", "我"), ("gj", "書"), ("i", "喔"), ("su3", "你")];
    let run = |rows: &[(&str, &str)], keys: &str| search(&mut model(), &mut Phonetic(Fixed::new(rows)), keys).candidates();
    for (keys, with) in [("gji", "gji "), ("su3gji", "su3gji "), ("gji", "gji  ")] {
        let (a, b) = (run(&rows, keys), run(&rows, with));
        assert_eq!(texts(&a), texts(&b), "{with}");
        assert!(a.iter().zip(&b).all(|(a, b)| a.kind == b.kind));
    }
    // With such a character, Space is the first tone.
    rows.push(("gji", "說"));
    let found = run(&rows, "gji ");
    assert_eq!((texts(&found)[0].as_str(), find(&found, "碩").kind), ("說", Kind::Contrary));
    assert_eq!(texts(&run(&rows, "su3gji "))[0], "你說");
}

/// No character of the first syllable has the typed tone. The Space after it must not become its first tone.
#[test]
fn a_space_after_a_typed_tone_changes_nothing() {
    let rows = [("2u", "低"), ("2u", "滴"), ("2u4", "地"), ("2u6", "提"), ("cl3", "好"), ("su3", "你")];
    let run = |keys: &str| completed(&mut model(), &mut Phonetic(Fixed::new(&rows)), keys);
    for (keys, with) in [
        ("2u7", "2u7 "), ("2u7", "2u7  "), ("2u3", "2u3 "), ("su32u7", "su32u7 "), ("2u7cl3", "2u7 cl3"), ("2u4", "2u4 "),
        ("su3c4", "su3c4 "),
    ] {
        let (a, b) = (run(keys), run(with));
        assert!(!a.is_empty());
        assert_eq!(texts(&a), texts(&b), "{with}");
        assert!(a.iter().zip(&b).all(|(a, b)| a.kind == b.kind), "{with}");
    }
    // Without a typed tone, Space is the first tone.
    assert_ne!(texts(&run("2u4")), texts(&run("2u ")));
}

/// Dayi and Array codes have no end mark. These rows are written for the test.
#[test]
fn codes_without_an_end_mark() {
    let mut db = Words::new(&[
        ("", "一", -2.0), ("", "二", -3.0), ("", "三", -3.2), ("", "四", -3.4), ("", "五", -5.0), ("", "六", -3.6),
        ("", "一三", -4.0), ("", "二四", -4.5),
    ]);
    // A short code starts longer codes: `a`, `ab`, `abc`. A digit is a normal key.
    let rows = [("a", "一"), ("ab", "二"), ("abc", "五"), ("bc", "三"), ("c", "四"), ("a2", "六"), ("3", "六"), ("a", "一三"), ("ac", "六一")];
    let mut table = Plain(Fixed::new(&rows));
    let mut run = |keys: &str| {
        let mut search = Search::new(0.0);
        search.update(&mut db, &mut table, &[], &wide(keys)).unwrap();
        search
    };
    let found = run("abc").candidates();
    // 五 is one code for all keys, so it is first. The divisions a|bc and ab|c follow.
    assert_eq!(texts(&found)[..3], ["五", "一三", "二四"]);
    assert_eq!((find(&found, "一三").cuts.clone(), find(&found, "二四").cuts.clone()), (vec![1, 2], vec![2, 1]));
    assert_eq!((find(&found, "一").keys, find(&found, "二").keys), (1, 2));
    // `3` is a tone in phonetic only.
    let found = run("abc3");
    assert_eq!(plain(found.results().1.next().unwrap().0), "一三六");
    assert_eq!(found.candidates()[0].cuts, [1, 2, 1]);
    // A phrase row of the table stays a direct match. It has no joined code.
    let found = run("ac").candidates();
    assert_eq!((texts(&found)[0].as_str(), found[0].kind, found[0].cuts.len()), ("六一", Kind::Row, 0));
    // A digit after a letter ends the short code.
    assert_eq!(texts(&run("a2").candidates())[0], "六");
    assert!(run("zz").candidates().is_empty());
}

#[cfg(feature = "continuous-cases")]
mod reference {
    use super::*;
    use crate::cases::{Case, Row as CaseRow, area};
    use crate::keys::remap;

    /// The table with the rows of the case, in the order of LIME.
    fn table(mut rows: Vec<CaseRow>) -> Fixed {
        rows.sort_by_key(|(_, word, score, base)| {
            let one = word.chars().count() == 1 && (*score > 0 || *base > 0);
            (!one, -score, -base)
        });
        Fixed(rows.iter().map(|(code, word, _, _)| (wide(code), wide(word))).collect())
    }

    /// The words of the case get a score from the order of their rows.
    fn words(rows: &[CaseRow]) -> Words {
        let mut found = Words::default();
        for (_, word, _, base) in rows.iter().filter(|row| row.1.chars().count() == 1) {
            let base = (*base as f64 + 1.0).log10() - 7.0;
            found.0.insert((vec![], wide(word)), Entry { base, uses: 0, order: 0 });
        }
        found
    }

    fn run(case: &Case, rows: Vec<CaseRow>, input: &str) -> Vec<Candidate> {
        let keys = plain(&remap(case.keyboard().unwrap(), input));
        let mut db = words(&rows);
        let table = table(rows);
        if case.table() == "phonetic" {
            search(&mut db, &mut Phonetic(table), &keys).candidates()
        } else {
            search(&mut db, &mut Plain(table), &keys).candidates()
        }
    }

    #[test]
    fn area_split() {
        let mut used = Vec::new();
        for case in area(&["split"]) {
            // Hsu and ETEN26 have no LD. A physical keyboard with dual codes stays in the host.
            // The last case is about the function getRealCodeLength, which does not exist here.
            let dual = case.steps().iter().any(|step| !step["dual"].is_null());
            if case.keyboard().is_none() || dual || case.id() == "split-code-longer-than-buffer" {
                continue;
            }
            for (i, step) in case.steps().iter().enumerate() {
                let (code, word) = (step["split"]["code"].as_str().unwrap(), step["split"]["word"].as_str().unwrap());
                let mut rows = case.rows();
                rows.push((code.into(), word.into(), 0, 1));
                let found = run(&case, rows, step["input"].as_str().unwrap());
                assert_eq!(find(&found, word).keys as u64, case.expected(i, "consumed").as_u64().unwrap(), "{}", case.id());
            }
            used.push(case.id());
        }
        assert_eq!(used.len(), 8, "{used:?}");
    }

    /// The rows of the table keep the order of LIME. The list can have more results.
    #[test]
    fn areas_query_and_runtime() {
        let mut used = Vec::new();
        for case in area(&["query", "runtime"]) {
            if case.keyboard().is_none() || case.has("dictionary") || case.has("related") {
                continue;
            }
            let mut input = String::new();
            for (i, step) in case.steps().iter().enumerate() {
                if let Some(keys) = step["type"].as_str() {
                    input += keys;
                } else if let Some(n) = step["backspace"].as_u64() {
                    input.truncate(input.len() - n as usize);
                } else {
                    break; // A pick needs the session.
                }
                if input.is_empty() {
                    continue;
                }
                let found = run(&case, case.rows(), &input);
                let expected = case.expected(i, "candidates");
                let mut last = None;
                for one in expected.as_array().unwrap() {
                    let (word, kind) = (one[0].as_str().unwrap(), one[2].as_str().unwrap());
                    // The typed keys are no result here. A single symbol starts no longer input.
                    if kind == "composing" || word == "ㄋ" {
                        continue;
                    }
                    let here = place(&found, word);
                    assert!(last < Some(here), "{} {input}: {word} in {:?}", case.id(), texts(&found));
                    last = Some(here);
                }
                if expected.as_array().unwrap().len() == 1 {
                    assert!(found.is_empty(), "{}", case.id());
                }
            }
            used.push(case.id());
        }
        assert_eq!(used.len(), 15, "{used:?}");
    }

    /// One more tone key or Space, for each input of the reference cases.
    #[test]
    fn one_extra_tone_key_keeps_the_correct_results() {
        let (mut idle, mut typed, mut replaced) = (0, 0, 0);
        for case in area(&["split", "query", "runtime", "settings", "session", "learning"]) {
            if case.keyboard().is_none() {
                continue;
            }
            let phonetic = case.table() == "phonetic";
            let mut input = String::new();
            for step in case.steps() {
                let mut rows = case.rows();
                if let Some(keys) = step["input"].as_str() {
                    input = keys.into();
                    let row = &step["split"];
                    rows.push((row["code"].as_str().unwrap().into(), row["word"].as_str().unwrap().into(), 0, 1));
                } else if let Some(keys) = step["type"].as_str() {
                    input += keys;
                } else if let Some(n) = step["backspace"].as_u64() {
                    input.truncate(input.len().saturating_sub(n as usize));
                } else {
                    input.clear(); // A pick or the end of the input. The next keys are a new input here.
                }
                if input.is_empty() {
                    continue;
                }
                let base = run(&case, rows.clone(), &input);
                let standard = plain(&remap(case.keyboard().unwrap(), &input));
                let is_tone = |key: char| phonetic && "3467 ".contains(key);
                for at in 1..=input.len() {
                    // Inside a syllable, a tone is another input. Only the end and a place after a tone matter.
                    let second = is_tone(standard[..at].chars().last().unwrap());
                    if at < input.len() && !second {
                        continue;
                    }
                    for key in "3467 ".chars() {
                        // The key of the user for this tone.
                        let raw = (' '..='~').find(|&k| crate::keys::standard(case.keyboard().unwrap(), k) == key).unwrap();
                        let more = format!("{}{raw}{}", &input[..at], &input[at..]);
                        let found = run(&case, rows.clone(), &more);
                        let name = format!("{} {more}", case.id());
                        // The table decides if the last character has this tone.
                        let fits = |c: &&Candidate| {
                            let word = plain(&c.text);
                            let Some(n) = c.cuts.last().filter(|_| phonetic && !second && c.keys == at) else { return false };
                            let code = &standard[at - n..at];
                            let with = if key == ' ' { code.to_string() } else { format!("{code}{key}") };
                            let last = word.chars().last().unwrap().to_string();
                            rows.iter().any(|row| row.0 == with && row.1 == last)
                                || (key == '7' && matches!(c.kind, Kind::Row | Kind::Phrase) && c.cuts.len() > 1)
                        };
                        let right: Vec<_> = base.iter().filter(fits).collect();
                        // A second tone replaces the first one if the table has a character with it.
                        let body = standard[..at].trim_end_matches(is_tone);
                        let last = |row: &&CaseRow| key != ' ' && row.0.ends_with(key) && row.1.chars().count() == 1 && body.ends_with(&row.0[..row.0.len() - 1]);
                        if second && rows.iter().find(last).is_some() {
                            let tone = body.len();
                            let one = format!("{}{raw}{}", &input[..tone], &input[at..]);
                            assert_eq!(texts(&found), texts(&run(&case, rows.clone(), &one)), "{name}");
                            replaced += 1;
                            continue;
                        }
                        if right.is_empty() {
                            assert_eq!(texts(&found), texts(&base), "{name}");
                            for (a, b) in base.iter().zip(&found) {
                                assert_eq!(a.kind, b.kind, "{name}");
                                let more = usize::from(phonetic && a.keys >= at);
                                assert_eq!(a.keys + more, b.keys, "{name}: {}", plain(&a.text));
                            }
                            idle += 1;
                        } else {
                            for one in right {
                                let here = find(&found, &plain(&one.text));
                                assert!(here.kind != Kind::Contrary && here.keys == at + 1, "{name}: {here:?}");
                            }
                            typed += 1;
                        }
                    }
                }
            }
        }
        println!("idle {idle}, typed {typed}, replaced {replaced}");
        assert!(idle > 100 && typed > 10 && replaced > 10, "idle {idle}, typed {typed}, replaced {replaced}");
    }
}

fn dual(keyboard: Keyboard) -> Dual<Fixed> {
    Dual { table: phonetic().0, keyboard }
}

/// 許氏 and 倚天 26 keys: the syllable tells which meaning of a key is right, also if the key can be a tone.
#[test]
fn a_key_with_two_meanings_gives_the_right_syllable() {
    // 你 su3, 好 cl3, 天 wu0 and a Space, 氣 fu4
    for (keyboard, hello, weather) in [(Keyboard::Hsu, "nefhwf", "tem vej"), (Keyboard::Eten26, "nejhzj", "tem vek")] {
        let run = |keys: &str| texts(&search(&mut model(), &mut dual(keyboard), keys).candidates());
        let same = |typed: &str, standard: &str| {
            assert_eq!(run(typed)[..2], texts(&search(&mut model(), &mut phonetic(), standard).candidates())[..2], "{keyboard:?} {standard}");
        };
        same(hello, "su3cl3");
        assert_eq!(run(weather)[0], "天氣", "{keyboard:?}");
        assert_eq!(run(&hello[..3])[..2], ["你", "妳"], "{keyboard:?}: the tone");
        // Without a tone, the characters of each tone are there.
        assert!(run(&hello[..2]).contains(&"呢".into()), "{keyboard:?}");
        let toneless: String = [&hello[..2], &hello[3..5]].concat();
        same(&toneless, "sucl");
        // A single key: the first meaning is first, also if it is a symbol.
        assert_eq!(run("n")[0], "ㄋ", "{keyboard:?}");
        assert!(run("m").contains(&"安".into()), "{keyboard:?}: the second meaning");
    }
}

/// The host learns with the reading and not with the typed keys.
#[test]
fn a_result_has_its_reading() {
    let mut codes = dual(Keyboard::Hsu);
    let mut known = Default::default();
    let mut read = |word: &str, keys: &str, cuts: &[usize]| {
        codes.code(&mut known, &wide(word), &wide(keys), cuts).unwrap().map(|code| plain(&code))
    };
    assert_eq!(read("你好", "nefhwf", &[3, 3]).as_deref(), Some("su3cl3"));
    assert_eq!(read("你好", "nehw", &[2, 2]).as_deref(), Some("sucl"));
    assert_eq!(read("天氣", "tem vej", &[4, 3]).as_deref(), Some("wu0 fu4"));
    assert_eq!(read("安", "m", &[1]).as_deref(), Some("0"));
    assert_eq!(read("ㄋ", "n", &[]).as_deref(), Some("s"));
    assert_eq!(read("妳好", "nehw", &[]).as_deref(), Some("sucl"), "a phrase of the table");
    assert_eq!(read("你好", "jen", &[3]), None);
}

/// Space is the first tone or without an effect, as with the standard keyboard.
#[test]
fn a_space_after_a_key_with_two_meanings() {
    let run = |keys: &str| texts(&search(&mut model(), &mut dual(Keyboard::Hsu), keys).candidates());
    assert_eq!(run("tem ")[0], "天");
    let other = search(&mut model(), &mut dual(Keyboard::Hsu), "tem ").candidates().into_iter().find(|one| plain(&one.text) == "田");
    assert_eq!(other.map(|one| one.kind), Some(Kind::Contrary), "the tone is known now");
    assert_eq!(run("nef "), run("nef"));
    assert_eq!(run("nehw "), run("nehw"), "no tone before it, so Space only picks");
    // A long input and unknown keys end without a result, and never with an error.
    run(&"jxl".repeat(60));
    run("nef,1!");
}
