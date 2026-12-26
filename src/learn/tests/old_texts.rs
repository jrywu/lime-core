//! What a move leaves behind: older copies, the texts in the file after a deletion, and the work for many moves. See `forget::Move`.
use super::corrections::correct;
use super::moves::{KINDS, counts, exchange, files, pick};
use super::*;
use std::path::Path;

fn decide(path: &str, [first, second]: [&str; 2], removed: bool) {
    let (first, second) = (wide(first), wide(second));
    PairChange { first: &first, second: &second, removed, added: !removed, side: Side::App, generation: -1 }.write(path).unwrap();
}

/// The places in the file that have one of these texts, also in a package from this file. A pair that the user deleted stays away, so its
/// decision keeps its texts.
fn left(path: &str, texts: &[&str]) -> Vec<String> {
    let (copy, mut found) = (format!("{path}.package"), Vec::new());
    crate::lime_files::copy_of_user(Path::new(path), Path::new(&copy)).unwrap();
    for path in [path, &copy] {
        let db = open_file(path);
        for table in read(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'") {
            for column in read(&db, &format!("SELECT name FROM pragma_table_info('{table}')")) {
                let deleted = if table == pairs::TABLE { "removed=0 AND " } else { "" };
                for text in texts {
                    let sql = format!("SELECT count(*) FROM [{table}] WHERE {deleted} instr(CAST([{column}] AS TEXT),'{text}')>0");
                    if count(&db, &sql).unwrap() > 0 {
                        found.push(format!("{} {table}.{column} {text}", if path == copy { "package" } else { "file" }));
                    }
                }
            }
        }
    }
    std::fs::remove_file(copy).unwrap();
    found
}

/// Fault 1 of the review: the keyboard knows a move, and then it reads a copy from before it. The old row does not come back.
#[test]
fn an_older_copy_does_not_bring_the_old_row_back() {
    for (table, [a, b, c]) in KINDS {
        for copy_first in [true, false] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            (0..6).for_each(|_| pick(keyboard, table, a));
            exchange(&folder, keyboard, app);
            let old = folder.path("old.db");
            std::fs::copy(app, &old).unwrap();
            let follow = || if copy_first { bring(&folder, app, keyboard) } else { send(keyboard, app) };
            let found = || counts(keyboard, table, &[a, b, c])[..3].to_vec();
            correct(app, table, a, b).unwrap();
            follow();
            let middle = folder.path("middle.db");
            std::fs::copy(app, &middle).unwrap();
            all(|| take(&old, keyboard)).unwrap();
            assert_eq!(found(), [0, 6, 0], "{table}");
            correct(app, table, b, c).unwrap();
            follow();
            for copy in [&old, &middle] {
                all(|| take(copy, keyboard)).unwrap();
                assert_eq!(found(), [0, 0, 6], "{table} {copy}");
            }
            // Back to the first text
            correct(app, table, c, a).unwrap();
            follow();
            for copy in [&old, &middle, &old] {
                all(|| take(copy, keyboard)).unwrap();
                assert_eq!(found(), [6, 0, 0], "{table} {copy}");
            }
            exchange(&folder, keyboard, app);
            assert_eq!((found(), state(keyboard)), (vec![6, 0, 0], state(app)), "{table}");
        }
    }
}

/// The keyboard follows with a transfer only. It then knows that the old pair is deleted, so a later move takes no use along that the app
/// did not count.
#[test]
fn a_transfer_brings_the_decisions_of_a_moved_pair() {
    let (table, [a, b, c]) = KINDS[2];
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    (0..2).for_each(|_| pick(keyboard, table, a));
    exchange(&folder, keyboard, app);
    correct(app, table, a, b).unwrap();
    send(keyboard, app);
    pick(keyboard, table, a);
    assert_eq!(counts(keyboard, table, &[a, b]), [0, 2]);
    send(keyboard, app);
    correct(app, table, a, c).unwrap();
    correct(app, table, b, c).unwrap();
    exchange(&folder, keyboard, app);
    for path in [keyboard, app] {
        assert_eq!(counts(path, table, &[a, b, c]), [0, 0, 2], "{path}");
    }
}

