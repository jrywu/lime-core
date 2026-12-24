//! Released LIME searches with the full-text search of SQLite: FTS4 on Android, FTS5 on the iPhone. These tests make the
//! same tables from the names and tags of emojibase, and they compare both searches with the C functions. The queries
//! are the queries of LimeDB.java and LimeDB.swift. `check` describes the comparison of the new order of the candidates.
use super::flags::{Names, usual_names};
use super::*;
use crate::common::run;
use crate::sqlite::Connection;

const FTS4: &str = "CREATE VIRTUAL TABLE emoji_fts USING fts4(name_en,name_tw,tags_en,tags_tw,
    tokenize=unicode61 \"remove_diacritics=1\",content=emoji_data)";
const FTS5: &str = "CREATE VIRTUAL TABLE emoji_fts USING fts5(name_en,name_tw,tags_en,tags_tw,
    content='emoji_data',content_rowid='rowid',tokenize='unicode61 remove_diacritics 1')";

/// No limit, for SQLite
const ALL: usize = 1_000_000;

struct Lime {
    db: Connection,
    name: &'static str,
}

impl Lime {
    /// The tables of LIME. A Windows version can lack a search.
    fn new(name: &'static str, fill: impl FnOnce(&mut Connection)) -> Option<Self> {
        let mut db = Connection::create(":memory:").unwrap();
        run(&db, "CREATE TABLE emoji_data(value TEXT PRIMARY KEY,sort_order INTEGER,name_en TEXT,name_tw TEXT,tags_en TEXT,tags_tw TEXT)").unwrap();
        run(&db, "CREATE TABLE emoji_user(value TEXT PRIMARY KEY,last_used INTEGER,use_count INTEGER NOT NULL DEFAULT 0)").unwrap();
        run(&db, "BEGIN").unwrap();
        fill(&mut db);
        run(&db, "COMMIT").unwrap();
        let made = run(&db, if name == "FTS4" { FTS4 } else { FTS5 });
        if cfg!(windows) && made.is_err() {
            println!("This Windows has no {name}.");
            return None;
        }
        made.unwrap();
        run(&db, "INSERT INTO emoji_fts(emoji_fts) VALUES('rebuild')").unwrap();
        Some(Self { db, name })
    }

    fn of_sources(name: &'static str, sources: &[Source]) -> Option<Self> {
        Self::new(name, |db| {
            for (row, order) in sources.iter().zip(1..) {
                let [english, chinese] = &row.tags;
                // LIME also adds each Chinese character of a tag.
                let single = chinese.iter().flat_map(|tag| tag.chars()).filter(|&ch| is_chinese(ch)).map(String::from);
                let chinese: Vec<_> = chinese.iter().cloned().chain(single).collect();
                let values = [&row.emoji, &format!("{order}"), &row.names[0], &row.names[1], &english.join("|"), &chinese.join("|")];
                let values = values.map(|value| value.encode_utf16().collect::<Vec<_>>());
                let values: Vec<_> = values.iter().map(Vec::as_slice).collect();
                db.query(c"INSERT INTO emoji_data VALUES(?1,CAST(?2 AS INTEGER),?3,?4,?5,?6)", &values).unwrap().next().unwrap();
            }
        })
    }

    fn set_used(&mut self, used: &[(&str, i64)]) {
        run(&self.db, "BEGIN").unwrap();
        run(&self.db, "DELETE FROM emoji_user").unwrap();
        for (emoji, time) in used {
            let values = [emoji.encode_utf16().collect::<Vec<_>>(), time.to_string().encode_utf16().collect()];
            let sql = c"INSERT INTO emoji_user VALUES(?1,CAST(?2 AS INTEGER),1)";
            self.db.query(sql, &[&values[0], &values[1]]).unwrap().next().unwrap();
        }
        run(&self.db, "COMMIT").unwrap();
    }

