use super::*;
use crate::entry::Rows;
use std::cell::RefCell;

/// The rows of `ngram` in memory: context, word, and entry
#[derive(Default)]
pub(super) struct Memory {
    pub(super) rows: Vec<(String, String, Entry)>,
    pub(super) blocked: Vec<String>,
    /// The decisions of the user: the first text, the second text, and true for a deleted pair
    pub(super) decided: Vec<(String, String, bool)>,
    /// The order of the rows must have no effect.
    pub(super) reverse: bool,
    scans: RefCell<usize>,
}

pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn narrow(text: &[u16]) -> String {
    String::from_utf16(text).unwrap()
}

impl Memory {
    pub(super) fn row(&mut self, context: &str, word: &str, base: f64, uses: i32, order: i32) {
        self.rows.push((context.into(), word.into(), Entry { base, uses, order }));
    }
}

impl Dictionary for Memory {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        let word = narrow(word);
        Ok(self.rows.iter().find(|row| row.0.is_empty() && row.1 == word).map_or(Entry::default(), |row| row.2))
    }

    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        *self.scans.borrow_mut() += 1;
        let (context, head) = (narrow(context), narrow(head));
        let fits = |row: &&(String, String, Entry)| row.0 == context && row.1.starts_with(&head) && (row.1 != head || !context.is_empty());
        let mut rows: Rows = self.rows.iter().filter(fits).map(|row| (wide(&row.1), row.2)).collect();
        if self.reverse {
            rows.reverse();
        }
        Ok(rows)
    }

    fn blocked(&self, phrase: &[u16]) -> bool {
        self.blocked.contains(&narrow(phrase))
    }

    fn decisions(&mut self, first: &[u16]) -> Result<Vec<(Vec<u16>, bool)>> {
        let first = narrow(first);
        Ok(self.decided.iter().filter(|one| one.0 == first).map(|one| (wide(&one.1), one.2)).collect())
    }
}

pub(super) fn model() -> Memory {
    let mut db = Memory::default();
    for (context, word, base) in [
        ("", "電", -4.0), ("", "電話", -3.0), ("", "電腦", -3.2), ("", "電影院", -4.0),
        ("電", "的", -0.5), ("電", "話", -0.6),
        ("", "中華", -3.0), ("", "中華民國", -2.5), ("", "華", -4.5), ("", "華人", -4.0),
        ("中華", "電信", -0.4), ("中華", "民國", -1.5), ("華", "山", -0.2),
        ("", "的", -1.0), ("", "的確", -4.0), ("的", "人", -1.5), ("的", "時候", -1.7),
        // These rows are data of 智慧選字.
        ("@wu0", "天", -1.0), ("~電", "視", -1.0), ("電", "@2u04:墊", -0.1),
    ] {
        db.row(context, word, base, 0, 0);
    }
    db
}

fn list(db: &mut Memory, text: &str, last: usize, pairs: &[Pair]) -> Vec<(String, usize, i32)> {
    let found = find(db, &wide(text), last, pairs, 1000).unwrap();
    found.into_iter().map(|one| (narrow(&one.text), one.before, one.kind)).collect()
}

fn texts(db: &mut Memory, text: &str, last: usize, pairs: &[Pair]) -> Vec<String> {
    list(db, text, last, pairs).into_iter().map(|one| one.0).collect()
}

pub(super) fn pair(word: &str, before: usize, uses: i32) -> Pair {
    Pair { word: wide(word), before, uses }
}

#[test]
fn completions_come_first_after_a_character_that_is_seldom_a_word() {
    let mut db = model();
    // 話 is a completion and a next word. It comes one time, with both kinds.
    let kinds = COMPLETION | FOLLOWING;
    let wanted = [("話", kinds), ("腦", COMPLETION), ("影院", COMPLETION), ("的", FOLLOWING)];
    assert_eq!(list(&mut db, "電", 1, &[]), wanted.map(|(text, kind)| (text.to_string(), 1, kind)));
    // 的 is nearly always a complete word.
    assert_eq!(texts(&mut db, "的", 1, &[]), ["人", "時候", "確"]);
}