/// Fault 3 of the review: no text of a pair stays in a file after the user empties the list, and no older file brings it back.
#[test]
fn an_empty_list_leaves_no_text_of_a_moved_pair() {
    let (table, [a, b, c]) = KINDS[2];
    let texts = ["錯", "對", "字"];
    for first in ["copy", "transfer"] {
        let folder = Fixture::new();
        let [keyboard, app] = &files(&folder);
        (0..3).for_each(|_| pick(keyboard, table, a));
        exchange(&folder, keyboard, app);
        correct(app, table, a, b).unwrap();
        exchange(&folder, keyboard, app);
        correct(app, table, b, c).unwrap();
        pick(keyboard, table, b);
        exchange(&folder, keyboard, app);
        assert_eq!(counts(app, table, &[a, b, c]), [0, 0, 4]);
        assert!(!left(app, &texts).is_empty() && !left(keyboard, &texts).is_empty());
        let old = folder.path("old.db");
        std::fs::copy(app, &old).unwrap();

        clear_pairs(app, Side::App, -1).unwrap();
        assert_eq!(left(app, &texts), [""; 0], "{first}");
        // The keyboard does not know the empty list yet, and it still has the old moves.
        if first == "transfer" {
            send(keyboard, app);
            assert_eq!(left(app, &texts), [""; 0]);
        }
        bring(&folder, app, keyboard);
        for _ in 0..2 {
            for path in [app, keyboard] {
                assert_eq!(left(path, &texts), [""; 0], "{first} {path}");
            }
            all(|| take(&old, keyboard)).unwrap();
            send(keyboard, app);
        }

        // The old moves do not touch the later uses of the same texts.
        decide(app, b, false);
        exchange(&folder, keyboard, app);
        (0..2).for_each(|_| pick(keyboard, table, b));
        all(|| take(&old, keyboard)).unwrap();
        exchange(&folder, keyboard, app);
        for path in [app, keyboard] {
            assert_eq!(counts(path, table, &[a, b, c]), [0, 2, 0], "{first} {path}");
        }
        assert_eq!(forget::markers(&open_file(app), "main").unwrap().moves.len(), 0);

        // A new move after the empty list works, also if the keyboard learns it before the list.
        clear_pairs(app, Side::App, -1).unwrap();
        correct(app, table, b, c).unwrap();
        send(keyboard, app);
        bring(&folder, app, keyboard);
        assert_eq!(forget::markers(&open_file(keyboard), "main"), forget::markers(&open_file(app), "main"));
        assert_eq!(forget::markers(&open_file(app), "main").unwrap().moves.len(), 1);
        pick(keyboard, table, c);
        exchange(&folder, keyboard, app);
        for path in [app, keyboard] {
            assert_eq!(counts(path, table, &[a, b, c]), [0, 0, 1], "{first} {path}");
        }
    }
}

/// The user deletes a pair and brings it back, or corrects it there and back, and then empties the list. The empty list removes the second
/// decision, so the keyboard must not keep the first one.
#[test]
fn a_pair_that_came_back_before_an_empty_list_counts_again() {
    let (table, [a, b, _]) = KINDS[2];
    for with_moves in [true, false] {
        for keyboard_waits in [true, false] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            pick(keyboard, table, a);
            exchange(&folder, keyboard, app);
            if with_moves { correct(app, table, a, b).unwrap() } else { decide(app, a, true) }
            exchange(&folder, keyboard, app);
            if with_moves { correct(app, table, b, a).unwrap() } else { decide(app, a, false) }
            clear_pairs(app, Side::App, -1).unwrap();
            // A deletion in the keyboard that the app does not have yet stays. It is some seconds later. In one second, each deletion wins.
            TIME.set(Some(common::clock() + 10));
            let (first, second) = (wide("後"), wide("來"));
            if keyboard_waits {
                PairChange { first: &first, second: &second, removed: true, added: false, side: Side::Keyboard, generation: -1 }.write(keyboard).unwrap();
                send(keyboard, app);
            }
            bring(&folder, app, keyboard);
            pick(keyboard, table, a);
            for _ in 0..2 {
                exchange(&folder, keyboard, app);
            }
            TIME.set(None);
            for path in [keyboard, app] {
                assert_eq!(counts(path, table, &[a, b]), [1, 0], "{with_moves} {keyboard_waits} {path}");
                assert_eq!(pairs::is_removed(&mut open_file(path), &first, &second), Ok(keyboard_waits));
            }
            assert_eq!(state(keyboard), state(app));
        }
    }
}

