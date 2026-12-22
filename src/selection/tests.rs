use super::*;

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
        (corrections(&units, false), context_choices(&units, false, None).remove(0))
    };
    assert_eq!(learned(&text), (vec![wide("甲丁")], (wide("@k k"), wide("甲丁"))));
    text.boundary[0] = true;
    assert_eq!(learned(&text), (vec![], (wide("@k"), wide("甲"))));
}
