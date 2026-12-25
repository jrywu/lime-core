//! A simulated user who corrects each error. The test measures what the corrections teach.
use super::limits::read_table;
use super::*;

const COMMA: &str = "，";

/// The state of one unit of the text. The table has its characters.
#[derive(Clone, Default)]
struct Cell {
    selected: u32,
    locked: bool,
    span: usize,
    boundary: bool,
    end: bool,
}

struct Case<'a> {
    phonetic: bool,
    two_key: bool,
    /// The key, the characters, and their shares
    units: Vec<&'a (Word, Vec<Word>, Vec<f64>)>,
    truth: Vec<Word>,
}

impl<'a> Case<'a> {
    fn units<'b>(&'b self, cells: &[Cell], mark: &'b Word) -> Vec<Unit<'b>> {
        let made = self.units.iter().zip(cells).map(|((key, words, scores), cell)| Unit {
            words: words.iter().map(Vec::as_slice).collect(),
            scores,
            key,
            value: &words[cell.selected as usize],
            selected: cell.selected,
            locked: cell.locked,
            span: cell.span,
            boundary: cell.boundary,
            end: cell.end,
            two_key: self.two_key,
            ..Default::default()
        });
        let mark = Unit { words: vec![mark], value: mark, punctuation: true, two_key: self.two_key, ..Default::default() };
        made.chain([mark]).collect()
    }
    fn convert(&self, model: &mut Model, cells: &mut [Cell]) -> Graph {
        let mark = wide(COMMA);
        let mut graph = Graph::default();
        model.begin().unwrap();
        let units = self.units(cells, &mark);
        // 注音 and 二碼 keep the mark in the text. The other methods send the text before it.
        let count = if self.phonetic || self.two_key { units.len() } else { units.len() - 1 };
        graph.build(model, &[], &units[..count], self.phonetic).unwrap();
        model.end().unwrap();
        for choice in graph.choices() {
            if let Some(cell) = cells.get_mut(choice.position) {
                cell.end = choice.end;
                // The host does not change a selection of the user.
                if !cell.locked {
                    cell.selected = choice.selected;
                }
            }
        }
        graph
    }
    fn wrong(&self, cells: &[Cell]) -> Vec<usize> {
        (0..cells.len()).filter(|&i| self.units[i].1[cells[i].selected as usize] != self.truth[i]).collect()
    }
    fn text(&self, cells: &[Cell]) -> Vec<&'a Word> {
        self.units.iter().zip(cells).map(|(unit, cell)| &unit.1[cell.selected as usize]).collect()
    }
    /// The list at a unit
    fn menu(&self, model: &mut Model, cells: &[Cell], cursor: usize) -> Vec<MenuItem> {
        let mark = wide(COMMA);
        let mut units = self.units(cells, &mark);
        units.pop();
        model.begin().unwrap();
        let menu = Graph::menu(Some(&mut *model), &mut units, cursor, &[], self.phonetic, false, false).unwrap();
        model.end().unwrap();
        menu
    }
    /// The entry with the most wrong characters that has only correct characters. With equal numbers, the first one has
    /// the fewest keys. `single`: the user selects only characters.
    fn pick(&self, menu: &[MenuItem], wrong: &[usize], single: bool) -> Option<usize> {
        let repairs = |item: &MenuItem| {
            let range = item.start..item.start + item.indices.len();
            let correct = range.clone().zip(&item.indices).all(|(i, &n)| self.units[i].1[n as usize] == self.truth[i]);
            let count = wrong.iter().filter(|i| range.contains(i)).count();
            if correct && (!single || item.indices.len() == 1) { count } else { 0 }
        };
        let best = menu.iter().map(repairs).max().filter(|&n| n > 0)?;
        menu.iter().position(|item| repairs(item) == best)
    }
}

