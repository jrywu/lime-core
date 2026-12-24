//! The two rules of LIME 7 and DIME for flags. LIME 6 does not have them.
//! 1. The flag whose complete name is the typed word has a place at the start of the candidates.
//! 2. The complete word 國旗 counts as 旗子.
use super::*;
use std::collections::HashMap;

/// The complete names of the flags of countries and regions, without case, accents, spaces, and punctuation
pub(super) struct Names(HashMap<String, String>);

fn letters(text: &str) -> String {
    text.chars().filter(|letter| letter.is_alphanumeric()).flat_map(fold).collect()
}

/// The English and the Chinese name of a flag, from the text file of the names
fn names_of(row: &Source) -> Option<[&str; 2]> {
    Some([row.names[0].strip_prefix("flag: ")?, row.names[1].strip_prefix("旗子：")?])
}

impl Names {
    pub(super) fn new(sources: &[Source]) -> Self {
        let each = sources.iter().filter_map(|row| Some((row, names_of(row)?)));
        Self(each.flat_map(|(row, names)| names.map(|name| (letters(name), row.emoji.clone()))).collect())
    }

    /// Change a complete list of the candidates of LIME 6 as rule 1 says. `whole` is the number of the emoji that match a whole
    /// word. If there is none, the flag is the only one. This calculation uses only `fold` of the library.
    pub(super) fn change(&self, text: &str, mut list: Vec<String>, whole: usize, used: &[(&str, i64)]) -> Vec<String> {
        let Some(flag) = self.0.get(&letters(text)) else { return list };
        let leads = whole > 0 && list.first().is_some_and(|first| {
            let other_flag = self.0.values().any(|emoji| emoji == first);
            first != flag && (!other_flag || used.iter().any(|(emoji, _)| emoji == first))
        });
        list.retain(|emoji| emoji != flag);
        list.insert(usize::from(leads), flag.clone());
        list
    }
}

/// The candidates by the rule of LIME 6, from the lists of the panel, and the number of the emoji of the whole words. The panel
/// does not have rule 1.
fn of_lime_6(host: &Host, text: &str, order: &HashMap<&str, usize>) -> (Vec<String>, usize) {
    let words = text.split_whitespace().map(|word| word.chars().filter(|&ch| ch == '_' || ch.is_alphanumeric()).collect::<String>());
    let words: Vec<_> = words.filter(|word| word.len() != 1 || !word.as_bytes()[0].is_ascii_alphabetic()).collect();
    let firsts = words.iter().filter(|word| word.chars().count() > 1).filter_map(|word| word.chars().next());
    let firsts: Vec<_> = firsts.filter(|&first| is_chinese(first)).map(String::from).collect();
    let (mut list, mut whole) = (Vec::<String>::new(), None);
    for group in [&words, &firsts] {
        let mut found: Vec<_> = group.iter().flat_map(|word| panel(host, word)).filter(|emoji| !list.contains(emoji)).collect();
        found.sort_by_key(|emoji| order[emoji.as_str()]);
        found.dedup();
        list.extend(found);
        whole.get_or_insert(list.len());
    }
    (list, whole.unwrap())
}

fn order(sources: &[Source]) -> HashMap<&str, usize> {
    sources.iter().zip(0..).map(|(row, place)| (row.emoji.as_str(), place)).collect()
}

/// The rows without the flags of countries and regions
fn no_country(sources: &[Source]) -> HashSet<String> {
    sources.iter().filter(|row| names_of(row).is_none()).map(|row| row.emoji.clone()).collect()
}

#[test]
fn each_flag_of_a_country_has_a_name_of_its_own() {
    let sources = sources();
    let flags: Vec<_> = sources.iter().filter(|row| names_of(row).is_some()).collect();
    assert_eq!((flags.len(), Names::new(&sources).0.len()), (262, 524));
    assert!(flags.iter().all(|row| row.group == 8));
    // Both beginnings are always together, so one of them alone gives the same rows.
    assert!(sources.iter().all(|row| row.names[0].starts_with("flag: ") == row.names[1].starts_with("旗子：")));
}

#[test]
fn the_test_list() {
    let sources = sources();
    let mut count = 0;
    for line in include_str!("../../../txt/emoji_flag_cases.txt").lines().filter(|line| !line.starts_with(['#', '\u{feff}'])) {
        let [list, text, used, hidden, wanted] = line.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let host = Host::new();
        let used: Vec<_> = used.split(' ').filter(|&emoji| emoji != "-").zip((1..100).rev()).collect();
        host.set_used(&used);
        if hidden == "flags" {
            host.show_only(&no_country(&sources));
        }
        let mode = if list == "panel" { PANEL } else { CANDIDATE };
        let found = host.search(mode, text, 8).join(" ");
        assert_eq!(if found.is_empty() { "-" } else { &found }, wanted, "{line}");
        count += 1;
    }
    assert_eq!(count, 60);
}