#[test]
fn next_words_come_first_after_a_selected_word() {
    let mut db = model();
    // The result of the longest end comes first. 國 as a completion of 中華民 has no row.
    assert_eq!(texts(&mut db, "中華", 0, &[]), ["民國", "電信", "人", "山"]);
    assert_eq!(texts(&mut db, "中華", 1, &[]), ["民國", "電信", "人", "山"]);
    // 華 is a part of the selected word. So 華人 comes last.
    assert_eq!(texts(&mut db, "中華", 2, &[]), ["電信", "民國", "山", "人"]);
    assert_eq!(texts(&mut db, "大中華", 3, &[]), ["電信", "民國", "山", "人"]);
    assert_eq!(texts(&mut db, "大中華", 2, &[]), ["電信", "民國", "山", "人"]);
}

/// The user chose 天氣, 天下, and 天空 before. After the word 今天, they come after all other results.
#[test]
fn a_learned_completion_inside_the_selected_word_comes_last() {
    let mut db = Memory::default();
    for (context, word, base, uses, order) in [
        ("", "今天", -3.0, 9, 0), ("今天", "下午", -1.0, 0, 0), ("今天", "是", -1.5, 0, 0), ("", "今天下", -5.0, 1, 0),
        ("", "天", -3.0, 0, 0), ("", "天氣", -3.5, 3, 0), ("", "天下", -3.6, 2, 0), ("", "天空", -3.4, 0, 0), ("", "天台", -100.0, 0, -1),
        ("天", "氣", -1.0, 0, 0), ("天", "的", -0.5, 0, 0), ("天", "後", -2.0, 4, 0),
    ] {
        db.row(context, word, base, uses, order);
    }
    // 下 completes the selected word itself, so its use counts. 氣 is also a next word of 天 in the model. The use of 天氣 stays in its
    // kind and gives it no better place.
    let wanted = [
        ("下", 2, LEARNED | COMPLETION), ("後", 1, LEARNED | FOLLOWING), ("下午", 2, FOLLOWING), ("是", 2, FOLLOWING),
        ("的", 1, FOLLOWING), ("氣", 1, LEARNED | COMPLETION | FOLLOWING), ("台", 1, OWN | COMPLETION), ("空", 1, COMPLETION),
    ];
    assert_eq!(list(&mut db, "今天", 2, &[]), wanted.map(|(text, before, kind)| (text.to_string(), before, kind)));
    // Single characters: nobody knows the word, so the learned results come first.
    assert_eq!(texts(&mut db, "今天", 1, &[])[..5], ["下", "後", "氣", "台", "下午"]);
}

#[test]
fn only_the_chinese_characters_at_the_end_count() {
    let mut db = model();
    let wanted = texts(&mut db, "中華", 0, &[]);
    for text in ["，中華", "abc中華", "天。中華", "\u{fffd}中華", "⼀中華"] {
        assert_eq!(texts(&mut db, text, 0, &[]), wanted, "{text}");
    }
    for text in ["", "中華，", "中華 ", "中華a", "ㄉ", "⼀", "😀"] {
        *db.scans.borrow_mut() = 0;
        assert_eq!(list(&mut db, text, 0, &[pair("民國", 2, 5)]), [], "{text}");
        assert_eq!(*db.scans.borrow(), 0);
    }
    // At most eight characters, and a character outside the BMP is one character.
    assert_eq!(ends(&wide("一二三四五六七八九十")).iter().map(|end| narrow(end)).collect::<Vec<_>>()[0], "三四五六七八九十");
    assert_eq!(ends(&wide("a𠀀中")), [wide("𠀀中"), wide("中")]);
    db.row("", "𠀀中", -4.0, 0, 0);
    assert_eq!(list(&mut db, "𠀀", 1, &[]), [("中".into(), 1, COMPLETION)]);
    // A half of a surrogate pair ends the text.
    assert_eq!(ends(&[0xdc00, 0x4e2d]), [&[0x4e2d][..]]);
    assert!(ends(&[0x4e2d, 0xd840]).is_empty());
}