/// Session::choose
fn choose(cells: &mut [Cell], item: &MenuItem, two_key: bool) {
    let (start, count) = (item.start, item.indices.len());
    // Session::split
    for (i, cell) in cells[..start].iter_mut().rev().take(8).enumerate() {
        if cell.span > i + 1 {
            cell.span = 0;
        }
    }
    for (cell, &n) in cells[start..].iter_mut().zip(&item.indices) {
        (cell.selected, cell.locked, cell.span) = (n, true, 0);
    }
    cells[start].span = count;
    if two_key && start > 0 && count > 1 {
        cells[start - 1].boundary = true;
        cells[start + count - 1].boundary = true;
    }
}

struct Work {
    cells: Vec<Cell>,
    selections: usize,
    keys: usize,
    /// The unit and the character of the wrong selection
    accident: Option<(usize, Word)>,
}

/// Correct the text. `right`: from the end of the text, because the cursor is there.
fn correct(case: &Case, model: &mut Model, first: &[Cell], right: bool, single: bool, learn: bool, slip: bool) -> Work {
    let mut work = Work { cells: first.to_vec(), selections: 0, keys: 0, accident: None };
    let mark = wide(COMMA);
    let mut place = case.units.len();
    let mut slip = slip;
    let mut accident = None;
    loop {
        let wrong: Vec<_> = case.wrong(&work.cells).into_iter().filter(|&i| Some(i) != accident).collect();
        let Some(&cursor) = (if right { wrong.last() } else { wrong.first() }) else { break };
        let menu = case.menu(model, &work.cells, cursor);
        let mut item = case.pick(&menu, &wrong, single).expect("the list has each character");
        if slip {
            // The user takes the next character of the list and does not see it.
            slip = false;
            let near = [item + 1, item.wrapping_sub(1)].into_iter().find(|&i| menu.get(i).is_some_and(|m| m.indices.len() == 1));
            if menu[item].indices.len() == 1
                && let Some(near) = near
            {
                item = near;
                accident = Some(cursor);
            }
        }
        work.selections += 1;
        work.keys += place.abs_diff(cursor) + 2 + item / 9;
        place = menu[item].start + menu[item].indices.len() - 1;
        let before = if case.two_key && learn { Some(case.convert(model, &mut work.cells.clone())) } else { None };
        choose(&mut work.cells, &menu[item], case.two_key);
        case.convert(model, &mut work.cells);
        if let Some(before) = before {
            let units = case.units(&work.cells, &mark);
            let pairs = selection_choices(&units, menu[item].start, Some(&before));
            write(model, &[], &pairs);
        }
        assert!(work.selections < 200);
    }
    work.accident = accident.map(|i| (i, case.units[i].1[work.cells[i].selected as usize].clone()));
    if work.selections > 0 {
        work.keys += case.units.len().abs_diff(place);
    }
    work
}

/// The rows with a use, for the output
fn used(model: &Model) -> Vec<String> {
    crate::fixture::rows(&model.db, "SELECT context||'>'||word||'='||userscore FROM ngram WHERE userscore>0 ORDER BY 1").into_iter().map(|row| row.replace(' ', "_")).collect()
}

fn write(model: &mut Model, words: &[Word], pairs: &[(Word, Word)]) {
    let rows: Vec<_> = words.iter().map(|w| (&[][..], &w[..])).chain(pairs.iter().map(|(c, w)| (&c[..], &w[..]))).collect();
    if !rows.is_empty() {
        let mut cache = std::mem::take(&mut model.cache);
        model.learn(&rows, words.len(), crate::model::ANY_GENERATION).unwrap();
        cache.clear_changed(&rows);
        model.cache = cache;
    }
}

#[derive(Default)]
struct Repeats(HashSet<(Word, Word, bool)>);
impl Repeats {
    fn pairs(truth: &[Word], i: usize) -> impl Iterator<Item = (Word, Word, bool)> {
        let before = i.checked_sub(1).map(|j| (truth[i].clone(), truth[j].clone(), true));
        before.into_iter().chain(truth.get(i + 1).map(|next| (truth[i].clone(), next.clone(), false)))
    }
    /// The errors that repeat an earlier error with the same character beside it. Then the new errors are known too.
    fn count(&mut self, truth: &[Word], wrong: &[usize]) -> usize {
        let again = wrong.iter().filter(|&&i| Self::pairs(truth, i).any(|pair| self.0.contains(&pair))).count();
        self.0.extend(wrong.iter().flat_map(|&i| Self::pairs(truth, i)));
        again
    }
}

