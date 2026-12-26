//! The uses that wait in the keyboard while the user corrects a record or a pair in the app, see `forget::Move`
use super::corrections::correct;
use super::*;

/// One correction with the table of the record: a place and its phrase, a place only, and a pair
pub type Row = [&'static str; 2];
pub const KINDS: [(&str, [Row; 3]); 3] = [
    ("cj", [["ab", "錯詞"], ["ac", "對詞"], ["ad", "好詞"]]),
    ("cj", [["ba", "對詞"], ["bb", "對詞"], ["bc", "對詞"]]),
    ("", [["錯", "字"], ["對", "字"], ["好", "字"]]),
];

fn context(table: &str, row: Row) -> String {
    if table.is_empty() { row[0].into() } else { format!("@#{table}/{}", row[0]) }
}

/// The user picks this row in the keyboard: the place and the phrase of a record, or the pair.
pub fn pick(path: &str, table: &str, row: Row) {
    let generation = common::generation(&mut open_file(path)).unwrap();
    let one = |context: String| Use { context: wide(context), word: wide(row[1]), generation, known: true, ..Use::default() };
    let mut uses = vec![one(context(table, row))];
    if !table.is_empty() {
        uses.push(one(String::new()));
    }
    assert_eq!(apply(path, &uses, true, Switches::ON), Ok(true));
}

/// The uses of the rows, and then the ones of the phrases of these rows
pub fn counts(path: &str, table: &str, rows: &[Row]) -> Vec<i32> {
    let of = |context: String, word: &str| {
        number(path, &format!("SELECT coalesce((SELECT userscore FROM ngram WHERE context='{context}' AND word='{word}'),0)"))
    };
    let phrases = rows.iter().filter(|_| !table.is_empty()).map(|row| of(String::new(), row[1]));
    rows.iter().map(|row| of(context(table, *row), row[1])).chain(phrases).collect()
}

pub fn files(folder: &Fixture) -> [String; 2] {
    let files = ["keyboard.db", "app.db"].map(|name| file(folder, name));
    for path in &files {
        common::create_tables(&open_file(path)).unwrap();
    }
    process("one");
    files
}

pub fn exchange(folder: &Fixture, keyboard: &str, app: &str) {
    send(keyboard, app);
    bring(folder, app, keyboard);
}

/// The keyboard follows with a copy or with a transfer. The app knows the old row, or all uses of it wait. The user picked the new row
/// too, before and after the correction, and the old row again after the keyboard followed.
#[test]
fn the_waiting_uses_follow_a_correction() {
    for (kind, (table, [old, new, _])) in KINDS.into_iter().enumerate() {
        for (first, known) in [("copy", true), ("copy", false), ("transfer", true), ("transfer", false)] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            if known {
                (0..4).for_each(|_| pick(keyboard, table, old));
                pick(keyboard, table, new);
            } else {
                learn(keyboard, &["天氣"]);
            }
            exchange(&folder, keyboard, app);
            (0..3).for_each(|_| pick(keyboard, table, old));
            (0..2).for_each(|_| pick(keyboard, table, new));
            correct(app, table, old, new).unwrap();
            // The phrase of a record moves only if the word changed.
            let same = old[1] == new[1];
            let sum = if known { 10 } else { 5 };
            let wanted = |old_uses: i32, new_uses: i32| match (table, same) {
                ("", _) => vec![old_uses, new_uses],
                (_, false) => vec![old_uses, new_uses, old_uses, new_uses],
                (_, true) => vec![old_uses, new_uses, old_uses + new_uses, old_uses + new_uses],
            };
            let name = format!("{kind} {first} {known}");
            if first == "copy" {
                bring(&folder, app, keyboard);
            } else {
                assert_eq!(transfer(keyboard, app), Ok(false));
                assert_eq!(counts(app, table, &[old, new]), wanted(0, sum), "{name}");
            }
            assert_eq!(counts(keyboard, table, &[old, new]), wanted(0, sum), "{name}");
            exchange(&folder, keyboard, app);
            for path in [keyboard, app] {
                assert_eq!(counts(path, table, &[old, new]), wanted(0, sum), "{name}");
            }
            // A new use stays where the user made it. The pair is deleted, so it counts nothing.
            pick(keyboard, table, old);
            pick(keyboard, table, new);
            exchange(&folder, keyboard, app);
            for path in [keyboard, app] {
                assert_eq!(counts(path, table, &[old, new]), wanted(i32::from(!table.is_empty()), sum + 1), "{name}");
            }
            assert_eq!(state(keyboard), state(app), "{name}");
        }
    }
}