#[test]
fn the_groups_have_their_order() {
    let mut db = model();
    db.row("", "電梯", -100.0, 2, 0);
    db.row("電", "動", -100.0, 5, 0);
    db.row("", "電鍋", -100.0, 0, -1);
    db.row("", "電子郵件：a", -100.0, 0, 2);
    db.row("", "電池", -100.0, 0, 1);
    // A supplied word that the user used
    db.rows.iter_mut().find(|row| row.1 == "電影院").unwrap().2.uses = 2;
    let pairs = [pair("燈", 1, 0), pair("費", 1, 3), pair("器", 1, 0), pair("遠", 2, 9), pair("空", 0, 9)];
    let wanted = [
        ("動", LEARNED | FOLLOWING), ("費", LEARNED | FOLLOWING), ("影院", LEARNED | COMPLETION), ("梯", LEARNED | COMPLETION),
        ("燈", OWN | FOLLOWING), ("器", OWN | FOLLOWING),
        ("池", OWN | COMPLETION), ("子郵件：a", OWN | COMPLETION), ("鍋", OWN | COMPLETION),
        ("話", COMPLETION | FOLLOWING), ("腦", COMPLETION), ("的", FOLLOWING),
    ];
    assert_eq!(list(&mut db, "電", 1, &pairs), wanted.map(|(text, kind)| (text.to_string(), 1, kind)));
}

#[test]
fn a_longer_end_comes_first_in_each_group() {
    let mut db = model();
    db.row("華", "僑", -100.0, 50, 0);
    let found = list(&mut db, "中華", 2, &[pair("隊", 2, 1), pair("航", 1, 90), pair("電信", 1, 3)]);
    let found: Vec<_> = found.iter().map(|(text, before, kind)| (text.as_str(), *before, *kind)).collect();
    // The model has 電信 after 中華, but the user used it after 華. The best place counts.
    let wanted = [
        ("隊", 2, LEARNED | FOLLOWING), ("航", 1, LEARNED | FOLLOWING), ("僑", 1, LEARNED | FOLLOWING),
        ("電信", 1, LEARNED | FOLLOWING), ("民國", 2, COMPLETION | FOLLOWING), ("山", 1, FOLLOWING), ("人", 1, COMPLETION),
    ];
    assert_eq!(found, wanted);
}

#[test]
fn no_result_makes_a_removed_phrase() {
    let pairs = [pair("話", 1, 9), pair("信", 1, 9)];
    let mut db = model();
    db.blocked = vec!["電話".into(), "影院".into()];
    // 話 is not there as a completion, as a next word, or as a pair of the host. 影院 is a removed phrase itself.
    assert_eq!(texts(&mut db, "電", 1, &pairs), ["信", "腦", "的"]);
    // The phrase starts before the end that gives the result.
    db.row("", "來電", -4.0, 0, 0);
    db.blocked = vec!["來電腦".into()];
    assert_eq!(texts(&mut db, "來電", 1, &[]), ["話", "影院", "的"]);
    // Another phrase that only starts with the removed one stays.
    db.blocked = vec!["電影".into()];
    assert!(texts(&mut db, "電", 1, &[]).contains(&"影院".to_string()));
}

#[test]
fn a_limit_only_cuts_the_list() {
    let mut db = model();
    let all = find(&mut db, &wide("中華"), 2, &[], 1000).unwrap();
    for limit in 1..=all.len() + 1 {
        assert_eq!(find(&mut db, &wide("中華"), 2, &[], limit).unwrap(), all[..limit.min(all.len())]);
    }
}

#[test]
fn rows_without_a_score_have_no_effect() {
    let mut db = model();
    let before = list(&mut db, "電", 1, &[]);
    // A row with the mark -3, and a row whose uses were set to 0
    db.row("", "電燈", -100.0, 0, 0);
    db.row("電", "燈", -100.0, 0, 0);
    assert_eq!(list(&mut db, "電", 1, &[]), before);
}

/// The texts that the user used after 電: no character and no meaning keeps one out. The last ones are no text of the user: a
/// correction, a wrong row, and rows without a use.
const USED: [(&str, i32); 16] = [
    ("墊\n", 99), ("，", 12), ("……", 11), ("!?", 10), ("🌞", 9), ("❤️", 8), ("OK", 7), ("5G網路", 6), ("好！", 5), ("Ａ", 4), ("$$", 3), (" ", 2),
    ("@2u04:墊", 99), ("+墊", 99), ("OFF", 0), ("。", 0),
];

