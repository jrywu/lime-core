use super::*;
use crate::model::Model;
use crate::model::tests::Fixture;
use crate::phrases;
use std::collections::BTreeMap;

#[path = "limits.rs"]
mod limits;
#[path = "user.rs"]
mod user;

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

#[test]
fn a_negative_count_has_no_effect() {
    let base = Entry { base: -3.0, uses: 0, order: 0 };
    for uses in [-1, i32::MIN] {
        assert_eq!(score(Entry { uses, ..base }), score(base));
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
        let menu = Graph::menu(Some(db), &mut self.units(), cursor, &[], false, false, false).unwrap();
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

/// A table of the user can have such a mark.
#[test]
fn a_mark_can_have_two_characters() {
    let mut db = words();
    for mark in ["，", "……", "——"] {
        let mut text = Text::new(&["甲乙丙", "，", "丁戊"]);
        text.words[1] = vec![wide(mark)];
        assert_eq!(text.best(&mut db), format!("乙{mark}戊"));
    }
}

/// A mark can also be a word, because the first row of a two-key code can be one. It starts no phrase.
#[test]
fn a_phrase_does_not_start_in_a_mark() {
    let mut db = words();
    for mark in ["甲乙", "甲，", ""] {
        let mut text = Text::new(&["甲乙丙", "，", "丁戊", "丁戊"]);
        text.words[1] = vec![wide(mark)];
        assert_eq!(text.best(&mut db), format!("乙{mark}戊戊"), "{mark}");
        assert_eq!(text.menu(&mut db, 2), ["戊", "丁"], "{mark}");
        assert_eq!(text.menu(&mut db, 0), ["乙", "丙", "甲"], "{mark}");
    }
    // The first character of the mark is not the word before the next one.
    let mut db = Words::new(&[("甲", -5.0), ("乙", -3.0), ("丁", -3.5), ("戊", -3.2), ("甲丁", -3.0)]);
    let mut text = Text::new(&["乙", "，", "丁戊"]);
    text.words[1] = vec![wide("甲乙")];
    assert_eq!(text.best(&mut db), "乙甲乙戊");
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
            let wanted = Graph::menu(Some(&mut db), &mut text.units(), cursor, &before, false, false, false).unwrap();
            assert_eq!(list(graph.current_menu(&text.units(), cursor, false).unwrap()), list(wanted));
        }
        // A fixed choice hides the other choices in the graph.
        let mut units = text.units();
        units[0].locked = true;
        assert!(graph.current_menu(&units, 0, false).is_none());
        assert!(graph.current_menu(&text.units()[..5], 0, false).is_none());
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
        (corrections(&units, false), context_choices(&units, false, None))
    };
    // The user selected both characters, so the phrase has no keys.
    assert_eq!(learned(&text), (vec![wide("甲丁")], vec![(wide("@k k"), wide("甲丁"))]));
    text.boundary[0] = true;
    // The selection of each character has already taught its own code. All modes share the pair.
    assert_eq!(learned(&text), (vec![], vec![(wide("甲"), wide("丁")), (wide("甲"), wide("@k:丁"))]));
}