/// The app has the uses, but the keyboard stopped before it removed them from its list. Then the user corrects the record.
#[test]
fn the_uses_that_the_app_has_count_one_time() {
    for (table, [old, new, _]) in KINDS {
        for first in ["copy", "transfer"] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            pick(keyboard, table, old);
            exchange(&folder, keyboard, app);
            (0..3).for_each(|_| pick(keyboard, table, old));
            let stop = |name: &str| if name == "received" { Err(STOP) } else { Ok(()) };
            assert_eq!(hooked(stop, || transfer(keyboard, app)), Err(STOP));
            assert_eq!(counts(app, table, &[old])[0], 4);
            // Two more uses that the app does not have
            (0..2).for_each(|_| pick(keyboard, table, old));
            correct(app, table, old, new).unwrap();
            for _ in 0..2 {
                if first == "copy" { bring(&folder, app, keyboard) } else { send(keyboard, app) }
                assert_eq!((counts(keyboard, table, &[old])[0], counts(keyboard, table, &[new])[0]), (0, 6), "{table} {first}");
            }
            exchange(&folder, keyboard, app);
            assert_eq!((counts(app, table, &[new])[0], state(keyboard)), (6, state(app)), "{table} {first}");
        }
    }
}

/// A to B to C, and A to B to A. The keyboard sees both corrections at the same time, or one after the other.
#[test]
fn the_waiting_uses_follow_each_correction() {
    for (table, [a, b, c]) in KINDS {
        for (last, between) in [(c, true), (c, false), (a, true), (a, false)] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            pick(keyboard, table, a);
            exchange(&folder, keyboard, app);
            (0..2).for_each(|_| pick(keyboard, table, a));
            pick(keyboard, table, b);
            correct(app, table, a, b).unwrap();
            if between {
                bring(&folder, app, keyboard);
                pick(keyboard, table, b);
            }
            correct(app, table, b, last).unwrap();
            let sum = 4 + i32::from(between);
            for step in ["copy", "exchange"] {
                if step == "copy" { bring(&folder, app, keyboard) } else { exchange(&folder, keyboard, app) }
                let mut found = counts(keyboard, table, &[a, b, c]);
                found.truncate(3);
                assert_eq!(found, [a, b, c].map(|row| if row == last { sum } else { 0 }), "{table} {last:?} {between} {step}");
            }
            assert_eq!(state(keyboard), state(app));
            assert_eq!(forget::markers(&open_file(keyboard), "main"), forget::markers(&open_file(app), "main"));
        }
    }
}

