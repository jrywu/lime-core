//! The rules of LIME 7 and DIME for flags. LIME 6 does not have them.
//! 1. The flag whose complete name is the typed word has a place at the start of the candidates.
//! 2. The complete word 國旗 finds only the flags of countries and regions.
//! 3. `USUAL_NAMES` has other usual names in Taiwan.
//! 4. 臺 and 台 are the same character, and also 祕 and 秘. This rule is for all emoji.
use super::*;
use std::collections::HashMap;

/// The complete names of the flags of countries and regions, without case, accents, spaces, and punctuation. The names of
/// `USUAL_NAMES` are there too.
pub(super) struct Names(HashMap<String, String>);

/// The names of the text file and their flags
pub(super) fn usual_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    USUAL_NAMES.lines().filter(|line| !line.starts_with(['#', '\u{feff}'])).map(|line| line.split_once('\t').unwrap())
}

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
        let names = each.flat_map(|(row, names)| names.map(|name| (letters(name), row.emoji.clone())));
        Self(names.chain(usual_names().map(|(name, flag)| (letters(name), flag.into()))).collect())
    }

    /// Is this emoji the flag of a country or region?
    pub(super) fn has(&self, emoji: &str) -> bool {
        self.0.values().any(|flag| flag == emoji)
    }

    /// Change a complete list of the candidates of LIME 6 as rule 1 says. `whole` is the number of the emoji that match a whole
    /// word. If there is none, the flag is the only one. This calculation uses only `fold` of the library.
    pub(super) fn change(&self, text: &str, mut list: Vec<String>, whole: usize, used: &[(&str, i64)]) -> Vec<String> {
        let Some(flag) = self.0.get(&letters(text)) else { return list };
        let leads = whole > 0 && list.first().is_some_and(|first| {
            first != flag && (!self.has(first) || used.iter().any(|(emoji, _)| emoji == first))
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

/// The names of the text file that the data does not have. The data has 台灣 for 臺灣 and 秘魯 for 祕魯.
const NEW_NAMES: usize = 17;

#[test]
fn each_flag_of_a_country_has_a_name_of_its_own() {
    let sources = sources();
    let flags: Vec<_> = sources.iter().filter(|row| names_of(row).is_some()).collect();
    assert_eq!((flags.len(), Names::new(&sources).0.len()), (262, 524 + NEW_NAMES));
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
    assert_eq!(count, 108);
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

/// The sentence about punctuation in lime_emoji.h
#[test]
fn punctuation_in_a_complete_name() {
    let host = Host::new();
    for text in ["「日本」", "日本！", "日本-"] {
        assert_eq!(candidates(&host, text), candidates(&host, "日本"), "{text}");
    }
    for text in ["Timor-Leste", "timor leste", "(Timor) Leste."] {
        assert_eq!(host.search(CANDIDATE, text, 1), ["🇹🇱"], "{text}");
    }
    assert_eq!(host.search(CANDIDATE, "日本", 2)[1], "🇯🇵");
    assert_ne!(host.search(CANDIDATE, "日-本", 2)[1], "🇯🇵");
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
    let sources = sources();
    let flags: Vec<_> = sources.iter().filter(|row| names_of(row).is_some()).map(|row| row.emoji.clone()).collect();
    for text in ["國旗", " 國旗 ", "國旗！", "「國旗」"] {
        assert_eq!((panel(&host, text), candidates(&host, text)), (flags.clone(), flags.clone()), "{text}");
    }
    // The other flags stay with 旗子.
    assert_eq!(without(&panel(&host, "旗子"), "🏳️‍⚧️"), flags);
    let others = ["🏳️‍⚧️", "🎏", "⛳", "🏁", "🚩", "🎌", "🏴", "🏳️"];
    assert!(others.iter().all(|emoji| candidates(&host, "旗子").contains(&emoji.to_string()) && !flags.contains(&emoji.to_string())));
    // It is one word of several here.
    assert_eq!((panel(&host, "國旗 日本"), panel(&host, "國旗 韓國")), (vec!["🇯🇵".to_string()], vec!["🇰🇷".to_string()]));
    assert_eq!(candidates(&host, "國旗 國中")[..262], flags);
    assert_eq!(candidates(&host, "國旗 國中")[262..], candidates(&host, "國中"));
    for text in ["國", "國中", "國語", "國際", "國旗隊", "國_旗"] {
        assert!(!candidates(&host, text).contains(&"🇹🇼".to_string()), "{text}");
    }
    assert!(panel(&host, "國旗隊").is_empty() && panel(&host, "升國旗").is_empty());
    // A device that shows no flag of a country has no result. The emoji of 國 do not come.
    host.show_only(&no_country(&sources));
    assert!(candidates(&host, "國旗").is_empty() && panel(&host, "國旗").is_empty());
}

/// Each name of the text file finds its flag, and only the complete name counts.
#[test]
fn the_other_usual_names() {
    let (sources, host) = (sources(), Host::new());
    let order = order(&sources);
    assert_eq!(usual_names().map(|(name, _)| name).collect::<HashSet<_>>().len(), NEW_NAMES + 2);
    let words = words(&sources);
    for (name, flag) in usual_names() {
        assert!(sources.iter().any(|row| row.emoji == flag && names_of(row).is_some()), "{name}");
        if let Some(word) = [("臺灣", "台灣"), ("祕魯", "秘魯")].iter().find(|(new, _)| *new == name).map(|(_, word)| word) {
            assert_eq!((candidates(&host, name), panel(&host, name)), (candidates(&host, word), panel(&host, word)), "{name}");
            continue;
        }
        // No other emoji has the word, so the flag is the first one.
        assert!(!words.iter().any(|word| word.starts_with(name)), "{name}");
        let first: String = name.chars().take(1).collect();
        let old = panel(&host, &first);
        // The flag comes first, and then the emoji of the first character.
        let wanted: Vec<_> = std::iter::once(flag.to_string()).chain(without(&old, flag)).collect();
        for text in [name.to_string(), format!("「{name}」"), format!(" {name}！")] {
            assert_eq!((candidates(&host, &text), panel(&host, &text)), (wanted.clone(), vec![flag.to_string()]), "{text}");
        }
        assert_eq!(host.search(CANDIDATE, name, 1), [flag]);
        // Only the complete name counts.
        let longer = format!("{name}人");
        assert_eq!((candidates(&host, &longer), panel(&host, &longer)), (of_lime_6(&host, &longer, &order).0, vec![]), "{longer}");
    }
    // A flag that the user picked does not come for the other words with the first character of a name.
    host.set_used(&[("🇹🇼", 2), ("🇰🇷", 1)]);
    for text in ["中", "中午", "中華", "大", "大家", "大韓", "韓", "韓劇"] {
        assert!(!candidates(&host, text).iter().any(|emoji| ["🇹🇼", "🇰🇷"].contains(&emoji.as_str())), "{text}");
    }
    assert_eq!(host.search(CANDIDATE, "中華民國", 2), ["🇹🇼", "🫠"]);
    host.set_used(&[]);
    host.show_only(&no_country(&sources));
    let names = Names::new(&sources);
    for (name, _) in usual_names() {
        let found = [panel(&host, name), candidates(&host, name)].concat();
        assert!(!found.iter().any(|emoji| names.has(emoji)), "{name}");
    }
}

#[test]
fn two_forms_of_one_character() {
    let (sources, host) = (sources(), Host::new());
    assert_eq!(candidates(&host, "臺灣"), ["🧋", "🇹🇼", "🕎"]);
    assert!(panel(&host, "神祕").contains(&"👤".to_string()) && panel(&host, "祕密").contains(&"㊙️".to_string()));
    let words = words(&sources);
    for (character, other, count) in [('台', "臺", 3), ('秘', "祕", 4)] {
        assert!(!words.iter().any(|word| word.contains(other)));
        let texts: Vec<_> = words.iter().filter(|word| word.contains(character)).cloned().collect();
        assert_eq!(texts.len(), count, "{texts:?}");
        for text in texts.into_iter().chain([character.to_string(), format!("{character}北"), format!("舞{character}")]) {
            let new = text.replace(character, other);
            assert_eq!((candidates(&host, &new), panel(&host, &new)), (candidates(&host, &text), panel(&host, &text)), "{new}");
        }
    }
}
