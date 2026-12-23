use super::*;
use crate::model::Model;
use crate::model::tests::Fixture;
use crate::phrases;

/// Unigrams and pairs in memory. The first text is the context.
struct Words(BTreeMap<(Word, Word), f64>);

fn wide(text: &str) -> Word {
    text.encode_utf16().collect()
}
fn entry(base: f64) -> Entry {
    Entry { base, uses: 0, order: 0 }
}
impl Words {
    fn new(rows: &[(&str, f64)]) -> Self {
        Self(rows.iter().map(|&(word, base)| ((vec![], wide(word)), base)).collect())
    }
}
impl Dictionary for Words {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        Ok(entry(self.0.get(&(vec![], word.to_vec())).copied().unwrap_or(-100.0)))
    }
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        let found = self.0.iter().filter(|((c, w), _)| c == context && w.len() > head.len() && w.starts_with(head));
        Ok(found.map(|((_, w), &base)| (w.clone(), entry(base))).collect())
    }
}

struct Text {
    words: Vec<Vec<Word>>,
    selected: Vec<u32>,
    boundary: Vec<bool>,
    two_key: bool,
}
impl Text {
    fn new(units: &[&str]) -> Self {
        let words = |unit: &&str| unit.chars().map(|c| wide(&c.to_string())).collect();
        Self {
            words: units.iter().map(words).collect(),
            selected: vec![0; units.len()],
            boundary: vec![false; units.len()],
            two_key: true,
        }
    }
    fn units(&self) -> Vec<Unit<'_>> {
        (0..self.words.len())
            .map(|i| Unit {
                words: self.words[i].iter().map(|w| &w[..]).collect(),
                value: &self.words[i][self.selected[i] as usize],
                selected: self.selected[i],
                boundary: self.boundary[i],
                two_key: self.two_key,
                end: true,
                ..Default::default()
            })
            .collect()
    }
    fn best(&mut self, db: &mut Words) -> String {
        let mut graph = Graph::default();
        graph.build(db, &[], &self.units(), false).unwrap();
        for choice in graph.choices() {
            self.selected[choice.position] = choice.selected;
        }
        self.units().iter().map(|u| String::from_utf16(u.value).unwrap()).collect()
    }
    fn menu(&self, db: &mut Words, cursor: usize) -> Vec<String> {
        let menu = Graph::menu(Some(db), &mut self.units(), cursor, &[], false).unwrap();
        menu.iter().map(|item| String::from_utf16(&item.word).unwrap()).collect()
    }
}

fn words() -> Words {
    Words::new(&[("甲", -5.0), ("乙", -3.0), ("丙", -4.0), ("丁", -3.5), ("戊", -3.2), ("甲丁", -3.0), ("乙丁", -4.0)])
}

#[test]
fn scores_order_the_characters_of_a_two_key_code() {
    let mut db = words();
    let mut text = Text::new(&["甲乙丙己"]);
    assert_eq!(text.best(&mut db), "乙");
    assert_eq!(text.menu(&mut db, 0), ["乙", "丙", "甲", "己"]);
    text.two_key = false;
    text.selected[0] = 0;
    assert_eq!(text.best(&mut db), "甲");
    assert_eq!(text.menu(&mut db, 0), ["甲", "乙", "丙", "己"]);
}

#[test]
fn a_phrase_does_not_cross_a_boundary() {
    let mut db = words();
    let mut text = Text::new(&["甲乙丙", "丁戊"]);
    assert_eq!(text.best(&mut db), "甲丁");
    assert_eq!(text.menu(&mut db, 1), ["甲丁", "乙丁", "戊", "丁"]);
    assert_eq!(text.menu(&mut db, 0), ["甲丁", "乙丁", "乙", "丙", "甲"]);
    text.boundary[0] = true;
    assert_eq!(text.best(&mut db), "乙戊");
    assert_eq!(text.menu(&mut db, 1), ["戊", "丁"]);
    text.boundary = vec![false, true];
    assert_eq!(text.best(&mut db), "甲丁");
}