/// The user types the text, takes the correct character at `place` from the list, and sends the text.
fn correct_one(case: &Case, model: &mut Model, place: usize) {
    let mark = wide(COMMA);
    let mut cells = vec![Cell::default(); case.units.len()];
    case.convert(model, &mut cells);
    let menu = case.menu(model, &cells, place);
    let wanted = |item: &&MenuItem| item.start == place && item.indices.len() == 1 && case.units[place].1[item.indices[0] as usize] == case.truth[place];
    let item = menu.iter().find(wanted).expect("the list has each character");
    let before = case.convert(model, &mut cells.clone());
    choose(&mut cells, item, case.two_key);
    let graph = case.convert(model, &mut cells);
    if case.two_key {
        let pairs = selection_choices(&case.units(&cells, &mark), place, Some(&before));
        write(model, &[], &pairs);
    }
    let units = case.units(&cells, &mark);
    let mut pairs = context_choices(&units, case.phonetic, Some(&graph));
    if case.two_key {
        pairs.extend(accepted_choices(&units));
    }
    write(model, &corrections(&units, case.phonetic), &pairs);
}

/// What the correction of one character changes. The files are the same as in `a_user_corrects_the_text`. USER_KIND is `PART/PARTS LINES`.
/// Each error of a line with only one error is one case, and each case starts without learning. The user corrects this character
/// one time and then three times. After that, the program converts the line again, up to LINES other lines where the same key has the
/// same character, and up to LINES other lines where the same key has another character. One row of the output has the number of the
/// line, the place, the corrections (0, 1 or 3), the group (`self`, `same` or `other`), the lines of this group in the text, the converted lines, their characters, the
/// wrong characters, and the wrong characters at this key.
#[test]
#[ignore = "needs a model and the files of the simulation"]
fn one_corrected_character_in_other_texts() {
    let case = std::env::var("USER_CASE").unwrap();
    let [file, table, keys, truth, output, method] = case.split('|').collect::<Vec<_>>()[..] else { panic!("{case}") };
    let kind = std::env::var("USER_KIND").unwrap();
    let (part, limit) = kind.split_once(' ').unwrap();
    let (part, parts) = part.split_once('/').unwrap();
    let [part, parts, limit] = [part, parts, limit].map(|n| n.parse::<usize>().unwrap());
    let table = std::fs::read_to_string(table).unwrap();
    let table = read_table(&table, method == "two-key");
    let mut model = Model::open(file, "", false, false).unwrap();
    model.db.execute(c"PRAGMA synchronous=OFF", &[]).unwrap();
    model.db.execute(c"PRAGMA journal_mode=MEMORY", &[]).unwrap();
    model.db.execute(c"CREATE INDEX IF NOT EXISTS used ON ngram(userscore) WHERE userscore>0", &[]).unwrap();
    let (keys, truths) = (std::fs::read_to_string(keys).unwrap(), std::fs::read_to_string(truth).unwrap());
    // The same text two times gives no more information.
    let mut seen = HashSet::new();
    let lines: Vec<_> = keys.lines().zip(truths.lines()).filter(|line| seen.insert(line.1)).collect();
    let cases: Vec<Case> = lines.iter().map(|(keys, truth)| Case {
        phonetic: method == "phonetic",
        two_key: method == "two-key",
        units: keys.split(' ').map(|key| &table[key]).collect(),
        truth: truth.chars().map(|c| wide(&c.to_string())).collect(),
    }).collect();
    let mut places: HashMap<&Word, Vec<(usize, usize)>> = HashMap::new();
    for (i, case) in cases.iter().enumerate() {
        for (j, unit) in case.units.iter().enumerate() {
            places.entry(&unit.0).or_default().push((i, j));
        }
    }
    let errors = |case: &Case, model: &mut Model| {
        let mut cells = vec![Cell::default(); case.units.len()];
        case.convert(model, &mut cells);
        case.wrong(&cells)
    };
    let mut rows = String::new();
    for (i, case) in cases.iter().enumerate().skip(part).step_by(parts) {
        let [place] = errors(case, &mut model)[..] else { continue };
        let (key, right) = (&case.units[place].0, &case.truth[place]);
        // Each line one time. The order depends only on the case, so two versions of the program have the same lines.
        let mut others: Vec<_> = places[key].iter().filter(|(line, _)| *line != i).copied().collect();
        others.dedup_by_key(|one| one.0);
        others.sort_by_key(|(line, _)| (line * 7919 + i * 104_729) % 1_000_003);
        let (same, other): (Vec<_>, Vec<_>) = others.into_iter().partition(|&(line, at)| cases[line].truth[at] == *right);
        for corrections in [0, 1, 3] {
            for _ in 0..[0, 1, 0, 2][corrections] {
                correct_one(case, &mut model, place);
            }
            for (name, group) in [("self", &vec![(i, place)]), ("same", &same), ("other", &other)] {
                let [mut characters, mut wrong, mut here] = [0; 3];
                for &(line, _) in group.iter().take(limit) {
                    let found = errors(&cases[line], &mut model);
                    characters += cases[line].units.len();
                    wrong += found.len();
                    here += found.iter().filter(|&&at| cases[line].units[at].0 == *key).count();
                }
                let (all, done) = (group.len(), group.len().min(limit));
                rows += &format!("{i}\t{place}\t{}\t{corrections}\t{name}\t{all}\t{done}\t{characters}\t{wrong}\t{here}\n", String::from_utf16_lossy(right));
            }
        }
        model.db.execute(c"DELETE FROM ngram WHERE basescore IS NULL AND userscore>0", &[]).unwrap();
        model.db.execute(c"UPDATE ngram SET userscore=0 WHERE userscore>0", &[]).unwrap();
        model.cache = Default::default();
    }
    std::fs::write(output, rows).unwrap();
}