    fn find(&mut self, query: &str, limit: usize) -> Vec<String> {
        if query.is_empty() {
            return Vec::new();
        }
        let sql = c"SELECT d.value FROM emoji_fts f JOIN emoji_data d ON d.rowid=f.rowid LEFT JOIN emoji_user u ON u.value=d.value
            WHERE emoji_fts MATCH ?1 ORDER BY (u.last_used IS NULL),u.last_used DESC,d.sort_order ASC LIMIT CAST(?2 AS INTEGER)";
        let values = [query, &limit.to_string()].map(|value| value.encode_utf16().collect::<Vec<_>>());
        let mut found = self.db.query(sql, &[&values[0], &values[1]]).unwrap();
        let mut result = Vec::new();
        while found.next().unwrap_or_else(|code| panic!("{query}: {code}")) {
            result.push(String::from_utf16(&found.text(0).unwrap()).unwrap());
        }
        result
    }
}

/// `sanitizedEmojiTokens` in LimeDB.java. LIME 7 searches 台 for 臺 and 秘 for 祕.
fn tokens(text: &str) -> Vec<String> {
    let good = |ch: &char| ch.is_alphanumeric() || *ch == '_';
    let parts = text.split_ascii_whitespace().map(|part| part.chars().filter(good).collect::<String>());
    parts.filter(|part| !part.is_empty()).map(|part| part.replace('臺', "台").replace('祕', "秘")).collect()
}

/// `buildEmojiPanelSearchQuery` and `buildEmojiCandidateQuery`. Without `characters`, the query for the candidates has only the
/// whole words.
fn query(mode: i32, text: &str, characters: bool) -> String {
    let mut terms = Vec::new();
    for token in tokens(text) {
        if token == "國旗" {
            terms.push("旗子*".into());
        } else if mode == PANEL {
            terms.push(token + "*");
        } else if token.len() != 1 || !token.as_bytes()[0].is_ascii_alphabetic() {
            let first = token.chars().next().unwrap();
            terms.push(format!("{token}*"));
            if characters && is_chinese(first) && token.chars().count() > 1 {
                terms.push(format!("{first}*"));
            }
        }
    }
    terms.join(if mode == PANEL { " " } else { " OR " })
}

/// Compare one search with SQLite. Return false for a text without a result.
///
/// The panel has the order of released LIME. The candidates have a new order, so their comparison has two steps. First, the
/// set of all matches is the set of released LIME. Then, the list is the list of a separate calculation: SQLite finds the
/// whole words alone, and the rest of its matches follows. SQLite also gives the order inside both parts.
///
/// LIME 6 does not have the rules for flags, so this calculation adds them. The query takes 旗子 for the complete word 國旗, and
/// `national` removes the flag that belongs to no country. SQLite does not have the names of `USUAL_NAMES`, so their flags come
/// here. `names` changes the list for the complete name of a flag.
fn check(host: &Host, lime: &mut Lime, mode: i32, text: &str, limit: usize, names: &Names, used: &[(&str, i64)]) -> bool {
    let all = query(mode, text, true);
    let usual = usual_names().find(|(name, _)| *name == text).map(|(_, flag)| flag.to_string());
    let national = |mut list: Vec<String>| {
        if tokens(text).contains(&"國旗".into()) {
            list.retain(|emoji| emoji != "🏳️‍⚧️");
        }
        list
    };
    if mode == PANEL {
        let mut wanted = national(lime.find(&all, limit + 1));
        wanted.truncate(limit);
        let usual = usual.filter(|flag| !wanted.contains(flag));
        assert!(usual.is_none() || wanted.is_empty(), "{text}");
        wanted.extend(usual);
        assert_eq!(host.search(mode, text, limit), wanted, "{} {text}", lime.name);
        return !wanted.is_empty();
    }
    let (whole, mut matches) = (query(mode, text, false), national(lime.find(&all, ALL)));
    let usual = usual.filter(|flag| !matches.contains(flag));
    matches.extend(usual);
    let found = host.search(mode, text, usize::MAX);
    let set = |list: &[String]| list.iter().cloned().collect::<BTreeSet<_>>();
    assert_eq!((found.len(), set(&found)), (matches.len(), set(&matches)), "{} {text}", lime.name);
    let mut wanted = if whole == all { matches.clone() } else { national(lime.find(&whole, ALL)) };
    let first = set(&wanted);
    wanted.extend(matches.into_iter().filter(|emoji| !first.contains(emoji)));
    let wanted = names.change(text, wanted, first.len(), used);
    assert_eq!(found, wanted, "{} {text}", lime.name);
    assert_eq!(host.search(mode, text, limit), wanted[..limit.min(wanted.len())], "{} {text}", lime.name);
    !wanted.is_empty()
}