#[test]
fn a_mark_is_before_the_characters() {
    let mut db = words();
    let mut text = Text::new(&["甲乙", "，丁", "丙"]);
    assert_eq!(text.best(&mut db), "乙，丙");
    assert_eq!(text.menu(&mut db, 1), ["，", "丁"]);
    // The user can select the character.
    text.selected[1] = 1;
    let mut units = text.units();
    units[1].locked = true;
    let mut graph = Graph::default();
    graph.build(&mut db, &[], &units, false).unwrap();
    let choices: Vec<_> = graph.choices().iter().map(|c| (c.position, c.selected)).collect();
    assert_eq!(choices, [(2, 0), (0, 0), (1, 1)]); // 甲丁 is a phrase.
    // A change before the mark has an effect.
    let mut text = Text::new(&["甲乙丙", "丁戊", "，丁", "丙"]);
    assert_eq!(text.best(&mut db), "甲丁，丙");
    assert_eq!(text.menu(&mut db, 0)[0], "甲丁");
}

#[test]
fn the_graph_of_the_text_gives_the_same_menu() {
    let mut db = words();
    let mut text = Text::new(&["甲乙丙", "丁戊", "，丁", "丙甲", "丁戊", "乙"]);
    let before = wide("甲");
    for boundary in [false, true] {
        text.boundary[3] = boundary;
        let mut graph = Graph::default();
        graph.build(&mut db, &before, &text.units(), false).unwrap();
        for choice in graph.choices() {
            text.selected[choice.position] = choice.selected;
        }
        for cursor in 0..text.words.len() {
            let list = |menu: Vec<MenuItem>| -> Vec<_> {
                menu.into_iter().map(|i| (i.word, i.start, i.indices)).collect()
            };
            let wanted = Graph::menu(Some(&mut db), &mut text.units(), cursor, &before, false).unwrap();
            assert_eq!(list(graph.current_menu(&text.units(), cursor).unwrap()), list(wanted));
        }
        // A fixed choice hides the other choices in the graph.
        let mut units = text.units();
        units[0].locked = true;
        assert!(graph.current_menu(&units, 0).is_none());
        assert!(graph.current_menu(&text.units()[..5], 0).is_none());
    }
}

#[test]
fn learning_does_not_cross_a_boundary() {
    let mut text = Text::new(&["甲", "丁"]);
    let key = wide("k");
    let learned = |text: &Text| {
        let mut units = text.units();
        for u in &mut units {
            (u.locked, u.span, u.key) = (true, 1, &key);
        }
        assert!(corrections(&units, false).is_empty());
        context_choices(&units, false, None)
    };
    assert_eq!(learned(&text), [(wide("*k k"), wide("甲丁")), (wide("@k k"), wide("甲丁"))]);
    text.boundary[0] = true;
    // The selection of each character has already taught its own code.
    assert_eq!(learned(&text), [(wide("甲"), wide("@k:丁"))]);
}

impl Dictionary for Model {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        Model::lookup(self, &[], word)
    }
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        Model::scan(self, context, head)
    }
}