impl Dictionary for Model {
    fn lookup(&mut self, word: &[u16]) -> Result<Entry> {
        Model::lookup(self, &[], word)
    }
    fn blocked(&self, phrase: &[u16]) -> bool {
        Model::blocked(self, phrase)
    }
    fn scan(&mut self, context: &[u16], head: &[u16]) -> Result<Rows> {
        Model::scan(self, context, head)
    }
    fn supplied(&mut self, context: &[u16], word: &[u16]) -> Result<f64> {
        Model::lookup(self, context, word).map(|e| e.base)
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
            model.db.query(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('',?,CAST(? AS REAL),0,NULL)", &[&wide(word), &wide(base)]).unwrap().finish().unwrap();
        }
        Self { model, _folder: folder }
    }
    /// The result, with the choice of the user for some units. The two rows of the text are units.
    fn best(&mut self, two_key: bool) -> String {
        self.graph(two_key).0
    }
    fn graph(&mut self, two_key: bool) -> (String, Graph) {
        self.read(two_key, &CHOICES, &[])
    }
    /// 智慧選字 has the full codes as its keys.
    fn keys(two_key: bool, count: usize) -> Vec<String> {
        (1..=count).map(|i| if two_key { format!("#e/k{i}") } else { format!("f{i}") }).collect()
    }
    fn read(&mut self, two_key: bool, choices: &[&str], locks: &[(usize, char)]) -> (String, Graph) {
        self.model.begin().unwrap();
        let words: Vec<Vec<Word>> = choices.iter().map(|c| c.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let keys: Vec<_> = Self::keys(two_key, choices.len()).iter().map(|k| wide(k)).collect();
        let mut result = vec![0; choices.len()];
        for &(i, wanted) in locks {
            result[i] = choices[i].chars().position(|c| c == wanted).unwrap();
        }
        let units: Vec<_> = (0..choices.len())
            .map(|i| Unit {
                words: words[i].iter().map(|w| &w[..]).collect(), value: &words[i][result[i]], key: &keys[i], two_key,
                selected: result[i] as u32, locked: locks.iter().any(|l| l.0 == i), ..Default::default()
            })
            .collect();
        let mut graph = Graph::default();
        graph.build(&mut self.model, &[], &units, false).unwrap();
        self.model.end().unwrap();
        for choice in graph.choices() {
            result[choice.position] = choice.selected as usize;
        }
        ((0..choices.len()).map(|i| choices[i].chars().nth(result[i]).unwrap()).collect(), graph)
    }
    /// The user selects a part of the text. `sent` is false if the text ends without Enter.
    fn pick(&mut self, text: &str, start: usize, span: usize, two_key: bool, sent: bool) {
        let graph = self.graph(two_key).1;
        let values: Vec<_> = text.chars().map(|c| wide(&c.to_string())).collect();
        let keys = if two_key { KEYS } else { ["f1", "f2"] }.map(wide);
        let units: Vec<_> = (0..2)
            .map(|i| Unit {
                value: &values[i], key: &keys[i], two_key, end: i == 1, locked: (start..start + span).contains(&i),
                span: if i == start { span } else { 0 }, ..Default::default()
            })
            .collect();
        let mut save = |words: Vec<Word>, pairs: Vec<(Word, Word)>| {
            let rows: Vec<_> = words.iter().map(|w| (&[][..], &w[..])).chain(pairs.iter().map(|(c, w)| (&c[..], &w[..]))).collect();
            if !rows.is_empty() {
                self.model.learn(&rows, words.len(), crate::model::ANY_GENERATION).unwrap();
            }
        };
        if two_key {
            save(vec![], selection_choices(&units, start, Some(&graph)));
        }
        if sent {
            let mut pairs = context_choices(&units, false, None);
            pairs.extend(accepted_choices(&units));
            save(corrections(&units, false), pairs);
        }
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
        self.learn(text, &[index], |u| selection_choices(u, index, None));
        // One selected character with its neighbor is not a phrase for all modes. The first list is empty.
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
    db.learn("甲丙", &[0], |u| selection_choices(u, 0, None));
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
    db.learn("甲丁", &[1], |u| selection_choices(u, 1, None));
    db.learn("甲丁", &[], |_| vec![(wide("@#e/k1 #e/k2"), wide("甲丁")), (wide("@#e/k1 #e/k9"), wide("甲丙")), (wide("@k1"), wide("甲"))]);
    db.learn("乙丁", &[0], |u| selection_choices(u, 0, None));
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
fn a_selected_phrase_of_the_two_key_mode_is_for_all_modes() {
    let mut db = Learning::new();
    assert_eq!((db.best(true), db.best(false)), ("甲丙".into(), "甲丙".into()));
    db.pick("乙丙", 0, 2, true, true);
    // One selection is one use. The row with the keys is only the choice for this code.
    assert_eq!(db.rows(), ["=乙丙:1", "@#e/k1 #e/k2=乙丙:1"]);
    assert_eq!((db.best(true), db.best(false)), ("乙丙".into(), "乙丙".into()));
    // The other direction, from 智慧選字
    let mut db = Learning::new();
    db.pick("乙丙", 0, 2, false, true);
    assert_eq!(db.rows(), ["=乙丙:1", "@f1 f2=乙丙:1"]);
    assert_eq!((db.best(true), db.best(false)), ("乙丙".into(), "乙丙".into()));
    // Text without a selection, and one selected character, do not change 智慧選字.
    let mut db = Learning::new();
    for _ in 0..50 {
        db.learn("乙丙", &[], accepted_choices);
    }
    db.pick("乙丙", 0, 1, true, true);
    assert_eq!(db.best(true), "乙丙");
    assert_eq!(db.best(false), "甲丙");
    assert!(db.rows().iter().all(|row| row.contains("#e/")), "{:?}", db.rows());
}

#[test]
fn shared_and_tagged_uses_do_not_add_up() {
    let value = |rows: &[(&str, &str)]| {
        let mut db = Learning::new();
        db.learn("乙丙", &[], |_| rows.iter().map(|(c, w)| (wide(c), wide(w))).collect());
        let graph = db.graph(true).1;
        graph.layers[2].paths.iter().filter(|p| *p.word == *wide("乙丙")).map(|p| p.score).fold(f64::MIN, f64::max)
    };
    let shared = value(&[("", "乙丙")]);
    assert_eq!(value(&[("*#e/k1 #e/k2", "乙丙")]), shared); // An old row of the trial
    assert_eq!(value(&[("", "乙丙"), ("*#e/k1 #e/k2", "乙丙")]), shared);
    assert_eq!(value(&[("", "乙丙"), ("+#e/k1 #e/k2", "乙丙")]), shared);
    assert!(value(&[("", "乙丙"), ("", "乙丙")]) > shared); // Two selections
    assert!(value(&[("+#e/k1 #e/k2", "乙丙")]) < shared);
}

#[test]
fn a_correction_in_the_two_key_mode_replaces_a_shared_phrase() {
    for (picks, two_key) in [(1, true), (5, true), (1, false), (5, false)] {
        for (start, span) in [(0, 1), (0, 2)] {
            let mut db = Learning::new();
            for _ in 0..picks {
                db.pick("甲丙", 0, 2, two_key, true);
            }
            assert_eq!(db.best(true), "甲丙");
            db.pick("乙丙", start, span, true, true);
            assert_eq!(db.best(true), "乙丙", "{picks} {two_key} {span}");
            // The shared row keeps its uses. One selected character does not change 智慧選字.
            assert!(db.rows().contains(&format!("=甲丙:{picks}")));
            assert!(db.rows().contains(&format!("!#e/k1 #e/k2=甲丙:{picks}")));
            if span == 1 || picks > 1 {
                assert_eq!(db.best(false), "甲丙");
            }
            // A new selection of the first phrase counts again, in each mode.
            for again in [true, false] {
                db.pick("甲丙", 0, 2, again, true);
                // A phrase that the user selected for this code stays the choice for the code.
                assert_eq!(db.best(true), if again || span == 1 { "甲丙" } else { "乙丙" });
                db.pick("乙丙", start, span, true, true);
                assert_eq!(db.best(true), "乙丙");
            }
        }
    }
    // The selection has its effect before Enter. A phrase that nobody selected gives no row.
    let mut db = Learning::new();
    db.pick("乙丙", 0, 1, true, false);
    assert_eq!(db.rows(), ["@#e/k1=乙:1"]);
    let mut db = Learning::new();
    db.pick("甲丙", 0, 2, false, true);
    db.pick("乙丙", 0, 1, true, false);
    assert_eq!(db.rows(), ["!#e/k1 #e/k2=甲丙:1", "=甲丙:1", "@#e/k1=乙:1", "@f1 f2=甲丙:1"]);
}

#[test]
fn a_choice_for_the_keys_has_priority_over_a_shared_pair() {
    let row = |c: &str, w: &str| (wide(c), wide(w));
    // The order of the candidates has no effect.
    for choices in [["甲乙", "丙丁"], ["甲乙", "丁丙"]] {
        let mut db = Learning::new();
        let own = |word: &str| row("甲", &format!("@#e/k2:{word}"));
        db.learn("甲丁", &[], |_| vec![row("甲", "丁"); 3]);
        assert_eq!(db.read(true, &choices, &[]).0, "甲丁");
        // A later correction in the two-key mode
        db.learn("甲丙", &[], |_| vec![own("丙")]);
        assert_eq!(db.read(true, &choices, &[]).0, "甲丙");
        db.learn("甲丁", &[], |_| vec![own("丁")]);
        assert_eq!(db.read(true, &choices, &[]).0, "甲丁");
    }
}

#[test]
fn an_impossible_choice_does_not_lower_a_shared_pair() {
    // The learned pair is 乙 and 丁. 甲 and 丙 are more frequent alone.
    for (first, last) in [(0, 0), (1, 0), (0, 1), (2, 2)] {
        for two_key in [true, false] {
            let mut db = Learning::new();
            let keys = Learning::keys(two_key, first + 2);
            db.learn("乙丁", &[], |_| vec![(wide("乙"), wide("丁")); 3]);
            db.learn("乙丙", &[], |_| vec![(wide("乙"), wide(&format!("@{}:丙", keys[first + 1])))]);
            let mut read = |second: &str, locks: &[(usize, char)]| {
                let choices = [vec!["己"; first], vec!["甲乙", second], vec!["戊"; last]].concat();
                let text = db.read(two_key, &choices, locks).0;
                text.chars().skip(first).take(2).collect::<String>()
            };
            // The selection of the second character does not change the first one.
            assert_eq!(read("丙丁", &[(first + 1, '丁')]), "乙丁", "{first} {last} {two_key}");
            assert_eq!(read("丁丙", &[(first + 1, '丁')]), "乙丁", "{first} {last} {two_key}");
            // The code does not give 丙 now.
            assert_eq!(read("庚丁", &[]), "乙丁", "{first} {last} {two_key}");
            if two_key {
                assert_eq!(read("丙丁", &[]), "乙丙");
            }
        }
    }
}

/// 行列 writes a pair without keys for a selection with a 簡碼. The uses decide, as before 二碼模式.
#[test]
fn a_shared_pair_does_not_change_the_order_in_other_modes() {
    let mut db = Learning::new();
    db.learn("甲丙", &[], |_| vec![(wide("甲"), wide("@f2:丙"))]);
    assert_eq!(db.best(false), "甲丙");
    db.learn("甲丁", &[], |_| vec![(wide("甲"), wide("丁")); 10]);
    assert_eq!(db.best(false), "甲丁");
    // More selections with the full code win again.
    db.learn("甲丙", &[], |_| vec![(wide("甲"), wide("@f2:丙")); 10]);
    assert_eq!(db.best(false), "甲丙");
    // With the same number of uses, the first candidate wins.
    let mut db = Learning::new();
    db.learn("甲丁", &[], |_| vec![(wide("甲"), wide("丁")), (wide("甲"), wide("@f2:丙"))]);
    assert_eq!(db.read(false, &["甲", "丙丁"], &[]).0, "甲丙");
    assert_eq!(db.read(false, &["甲", "丁丙"], &[]).0, "甲丁");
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
    assert_eq!(rows(&[(0, 2), (1, 0)], true), (1, vec![])); // A selected phrase is for all modes.
    assert_eq!(rows(&[(0, 1), (1, 1)], true), (1, vec![])); // The user selected both characters.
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
        crate::common::run(&db.model.db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#e/k1 #e/k2','乙丁',NULL,0,{mark})")).unwrap();
        let keys = KEYS.map(wide);
        let words: Vec<Vec<Word>> = CHOICES.iter().map(|c| c.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let units: Vec<_> = (0..2)
            .map(|i| Unit { words: words[i].iter().map(|w| &w[..]).collect(), value: &words[i][0], key: &keys[i], two_key: true, ..Default::default() })
            .collect();
        let mut graph = Graph::default();
        graph.build(&mut db.model, &[], &units, false).unwrap();
        let paths: Vec<_> = graph.layers[2].paths.iter().map(|p| (p.word.clone(), p.score.to_bits())).collect();
        results.push((db.best(true), db.best(false), paths));
    }
    assert_eq!(results[1], results[2]);
    assert_eq!((results[1].0.as_str(), results[1].1.as_str()), ("乙丁", "甲丙")); // 智慧選字 has other keys.
    assert_ne!(results[0], results[1]);
}

/// A later version can write another mark. This version must not take it for an added phrase.
#[test]
fn a_mark_of_a_later_version_is_no_added_phrase() {
    for mark in ["-2", "-9"] {
        for uses in [0, 2] {
            for (context, two_key) in [("@#e/k1 #e/k2", true), ("@f1 f2", false)] {
                let mut db = Learning::new();
                crate::common::run(&db.model.db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','乙丁',NULL,{uses},{mark})")).unwrap();
                assert_eq!(db.best(two_key), "甲丙", "{mark} {uses} {context}");
                assert_eq!(db.model.lookup(&wide(context), &wide("乙丁")).unwrap(), Default::default());
            }
        }
    }
}

/// The same rows in the empty context, which has the shared uses and the import order of Phrase.cin.
#[test]
fn a_mark_of_a_later_version_hides_a_word_without_keys() {
    for (mark, base, uses, wanted) in [
        ("NULL", "NULL", 0, "甲丙"), ("1", "NULL", 0, "甲丙"), ("1", "-1.0", 0, "乙丁"), ("1", "NULL", 2, "乙丁"),
        ("-3", "NULL", 2, "乙丁"), ("-3", "NULL", 0, "甲丙"),
        ("-2", "-1.0", 0, "甲丙"), ("-2", "NULL", 2, "甲丙"), ("-9", "-1.0", 2, "甲丙"),
    ] {
        let mut db = Learning::new();
        crate::common::run(&db.model.db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('','乙丁',{base},{uses},{mark})")).unwrap();
        for two_key in [true, false] {
            assert_eq!(db.best(two_key), wanted, "{mark} {base} {uses} {two_key}");
        }
        let entry = db.model.lookup(&[], &wide("乙丁")).unwrap();
        let row = db.model.scan(&[], &wide("乙")).unwrap().into_iter().find(|row| row.0 == wide("乙丁")).map(|row| row.1);
        assert_eq!(row.unwrap_or_default(), entry, "{mark} {base} {uses}");
        assert_eq!(entry == Default::default(), ["-2", "-9"].contains(&mark) || base == "NULL" && uses == 0 && mark != "1", "{mark} {base} {uses}");
    }
}

/// The user removed 甲丙, which is the best guess. No row brings it back as a phrase: not the model, not the uses, and not a
/// row with keys. Only an add does.
#[test]
fn a_removed_phrase_is_not_offered() {
    // The phrases that the graph has, and that the menu thus shows
    let offered = |db: &mut Learning, two_key: bool| {
        let (text, graph) = db.graph(two_key);
        (text, graph.layers[2].paths.iter().any(|p| *p.word == *wide("甲丙")))
    };
    for two_key in [true, false] {
        for uses in [0, 9] {
            let mut db = Learning::new();
            assert_eq!(offered(&mut db, two_key), ("甲丙".into(), true));
            let keys = Learning::keys(two_key, 2).join(" ");
            for context in ["".into(), format!("@{keys}"), format!("*{keys}"), format!("+{keys}")] {
                let sql = format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','甲丙',NULL,{uses},NULL) ON CONFLICT(context,word) DO UPDATE SET userscore={uses}");
                crate::common::run(&db.model.db, &sql).unwrap();
            }
            // The mark has the keys of another table. A mark for one character has no effect.
            crate::common::run(&db.model.db, "INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('@#cj5/x #cj5/y','甲丙',NULL,0,-2),('@#cj5/x','乙',NULL,0,-2)").unwrap();
            db.model.cache.clear();
            assert_eq!(offered(&mut db, two_key), ("乙丙".into(), false), "{two_key} {uses}");
            // A new use does not bring it back.
            db.model.learn(&[(&[], &wide("甲丙"))], 1, crate::model::ANY_GENERATION).unwrap();
            assert!(!offered(&mut db, two_key).1);
            db.model.add(&wide(&format!("@{keys}")), &wide("甲丙"), crate::model::ANY_GENERATION).unwrap();
            assert_eq!(offered(&mut db, two_key), ("甲丙".into(), true));
        }
    }
}

#[test]
fn a_newer_correction_wins_and_the_added_phrase_stays_in_the_list() {
    for mark in ["-1", "1"] {
        let mut db = Learning::new();
        let context = wide("@#e/k1 #e/k2");
        db.model.add(&context, &wide("乙丁"), crate::model::ANY_GENERATION).unwrap();
        db.model.db.execute(c"UPDATE ngram SET customorder=CAST(? AS INTEGER) WHERE customorder=-1", &[&wide(mark)]).unwrap();
        assert_eq!((db.best(true).as_str(), db.best(false).as_str()), ("乙丁", "甲丙")); // 智慧選字 has other keys.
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

/// The user added a phrase and used it in all modes. A later correction in the two-key mode wins there, and the other
/// modes keep the phrase.
#[test]
fn a_correction_replaces_an_added_phrase_that_all_modes_share() {
    for (start, span) in [(0, 1), (0, 2)] {
        let mut db = Learning::new();
        let units = [("k1", "甲"), ("k2", "丙")].map(|(key, word)| (key.to_string(), word.to_string()));
        let phrase = phrases::Phrase::new(phrases::Method::DayiTwoKey, &units).unwrap();
        let add = |db: &mut Learning| phrase.change(&mut db.model.db, phrases::Change::Add, 1, crate::model::ANY_GENERATION).unwrap();
        assert_eq!(add(&mut db), phrases::State::None);
        db.pick("甲丙", 0, 2, true, true);
        assert_eq!((db.best(true).as_str(), db.best(false).as_str()), ("甲丙", "甲丙"));
        db.pick("乙丙", start, span, true, true);
        assert_eq!(db.best(true), "乙丙", "{span}");
        // Two shared uses stay for the other modes: the add and the selection.
        assert_eq!(db.best(false), "甲丙");
        assert!(db.rows().contains(&"=甲丙:2".to_string()) && db.rows().contains(&"!#e/k1 #e/k2=甲丙:2".to_string()));
        // The list has the added phrase one time. The other rows of the correction are not in it.
        assert_eq!(phrases::list(&mut db.model.db).unwrap().len(), 1);
        assert_eq!(phrase.state(&mut db.model.db), Ok(phrases::State::Added));
        // The user removes the phrase. The correction stays.
        assert_eq!(phrase.change(&mut db.model.db, phrases::Change::Remove, 1, crate::model::ANY_GENERATION), Ok(phrases::State::Added));
        assert_eq!(phrases::list(&mut db.model.db).unwrap(), []);
        assert_eq!((db.best(true).as_str(), db.best(false).as_str()), ("乙丙", "甲丙"));
        // A new add marks the phrase again.
        assert_eq!(add(&mut db), phrases::State::None);
        assert_eq!(db.model.scan(&wide("@#e/k1 #e/k2"), &wide("")).unwrap().iter().filter(|row| row.1.order == -1).count(), 1);
    }
}

/// Zhuyin with the reading shares and scores of real data. 他 is also ㄊㄨㄛ, and 的 is also ㄉㄧˋ.
struct Readings {
    model: Model,
    _folder: Fixture,
}
impl Readings {
    const TABLE: [(&str, &str, &[f64]); 9] = [
        ("wji", "拖他", &[0.0, -0.92]),
        ("2u4", "地的", &[-0.12, -1.18]),
        ("w8", "他", &[-0.05]),
        ("2k7", "的得", &[-0.33, -0.75]),
        ("tj/6", "蟲重", &[0.0, -0.48]),
        ("5j/4", "重眾", &[-0.18, 0.0]),
        ("fu/4", "慶", &[0.0]),
        ("d04", "看", &[-0.08]),
        (">", "。之乎", &[0.0, 0.0, 0.0]),
    ];
    fn new() -> Self {
        let folder = Fixture::new();
        let model = Model::open(&folder.database("lime.db"), "", false, false).unwrap();
        let mut readings = Self { model, _folder: folder };
        for (context, word, base) in [
            ("", "拖", "-4.48"), ("", "他", "-2.14"), ("", "地", "-2.79"), ("", "的", "-1.26"), ("", "得", "-2.78"), ("", "看", "-2.69"),
            ("", "蟲", "-4.2"), ("", "重", "-3.4"), ("", "眾", "-4.1"), ("", "慶", "-4.4"),
            ("", "他的", "-4.35"), ("", "拖地", "-5.68"), ("", "重慶", "-4.86"), ("", "看得", "-5.15"), ("", "看的", "-5.03"),
            ("@w8 2k7", "他的", "-4.35"), ("@wji 2u4", "拖地", "-5.68"), ("@tj/6 fu/4", "重慶", "-4.86"),
            ("@d04 2k7", "看得", "-5.15"), ("@d04 2k7", "看的", "-5.03"), ("他", "的", "-0.82"), ("看", "得", "-1.42"), ("看", "的", "-1.61"),
        ] {
            readings.insert(context, word, base, 0, "NULL");
        }
        readings
    }
    fn insert(&mut self, context: &str, word: &str, base: &str, uses: i32, order: &str) {
        let sql = format!("INSERT OR REPLACE INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',{base},{uses},{order})");
        crate::common::run(&self.model.db, &sql).unwrap();
        // SQLite reports only the writes of other connections.
        self.model.cache.clear();
    }
    /// The text for the keys, and the score of a phrase of two characters. `selected` is the choice of the user for a unit.
    fn read(&mut self, keys: &str, shares: bool, selected: Option<(usize, &str)>, phrase: &str) -> (String, Vec<u64>) {
        let rows: Vec<_> = keys.split(' ').map(|key| Self::TABLE.iter().find(|row| row.0 == key).unwrap()).collect();
        let keys: Vec<_> = rows.iter().map(|row| wide(row.0)).collect();
        let words: Vec<Vec<Word>> = rows.iter().map(|row| row.1.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let units: Vec<_> = (0..rows.len())
            .map(|i| {
                let choice = selected.filter(|s| s.0 == i).map(|s| words[i].iter().position(|w| *w == wide(s.1)).unwrap());
                Unit {
                    words: words[i].iter().map(|w| &w[..]).collect(), scores: if shares { rows[i].2 } else { &[] }, key: &keys[i],
                    value: &words[i][choice.unwrap_or(0)], selected: choice.unwrap_or(0) as u32, locked: choice.is_some(), ..Default::default()
                }
            })
            .collect();
        self.model.begin().unwrap();
        let mut graph = Graph::default();
        graph.build(&mut self.model, &[], &units, true).unwrap();
        self.model.end().unwrap();
        let mut result: Vec<_> = units.iter().map(|u| u.selected as usize).collect();
        // The session does not change a unit that the user selected.
        for choice in graph.choices().iter().filter(|c| !units[c.position].locked) {
            result[choice.position] = choice.selected as usize;
        }
        let text = result.iter().zip(&words).map(|(&i, words)| String::from_utf16(&words[i]).unwrap()).collect();
        let scores = graph.layers.iter().flat_map(|l| &l.paths).filter(|p| *p.word == *wide(phrase)).map(|p| p.score.to_bits()).collect();
        (text, scores)
    }
    fn best(&mut self, keys: &str) -> String {
        self.read(keys, true, None, "").0
    }
    fn menu(&mut self, keys: &str) -> Vec<String> {
        self.menu_in(keys, false)
    }
    fn menu_in(&mut self, keys: &str, fixed_order: bool) -> Vec<String> {
        let rows: Vec<_> = keys.split(' ').map(|key| Self::TABLE.iter().find(|row| row.0 == key).unwrap()).collect();
        let keys: Vec<_> = rows.iter().map(|row| wide(row.0)).collect();
        let words: Vec<Vec<Word>> = rows.iter().map(|row| row.1.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let mut units: Vec<_> = (0..rows.len())
            .map(|i| Unit { words: words[i].iter().map(|w| &w[..]).collect(), scores: rows[i].2, key: &keys[i], value: &words[i][0], ..Default::default() })
            .collect();
        self.model.begin().unwrap();
        let menu = Graph::menu(Some(&mut self.model), &mut units, 0, &[], true, false, fixed_order).unwrap();
        self.model.end().unwrap();
        menu.iter().map(|item| String::from_utf16(&item.word).unwrap()).collect()
    }
}

#[test]
fn a_phrase_with_a_rare_reading_gets_the_deductions_of_its_characters() {
    let mut db = Readings::new();
    // The other input methods have no shares. There, the more common phrase wins.
    assert_eq!(db.read("wji 2u4", false, None, "").0, "他的");
    let (text, scores) = db.read("wji 2u4", true, None, "他的");
    assert_eq!(text, "拖地");
    // The phrase 他的 gets both shares. Both are below 1/3, so they count two times.
    assert!((f64::from_bits(scores[0]) - (-4.35 - 2.0 * (0.92 + 1.18))).abs() < 1e-9);
    // A more common reading counts one time.
    let scores = db.read("d04 2k7", true, None, "看的").1;
    assert!(scores.iter().any(|&s| (f64::from_bits(s) - (-5.03 - 0.08 - 0.33)).abs() < 1e-9));
    // The pair 他 and 的 gets the shares too. Without the phrase, only the pair can give 他的.
    db.insert("", "他的", "NULL", 0, "NULL");
    assert_eq!(db.read("wji 2u4", false, None, "").0, "他的");
    assert_eq!(db.best("wji 2u4"), "拖地");
}

/// 注音 has the key `>`, so the rows of 智慧選字 for it also start with `@>`. The usual table has only 。 and other marks there, and 智慧選字 does not
/// choose them. A table of the user can have characters. The pairs whose texts have this start in the file change no result.
#[test]
fn a_pair_with_a_reserved_sign_changes_no_result() {
    let inputs = [">", "wji >", "> 2k7", "wji > 2k7", "wji 2u4 >", "d04 2k7 > w8 2k7", "tj/6 fu/4 >"];
    let mut results = Vec::new();
    for pairs in [false, true] {
        let mut db = Readings::new();
        // The user corrected the character alone, after 他, and before 得, and one phrase with two keys.
        for (context, word) in [("@>", "乎"), ("他", "@>:乎"), ("乎", "@2k7:得"), ("@> 2k7", "乎的")] {
            db.insert(context, word, "NULL", 2, "NULL");
        }
        for (word, base) in [("之", "-2.0"), ("乎", "-2.4")] {
            db.insert("", word, base, 0, "NULL");
        }
        if pairs {
            for (context, word) in [
                ("@>他", "之"), ("@>他", "@>@home"), ("@>@home", "的"), ("@>^^", "他"), ("@>@>", "之"), ("@>2k7", "得"), ("@>之", "得"), ("他", "@>@home"), ("他", "@>*"),
                ("他", "@>@>"), ("看", "@>-的"), ("乎", "@>@2k7"), ("@>+", "看"), ("@>~他", "的"), ("@>!#e/", "他"),
            ] {
                db.insert(context, word, "NULL", 9, "NULL");
            }
        }
        let one = |keys: &&str| (db.read(keys, true, None, "的"), db.menu(keys), db.menu_in(keys, true));
        results.push(inputs.iter().map(one).collect::<Vec<_>>());
    }
    assert_eq!(results[0], results[1]);
    // The corrections have an effect in both cases.
    assert_eq!((&results[0][0].0.0[..], &results[0][2].0.0[..]), ("乎", "乎的"));
}

/// The spoken tone of 一 has no deduction, see spoken.rs.
#[test]
fn a_spoken_tone_is_as_good_as_the_usual_one() {
    use crate::spoken::tests::{LISTS, ROWS, TEXTS};
    let folder = Fixture::new();
    let mut model = Model::open(&folder.database("lime.db"), "", false, false).unwrap();
    for (context, word, base) in ROWS {
        crate::common::run(&model.db, &format!("INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{word}',{base},0,NULL)")).unwrap();
    }
    let shares = |list: &str| -> Vec<f64> {
        let place = |one: char, list: &str| list.chars().position(|other| other == one).map_or(0.0, |place| 1.0 / (place + 1) as f64);
        list.chars().map(|one| (place(one, list) / LISTS.iter().map(|other| place(one, other.1)).sum::<f64>()).log10()).collect()
    };
    for (keys, expected) in TEXTS {
        let rows: Vec<_> = keys.split(' ').map(|key| LISTS.iter().find(|row| row.0 == key).unwrap()).collect();
        let keys: Vec<_> = rows.iter().map(|row| wide(row.0)).collect();
        let words: Vec<Vec<Word>> = rows.iter().map(|row| row.1.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let scores: Vec<_> = rows.iter().map(|row| shares(row.1)).collect();
        let units: Vec<_> = (0..rows.len())
            .map(|i| Unit { words: words[i].iter().map(|w| &w[..]).collect(), scores: &scores[i], key: &keys[i], value: &words[i][0], ..Default::default() })
            .collect();
        model.begin().unwrap();
        // The graph gets the units one by one, as in the program.
        let mut graph = Graph::default();
        for end in 1..=units.len() {
            graph.build(&mut model, &[], &units[..end], true).unwrap();
        }
        model.end().unwrap();
        let mut text = vec![Word::new(); units.len()];
        for choice in graph.choices() {
            text[choice.position] = words[choice.position][choice.selected as usize].clone();
        }
        assert_eq!(String::from_utf16(&text.concat()).unwrap(), expected);
    }
}

#[test]
fn a_reading_row_gives_a_phrase_with_a_second_reading() {
    let mut db = Readings::new();
    assert_eq!(db.best("w8 2k7"), "他的");
    let (text, scores) = db.read("tj/6 fu/4", true, None, "重慶");
    assert_eq!(text, "重慶");
    // The path of the row has no deduction.
    assert!(scores.iter().any(|&s| (f64::from_bits(s) - (-4.86 + 0.75)).abs() < 1e-9));
    // The menu uses the best path of a phrase. 蟲慶 has no row, and its score is between the two paths of 重慶.
    db.insert("", "蟲慶", "-5.2", 0, "NULL");
    assert_eq!(db.read("tj/6 fu/4", true, None, "").0, "重慶");
    assert_eq!(db.menu("tj/6 fu/4")[..2], ["重慶", "蟲慶"]);
    // The word list has the phrase only for the other keys.
    assert_eq!(db.best("5j/4 fu/4"), "重慶");
}

#[test]
fn choices_of_the_user_have_no_deduction_for_a_rare_reading() {
    // A pair that the user taught, an imported phrase, a learned phrase that has no supplied score, and a phrase that
    // the user added for these keys.
    for (context, word, base, uses, order) in [
        ("他", "的", "-0.82", 1, "NULL"), ("", "他的", "-4.35", 0, "2"), ("", "他的", "NULL", 1, "NULL"), ("@wji 2u4", "他的", "NULL", 0, "-1"),
    ] {
        let mut db = Readings::new();
        assert_eq!(db.best("wji 2u4"), "拖地");
        db.insert(context, word, base, uses, order);
        let (text, scores) = db.read("wji 2u4", true, None, "他的");
        assert_eq!(text, "他的", "{context} {word} {uses} {order}");
        if context.is_empty() {
            assert_eq!(scores, db.read("wji 2u4", false, None, "他的").1);
        }
    }
    // The user selected one character. The phrase gets only the share of the other one.
    let mut db = Readings::new();
    let (text, scores) = db.read("wji 2u4", true, Some((0, "他")), "他的");
    assert_eq!(text, "他的");
    assert!((f64::from_bits(scores[0]) - (-4.35 - 2.0 * 1.18)).abs() < 1e-9);
    assert_eq!(db.read("wji 2u4", true, Some((1, "的")), "").0, "他的");
}

#[test]
fn a_selection_with_the_usual_keys_does_not_change_a_rare_reading() {
    let mut db = Readings::new();
    // One selection of 他的 writes the shared row and the row with the keys.
    db.insert("", "他的", "-4.35", 1, "NULL");
    db.insert("@w8 2k7", "他的", "-4.35", 1, "NULL");
    assert_eq!(db.best("w8 2k7"), "他的");
    assert_eq!(db.best("wji 2u4"), "拖地");
    // The other input methods use the shared row.
    assert_eq!(db.read("wji 2u4", false, None, "").0, "他的");
    // A selection with the rare keys stays.
    db.insert("@wji 2u4", "他的", "NULL", 1, "NULL");
    assert_eq!(db.best("wji 2u4"), "他的");
    // The list of readings has 看得 for these keys, so the shared row counts. 得 is rare there.
    let mut db = Readings::new();
    assert_eq!(db.best("d04 2k7"), "看的");
    db.insert("", "看得", "-5.15", 1, "NULL");
    assert_eq!(db.best("d04 2k7"), "看得");
    assert_eq!(db.menu("d04 2k7")[0], "看得");
    // The same rule for a character. 的 keeps its use for ㄉㄜ˙.
    let mut db = Readings::new();
    let before = [db.read("2u4", true, None, "的").1, db.read("2k7", true, None, "的").1];
    // The model keeps the row of a character, so the change needs a new model.
    db = Readings::new();
    db.insert("", "的", "-1.26", 1, "NULL");
    assert_eq!(db.read("2u4", true, None, "的").1, before[0]);
    assert_ne!(db.read("2k7", true, None, "的").1, before[1]);
}

#[test]
fn an_untaught_pair_does_not_hide_a_taught_pair() {
    let mut db = Readings::new();
    // Before the deduction, the pair 重 and 的 has the better score.
    db.insert("重", "的", "-0.1", 0, "NULL");
    assert_eq!(db.read("tj/6 2u4", false, None, "").0, "重的");
    db.insert("蟲", "的", "NULL", 1, "NULL");
    assert_eq!(db.best("tj/6 2u4"), "蟲的");
}

#[test]
fn a_phrase_of_the_user_keeps_its_place_in_the_menu() {
    // An imported phrase and a learned phrase. The listed word 重慶 has the bonus of the list of readings.
    for (base, uses, order) in [("-4.5", 0, "2"), ("-6", 1, "NULL")] {
        let mut db = Readings::new();
        db.insert("", "蟲慶", base, 0, "NULL");
        assert_eq!(db.menu("tj/6 fu/4")[..2], ["重慶", "蟲慶"]);
        db.insert("", "蟲慶", base, uses, order);
        assert_eq!(db.menu("tj/6 fu/4")[..2], ["蟲慶", "重慶"]);
        // The rule is only for the menu.
        assert_eq!(db.best("tj/6 fu/4"), "重慶");
    }
    // The rows with the keys have no second bonus: a phrase that the user added and sent stays after a selected one.
    let mut db = Readings::new();
    db.insert("@tj/6 fu/4", "蟲慶", "NULL", 1, "-1");
    db.insert("@tj/6 fu/4", "重慶", "NULL", 2, "NULL");
    assert_eq!(db.menu("tj/6 fu/4")[..2], ["重慶", "蟲慶"]);
}

/// The score of the character for its keys after the number of corrections, and the score without one.
fn learned_character(uses: i32, shares: bool) -> f64 {
    let mut db = Readings::new();
    db.insert("", "蟲", "-4.2", uses, "NULL");
    f64::from_bits(db.read("tj/6", shares, None, "蟲").1[0])
}

#[test]
fn one_corrected_character_has_a_small_effect() {
    let same = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
    same(learned_character(0, true), -4.2);
    same(learned_character(1, true), -4.2 + 0.3);
    same(learned_character(2, true), -4.2 + 0.6);
    // Many corrections have at most the effect that each selection had before.
    same(learned_character(20, true), -4.2 + 601f64.log10());
    // A negative number from a damaged row has no effect.
    same(learned_character(-1, true), -4.2);
    // One correction of 蟲 does not change the phrase 重慶.
    let mut db = Readings::new();
    db.insert("", "蟲", "-4.2", 1, "NULL");
    db.insert("@tj/6", "蟲", "NULL", 1, "NULL");
    assert_eq!(db.best("tj/6 fu/4"), "重慶");
    // The character alone changes only after more corrections.
    assert_eq!(db.best("tj/6"), "重");
    db.insert("", "蟲", "-4.2", 3, "NULL");
    assert_eq!(db.best("tj/6"), "蟲");
}

#[test]
fn a_corrected_character_is_weaker_than_a_phrase_after_a_word() {
    let mut db = Readings::new();
    db.insert("看", "@2k7:得", "NULL", 1, "NULL");
    let after = |db: &mut Readings, text| db.read("d04 2k7", true, None, text).1.iter().map(|&s| f64::from_bits(s)).fold(f64::MIN, f64::max);
    let one = after(&mut db, "得");
    db.insert("看", "@2k7:得", "NULL", 2, "NULL");
    // The second use divides the deduction by two.
    assert!((after(&mut db, "得") - one - 0.5).abs() < 1e-9);
    let mut db = Readings::new();
    db.insert("看", "@w8 2k7:他的", "NULL", 1, "NULL");
    let before = f64::from_bits(db.read("d04", true, None, "看").1[0]);
    let phrase = db.read("d04 w8 2k7", true, None, "他的").1.iter().map(|&s| f64::from_bits(s)).fold(f64::MIN, f64::max);
    assert!((phrase - before + 0.1).abs() < 1e-9 && (one - before + 1.0).abs() < 1e-9, "{before} {phrase} {one}");
}

#[test]
fn a_corrected_character_teaches_the_phrases_with_its_neighbors() {
    let text: Vec<Word> = "在臺灣嗎".chars().map(|c| wide(&c.to_string())).collect();
    let key = wide("a");
    let rows = |locked: &[usize], marks: &[usize]| -> Vec<String> {
        let units: Vec<_> = text
            .iter()
            .enumerate()
            .map(|(i, w)| Unit {
                words: vec![&w[..]], value: w, key: if marks.contains(&i) { &[] } else { &key[..] },
                locked: locked.contains(&i), span: usize::from(locked.contains(&i)), ..Default::default()
            })
            .collect();
        corrections(&units, true).iter().map(|w| String::from_utf16(w).unwrap()).collect()
    };
    assert_eq!(rows(&[1], &[]), ["在臺", "臺灣"]);
    assert_eq!(rows(&[0], &[]), ["在臺"]);
    assert_eq!(rows(&[3], &[]), ["灣嗎"]);
    // A mark is no neighbor. Without a neighbor, the character stays alone.
    assert_eq!(rows(&[1], &[0]), ["臺灣"]);
    assert_eq!(rows(&[1], &[0, 2]), ["臺"]);
    // Two selected characters are one phrase, as before.
    assert_eq!(rows(&[1, 2], &[]), ["臺灣"]);
    assert_eq!(rows(&[], &[]), [""; 0]);
}

/// 300 random profiles with 6 selections each, half of them with added phrases of the trial version. The number is
/// the hash of all results and all path scores of the code before the marks (commit 61b4f85).
/// The scores of one learned character changed later, see `character_bonus`. With the old scores (`weak` = false and
/// `CHARACTER_AFTER_WORD` = -0.1), the hash was still 4e49c9f8…, and with the new scores it was 1fa65077….
/// Then the score of an added phrase (`ADDED_SCORE`) changed. With the old score of -1.5, the hash is still 1fa65077….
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
        for context in ["", "@#e/k1 #e/k2", "*#e/k1 #e/k2", "+#e/k1 #e/k2", "!#e/k1 #e/k2", "@#e/k1", "@#e/k2", "甲", "乙"] {
            for text in texts {
                let other_length = context.starts_with(['@', '*', '+', '!']) && text.chars().count() != context.split(' ').count();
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
                let sql = format!("INSERT OR IGNORE INTO ngram(context,word,basescore,userscore,customorder) VALUES('{context}','{text}',{base},{},{order})", random.next(4));
                db.model.db.execute(&std::ffi::CString::new(sql).unwrap(), &[]).unwrap();
            }
        }
        let (mut line, mut rounded) = (format!("{marks} {seed}"), format!("{marks} {seed}"));
        for _ in 0..6 {
            let best = format!(" {}{}", db.best(true), db.best(false));
            line += &best;
            rounded += &best;
            for graph in [db.graph(true).1, db.graph(false).1] {
                for path in graph.layers.iter().flat_map(|layer| &layer.paths) {
                    line += &format!(",{:x}", path.score.to_bits());
                    rounded += &format!(",{:.6}", path.score);
                }
            }
            let text = texts[4 + random.next(4)];
            let (start, span) = [(0, 1), (1, 1), (0, 2)][random.next(3)];
            match random.next(4) {
                0 => db.select(text, random.next(2)),
                1 => db.pick(text, start, span, false, true),
                _ => db.pick(text, start, span, true, random.next(3) != 0),
            }
        }
        [line + "\n", rounded + "\n"]
    };
    // Four threads share the profiles. The hash uses their order.
    let mut lines: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|part| scope.spawn(move || (part..300).step_by(4).map(|n| (n, profile(n >= 150, n % 150))).collect::<Vec<_>>()))
            .collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    lines.sort_unstable();
    let hash = |kind: usize| -> String {
        let mut hash = Sha256::new();
        for (_, line) in &lines {
            hash.update(&line[kind]);
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    };
    // The last bit of a logarithm depends on the system. The texts and the rounded scores do not.
    if cfg!(windows) {
        assert_eq!(hash(0), "ec08bf8cd3074c59cc54fc245a3b5fdd9919632e5603a26e0eb07f09eef6864d", "the hash of the texts: {}", hash(1));
    }
    assert_eq!(hash(1), "2c3391307d23cebfb6baf64439c99d71efddedb80308df9487c97f56aec7473c");
}

/// txt/artificial_model.sqlite is large enough for a sentence.
#[test]
fn the_artificial_model_selects_a_sentence() {
    let folder = Fixture::new();
    let path = folder.path("model.db");
    std::fs::write(&path, include_bytes!("../../txt/artificial_model.sqlite")).unwrap();
    let mut model = Model::open(&path, "", true, false).unwrap();
    let choices = ["金今", "添天", "添天", "器汽氣", "很", "好"].map(|text| text.chars().map(|c| wide(&c.to_string())).collect::<Vec<_>>());
    let keys = ["rup", "wu0", "wu0", "fu4", "cp3", "cl3"].map(wide);
    let units: Vec<_> = choices
        .iter()
        .zip(&keys)
        .map(|(words, key)| Unit { words: words.iter().map(Vec::as_slice).collect(), key, ..Default::default() })
        .collect();
    let mut graph = Graph::default();
    graph.build(&mut model, &[], &units, true).unwrap();
    let mut found = graph.choices();
    found.sort_by_key(|c| c.position);
    let text: Vec<_> = found.iter().map(|c| String::from_utf16(&choices[c.position][c.selected as usize]).unwrap()).collect();
    assert_eq!(text.concat(), "今天天氣很好");
}

/// DIME asks for the fixed order. LIME does not, so a selection can move an entry there. A phrase that is only learned
/// comes at the end, so the menu before the learning is the start of each later menu.
#[test]
fn learning_moves_no_entry_of_a_menu_with_a_fixed_order() {
    // The keys, the characters of the table, and if the method is 注音 or the two-key mode
    for (phonetic, two_key) in [(false, false), (true, false), (false, true)] {
        let mut db = Learning::new();
        let prefix = if two_key { "#e/" } else { "" };
        // 庚 and 丙 are not in the model. 甲丙 is a more frequent phrase than 乙丙.
        let choices = ["庚乙甲", "丙丁"];
        let words: Vec<Vec<Word>> = choices.iter().map(|c| c.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let keys = ["k1", "k2"].map(|k| wide(&format!("{prefix}{k}")));
        let shares = [vec![0.0, -0.9, -0.1], vec![0.0, -0.2]];
        let make = |selected: [usize; 2], locked: bool, span: usize| -> Vec<Unit<'_>> {
            (0..2)
                .map(|i| Unit {
                    words: words[i].iter().map(|w| &w[..]).collect(), scores: if phonetic { &shares[i] } else { &[] }, key: &keys[i],
                    value: &words[i][selected[i]], selected: selected[i] as u32, locked, two_key, end: i == 1,
                    span: if span == 2 && i == 1 { 0 } else { span }, ..Default::default()
                })
                .collect()
        };
        let menus = |db: &mut Learning, fixed: bool| -> Vec<Vec<String>> {
            db.model.begin().unwrap();
            let mut graph = Graph::default();
            graph.build(&mut db.model, &[], &make([0, 0], false, 0), phonetic).unwrap();
            let mut all: Vec<Vec<MenuItem>> = (0..2)
                .map(|cursor| Graph::menu(Some(&mut db.model), &mut make([0, 0], false, 0), cursor, &[], phonetic, false, fixed).unwrap())
                .collect();
            all.extend((0..2).filter_map(|cursor| graph.current_menu(&make([0, 0], false, 0), cursor, fixed)));
            db.model.end().unwrap();
            all.iter().map(|menu| menu.iter().map(|item| String::from_utf16(&item.word).unwrap()).collect()).collect()
        };
        let (fixed, moving) = (menus(&mut db, true), menus(&mut db, false));
        assert_eq!(fixed.len(), if two_key { 4 } else { 2 });
        for (i, menu) in fixed.iter().enumerate() {
            let table: Vec<_> = choices[i % 2].chars().map(|c| c.to_string()).collect();
            assert_eq!(menu[..2], ["甲丙", "乙丙"]);
            assert_eq!(menu[2..], table);
        }
        for (selected, span) in [([1, 0], 2), ([2, 1], 1), ([1, 1], 1), ([1, 0], 2)] {
            for _ in 0..20 {
                let units = make(selected, true, span);
                let mut pairs = context_choices(&units, phonetic, None);
                if two_key {
                    pairs.extend(selection_choices(&units, 0, None));
                    pairs.extend(accepted_choices(&units));
                }
                let found = corrections(&units, phonetic);
                let rows: Vec<_> = found.iter().map(|w| (&[][..], &w[..])).chain(pairs.iter().map(|(c, w)| (&c[..], &w[..]))).collect();
                db.model.learn(&rows, found.len(), crate::model::ANY_GENERATION).unwrap();
                let now = menus(&mut db, true);
                for (menu, before) in now.iter().zip(&fixed) {
                    assert_eq!(menu[..before.len()], before[..]);
                    assert!(menu[before.len()..].iter().all(|word| word.chars().count() == 2));
                }
            }
        }
        // The default is the order of LIME.
        assert_ne!(menus(&mut db, false), moving);
        assert_eq!(menus(&mut db, false)[0][0], "乙丙");
    }
}

/// The user makes one phrase and then two more. The order of the learned phrases is the order of the table, and a second
/// use changes nothing. An added phrase with uses stays with the phrases.
#[test]
fn learned_phrases_come_after_the_characters_of_a_menu_with_a_fixed_order() {
    for (phonetic, two_key) in [(false, false), (true, false), (false, true)] {
        let mut db = Learning::new();
        let choices = ["戊庚乙甲", "己丙丁"];
        let words: Vec<Vec<Word>> = choices.iter().map(|c| c.chars().map(|c| wide(&c.to_string())).collect()).collect();
        let keys = ["k1", "k2"].map(|k| wide(&format!("{}{k}", if two_key { "#e/" } else { "" })));
        let menu = |db: &mut Learning, cursor: usize| -> Vec<String> {
            let mut units: Vec<_> = (0..2)
                .map(|i| Unit { words: words[i].iter().map(|w| &w[..]).collect(), key: &keys[i], value: &words[i][0], two_key, ..Default::default() })
                .collect();
            db.model.begin().unwrap();
            let menu = Graph::menu(Some(&mut db.model), &mut units, cursor, &[], phonetic, false, true).unwrap();
            db.model.end().unwrap();
            menu.iter().map(|item| String::from_utf16(&item.word).unwrap()).collect()
        };
        for cursor in 0..2 {
            let before = menu(&mut db, cursor);
            assert_eq!(before[..2], ["甲丙", "乙丙"]);
            let mut learned = Vec::new();
            for (word, order) in [("庚丁", vec!["庚丁"]), ("庚丁", vec!["庚丁"]), ("庚己", vec!["庚己", "庚丁"]), ("戊丁", vec!["戊丁", "庚己", "庚丁"])] {
                db.model.learn(&[(&[], &wide(word))], 1, crate::model::ANY_GENERATION).unwrap();
                learned = [before.clone(), order.iter().map(|w| w.to_string()).collect()].concat();
                assert_eq!(menu(&mut db, cursor), learned);
            }
            // A phrase of the model with uses stays in its place.
            db.model.learn(&[(&[], &wide("乙丙"))], 1, crate::model::ANY_GENERATION).unwrap();
            assert_eq!(menu(&mut db, cursor), learned);
            // The user adds a phrase that is learned. It then has the place of an added phrase.
            db.model.db.query(c"UPDATE ngram SET customorder=1 WHERE context='' AND word='庚丁'", &[]).unwrap().finish().unwrap();
            db.model.cache.clear();
            let mut added = [&before[..2], &["庚丁".to_string()], &before[2..]].concat();
            added.extend(["戊丁", "庚己"].map(String::from));
            assert_eq!(menu(&mut db, cursor), added);
            db.model.db.query(c"DELETE FROM ngram WHERE basescore IS NULL", &[]).unwrap().finish().unwrap();
            db.model.db.query(c"UPDATE ngram SET userscore=0", &[]).unwrap().finish().unwrap();
            db.model.cache.clear();
            assert_eq!(menu(&mut db, cursor), before);
        }
    }
}

/// An imported phrase and a phrase of the list of readings
#[test]
fn a_fixed_order_puts_a_phrase_of_the_user_after_the_supplied_phrases() {
    let menu = |db: &mut Readings| db.menu_in("tj/6 fu/4", true);
    let mut db = Readings::new();
    db.insert("", "蟲慶", "-5.2", 0, "NULL");
    let before = menu(&mut db);
    assert_eq!(before[..2], ["重慶", "蟲慶"]);
    for (uses, order) in [(1, "NULL"), (20, "NULL"), (0, "2"), (3, "-1")] {
        db.insert("", "蟲慶", "-5.2", uses, order);
        db.insert("@tj/6 fu/4", "蟲慶", "NULL", uses, order);
        assert_eq!(menu(&mut db), before);
    }
}

/// Characters that are only in the list. The first code is as `xi` of 倉頡: it has the mark 、 before 丶 and 广.
/// `hidden` leaves them out, as the versions before did.
struct Listed {
    db: Learning,
    units: Vec<(Word, Vec<Word>, Vec<f64>)>,
}
impl Listed {
    fn new(units: &[(&str, &str, &str)]) -> Self {
        Self::with("#c/", units)
    }
    fn with(prefix: &str, units: &[(&str, &str, &str)]) -> Self {
        let mut db = Learning::new();
        // The model likes these characters more than all others.
        for (context, word) in [("", "丶"), ("", "甲丶"), ("", "丶丙"), ("甲", "丶"), ("甲", "丁")] {
            db.model.db.query(c"INSERT INTO ngram(context,word,basescore,userscore,customorder) VALUES(?,?,-0.1,0,NULL)", &[&wide(context), &wide(word)]).unwrap().finish().unwrap();
        }
        let word = |c: char| wide(&c.to_string());
        let units = units.iter().map(|(key, usual, listed)| {
            let words: Vec<_> = usual.chars().chain(listed.chars()).map(word).collect();
            let shares = (0..words.len()).map(|i| if i < usual.chars().count() { 0.0 } else { LISTED_ONLY }).collect();
            (wide(&format!("{prefix}{key}")), words, shares)
        });
        Self { units: units.collect(), db }
    }
    /// `selected` has the choices of the user, and the other units have the first character.
    fn make(&self, selected: &[(usize, usize)], hidden: bool) -> Vec<Unit<'_>> {
        Self::units(&self.units, selected, hidden)
    }
    fn units<'a>(units: &'a [(Word, Vec<Word>, Vec<f64>)], selected: &[(usize, usize)], hidden: bool) -> Vec<Unit<'a>> {
        let mut result = Vec::new();
        for (i, (key, words, shares)) in units.iter().enumerate() {
            let choice = selected.iter().find(|s| s.0 == i).map(|s| s.1);
            let count = if hidden { shares.iter().filter(|&&s| s == 0.0).count() } else { words.len() };
            let index = choice.unwrap_or(0);
            result.push(Unit {
                words: words[..count].iter().map(|w| &w[..]).collect(), scores: if hidden { &[] } else { shares }, key,
                value: &words[index], selected: index as u32, locked: choice.is_some(), span: usize::from(choice.is_some()),
                ..Default::default()
            });
        }
        result
    }
    fn text(&mut self, selected: &[(usize, usize)], hidden: bool) -> String {
        let mut graph = Graph::default();
        let mut result: Vec<_> = (0..self.units.len()).map(|i| selected.iter().find(|s| s.0 == i).map_or(0, |s| s.1)).collect();
        self.db.model.begin().unwrap();
        let units = Self::units(&self.units, selected, hidden);
        graph.build(&mut self.db.model, &[], &units, false).unwrap();
        self.db.model.end().unwrap();
        for choice in graph.choices().iter().filter(|c| !units[c.position].locked) {
            result[choice.position] = choice.selected as usize;
        }
        result.iter().zip(&self.units).map(|(&i, unit)| String::from_utf16(&unit.1[i]).unwrap()).collect()
    }
    fn send(&mut self, selected: &[(usize, usize)]) {
        let units = self.make(selected, false);
        let (words, pairs) = (corrections(&units, false), context_choices(&units, false, None));
        let rows: Vec<_> = words.iter().map(|w| (&[][..], &w[..])).chain(pairs.iter().map(|(c, w)| (&c[..], &w[..]))).collect();
        self.db.model.learn(&rows, words.len(), crate::model::ANY_GENERATION).unwrap();
    }
}

#[test]
fn a_character_that_is_only_in_the_list_needs_a_selection() {
    let xi = ("xi", "、", "丶广");
    let (left, right) = (("k1", "甲乙", ""), ("k2", "丁丙", ""));
    for (codes, place) in [(vec![xi], 0), (vec![left, xi], 1), (vec![xi, right], 0), (vec![left, xi, right], 1), (vec![left, xi, xi, right], 1)] {
        let new = || Listed::new(&codes);
        let mut text = new();
        let before = text.text(&[], true);
        assert_eq!(before.chars().nth(place), Some('、'));
        assert_eq!(text.text(&[], false), before);
        // Selections of 丶 and 广 for other codes do not change this code.
        for (context, word) in [("", "丶"), ("", "广"), ("", "甲丶"), ("甲", "丶"), ("甲", "广"), ("@#c/i", "丶"), ("甲", "@#c/i:丶")] {
            text.db.model.learn(&[(&wide(context), &wide(word))], usize::from(context.is_empty()), crate::model::ANY_GENERATION).unwrap();
        }
        assert_eq!(text.text(&[], false), text.text(&[], true));
        assert_eq!(text.text(&[], false).chars().nth(place), Some('、'));
        // The list has all characters.
        let units = text.make(&[], false);
        assert_eq!(units[place].words, [wide("、"), wide("丶"), wide("广")]);
        for (choice, word) in [(1, '丶'), (2, '广')] {
            let mut text = new();
            let menu = Graph::menu(Some(&mut Learning::new().model), &mut text.make(&[], false), place, &[], false, false, true).unwrap();
            let singles: Vec<_> = menu.iter().filter(|item| item.indices.len() == 1).map(|item| String::from_utf16(&item.word).unwrap()).collect();
            assert_eq!(singles, ["、", "丶", "广"]);
            // The selection stays, and DIME learns it for this code.
            assert_eq!(text.text(&[(place, choice)], false).chars().nth(place), Some(word));
            text.send(&[(place, choice)]);
            assert_eq!(text.text(&[], false).chars().nth(place), Some(word));
        }
    }
}

/// 自建 with the table cj5, and 行列40: the prefix of 智慧選字 is the full name of the table, so the picks from the list have nearly the same
/// context. A correction wins in the text and changes no count of the list.
#[test]
fn a_correction_keeps_the_picks_of_the_list() {
    for table in ["cj5", "array40"] {
        let place = format!("@#{table}/ab");
        let mut text = Listed::with(&format!("#{table}/"), &[("ab", "甲乙丙丁戊", "")]);
        let picks = [("乙", 2), ("丙", 1)];
        for (word, uses) in picks {
            crate::uses::add(&mut text.db.model.db, &wide(&place), &wide(word), uses).unwrap();
        }
        let rows = |text: &Listed, context: &str| {
            let sql = format!("SELECT word||userscore FROM ngram WHERE context='{context}' AND userscore>0 ORDER BY userscore DESC");
            crate::fixture::rows(&text.db.model.db, &sql)
        };
        let list = |text: &mut Listed| -> Vec<Word> {
            let menu = Graph::menu(Some(&mut text.db.model), &mut Listed::units(&text.units, &[], false), 0, &[], false, false, true).unwrap();
            menu.into_iter().map(|item| item.word).collect()
        };
        let before = list(&mut text);
        for (choice, word) in [(3, "丁"), (4, "戊"), (3, "丁")] {
            text.send(&[(0, choice)]);
            assert_eq!(rows(&text, &format!("{place} #{table}/")), [format!("{word}1")], "{table}: only the last correction counts");
            assert_eq!(rows(&text, &place), ["乙2", "丙1"], "{table}: the picks stay");
            assert_eq!(list(&mut text), before, "{table}: no candidate moves");
        }
        // Only the row with the keys, without the uses of the text in all input methods. Many picks do not hide it.
        let model = &mut text.db.model;
        crate::common::run(&model.db, "UPDATE ngram SET userscore=0 WHERE context=''").unwrap();
        crate::uses::add(&mut model.db, &wide(&place), &wide("乙"), 40).unwrap();
        model.cache.clear();
        assert_eq!(text.text(&[], false), "丁", "{table}: the correction wins");
        assert_eq!(list(&mut text), before, "{table}: no candidate moves");
    }
}

/// The own `Generic.cin` of DIME and the table `custom` of LIME have the same prefix `#g/`. A phrase that the user learned or added with one
/// table never appears for the same keys of a table with other characters: each character must be a candidate of its key.
#[test]
fn a_phrase_of_another_own_table_does_not_appear() {
    let first = [("a", "天地", ""), ("b", "汽氣", "")];
    // No common character, only one common character, and both characters at the wrong key
    for second in [[("a", "日月", ""), ("b", "山水", "")], [("a", "日天", ""), ("b", "山水", "")], [("a", "日月", ""), ("b", "山氣", "")], [("a", "日氣", ""), ("b", "山天", "")]] {
        let mut text = Listed::with("#g/", &second);
        let other = Listed::with("#g/", &second);
        let list = |text: &mut Listed, cursor: usize| {
            let menu = Graph::menu(Some(&mut text.db.model), &mut Listed::units(&text.units, &[], false), cursor, &[], false, false, true).unwrap();
            menu.into_iter().map(|item| String::from_utf16(&item.word).unwrap()).collect::<Vec<_>>()
        };
        let before = (text.text(&[], false), list(&mut text, 0), list(&mut text, 1));
        let own = std::mem::replace(&mut text.units, Listed::with("#g/", &first).units);
        for _ in 0..5 {
            text.send(&[(0, 0), (1, 1)]);
        }
        crate::common::run(&text.db.model.db, "INSERT INTO ngram(context,word,userscore,customorder) VALUES('@#g/a #g/b','天汽',9,-1),('@#g/a #g/b','天氣',9,-1)
            ON CONFLICT(context,word) DO UPDATE SET userscore=9,customorder=-1").unwrap();
        text.db.model.cache.clear();
        assert_eq!(text.text(&[], false), "天氣");
        text.units = own;
        assert_eq!((list(&mut text, 0), list(&mut text, 1)), (before.1, before.2), "{second:?}");
        let found = text.text(&[], false);
        assert!(!["天氣", "天汽"].contains(&&found[..]), "{second:?}: {found}");
        // A common character has the count of the word in all input methods, but no phrase comes from the other table.
        assert!(found.chars().zip(&other.units).all(|(c, unit)| unit.1.contains(&wide(&c.to_string()))), "{second:?}: {found}");
    }
}

/// An earlier version wrote the correction in the place of the list. It counts until the user corrects the code again.
#[test]
fn an_earlier_correction_in_the_place_of_the_list_counts() {
    for (prefix, own) in [("#cj5/", "@#cj5/ab"), ("#array40/", "@#array40/ab"), ("#c/", "@#c/ab"), ("", "@ab")] {
        let mut text = Listed::with(prefix, &[("ab", "甲乙丙", "")]);
        assert_eq!(text.text(&[], false), "甲", "{prefix}");
        crate::uses::add(&mut text.db.model.db, &wide(own), &wide("乙"), 1).unwrap();
        text.db.model.cache.clear();
        assert_eq!(text.text(&[], false), "乙", "{prefix}");
        text.send(&[(0, 2)]);
        assert_eq!(text.text(&[], false), "丙", "{prefix}");
    }
}

#[test]
fn the_other_characters_of_the_code_give_the_same_text() {
    // As `kdd`, where the code has usual characters too
    for codes in [vec![("k1", "丙甲", "丶"), ("k2", "丁丙", "")], vec![("k1", "甲乙", ""), ("k2", "丁丙", "丶广")], vec![("k2", "庚", "丶"), ("k1", "丁丙", "丶")]] {
        let mut text = Listed::new(&codes);
        assert_eq!(text.text(&[], false), text.text(&[], true));
        assert!(!text.text(&[], false).contains('丶'));
    }
}