/// The user empties the list and then corrects a pair, all in one second or with the clock put back. The keyboard gets the correction
/// from a transfer. A copy from between the two does not remove it again.
#[test]
fn a_correction_after_an_empty_list_stays_with_an_older_copy() {
    let (table, [a, b, c]) = KINDS[2];
    for back in [0, 100] {
        for before in [true, false] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            let start = common::clock();
            TIME.set(Some(start));
            pick(keyboard, table, a);
            exchange(&folder, keyboard, app);
            if before {
                correct(app, table, c, b).unwrap();
                exchange(&folder, keyboard, app);
            }
            clear_pairs(app, Side::App, -1).unwrap();
            let copy = folder.path("between.db");
            std::fs::copy(app, &copy).unwrap();
            TIME.set(Some(start - back));
            correct(app, table, a, b).unwrap();
            send(keyboard, app);
            pick(keyboard, table, b);
            all(|| take(&copy, keyboard)).unwrap();
            // Nothing counts a use of the old text. The first pick of the new text came before the keyboard knew the empty list, so it is gone.
            pick(keyboard, table, a);
            pick(keyboard, table, b);
            assert_eq!(counts(keyboard, table, &[a, b]), [0, 1], "{back} {before}");
            for _ in 0..2 {
                exchange(&folder, keyboard, app);
            }
            TIME.set(None);
            assert_eq!(counts(app, table, &[a, b]), [0, 1], "{back} {before}");
            assert_eq!(state(keyboard), state(app));
        }
    }
}

/// The app deleted this pair, and the keyboard picks it before it knows that. The app does not count these uses. After an empty list, the
/// keyboard does not count them either.
#[test]
fn uses_of_a_deleted_pair_do_not_count_after_an_empty_list() {
    let (table, [a, b, _]) = KINDS[2];
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    pick(keyboard, table, a);
    exchange(&folder, keyboard, app);
    decide(app, a, true);
    clear_pairs(app, Side::App, -1).unwrap();
    // A new phrase gives the keyboard the revision of the app, but not its empty list.
    learn(keyboard, &["天氣"]);
    send(keyboard, app);
    for row in [a, a, b] {
        pick(keyboard, table, row);
    }
    let revision = number(keyboard, "SELECT min(revision) FROM learn_waiting WHERE context<>''");
    assert_eq!(revision, number(app, "SELECT value FROM lime_core WHERE key='learning_revision'"));
    for _ in 0..2 {
        bring(&folder, app, keyboard);
        assert_eq!(counts(keyboard, table, &[a, b]), [0, 1]);
        send(keyboard, app);
    }
    assert_eq!(counts(app, table, &[a, b]), [0, 1]);
    assert_eq!(state(keyboard), state(app));
}

/// The keyboard deletes a pair while the app empties its list. No order of the work loses this deletion.
#[test]
fn a_deletion_in_the_keyboard_stays_after_an_empty_list() {
    let deletion = |path: &str| {
        let (first, second) = (wide("天"), wide("氣"));
        PairChange { first: &first, second: &second, removed: true, added: false, side: Side::Keyboard, generation: -1 }.write(path).unwrap();
    };
    for order in ["copy", "send", "copy of before"] {
        let folder = Fixture::new();
        let [keyboard, app] = &files(&folder);
        pick(keyboard, "", KINDS[2].1[0]);
        exchange(&folder, keyboard, app);
        clear_pairs(app, Side::App, -1).unwrap();
        let copy = folder.path("before.db");
        std::fs::copy(app, &copy).unwrap();
        deletion(keyboard);
        match order {
            "copy" => bring(&folder, app, keyboard),
            "send" => send(keyboard, app),
            _ => { send(keyboard, app); all(|| take(&copy, keyboard)).unwrap() }
        }
        exchange(&folder, keyboard, app);
        for path in [keyboard, app] {
            assert_eq!(pairs::is_removed(&mut open_file(path), &wide("天"), &wide("氣")), Ok(true), "{order} {path}");
        }
        assert_eq!(state(keyboard), state(app));
    }
}

/// The list of the rows to send stops at a pair, and then the user empties the list. This place has no text either.
#[test]
fn an_empty_list_leaves_no_place_of_a_stopped_transfer() {
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    for word in ["一", "二", "三", "四", "五"] {
        pair(keyboard, "錯", word, true);
    }
    learn(keyboard, &["天氣"]);
    LIMITS.set(Some((2, 100, RUNS)));
    // The first transfer sends the entries. A new name of the keyboard then sends all rows.
    send(keyboard, app);
    sql(app, "DELETE FROM learn_files");
    let mut parts = 0;
    let stop = move |name: &str| { parts += i32::from(name == "rows sent"); if parts == 2 { Err(STOP) } else { Ok(()) } };
    assert_eq!(hooked(stop, || all(|| transfer(keyboard, app))), Err(STOP));
    assert!(left(app, &["錯"]).iter().any(|row| row.contains("learn_files")) || number(app, "SELECT count(*) FROM learn_files WHERE context='錯'") == 1);
    clear_pairs(app, Side::App, -1).unwrap();
    assert_eq!((left(app, &["錯"]), number(app, "SELECT count(*) FROM learn_files WHERE context='錯'")), (vec![], 0));
    exchange(&folder, keyboard, app);
    LIMITS.set(None);
    for path in [app, keyboard] {
        assert_eq!((left(path, &["錯"]), uses(path, "天氣")), (vec![], 1), "{path}");
    }
}