/// The two-key code `k1 k2` with the choices 甲乙 and 丙丁. 甲丙 is the best guess, 乙丙 is a rare phrase.
struct Learning {
    model: Model,
    _folder: Fixture,
}
const KEYS: [&str; 2] = ["#e/k1", "#e/k2"];
const CHOICES: [&str; 2] = ["甲乙", "丙丁"];
impl Learning {
    fn new() -> Self {
        let folder = Fixture::new();
        let mut model = Model::open(&folder.database("lime.db"), "", false, false).unwrap();
        for (word, base) in [("甲", "-3.0"), ("乙", "-3.4"), ("丙", "-3.0"), ("丁", "-3.4"), ("甲丙", "-5.0"), ("乙丙", "-5.6")] {
            model.db.query(c"INSERT INTO ngram VALUES('',?,CAST(? AS REAL),0,NULL)", &[&wide(word), &wide(base)]).unwrap().finish().unwrap();
        }
        Self { model, _folder: folder }
    }
    /// The result, with the choice of the user for some units. The two rows of the text are units.
    fn best(&mut self, two_key: bool) -> String {
        self.model.begin().unwrap();
        let words: Vec<Vec<Word>> = CHOICES.iter().map(|c| c.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let keys = KEYS.map(wide);
        let units: Vec<_> = (0..2)
            .map(|i| Unit { words: words[i].iter().map(|w| &w[..]).collect(), value: &words[i][0], key: &keys[i], two_key, ..Default::default() })
            .collect();
        let mut graph = Graph::default();
        graph.build(&mut self.model, &[], &units, false).unwrap();
        self.model.end().unwrap();
        let mut result = vec![0; 2];
        for choice in graph.choices() {
            result[choice.position] = choice.selected as usize;
        }
        (0..2).map(|i| CHOICES[i].chars().nth(result[i]).unwrap()).collect()
    }
    fn learn(&mut self, text: &str, locked: &[usize], op: impl Fn(&[Unit]) -> Vec<(Word, Word)>) {
        let values: Vec<_> = text.chars().map(|c| wide(&c.to_string())).collect();
        let keys = KEYS.map(wide);
        let units: Vec<_> = (0..2)
            .map(|i| Unit {
                value: &values[i], key: &keys[i], two_key: true, end: i == 1,
                locked: locked.contains(&i), span: usize::from(locked.contains(&i)), ..Default::default()
            })
            .collect();
        let rows = op(&units);
        let rows: Vec<_> = rows.iter().map(|(c, w)| (&c[..], &w[..])).collect();
        self.model.learn(&rows, 0, crate::model::ANY_GENERATION).unwrap();
    }
    /// The user selects one character and presses Enter.
    fn select(&mut self, text: &str, index: usize) {
        self.learn(text, &[index], |u| selection_choices(u, index));
        // The first list has the words of all modes. It must be empty.
        self.learn(text, &[index], |u| corrections(u, false).into_iter().map(|w| (vec![], w)).chain(context_choices(u, false, None)).collect());
    }
    fn rows(&mut self) -> Vec<String> {
        let mut stmt = self.model.db.query(c"SELECT context||'='||word||':'||userscore FROM ngram WHERE userscore>0 ORDER BY 1", &[]).unwrap();
        let mut rows = vec![];
        while stmt.next().unwrap() {
            rows.push(String::from_utf16(&stmt.text(0).unwrap()).unwrap());
        }
        rows
    }
}

#[test]
fn one_selection_corrects_text_that_the_user_sent() {
    for times in [1, 50] {
        let mut db = Learning::new();
        assert_eq!(db.best(true), "甲丙");
        for _ in 0..times {
            db.learn("甲丙", &[], accepted_choices);
        }
        assert_eq!(db.rows(), [format!("+#e/k1 #e/k2=甲丙:{times}")]);
        assert_eq!(db.best(true), "甲丙");
        db.select("乙丙", 0);
        assert_eq!(db.rows(), ["*#e/k1 #e/k2=乙丙:1", "@#e/k1=乙:1"]); // The wrong phrase is gone.
        assert_eq!(db.best(true), "乙丙");
        // The other modes give the same result as before, also with the same keys.
        assert_eq!(db.best(false), "甲丙");
    }
}

#[test]
fn sent_text_has_less_effect_than_a_selection() {
    // One accepted text changes a close decision.
    let mut db = Learning::new();
    db.learn("乙丙", &[], accepted_choices);
    let accepted = db.best(true);
    // The accepted rows have no effect on the other modes, also if they use the same keys.
    assert_eq!(db.best(false), "甲丙");
    db.learn("甲丙", &[0], |u| selection_choices(u, 0));
    assert_eq!(db.best(true), "甲丙");
    // Text that the user sends later does not win against the selection of the same keys.
    let mut db = Learning::new();
    db.select("甲丁", 1);
    for _ in 0..50 {
        db.learn("甲丙", &[], |_| vec![(wide("+#e/k2"), wide("丙"))]);
    }
    assert_eq!(db.best(true), "甲丁");
    assert!(accepted_bonus(1_000_000) < 31f64.log10());
    assert_eq!(accepted, "甲丙"); // The difference of 0.6 is larger than one accepted text.
}

#[test]
fn a_selection_forgets_only_different_characters() {
    let mut db = Learning::new();
    db.learn("甲丙", &[], accepted_choices);
    db.learn("甲丁", &[1], |u| selection_choices(u, 1));
    db.learn("甲丁", &[], |_| vec![(wide("@#e/k1 #e/k2"), wide("甲丁")), (wide("@#e/k1 #e/k9"), wide("甲丙")), (wide("@k1"), wide("甲"))]);
    db.learn("乙丁", &[0], |u| selection_choices(u, 0));
    assert_eq!(db.rows(), ["@#e/k1 #e/k9=甲丙:1", "@#e/k1=乙:1", "@#e/k2=丁:1", "@k1=甲:1"]);
}

#[test]
fn a_new_selection_replaces_the_corrected_phrase() {
    let mut db = Learning::new();
    db.select("乙丙", 0);
    db.select("乙丙", 0);
    db.select("甲丙", 0);
    assert_eq!(db.rows(), ["*#e/k1 #e/k2=甲丙:1", "@#e/k1=甲:1"]);
    assert_eq!(db.best(true), "甲丙");
}

#[test]
fn corrected_phrases_of_the_two_key_mode_have_their_own_keys() {
    let keys = ["#e/a", "#e/b", "", "#e/c"].map(wide);
    let values = ["甲", "乙", "，", "丙"].map(wide);
    let rows = |locked: &[(usize, usize)], two_key: bool| {
        let units: Vec<_> = (0..4)
            .map(|i| {
                let span = locked.iter().find(|l| l.0 == i).map(|l| l.1);
                Unit { value: &values[i], key: &keys[i], two_key, locked: span.is_some(), span: span.unwrap_or(0), ..Default::default() }
            })
            .collect();
        let own: Vec<_> = context_choices(&units, false, None)
            .into_iter()
            .filter(|(c, _)| c.starts_with(&wide("*")))
            .map(|(c, w)| String::from_utf16(&[&c[..], &w].concat()).unwrap())
            .collect();
        (corrections(&units, false).len(), own)
    };
    assert_eq!(rows(&[(0, 2), (1, 0)], true), (0, vec!["*#e/a #e/b甲乙".to_string()])); // A selected phrase
    assert_eq!(rows(&[(1, 1)], true), (0, vec!["*#e/a #e/b甲乙".to_string()])); // A character with its neighbor
    assert_eq!(rows(&[(3, 1)], true), (0, vec![])); // A mark is not a neighbor.
    assert_eq!(rows(&[(1, 1)], false), (1, vec![]));
}

#[test]
fn only_parts_without_a_selection_are_accepted() {
    let keys = ["#e/a", "#e/b", "#e/c", "", "#e/d"].map(wide);
    let values = ["甲", "乙", "丙", "，", "丁"].map(wide);
    let mut units: Vec<_> = (0..5)
        .map(|i| Unit { value: &values[i], key: &keys[i], two_key: true, end: i != 0, ..Default::default() })
        .collect();
    let rows = |units: &[Unit]| -> Vec<_> {
        accepted_choices(units).iter().map(|(c, w)| String::from_utf16(&[&c[..], w].concat()).unwrap()).collect()
    };
    assert_eq!(rows(&units), ["+#e/a #e/b甲乙", "+#e/c丙", "+#e/d丁"]);
    units[1].locked = true;
    assert_eq!(rows(&units), ["+#e/c丙", "+#e/d丁"]);
    units.iter_mut().for_each(|u| u.two_key = false);
    assert!(rows(&units).is_empty());
    // Enter does not learn a selection a second time. It learns the choice after the previous word.
    let mut units: Vec<_> = (0..2)
        .map(|i| Unit { value: &values[i], key: &keys[i], two_key: true, end: true, locked: i == 1, span: i, ..Default::default() })
        .collect();
    let row = |c: &str, w: &str| (wide(c), wide(w));
    assert_eq!(context_choices(&units, false, None), [row("*#e/a #e/b", "甲乙"), row("甲", "@#e/b:乙")]);
    units.iter_mut().for_each(|u| u.two_key = false);
    assert_eq!(context_choices(&units, false, None), [row("@#e/b", "乙"), row("甲", "@#e/b:乙")]);
}

#[test]
fn an_added_phrase_has_the_same_score_with_each_mark() {
    let mut results = Vec::new();
    for mark in ["NULL", "1", "-1"] {
        let mut db = Learning::new();
        crate::common::run(&db.model.db, &format!("INSERT INTO ngram VALUES('@#e/k1 #e/k2','乙丁',NULL,0,{mark})")).unwrap();
        let keys = KEYS.map(wide);
        let words: Vec<Vec<Word>> = CHOICES.iter().map(|c| c.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let units: Vec<_> = (0..2)
            .map(|i| Unit { words: words[i].iter().map(|w| &w[..]).collect(), value: &words[i][0], key: &keys[i], two_key: true, ..Default::default() })
            .collect();
        let mut graph = Graph::default();
        graph.build(&mut db.model, &[], &units, false).unwrap();
        let paths: Vec<_> = graph.layers[1].paths.iter().map(|p| (p.word.clone(), p.score.to_bits())).collect();
        results.push((db.best(true), db.best(false), paths));
    }
    assert_eq!(results[1], results[2]);
    assert_eq!((results[1].0.as_str(), results[1].1.as_str()), ("乙丁", "乙丁"));
    assert_ne!(results[0], results[1]);
}

#[test]
fn a_newer_correction_wins_and_the_added_phrase_stays_in_the_list() {
    for mark in ["-1", "1"] {
        let mut db = Learning::new();
        let context = wide("@#e/k1 #e/k2");
        db.model.add(&context, &wide("乙丁"), crate::model::ANY_GENERATION).unwrap();
        db.model.db.execute(c"UPDATE ngram SET customorder=CAST(? AS INTEGER) WHERE customorder=-1", &[&wide(mark)]).unwrap();
        assert_eq!((db.best(true).as_str(), db.best(false).as_str()), ("乙丁", "乙丁"));
        db.select("甲丙", 0);
        assert_eq!((db.best(true).as_str(), db.best(false).as_str()), ("甲丙", "甲丙"));
        assert_eq!(db.rows(), ["*#e/k1 #e/k2=甲丙:1", "@#e/k1=甲:1"]);
        // The graph does not see the row. The user can still find and delete the phrase.
        assert_eq!(db.model.scan(&context, &[]).unwrap(), []);
        assert_eq!(db.model.lookup(&context, &wide("乙丁")).unwrap(), Default::default());
        let listed = phrases::list(&mut db.model.db).unwrap();
        assert_eq!(listed.len(), 1);
        let phrase = phrases::Phrase::stored(listed[0].method, &listed[0].units).unwrap();
        assert_eq!(phrase.state(&mut db.model.db), Ok(phrases::State::Added));
        // A new add makes it active again.
        db.model.add(&context, &wide("乙丁"), crate::model::ANY_GENERATION).unwrap();
        assert_eq!(db.model.scan(&context, &[]).unwrap()[0].1.order, -1);
        db.select("甲丙", 0);
        // A new selection of the phrase counts as for a phrase without a mark. The next correction removes this count.
        db.model.learn(&[(&context, &wide("乙丁"))], 0, crate::model::ANY_GENERATION).unwrap();
        let row = db.model.scan(&context, &[]).unwrap();
        assert_eq!((row[0].1.uses, row[0].1.order), (1, 0));
        db.select("甲丙", 0);
        assert_eq!(db.model.scan(&context, &[]).unwrap(), []);
        assert_eq!(phrase.change(&mut db.model.db, phrases::Change::Remove, 0, crate::model::ANY_GENERATION), Ok(phrases::State::Added));
        assert_eq!(phrases::list(&mut db.model.db).unwrap(), []);
        assert_eq!(db.model.db.number(c"SELECT count(*) FROM ngram WHERE word='乙丁'"), Ok(0));
    }
}

/// 300 random profiles with 6 corrections each, half of them with added phrases of the trial version. The number is
/// the hash of all results and all path scores of the code before the marks (commit 88aaa4e).
#[cfg(feature = "backup")]
#[test]
fn corrections_give_the_order_of_the_trial_version() {
    use sha2::{Digest, Sha256};
    struct Random(u64);
    impl Random {
        fn next(&mut self, limit: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % limit
        }
    }
    let profile = |marks: bool, seed: u64| {
        let mut random = Random(seed * 7919 + 1);
        let mut db = Learning::new();
        // The test makes many small changes, and no other process reads them.
        db.model.db.execute(c"PRAGMA synchronous=OFF", &[]).unwrap();
        db.model.db.query(c"PRAGMA journal_mode=MEMORY", &[]).unwrap().finish().unwrap();
        let texts = ["甲", "乙", "丙", "丁", "甲丙", "甲丁", "乙丙", "乙丁"];
        for context in ["", "@#e/k1 #e/k2", "*#e/k1 #e/k2", "+#e/k1 #e/k2", "@#e/k1", "@#e/k2", "甲", "乙"] {
            for text in texts {
                let other_length = context.starts_with(['@', '*', '+']) && text.chars().count() != context.split(' ').count();
                if random.next(4) != 0 || other_length {
                    continue;
                }
                let base = if random.next(3) == 0 { "NULL".into() } else { format!("-{}.{}", 1 + random.next(7), random.next(10)) };
                let order = if marks && context.starts_with('@') && random.next(2) == 0 {
                    "1".to_string()
                } else if context.is_empty() && random.next(3) == 0 {
                    (1 + random.next(9)).to_string()
                } else {
                    "NULL".into()
                };
                let sql = format!("INSERT OR IGNORE INTO ngram VALUES('{context}','{text}',{base},{},{order})", random.next(4));
                db.model.db.execute(&std::ffi::CString::new(sql).unwrap(), &[]).unwrap();
            }
        }
        let mut line = format!("{marks} {seed}");
        for _ in 0..6 {
            line += &format!(" {}{}", db.best(true), db.best(false));
            let words: Vec<Vec<Word>> = CHOICES.iter().map(|c| c.chars().map(|c| wide(&c.to_string())).collect()).collect();
            let keys = KEYS.map(wide);
            let units: Vec<_> = (0..2)
                .map(|i| Unit { words: words[i].iter().map(|w| &w[..]).collect(), value: &words[i][0], key: &keys[i], two_key: true, ..Default::default() })
                .collect();
            let mut graph = Graph::default();
            graph.build(&mut db.model, &[], &units, false).unwrap();
            for path in graph.layers.iter().flat_map(|layer| &layer.paths) {
                line += &format!(",{:x}", path.score.to_bits());
            }
            db.select(texts[4 + random.next(4)], random.next(2));
        }
        line + "\n"
    };
    // Four threads share the profiles. The hash uses their order.
    let mut lines: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|part| scope.spawn(move || (part..300).step_by(4).map(|n| (n, profile(n >= 150, n % 150))).collect::<Vec<_>>()))
            .collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    lines.sort_unstable();
    let mut hash = Sha256::new();
    for (_, line) in &lines {
        hash.update(line);
    }
    let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hash, "00062cd45ea4b99486d56a032f2e4a2e07f604f4c208c03c2378117a2f1a6d6a");
}