/// The user deletes the places of the table before or after the correction. The phrase is no place, so its uses stay.
#[test]
fn a_correction_and_a_deletion_of_the_table() {
    let (table, [old, new, _]) = KINDS[0];
    for (deleted_first, copy) in [(true, true), (true, false), (false, true), (false, false)] {
        let folder = Fixture::new();
        let [keyboard, app] = &files(&folder);
        pick(keyboard, table, old);
        exchange(&folder, keyboard, app);
        (0..2).for_each(|_| pick(keyboard, table, old));
        // The same second
        TIME.set(Some(common::clock() + 100));
        if deleted_first {
            forget_table(app, table).unwrap();
            if copy { bring(&folder, app, keyboard) } else { send(keyboard, app) }
            (0..5).for_each(|_| pick(keyboard, table, old));
            correct(app, table, old, new).unwrap();
        } else {
            correct(app, table, old, new).unwrap();
            forget_table(app, table).unwrap();
        }
        TIME.set(None);
        if copy { bring(&folder, app, keyboard) } else { send(keyboard, app) }
        exchange(&folder, keyboard, app);
        let more = if deleted_first { 5 } else { 0 };
        assert_eq!(counts(app, table, &[old, new]), [0, more, 0, 3 + more], "{deleted_first} {copy}");
        assert_eq!(state(keyboard), state(app));
        // The deletion also removes the keys of the older moves of its places. The phrase keeps its own.
        let keys = number(app, "SELECT count(*) FROM lime_core WHERE key GLOB 'lime_moved/*'");
        assert_eq!(keys, 1 + i32::from(deleted_first));
    }
}

/// The user deletes the new pair, or removes the new phrase, after the correction. Then the waiting uses do not count.
#[test]
fn a_deletion_of_the_new_text_wins() {
    let (table, [old, new, _]) = KINDS[2];
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    learn(keyboard, &["天氣"]);
    exchange(&folder, keyboard, app);
    pick(keyboard, table, old);
    correct(app, table, old, new).unwrap();
    let texts = new.map(wide);
    PairChange { first: &texts[0], second: &texts[1], removed: true, added: false, side: Side::App, generation: -1 }.write(app).unwrap();
    exchange(&folder, keyboard, app);
    assert_eq!(counts(app, table, &[old, new]), [0, 0]);
    let after = pairs::after(&mut open_file(keyboard), &wide(new[0])).unwrap();
    assert_eq!(after, [(wide(new[1]), true)]);

    let (table, [old, new, _]) = KINDS[0];
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    learn(keyboard, &["天氣"]);
    exchange(&folder, keyboard, app);
    pick(keyboard, table, old);
    correct(app, table, old, new).unwrap();
    change(app, new[1], true, Side::App);
    exchange(&folder, keyboard, app);
    assert_eq!(counts(app, table, &[old, new]), [0, 1, 0, 0]);
    assert!(blocks(keyboard, new[1]));
}

/// The user empties the list of the pairs before or after the correction.
#[test]
fn a_correction_and_an_empty_list_of_pairs() {
    let (table, [old, new, _]) = KINDS[2];
    for emptied_first in [true, false] {
        for followed in [true, false] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            pick(keyboard, table, old);
            exchange(&folder, keyboard, app);
            (0..2).for_each(|_| pick(keyboard, table, old));
            let mut wanted = 0;
            if emptied_first {
                clear_pairs(app, Side::App, -1).unwrap();
                if followed {
                    bring(&folder, app, keyboard);
                    (0..4).for_each(|_| pick(keyboard, table, old));
                    wanted = 4;
                }
                correct(app, table, old, new).unwrap();
            } else {
                correct(app, table, old, new).unwrap();
                if followed {
                    bring(&folder, app, keyboard);
                }
                clear_pairs(app, Side::App, -1).unwrap();
            }
            bring(&folder, app, keyboard);
            assert_eq!(counts(keyboard, table, &[old, new]), [0, wanted], "{emptied_first} {followed}");
            exchange(&folder, keyboard, app);
            for path in [keyboard, app] {
                assert_eq!(counts(path, table, &[old, new]), [0, wanted], "{emptied_first} {followed}");
            }
        }
    }
}