/// 60 emoji with a use, as in the comparison of LIME
fn used(sources: &[Source]) -> Vec<(&str, i64)> {
    let rows = sources.iter().step_by(31).zip(0i64..).take(60);
    rows.map(|(row, number)| (row.emoji.as_str(), 1_700_000_000 + number * 7_919 % 60)).collect()
}

/// Compare each text in both versions of the search. The limits are the limits of LIME.
fn compare(mode: i32, texts: &BTreeSet<String>, name: &str) {
    let sources = sources();
    let (used, names) = (used(&sources), Names::new(&sources));
    let limit = if mode == PANEL { 80 } else { 8 };
    let mut engines = 0;
    for engine in ["FTS4", "FTS5"] {
        let Some(mut lime) = Lime::of_sources(engine, &sources) else { continue };
        lime.set_used(&used);
        let host = Host::new();
        host.set_used(&used);
        let mut found = 0;
        for text in texts {
            found += usize::from(check(&host, &mut lime, mode, text, limit, &names, &used));
        }
        println!("{name}, {engine}: {} searches, {found} with a result, no difference", texts.len());
        assert!(found * 10 > texts.len() * 9);
        engines += 1;
    }
    assert!(engines > 0);
}

fn is_word_of(chinese: bool) -> impl Fn(&String) -> bool {
    move |word| word.chars().any(is_chinese) == chinese
}

/// Each beginning of each word
fn beginnings(words: impl Iterator<Item = String>) -> BTreeSet<String> {
    words.flat_map(|word| word.char_indices().map(|(at, ch)| word[..at + ch.len_utf8()].to_string()).collect::<Vec<_>>()).collect()
}

#[test]
fn candidates_for_chinese_words() {
    let words = words(&sources()).into_iter().filter(is_word_of(true));
    let mut texts: BTreeSet<_> = beginnings(words).into_iter().filter(|text| text.chars().count() <= 3).collect();
    // Another word after the first character, so that only this character finds something
    texts.extend(texts.clone().iter().map(|text| text.chars().take(1).chain(['字']).collect::<String>()));
    compare(CANDIDATE, &texts, "candidates, Chinese words with 1 to 3 characters");
}

#[test]
fn candidates_for_english_words() {
    let texts = beginnings(words(&sources()).into_iter().filter(is_word_of(false)));
    // One letter from A to Z has no result.
    compare(CANDIDATE, &texts, "candidates, English beginnings");
}

#[test]
fn the_panel_for_english_words() {
    compare(PANEL, &beginnings(words(&sources()).into_iter().filter(is_word_of(false))), "panel, English beginnings");
}

#[test]
fn the_panel_for_chinese_words() {
    compare(PANEL, &words(&sources()).into_iter().filter(is_word_of(true)).collect(), "panel, Chinese words");
}

#[test]
fn the_panel_for_two_words() {
    // Two words of one emoji. Each has a result.
    let mut texts = BTreeSet::new();
    for (row, number) in sources().iter().zip(0..) {
        let found: Vec<_> = words(std::slice::from_ref(row)).into_iter().collect();
        let (first, second) = (&found[number % found.len()], &found[(number * 7 + 1) % found.len()]);
        texts.insert(format!("{first} {second}"));
        texts.insert(format!("{} {first}", second.chars().take(2).collect::<String>()));
    }
    assert!(texts.len() > 2200);
    compare(PANEL, &texts, "panel, two words");
}