#[test]
fn each_complete_name_shows_its_flag() {
    let (sources, host) = (sources(), Host::new());
    let (names, order) = (Names::new(&sources), order(&sources));
    let mut moved = 0;
    for row in &sources {
        for name in names_of(row).into_iter().flatten() {
            let (old, whole) = of_lime_6(&host, name, &order);
            let wanted = names.change(name, old.clone(), whole, &[]);
            for text in [name.to_string(), name.to_uppercase(), format!(" {name} ")] {
                assert_eq!(candidates(&host, &text), wanted, "{text}");
            }
            let place = wanted.iter().position(|emoji| *emoji == row.emoji).unwrap();
            assert!(place < 2, "{name}");
            // The other emoji keep their order.
            assert_eq!(without(&wanted, &row.emoji), without(&old, &row.emoji), "{name}");
            // A shorter list is the start of a longer one. A list with one emoji has the first one only.
            for limit in 0..10 {
                assert_eq!(host.search(CANDIDATE, name, limit), wanted[..limit.min(wanted.len())], "{name} {limit}");
            }
            moved += usize::from(old != wanted);
        }
    }
    println!("{moved} of 524 names have another list than in LIME 6");
    assert!((60..100).contains(&moved), "{moved}");
}

fn without(list: &[String], emoji: &str) -> Vec<String> {
    list.iter().filter(|one| *one != emoji).cloned().collect()
}

#[test]
fn a_flag_that_the_device_cannot_show_has_no_place() {
    let (sources, host) = (sources(), Host::new());
    let order = order(&sources);
    let shown = no_country(&sources);
    let old: Vec<_> = sources.iter().flat_map(names_of).flatten().map(|name| (name, of_lime_6(&host, name, &order).0)).collect();
    host.show_only(&shown);
    for (name, old) in old {
        let wanted: Vec<_> = old.into_iter().filter(|emoji| shown.contains(emoji)).collect();
        assert_eq!(candidates(&host, name), wanted, "{name}");
    }
    // Only one flag is missing. The other flags keep their order.
    host.show_only(&sources.iter().map(|row| row.emoji.clone()).filter(|emoji| emoji != "🇺🇸").collect());
    assert_eq!(host.search(CANDIDATE, "美國", 2), ["🇺🇲", "💅"]);
}

/// Each word of the data, each beginning of it, and each word with 國. Only a complete name and 國旗 have another list.
#[test]
fn all_other_words_stay() {
    let sources = sources();
    let (names, order) = (Names::new(&sources), order(&sources));
    let mut texts: BTreeSet<String> = words(&sources);
    texts.extend(texts.clone().iter().map(|word| word.chars().take(2).collect()));
    texts.extend(texts.clone().iter().filter(|word| word.chars().all(is_chinese)).map(|word| format!("國{word}")));
    let texts: Vec<_> = texts.into_iter().filter(|text| !names.0.contains_key(&letters(text)) && text != "國旗").collect();
    assert!(texts.len() > 10_000);
    std::thread::scope(|scope| {
        for part in texts.chunks(texts.len().div_ceil(4)) {
            let order = &order;
            scope.spawn(move || {
                let host = Host::new();
                part.iter().for_each(|text| assert_eq!(candidates(&host, text), of_lime_6(&host, text, order).0, "{text}"));
            });
        }
    });
}

#[test]
fn the_complete_word_for_a_national_flag() {
    let host = Host::new();
    let flags = panel(&host, "旗子");
    assert_eq!(flags.len(), 263);
    for text in ["國旗", " 國旗 ", "國旗！", "「國旗」"] {
        assert_eq!((panel(&host, text), candidates(&host, text)), (flags.clone(), candidates(&host, "旗子")), "{text}");
    }
    // It is one word of several here.
    assert_eq!(panel(&host, "國旗 日本"), panel(&host, "旗子 日本"));
    for text in ["國", "國中", "國語", "國際", "國旗隊", "國_旗"] {
        assert!(!candidates(&host, text).contains(&"🇹🇼".to_string()), "{text}");
    }
    assert!(panel(&host, "國旗隊").is_empty() && panel(&host, "升國旗").is_empty());
}