/// A reset and a restore remove all waiting uses. The keys follow the file, so no older move changes a later use.
#[test]
fn a_correction_before_a_reset_or_a_restore() {
    for (table, [old, new, _]) in KINDS {
        for restore in [true, false] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            pick(keyboard, table, old);
            exchange(&folder, keyboard, app);
            let backup = folder.path("backup.db");
            std::fs::copy(app, &backup).unwrap();
            pick(keyboard, table, old);
            correct(app, table, old, new).unwrap();
            if restore {
                restored(&backup, app).unwrap();
                std::fs::copy(&backup, app).unwrap();
            } else {
                reset(app).unwrap();
            }
            bring(&folder, app, keyboard);
            assert_eq!(state(keyboard), state(app), "{table} {restore}");
            let markers = forget::markers(&open_file(app), "main").unwrap();
            assert_eq!(forget::markers(&open_file(keyboard), "main").unwrap(), markers);
            // A reset keeps the places, and so their moves too.
            assert_eq!(markers.moves.len(), usize::from(!restore && !table.is_empty()), "{table} {restore}");
            let before = counts(keyboard, table, &[old])[0];
            assert_eq!(before, i32::from(restore));
            pick(keyboard, table, old);
            exchange(&folder, keyboard, app);
            assert_eq!((counts(app, table, &[old])[0], state(keyboard)), (before + 1, state(app)), "{table} {restore}");
            // A keyboard from a copy of the app knows the moves of the app.
            correct(app, table, old, new).unwrap();
            let copy = folder.path("new.db");
            std::fs::copy(app, &copy).unwrap();
            adopt(&copy).unwrap();
            std::fs::copy(&copy, keyboard).unwrap();
            let there = counts(app, table, &[new])[0];
            pick(keyboard, table, new);
            exchange(&folder, keyboard, app);
            assert_eq!((counts(app, table, &[new])[0], state(keyboard)), (there + 1, state(app)), "{table} {restore}");
        }
    }
}

#[test]
fn a_stop_while_the_waiting_uses_move() {
    let prepare = |folder: &Fixture| {
        let [keyboard, app] = files(folder);
        for (table, [old, ..]) in KINDS {
            pick(&keyboard, table, old);
        }
        exchange(folder, &keyboard, &app);
        for (table, [a, b, c]) in KINDS {
            (0..2).for_each(|_| pick(&keyboard, table, a));
            pick(&keyboard, table, b);
            correct(&app, table, a, b).unwrap();
            correct(&app, table, b, c).unwrap();
        }
        vec![keyboard, app]
    };
    // The keyboard follows with the transfer or with the copy.
    for copy_first in [false, true] {
        let work = |folder: &Fixture, files: &[String]| {
            let copy = |name: &str| {
                std::fs::copy(&files[1], folder.path(name)).unwrap();
                all(|| take(&folder.path(name), &files[0]))
            };
            if copy_first {
                copy("first.db")?;
            }
            all(|| transfer(&files[0], &files[1]))?;
            copy("second.db")
        };
        let names = stop_everywhere(prepare, work);
        for name in ["name", "mark", "receive", "remove", "take"] {
            assert!(names.iter().any(|found| found == name), "{name}: {names:?}");
        }
        let folder = Fixture::new();
        let files = prepare(&folder);
        work(&folder, &files).unwrap();
        assert_eq!(state(&files[0]), state(&files[1]));
        for (table, rows) in KINDS {
            assert_eq!(counts(&files[1], table, &rows)[..3], [0, 0, 4], "{table}");
        }
    }
}