/// FTS5 has errors for these texts, or other rules. The rules of FTS4 count.
#[test]
fn special_texts() {
    let sources = sources();
    let Some(mut lime) = Lime::of_sources("FTS4", &sources) else { return };
    let (host, names) = (Host::new(), Names::new(&sources));
    // Some builds of SQLite have only the simple query syntax of FTS4. There, OR comes before the AND between the parts of
    // a word with `_`, so the results for several words are different.
    let simple = crate::common::count(&lime.db, "SELECT NOT sqlite_compileoption_used('ENABLE_FTS3_PARENTHESIS')") == Ok(1);
    let mut found = 0;
    for text in [
        "AND", "OR", "NOT", "NEAR", "cat AND dog", "and or", "not cat", "cat_face", "CAT_FACE", "face_cat", "ca_face", "cat_", "_cat", "cat_face red",
        "red_hea 太陽_眼", "piñata", "PIÑATA", "pinata", "São Tomé", "sao tome", "Åland", "Réunion", "CURAÇAO", "don't", "man’s", "cat-face", "cat, dog", "1st", "1",
        "24", "é", "太陽 臉", "國旗", "國旗 cat", "國旗 日本", "國 旗", "臺灣", "臺", "燭臺 cat", "祕密", "中", "中華", "大韓民", "阿", "韓", "❤️", "❤️heart", "👍🏽 cat", "👨‍👩‍👧family", "cat👍🏽", "1️⃣", "a", "a b", "s cat", "ㄅ", "字字", "\u{20bb7}家",
    ]
    .into_iter()
    .chain(usual_names().map(|(name, _)| name))
    .filter(|text| !simple || !(text.contains('_') && text.contains(' ')))
    {
        for mode in [CANDIDATE, PANEL] {
            found += usize::from(check(&host, &mut lime, mode, text, 1_000, &names, &[]));
        }
    }
    assert!(found > 50, "{found}");
}

/// The comparison with the emoji.db and the words of LIME. The files are not in the repository. LIME_EMOJI_DB is the path of
/// emoji.db, and LIME_WORDS is the path of a text file with one word in each line.
/// Use: cargo test --release --features backup the_real_data_of_lime -- --ignored --nocapture
#[test]
#[ignore]
fn the_real_data_of_lime() {
    let path = std::env::var("LIME_EMOJI_DB").unwrap();
    let texts = std::fs::read_to_string(std::env::var("LIME_WORDS").unwrap()).unwrap();
    let texts: Vec<_> = texts.lines().collect();
    let sources = sources();
    let (used, names) = (used(&sources), Names::new(&sources));
    std::thread::scope(|scope| {
        for engine in ["FTS4", "FTS5"] {
            for part in texts.chunks(texts.len().div_ceil(4)) {
                let (path, used, names) = (&path, &used, &names);
                scope.spawn(move || {
                    let mut lime = Lime::new(engine, |db| {
                        let old = Connection::open(path, true).unwrap();
                        let mut rows = old.once(c"SELECT value,sort_order,name_en,name_tw,tags_en,tags_tw FROM emoji_data ORDER BY rowid").unwrap();
                        while rows.next().unwrap() {
                            let values: [Vec<u16>; 6] = std::array::from_fn(|column| rows.text(column as i32).unwrap());
                            let values: Vec<_> = values.iter().map(Vec::as_slice).collect();
                            db.query(c"INSERT INTO emoji_data VALUES(?1,CAST(?2 AS INTEGER),?3,?4,?5,?6)", &values).unwrap().next().unwrap();
                        }
                    })
                    .unwrap();
                    lime.set_used(used);
                    let old: HashSet<String> = crate::fixture::rows(&lime.db, "SELECT value FROM emoji_data").into_iter().collect();
                    // The file of LIME 6, and the one with the 207 other emoji
                    assert!(matches!(old.len(), 1707 | 1914));
                    let host = Host::new();
                    // The rows that LIME has are the same.
                    host.show_only(&old);
                    host.set_used(used);
                    let mut found = 0;
                    for text in part {
                        for (mode, limit) in [(CANDIDATE, 8), (PANEL, 80)] {
                            found += usize::from(check(&host, &mut lime, mode, text, limit, names, used));
                        }
                    }
                    println!("{engine}: {} searches, {found} with a result, no difference", part.len() * 2);
                });
            }
        }
    });
}