/// Each search shows each text that the user used, in the kinds of a pair and of a phrase.
#[test]
fn a_used_text_can_have_each_character() {
    let search: [fn(&mut Memory, &[u16], usize, &[Pair], usize) -> Result<Vec<Next>>; 2] = [find, weighed::find];
    let wanted: Vec<_> = USED[..12].iter().map(|(word, _)| *word).collect();
    for find in search {
        let own = |db: &mut Memory, text: &str| -> Vec<String> {
            let found = find(db, &wide(text), 1, &[], 1000).unwrap();
            found.iter().filter(|one| one.kind & LEARNED != 0).map(|one| narrow(&one.text)).collect()
        };
        let mut db = model();
        for (word, uses) in USED {
            db.row("電", word, -100.0, uses, 0);
        }
        assert_eq!(own(&mut db, "電"), wanted);
        // The user deleted a pair, and a phrase that a result would make.
        db.decided = vec![("電".into(), "，".into(), true)];
        db.blocked = vec!["電OK".into()];
        let rest: Vec<_> = wanted.iter().filter(|word| !["，", "OK"].contains(word)).copied().collect();
        assert_eq!(own(&mut db, "電"), rest);

        // Phrases: 卡拉OK after 卡拉. A reserved sign inside a phrase has no meaning.
        let mut db = model();
        for (word, uses) in [("卡拉OK", 5), ("卡拉，", 4), ("卡拉-好", 3), ("卡拉\u{7}", 9), ("卡拉B", 0)] {
            db.row("", word, -100.0, uses, 0);
        }
        db.row("", "卡拉C", -100.0, 0, -1);
        assert_eq!(own(&mut db, "卡拉"), ["\u{7}", "OK", "，", "-好"]);
        assert!(find(&mut db, &wide("卡拉"), 2, &[], 1000).unwrap().iter().any(|one| narrow(&one.text) == "C" && one.kind & OWN != 0));
        db.blocked = vec!["卡拉OK".into()];
        assert_eq!(own(&mut db, "卡拉"), ["\u{7}", "，", "-好"]);
    }
}

/// A model can have rows for the start and the end of a sentence. They are no text, but a text of the model can have each character.
#[test]
fn a_row_of_the_model_can_have_each_character() {
    let mut db = model();
    for (context, word) in [("天", "$$"), ("天", "^^"), ("天", "^#a"), ("天", "3C店"), ("", "天B")] {
        db.row(context, word, -1.0, 0, 0);
    }
    for found in [find(&mut db, &wide("天"), 1, &[], 10).unwrap(), weighed::find(&mut db, &wide("天"), 1, &[], 10).unwrap()] {
        let mut found: Vec<_> = found.iter().map(|one| narrow(&one.text)).collect();
        found.sort();
        assert_eq!(found, ["3C店", "B"]);
    }
}