/// The file is from an older version, or an older version made the correction: the keys of the moves are not there.
#[test]
fn without_the_key_of_a_move_the_waiting_uses_go_as_before() {
    let (table, [old, new, _]) = KINDS[0];
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    pick(keyboard, table, old);
    pick(keyboard, table, new);
    exchange(&folder, keyboard, app);
    pick(keyboard, table, old);
    pick(keyboard, table, new);
    correct(app, table, old, new).unwrap();
    // A key that this version cannot read is from a later one.
    sql(app, "DELETE FROM lime_core WHERE key GLOB 'lime_moved/*'");
    sql(app, "INSERT INTO lime_core(key,value) VALUES('lime_moved/7','later'),('lime_moved/x','1 1 1 abcd'),('lime_moved/8','9 9 9 abc'),
        ('lime_moved/9','1 1 1 @ab'),('lime_moved/10','0 1 1 錯天氣')");
    assert_eq!(forget::markers(&open_file(app), "main").unwrap().moves.len(), 0);
    exchange(&folder, keyboard, app);
    for path in [keyboard, app] {
        assert_eq!(counts(path, table, &[old, new]), [0, 2, 0, 2]);
    }
    pick(keyboard, table, new);
    exchange(&folder, keyboard, app);
    assert_eq!(counts(app, table, &[old, new]), [0, 3, 0, 3]);
}

/// The user corrects the record while the keyboard sends its uses.
#[test]
fn a_correction_during_a_transfer_loses_nothing() {
    for (table, [old, new, _]) in KINDS {
        for at in ["named", "marked"] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            pick(keyboard, table, old);
            exchange(&folder, keyboard, app);
            (0..2).for_each(|_| pick(keyboard, table, old));
            let (path, mut done) = (app.clone(), false);
            let hook = move |name: &str| {
                if name == at && !done {
                    done = true;
                    let path = path.clone();
                    std::thread::spawn(move || correct(&path, table, old, new)).join().unwrap().unwrap();
                }
                Ok(())
            };
            assert_eq!(hooked(hook, || transfer(keyboard, app)), Err(BUSY), "{table} {at}");
            exchange(&folder, keyboard, app);
            assert_eq!((counts(app, table, &[old])[0], counts(app, table, &[new])[0]), (0, 3), "{table} {at}");
            assert_eq!(state(keyboard), state(app));
        }
    }
}

/// Random work with three records, compared with a simple model: a use in the keyboard goes to the record where all later corrections put
/// its text. The keyboard sees the corrections late, takes older copies, and stops at any place. Two of three sequences have records, and
/// the user deletes their places. The others have pairs, and the user empties their list. A use between the empty list and the next copy
/// can be lost, so `maybe` has these uses.
#[test]
fn random_corrections_agree_with_a_simple_model() {
    let option = |name: &str| std::env::var(name).ok().map(|text| text.parse::<u64>().unwrap());
    let (first, many) = (option("LIME_LEARN_START").unwrap_or(1), option("LIME_LEARN_SEQUENCES").unwrap_or(24));
    let next = std::sync::atomic::AtomicU64::new(first);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                loop {
                    let start = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if start >= first + many {
                        break;
                    }
                    let mut log = Vec::new();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| random_corrections(start, &mut log)));
                    (HOOK.take(), LIMITS.set(None), TIME.set(None));
                    assert!(result.is_ok(), "LIME_LEARN_START={start}: {log:#?}");
                }
            });
        }
    });
}