/// Type a text, correct each error with the fewest keys, and send each part. USER_CASE has the paths of a copy of the model,
/// the table, the keys, the correct lines and the output, and the method `phonetic`, `two-key` or `other`, with `|` between
/// them. USER_KIND has words: `off` (no learning), `single` (the user selects only single characters), and `slip=N` (each Nth
/// corrected line has one wrong selection). `confirm`: each phrase that the user sends without a correction counts too.
/// `lose`: a phrase that was wrong because the user corrected a part of it loses one count. `pairs`: two words of the sent text that the model does not have as a pair count at each sending.
/// `accident`: in each line, the user replaces one correct unit by accident, sends the line, types it again, corrects it, and
/// sends it. `errors` counts the lines that the accident changed, and `retyped` the lines that are not as before after that.
/// The script
/// `scripts/simulate_user_corrections.py` of DIME makes the files.
#[test]
#[ignore = "needs a model and the files of the simulation"]
fn a_user_corrects_the_text() {
    let case = std::env::var("USER_CASE").unwrap();
    let [file, table, keys, truth, output, method] = case.split('|').collect::<Vec<_>>()[..] else { panic!("{case}") };
    let kind = std::env::var("USER_KIND").unwrap_or_default();
    let has = |name: &str| kind.split(' ').any(|word| word == name);
    let number = |name: &str| kind.split(' ').find_map(|w| w.strip_prefix(name)).map_or(0, |n| n.parse::<usize>().unwrap());
    let (learn, single, slip) = (!has("off"), has("single"), number("slip="));
    let (confirm, lose) = (has("confirm"), has("lose"));
    let table = std::fs::read_to_string(table).unwrap();
    let table = read_table(&table, method == "two-key");
    let mut model = Model::open(file, "", false, false).unwrap();
    model.db.execute(c"PRAGMA synchronous=OFF", &[]).unwrap();
    model.db.execute(c"PRAGMA journal_mode=MEMORY", &[]).unwrap();
    if has("accident") {
        // The test removes the uses after each line.
        model.db.execute(c"CREATE INDEX IF NOT EXISTS used ON ngram(userscore) WHERE userscore>0", &[]).unwrap();
    }
    // The second file never learns.
    let mut plain = Model::open(&format!("{file}.plain"), "", true, false).unwrap();
    let mark = wide(COMMA);
    let mut lines = String::new();
    let [mut characters, mut errors, mut again, mut first, mut first_again, mut new, mut selections, mut keys_used, mut corrected, mut accidents, mut back, mut retyped] = [0; 12];
    // The wrong selections: the key and the character
    let mut wrongly: HashSet<(Word, Word)> = HashSet::new();
    let (mut seen, mut seen_first) = (Repeats::default(), Repeats::default());
    let (all, truths) = (std::fs::read_to_string(keys).unwrap(), std::fs::read_to_string(truth).unwrap());
    for (keys, truth) in all.lines().zip(truths.lines()) {
        let case = Case {
            phonetic: method == "phonetic",
            two_key: method == "two-key",
            units: keys.split(' ').map(|key| &table[key]).collect(),
            truth: truth.chars().map(|c| wide(&c.to_string())).collect(),
        };
        let blank = vec![Cell::default(); case.units.len()];
        if has("accident") {
            // The text of the program is the wish of the user. So only the accident is wrong.
            let mut case = case;
            let mut start = blank.clone();
            case.convert(&mut model, &mut start);
            case.truth = case.text(&start).into_iter().cloned().collect();
            let send = |model: &mut Model, cells: &mut [Cell]| {
                let graph = case.convert(model, cells);
                let units = case.units(cells, &mark);
                let mut pairs = context_choices(&units, case.phonetic, Some(&graph));
                if case.two_key {
                    pairs.extend(accepted_choices(&units));
                }
                write(model, &corrections(&units, case.phonetic), &pairs);
            };
            let place = characters % case.units.len();
            characters += case.units.len();
            let mut cells = start.clone();
            let menu = case.menu(&mut model, &cells, place);
            let changes = |item: &&MenuItem| item.indices.iter().enumerate().any(|(i, &n)| start[item.start + i].selected != n);
            let Some(item) = menu.iter().find(changes) else { continue };
            choose(&mut cells, item, case.two_key);
            send(&mut model, &mut cells);
            let mut cells = blank.clone();
            case.convert(&mut model, &mut cells);
            if !case.wrong(&cells).is_empty() {
                errors += 1;
                let show = |cells: &[Cell]| String::from_utf16(&case.text(cells).into_iter().flatten().copied().collect::<Word>()).unwrap();
                let (accident, learned) = (show(&cells), used(&model));
                let mut cells = correct(&case, &mut model, &cells, true, false, true, false).cells;
                send(&mut model, &mut cells);
                let mut cells = blank.clone();
                case.convert(&mut model, &mut cells);
                if !case.wrong(&cells).is_empty() {
                    retyped += 1;
                    lines += &format!("{}\t{accident}\t{}\t{}\t{}\n", show(&start), show(&cells), learned.join(" "), used(&model).join(" "));
                }
            }
            model.db.execute(c"DELETE FROM ngram WHERE basescore IS NULL AND userscore>0", &[]).unwrap();
            model.db.execute(c"UPDATE ngram SET userscore=0 WHERE userscore>0", &[]).unwrap();
            model.cache = Default::default();
            continue;
        }
        let (mut before, mut cells) = (blank.clone(), blank);
        case.convert(&mut plain, &mut before);
        let mut graph = case.convert(&mut model, &mut cells);
        let (old, wrong) = (case.wrong(&before), case.wrong(&cells));
        characters += case.units.len();
        first += old.len();
        errors += wrong.len();
        let repeats = seen.count(&case.truth, &wrong);
        again += repeats;
        first_again += seen_first.count(&case.truth, &old);
        new += wrong.iter().filter(|i| !old.contains(i)).count();
        let chosen = |i: usize| (case.units[i].0.clone(), case.units[i].1[cells[i].selected as usize].clone());
        back += wrong.iter().filter(|i| !old.contains(i) && wrongly.contains(&chosen(**i))).count();
        let show = |cells: &[Cell]| String::from_utf16(&case.text(cells).into_iter().flatten().copied().collect::<Word>()).unwrap();
        let start = [show(&before), show(&cells)];
        // The phrases that the program offered: the first unit, the unit after the last one, and the text
        let offered: Vec<_> = graph.best_path().map(|(end, p)| (p.start, end, p.word.to_vec())).filter(|(first, end, _)| end - first > 1 && *end <= cells.len()).collect();
        if !wrong.is_empty() {
            corrected += 1;
            let slip = learn && slip > 0 && corrected % slip == 0;
            let sides = [false, true].map(|right| {
                let work = correct(&case, &mut model, &cells, right, single, false, false);
                (work.keys, right)
            });
            let right = sides.into_iter().min().unwrap().1;
            let work = correct(&case, &mut model, &cells, right, single, learn, slip);
            selections += work.selections;
            keys_used += work.keys;
            if let Some((i, word)) = work.accident {
                accidents += 1;
                wrongly.insert((case.units[i].0.clone(), word));
            }
            cells = work.cells;
            graph = case.convert(&mut model, &mut cells);
        }
        let units = case.units(&cells, &mark);
        let mut pairs = Vec::new();
        if learn {
            let words = corrections(&units, case.phonetic);
            pairs = context_choices(&units, case.phonetic, Some(&graph));
            if case.two_key {
                pairs.extend(accepted_choices(&units));
            }
            write(&mut model, &words, &pairs);
            let text = case.text(&cells);
            if has("pairs") {
                let mut path: Vec<_> = graph.best_path().filter(|(end, _)| *end <= cells.len()).map(|(end, p)| text[p.start..end].iter().copied().flatten().copied().collect::<Word>()).collect();
                path.reverse();
                for two in path.windows(2) {
                    let known = model.db.query(c"SELECT 1 FROM ngram WHERE context=? AND word=? AND basescore IS NOT NULL", &[&two[0], &two[1]]).unwrap().next().unwrap();
                    if !known {
                        write(&mut model, &[], &[(two[0].clone(), two[1].clone())]);
                    }
                }
            }
            for (first, end, word) in offered {
                let right = text[first..end].iter().copied().flatten().eq(&word);
                if right && confirm && !cells[first..end].iter().any(|cell| cell.locked) {
                    write(&mut model, &[word], &[]);
                } else if !right && lose {
                    model.db.query(c"UPDATE ngram SET userscore=userscore-1 WHERE context='' AND word=? AND userscore>0", &[&word]).unwrap().finish().unwrap();
                    model.cache.clear_changed(&[(&[], &word)]);
                }
            }
        }
        if !wrong.is_empty() {
            // The user types the same text again at once. An error means that the correction is forgotten.
            let mut same = vec![Cell::default(); case.units.len()];
            case.convert(&mut model, &mut same);
            let show = |cells: &[Cell]| case.text(cells).into_iter().cloned().collect::<Vec<_>>();
            retyped += usize::from(show(&same) != show(&cells));
        }
        // The accident is in the sent text.
        if start[0] != start[1] || !wrong.is_empty() {
            let locked: String = cells.iter().map(|c| if c.span > 0 { 'S' } else if c.locked { 's' } else { '-' }).collect();
            let pairs: Vec<_> = pairs.iter().map(|(c, w)| format!("{}>{}", String::from_utf16_lossy(c), String::from_utf16_lossy(w))).collect();
            lines += &format!("{truth}\t{}\t{}\t{locked}\t{repeats}\t{}\t{}\n", start[0], start[1], show(&cells), pairs.join(" | "));
        }
    }
    std::fs::write(output, lines).unwrap();
    println!("user characters={characters} plain={first} plain_again={first_again} errors={errors} again={again} new={new} selections={selections} keys={keys_used} lines={corrected} accidents={accidents} back={back} retyped={retyped}");
}