/// The same for the two other deletions. A reset keeps the places of the tables, and a deletion of a table keeps the phrases.
#[test]
fn a_reset_and_a_deletion_of_a_table_leave_no_text_of_a_move() {
    let folder = Fixture::new();
    let [keyboard, app] = &files(&folder);
    let (codes, pairs) = (KINDS[1].1, KINDS[2].1);
    for (table, [a, b, _]) in [KINDS[0], KINDS[1], KINDS[2]] {
        pick(keyboard, table, a);
        exchange(&folder, keyboard, app);
        pick(keyboard, table, a);
        correct(app, table, a, b).unwrap();
        exchange(&folder, keyboard, app);
    }
    forget_table(app, "cj").unwrap();
    bring(&folder, app, keyboard);
    send(keyboard, app);
    for path in [app, keyboard] {
        for text in codes.iter().chain(&KINDS[0].1).map(|row| row[0]) {
            assert_eq!(left(path, &[&format!("@#cj/{text}")]), [""; 0], "{path} {text}");
        }
        assert_eq!(counts(path, "", &pairs)[1], 2);
    }
    reset(app).unwrap();
    bring(&folder, app, keyboard);
    send(keyboard, app);
    for path in [app, keyboard] {
        assert_eq!(left(path, &["錯", "對", "字"]), [""; 0], "{path}");
    }
}

/// Fault 2 of the review: each move read all old scores of the file again. Now the number of these reads is the same for each number of
/// moves, and a restore does not read them for the moves.
#[test]
fn many_moves_read_the_old_scores_one_time() {
    let letter = |i: usize| char::from_u32(0x4e00 + i as u32).unwrap().to_string();
    let reads = |work: &dyn Fn()| {
        converter::READS.set(0);
        work();
        converter::READS.get()
    };
    for (table, first, second) in [("", "錯", "字"), ("cj", "ab", "錯")] {
        let mut found = Vec::new();
        for many in [0, 1, 20] {
            let folder = Fixture::new();
            let [keyboard, app] = &files(&folder);
            for path in [keyboard, app] {
                converter::convert(&mut open_file(path)).unwrap();
            }
            let old: Vec<_> = (0..many).map(|i| if table.is_empty() { [first.to_string() + &letter(i), second.into()] } else { [first.into(), second.to_string() + &letter(i)] }).collect();
            let new: Vec<_> = old.iter().map(|row| row.clone().map(|text| text.replace('錯', "對"))).collect();
            let texts = |row: &[String; 2]| -> [&'static str; 2] { row.clone().map(|text| &*text.leak()) };
            let (old, new): (Vec<_>, Vec<_>) = (old.iter().map(texts).collect(), new.iter().map(texts).collect());
            learn(keyboard, &["天氣"]);
            old.iter().for_each(|row| pick(keyboard, table, *row));
            exchange(&folder, keyboard, app);
            old.iter().for_each(|row| pick(keyboard, table, *row));
            for (old, new) in old.iter().zip(&new) {
                correct(app, table, *old, *new).unwrap();
            }
            // The same keyboard three times: it follows with a copy, with a transfer, or after a restore.
            let [second, third] = ["second.db", "third.db"].map(|name| { std::fs::copy(keyboard, folder.path(name)).unwrap(); folder.path(name) });
            let copy = reads(&|| bring(&folder, app, keyboard));
            let backup = folder.path("backup.db");
            std::fs::copy(app, &backup).unwrap();
            restored(&backup, app).unwrap();
            let restore = reads(&|| all(|| take(&backup, &third)).unwrap());
            let transferred = reads(&|| send(&second, app));
            found.push([copy, transferred, restore]);
            for (path, uses) in [(keyboard, 2), (&second, 2), (&third, 1)] {
                assert!(new.iter().all(|row| counts(path, table, &[*row])[0] == uses), "{table} {many} {path}");
                assert!(old.iter().all(|row| counts(path, table, &[*row])[0] == 0), "{table} {many} {path}");
            }
        }
        assert_eq!(found[1], found[2], "{table}");
        assert_eq!(found[0][2], found[2][2], "{table}: a restore");
        assert!(found[2][0] <= found[0][0] + 1 && found[2][1] <= found[0][1] + 1, "{table} {found:?}");
    }
}