/// A slow search with the text of the rules only. It has no structure of the real one.
fn simple(db: &Memory, text: &str, last: usize, pairs: &[Pair]) -> Vec<String> {
    let text: Vec<char> = text.chars().collect();
    let mut all: Vec<(i32, i32, i32, i64, f64, f64, String)> = Vec::new();
    for before in 1..=text.len().min(8) {
        let end: String = text[text.len() - before..].iter().collect();
        let known = |context: &str, word: &str| db.rows.iter().find(|r| r.0 == context && r.1 == word).map(|r| r.2);
        let p = |e: Entry| if e.base > -100.0 { 10f64.powf(e.base) } else { 0.0 };
        let family: f64 = db.rows.iter().filter(|r| r.0.is_empty() && r.1.starts_with(&end)).map(|r| p(r.2)).sum();
        let whole = known("", &end).map_or(0.0, p);
        let mut words: Vec<String> = db.rows.iter().filter(|r| r.0.is_empty() && r.1.starts_with(&end)).map(|r| r.1[end.len()..].to_string()).collect();
        words.extend(db.rows.iter().filter(|r| r.0 == end).map(|r| r.1.clone()));
        words.extend(pairs.iter().filter(|one| one.before == before).map(|one| narrow(&one.word)));
        words.retain(|word| !word.is_empty());
        words.sort();
        words.dedup();
        for word in words {
            let completion = known("", &format!("{end}{word}"));
            let following = known(&end, &word);
            let place = pairs.iter().position(|one| one.before == before && narrow(&one.word) == word);
            let uses = [completion.map(|e| e.uses), following.map(|e| e.uses), pairs.iter().filter(|one| one.before == before && narrow(&one.word) == word).map(|one| one.uses).max()];
            let next = uses[1..].iter().flatten().max().copied();
            let mut uses = uses.into_iter().flatten().max().unwrap_or(0);
            let mut order = completion.map_or(0, |e| e.order);
            let score = |e: Option<Entry>| e.filter(|e| e.base > -100.0);
            if uses == 0 && order == 0 && place.is_none() && score(completion).is_none() && score(following).is_none() {
                continue;
            }
            let a = score(completion).map_or(0.0, |e| p(e) / family);
            let b = score(following).map_or(0.0, |e| p(e) * whole / family);
            let base = |e: Option<Entry>| e.map_or(-100.0, |e| e.base);
            let (mut value, mut best) = (a.max(b), base(completion).max(base(following)));
            let inside = last >= 2 && before < last;
            // A next word is a row that has a score or a use, or a pair of the host.
            let follows = place.is_some() || following.is_some_and(|e| e.base > -100.0 || e.uses > 0);
            if inside && follows {
                (uses, order) = (next.unwrap_or(0), 0);
            }
            let (mut group, step, number) = if uses > 0 {
                (0, 0, -i64::from(uses))
            } else if let Some(place) = place {
                (1, 0, place as i64)
            } else if order > 0 {
                (1, 1, i64::from(order))
            } else if order < 0 {
                (1, 2, 0)
            } else if last >= before && last >= 2 {
                if score(following).is_some() {
                    (value, best) = (b, base(following));
                }
                (2, i32::from(score(following).is_none()), 0)
            } else {
                (2, 0, 0)
            };
            if inside && !follows {
                group += 3;
            }
            let removed = (1..=text.len().min(8)).any(|n| db.blocked.contains(&format!("{}{word}", text[text.len() - n..].iter().collect::<String>())));
            if !removed && !db.blocked.contains(&word) {
                all.push((group, -(before as i32), step, number, -value, -best, word));
            }
        }
    }
    // The two searches add the numbers in a different order. So a very small difference is no difference.
    let rounded = |value: f64| ((-value).ln() * -1e9).round();
    all.sort_by(|a, b| (a.0, a.1, a.2, a.3).cmp(&(b.0, b.1, b.2, b.3)).then(rounded(a.4).total_cmp(&rounded(b.4))).then(a.5.total_cmp(&b.5)).then(a.6.cmp(&b.6)));
    let mut result: Vec<String> = Vec::new();
    for one in all {
        if !result.contains(&one.6) {
            result.push(one.6);
        }
    }
    result
}

#[test]
fn a_simple_search_gives_the_same_lists() {
    let mut seed = 7u64;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let characters: Vec<char> = "天地人你𠀀".chars().collect();
    for round in 0..600 {
        let text = |random: &mut dyn FnMut(usize) -> usize, most: usize| -> String {
            (0..=random(most)).map(|_| characters[random(characters.len())]).collect()
        };
        let mut db = Memory { reverse: round % 2 == 1, ..Memory::default() };
        for _ in 0..60 {
            let context = if random(2) == 0 { String::new() } else { text(&mut random, 2) };
            let word = text(&mut random, 4);
            if db.rows.iter().any(|row| row.0 == context && row.1 == word) {
                continue;
            }
            let base = if random(5) == 0 { -100.0 } else { -(random(4000) as f64) / 700.0 };
            let uses = if random(6) == 0 { random(3) as i32 } else { 0 };
            let order = if context.is_empty() && random(8) == 0 { random(4) as i32 - 1 } else { 0 };
            db.row(&context, &word, base, uses, order);
        }
        db.blocked = (0..random(4)).map(|_| text(&mut random, 3)).filter(|word| word.chars().count() > 1).collect();
        let pairs: Vec<_> = (0..random(5)).map(|_| pair(&text(&mut random, 2), random(4), random(3) as i32)).collect();
        let committed = text(&mut random, 10);
        let last = random(4);
        let found = texts(&mut db, &committed, last, &pairs);
        assert_eq!(found, simple(&db, &committed, last, &pairs), "{round} {committed} {last}");
    }
}