fn random_corrections(start: u64, log: &mut Vec<String>) {
    let mut numbers = random::Numbers::new(start);
    let (table, rows) = if start % 3 == 0 { KINDS[2] } else { KINDS[0] };
    let pairs = table.is_empty();
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    LIMITS.set(Some((2 + numbers.below(4), 6 + 4 * numbers.below(2) as i32, RUNS)));
    // The places and the phrases of the three records
    let (mut places, mut phrases, mut maybe) = ([0; 3], [0; 3], [0; 3]);
    // The first text of a correction is a deleted pair. A use of it does not count until another correction makes the pair again.
    let deleted = |moves: &[(usize, usize)], row: usize| {
        moves.iter().fold(false, |gone, &(old, new)| if row == new { false } else { gone || row == old })
    };
    // The corrections and the deletions of the app, and how many of them the keyboard knows
    let (mut moves, mut deletions, mut known, mut knows_deletions) = (Vec::<(usize, usize)>::new(), 0, 0, 0);
    let mut copies: Vec<(String, usize, i32)> = Vec::new();
    let mut now = 1000;
    for step in 0..60 {
        now += numbers.below(2) as i32;
        TIME.set(Some(now));
        let choice = if step > 55 { 99 } else { numbers.below(100) };
        match choice {
            0..45 => {
                let row = numbers.below(3);
                pick(keyboard, table, rows[row]);
                let last = moves[known..].iter().fold(row, |at, &(old, new)| if at == old { new } else { at });
                if pairs {
                    if knows_deletions < deletions {
                        maybe[last] += 1;
                    } else if !deleted(&moves[..known], row) {
                        places[last] += 1;
                    }
                } else {
                    phrases[last] += 1;
                    // A deletion that the keyboard does not know yet takes this use away.
                    if knows_deletions == deletions {
                        places[last] += 1;
                    }
                }
                log.push(format!("pick {row}"));
            }
            45..60 => {
                let old = numbers.below(3);
                let new = (old + 1 + numbers.below(2)) % 3;
                correct(app, table, rows[old], rows[new]).unwrap();
                for list in [&mut places, &mut phrases, &mut maybe] {
                    list[new] += list[old];
                    list[old] = 0;
                }
                moves.push((old, new));
                log.push(format!("correct {old} {new}"));
            }
            60..63 => {
                if pairs { clear_pairs(app, Side::App, -1).unwrap() } else { forget_table(app, table).unwrap() }
                (places, maybe) = ([0; 3], [0; 3]);
                deletions += 1;
                log.push("delete".into());
            }
            63..70 => {
                let path = folder.path(&format!("copy{step}.db"));
                std::fs::copy(app, &path).unwrap();
                copies.push((path, moves.len(), deletions));
                log.push("copy".into());
            }
            _ => {
                let stop = if numbers.below(3) == 0 { 1 + numbers.below(8) } else { 0 };
                let mut left = stop;
                let hook = move |_: &str| { left = left.wrapping_sub(1); if left == 0 { Err(STOP) } else { Ok(()) } };
                let old = (choice < 80 && !copies.is_empty()).then(|| copies[numbers.below(copies.len())].clone());
                let result = match &old {
                    Some((path, ..)) => hooked(hook, || all(|| take(path, keyboard))),
                    None => hooked(hook, || all(|| transfer(keyboard, app))),
                };
                assert!(result.is_ok() || result == Err(STOP), "{result:?}");
                if result.is_err() {
                    process(&format!("p{step}-"));
                }
                // The first transaction of the work brings all changes.
                let (all_moves, all_deletions) = old.as_ref().map_or((moves.len(), deletions), |(_, moves, deletions)| (*moves, *deletions));
                if result.is_ok() || stop > 1 {
                    known = known.max(all_moves);
                    // A transfer does not bring the empty list of the pairs.
                    if !pairs || old.is_some() {
                        knows_deletions = knows_deletions.max(all_deletions);
                    }
                }
                log.push(format!("exchange, copy {:?}, stop {stop}, {result:?}", old.map(|one| one.1)));
            }
        }
        let found = counts(app, table, &rows);
        assert!(found[..3].iter().sum::<i32>() <= places.iter().chain(&maybe).sum() && found[3..].iter().sum::<i32>() <= phrases.iter().sum(), "{found:?} {places:?} {phrases:?}");
    }
    (0..2).for_each(|_| exchange(&folder, keyboard, app));
    if pairs {
        let found = counts(app, table, &rows);
        assert!((0..3).all(|row| (places[row]..=places[row] + maybe[row]).contains(&found[row])), "{found:?} {places:?} {maybe:?}");
        places.copy_from_slice(&found);
    }
    let wanted: Vec<_> = places.into_iter().chain(phrases.into_iter().filter(|_| !pairs)).collect();
    assert_eq!((counts(keyboard, table, &rows), counts(app, table, &rows)), (wanted.clone(), wanted));
    assert_eq!(number(keyboard, "SELECT count(*) FROM learn_waiting"), 0);
    assert_eq!(forget::markers(&open_file(keyboard), "main"), forget::markers(&open_file(app), "main"));
}
