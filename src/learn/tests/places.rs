//! The deletion of the learned places of one table, see src/forget.rs
use super::*;

/// The learned rows of tables whose names have the same start, and the other kinds of rows
const ROWS: &str = "INSERT INTO ngram(context,word,userscore,customorder) VALUES('@#array/a','日',5,NULL),('@#array/ab','明日',7,NULL),
    ('@#array//x','左',2,NULL),('@#array10/a','日',3,NULL),('@#array40/a','日',4,NULL),('@#arra/a','日',1,NULL),('@#array_b/a','日',6,NULL),
    ('@#a/x','日',8,NULL),('@#a/x #a/y','明日',9,NULL),('@array','明日',0,-1),('','明日',12,NULL),('明','日',2,NULL)";

fn places(path: &str) -> Vec<String> {
    read(&open_file(path), "SELECT context,word,userscore FROM ngram WHERE context GLOB '@#array/*' ORDER BY context,word")
}

/// The user takes a character in the keyboard, not the first one.
fn pick(path: &str, table: &str, word: &str) {
    let generation = common::generation(&mut open_file(path)).unwrap();
    let one = Use { context: uses::order(table, &wide("a")), word: wide(word), generation, known: true, ..Use::default() };
    assert_eq!(apply(path, &[one], true, Switches::ON), Ok(true));
}

/// The two files know each other and have the same places. More uses wait in the keyboard.
fn two_files(folder: &Fixture) -> Vec<String> {
    let (keyboard, app) = (file(folder, "keyboard.db"), file(folder, "app.db"));
    sql(&keyboard, ROWS);
    process("one");
    send(&keyboard, &app);
    bring(folder, &app, &keyboard);
    assert_eq!(places(&app).len(), 3);
    std::fs::copy(&app, folder.path("old.db")).unwrap();
    pick(&keyboard, "array", "日");
    pick(&keyboard, "array10", "日");
    learn(&keyboard, &["天氣"]);
    vec![keyboard, app]
}

#[test]
fn only_the_places_of_one_table_go_away() {
    let folder = Fixture::new();
    let (path, other) = (file(&folder, "one.db"), file(&folder, "two.db"));
    for path in [&path, &other] {
        sql(path, ROWS);
    }
    let kept: Vec<_> = state(&path).into_iter().filter(|row| !row.starts_with("@#array/")).collect();
    assert_eq!(kept.len(), 9);
    forget_table(&path, "array").unwrap();
    assert_eq!(state(&path), kept);
    // The statements in the header do the same, in the transaction of the host.
    let header = include_str!("../../../include/lime_learn.h").replace("\n *", "\n");
    let start = header.find("  CREATE TABLE IF NOT EXISTS lime_core").unwrap();
    let end = start + header[start..].find("1577836800));").unwrap() + "1577836800));".len();
    let host = || open_file(&other).write(|db| header[start..end].split_terminator(';').try_for_each(|sql| run(db, sql))).unwrap();
    host();
    assert_eq!(state(&other), kept);
    let marker = |path: &str| forget::markers(&open_file(path), "main").unwrap().tables["array"];
    let first = marker(&path);
    assert!((first - marker(&other)).abs() < 60, "{first} {}", marker(&other));
    // The next deletion is later, also in the same second and with a wrong clock.
    TIME.set(Some(5));
    forget_table(&path, "array").unwrap();
    TIME.set(None);
    assert_eq!(marker(&path), first + 1);
    let next = marker(&other);
    host();
    assert!(marker(&other) > next);
}

#[test]
fn a_deletion_in_the_app_reaches_the_keyboard() {
    // With full access, the keyboard sends first. Without it, only the copy comes.
    for full in [true, false] {
        let folder = Fixture::new();
        let files = two_files(&folder);
        let (keyboard, app) = (&files[0], &files[1]);
        forget_table(app, "array").unwrap();
        // A use in the app after the deletion
        sql(app, "INSERT INTO ngram(context,word,userscore) VALUES('@#array/a','月',1)");
        if full {
            send(keyboard, app);
        }
        bring(&folder, app, keyboard);
        assert_eq!((places(keyboard), places(app)), (vec!["@#array/a|月|1".to_string()], vec!["@#array/a|月|1".to_string()]), "{full}");
        // The other uses that waited are not lost.
        let other = "SELECT total(userscore) FROM ngram WHERE context='@#array10/a'";
        assert_eq!((number(keyboard, other), uses(keyboard, "天氣"), uses(keyboard, "明日")), (4, 1, 12));
        // A new use counts from zero on both sides, and no old copy brings the rows back.
        pick(keyboard, "array", "日");
        all(|| take(&folder.path("old.db"), keyboard)).unwrap();
        assert_eq!(places(keyboard), ["@#array/a|日|1", "@#array/a|月|1"]);
        send(keyboard, app);
        bring(&folder, app, keyboard);
        assert_eq!(state(keyboard), state(app));
        assert_eq!(places(app), ["@#array/a|日|1", "@#array/a|月|1"]);
        assert_eq!((number(app, other), uses(app, "天氣")), (4, 1));
    }
}

/// The app has an older state of the same file, for example on a restored phone without lime_learning_restored.
#[test]
fn an_older_file_of_the_app_gets_the_deletion() {
    let folder = Fixture::new();
    let files = two_files(&folder);
    let (keyboard, app) = (&files[0], &files[1]);
    forget_table(app, "array").unwrap();
    send(keyboard, app);
    std::fs::copy(folder.path("old.db"), app).unwrap();
    assert_eq!(places(app).len(), 3);
    pick(keyboard, "array", "月");
    send(keyboard, app);
    assert_eq!((places(app), places(keyboard)), (vec!["@#array/a|月|1".to_string()], vec!["@#array/a|月|1".to_string()]));
}

/// A backup from before the deletion brings the rows back, because the user restores it on purpose.
#[test]
fn a_restore_brings_the_rows_back() {
    let folder = Fixture::new();
    let files = two_files(&folder);
    let (keyboard, app) = (&files[0], &files[1]);
    forget_table(app, "array").unwrap();
    bring(&folder, app, keyboard);
    assert!(places(keyboard).is_empty());
    let backup = folder.path("old.db");
    restored(&backup, app).unwrap();
    std::fs::copy(&backup, app).unwrap();
    bring(&folder, app, keyboard);
    assert_eq!((places(keyboard).len(), state(keyboard)), (3, state(app)));
    // The next deletion works again.
    forget_table(app, "array").unwrap();
    bring(&folder, app, keyboard);
    assert!(places(keyboard).is_empty());
}

#[test]
fn a_stop_does_not_bring_the_rows_back() {
    let prepare = |folder: &Fixture| {
        let files = two_files(folder);
        forget_table(&files[1], "array").unwrap();
        // The keyboard has a deletion that the app does not know.
        forget_table(&files[0], "array40").unwrap();
        files
    };
    let work = |folder: &Fixture, files: &[String]| {
        all(|| transfer(&files[0], &files[1]))?;
        std::fs::copy(&files[1], folder.path("copy.db")).unwrap();
        all(|| take(&folder.path("copy.db"), &files[0]))
    };
    let names = stop_everywhere(prepare, work);
    for name in ["name", "follow", "followed", "receive", "take"] {
        assert!(names.iter().any(|found| found == name), "{name}: {names:?}");
    }
    let folder = Fixture::new();
    let files = prepare(&folder);
    work(&folder, &files).unwrap();
    assert_eq!(state(&files[0]), state(&files[1]));
    let old = "SELECT count(*) FROM ngram WHERE context GLOB '@#array/*' OR context GLOB '@#array40/*'";
    assert_eq!((number(&files[0], old), number(&files[1], old)), (0, 0));
}

/// The user deletes the rows in the app while the keyboard sends.
#[test]
fn a_deletion_during_a_transfer() {
    for name in ["marked", "followed"] {
        let folder = Fixture::new();
        let files = two_files(&folder);
        let (keyboard, app) = (&files[0], files[1].clone());
        forget_table(keyboard, "array40").unwrap();
        let mut done = false;
        let result = hooked(
            move |step| {
                if step == name && !std::mem::replace(&mut done, true) {
                    forget_table(&app, "array")?;
                }
                Ok(())
            },
            || transfer(keyboard, &files[1]),
        );
        assert_eq!(result, Err(BUSY), "{name}");
        send(keyboard, &files[1]);
        bring(&folder, &files[1], keyboard);
        assert_eq!((places(keyboard).len(), places(&files[1]).len()), (0, 0), "{name}");
        assert_eq!(state(keyboard), state(&files[1]));
    }
}

/// The user sets the count of a place whose code is `a`.
fn put(path: &str, word: &str, count: i32) -> i32 {
    change_count(path, "array", &wide("a"), &wide(word), count, common::ANY_GENERATION).unwrap()
}

#[test]
fn the_user_sets_the_count_of_one_place() {
    let folder = Fixture::new();
    let path = file(&folder, "one.db");
    sql(&path, ROWS);
    let kept: Vec<_> = state(&path).into_iter().filter(|row| !row.starts_with("@#array/a|日|")).collect();
    assert_eq!(kept.len(), 11);
    let other = |path: &str| state(path).into_iter().filter(|row| !row.starts_with("@#array/a|日|")).collect::<Vec<_>>();
    // `@#array//x` has the code `/x`, and the texts of the other tables have the same start.
    for (count, before) in [(2, 5), (9, 2), (0, 9), (0, 0), (1_000_000, 0), (5, 1_000_000)] {
        assert_eq!(put(&path, "日", count), before);
        assert_eq!(number(&path, "SELECT coalesce((SELECT userscore FROM ngram WHERE context='@#array/a' AND word='日'),0)"), count);
        assert_eq!(other(&path), kept);
    }
    assert_eq!(change_count(&path, "array", &wide("/x"), &wide("左"), 0, -1), Ok(2));
    assert_eq!(places(&path), ["@#array/a|日|5", "@#array/ab|明日|7"]);
    // A new place, and the undo with the old count
    assert_eq!((put(&path, "月", 3), put(&path, "月", 0)), (0, 3));
    assert_eq!(places(&path).len(), 2);
    // Each change is later than the last one, also in the same second and with a wrong clock.
    let time = |path: &str| forget::markers(&open_file(path), "main").unwrap().places[&(wide("@#array/a"), wide("月"))].0;
    let last = time(&path);
    TIME.set(Some(5));
    put(&path, "月", 1);
    TIME.set(None);
    assert_eq!(time(&path), last + 1);
    // LIME read its list before a reset.
    let old = common::generation(&mut open_file(&path)).unwrap();
    reset(&path).unwrap();
    assert_eq!(change_count(&path, "array", &wide("a"), &wide("日"), 1, old), Err(common::OUTDATED));
    assert_eq!(places(&path), ["@#array/a|日|5", "@#array/a|月|1", "@#array/ab|明日|7"]);
}

#[test]
fn a_count_of_the_user_reaches_the_other_file() {
    for full in [true, false] {
        for count in [0, 2, 40] {
            let folder = Fixture::new();
            let files = two_files(&folder);
            let (keyboard, app) = (&files[0], &files[1]);
            assert_eq!(put(app, "日", count), 5);
            // A use in the app after the change
            sql(app, "UPDATE ngram SET userscore=userscore+1 WHERE context='@#array/a' AND word='日'");
            let now = count + i32::from(count > 0);
            if full {
                send(keyboard, app);
            }
            bring(&folder, app, keyboard);
            let of = |path: &str| number(path, "SELECT coalesce((SELECT userscore FROM ngram WHERE context='@#array/a' AND word='日'),0)");
            assert_eq!((of(keyboard), of(app)), (now, now), "{full} {count}");
            // The other places and the other uses that waited stay.
            let other = "SELECT total(userscore) FROM ngram WHERE context='@#array10/a'";
            assert_eq!((places(keyboard).len(), number(keyboard, other), uses(keyboard, "天氣")), (2 + usize::from(now > 0), 4, 1));
            // A later use counts on both sides, and no old copy brings the old count back.
            pick(keyboard, "array", "日");
            all(|| take(&folder.path("old.db"), keyboard)).unwrap();
            assert_eq!(of(keyboard), now + 1, "{full} {count}");
            send(keyboard, app);
            bring(&folder, app, keyboard);
            assert_eq!((of(app), state(keyboard)), (now + 1, state(app)));
            // A change in the keyboard goes the other way.
            put(keyboard, "日", 1);
            send(keyboard, app);
            bring(&folder, app, keyboard);
            assert_eq!((of(app), of(keyboard)), (1, 1));
        }
    }
}

/// An older file of the app comes back, and later a real restore.
#[test]
fn an_older_file_of_the_app_and_a_restore_with_a_count() {
    let folder = Fixture::new();
    let files = two_files(&folder);
    let (keyboard, app) = (&files[0], &files[1]);
    let of = |path: &str| number(path, "SELECT coalesce((SELECT userscore FROM ngram WHERE context='@#array/a' AND word='日'),0)");
    put(app, "日", 1);
    send(keyboard, app);
    std::fs::copy(folder.path("old.db"), app).unwrap();
    assert_eq!(of(app), 5);
    send(keyboard, app);
    assert_eq!((of(app), of(keyboard)), (1, 1));
    let backup = folder.path("old.db");
    restored(&backup, app).unwrap();
    std::fs::copy(&backup, app).unwrap();
    bring(&folder, app, keyboard);
    assert_eq!((of(keyboard), state(keyboard)), (5, state(app)));
    put(app, "日", 2);
    bring(&folder, app, keyboard);
    assert_eq!(of(keyboard), 2);
}

/// The later change wins: the deletion of the table, or the count of a place. The keyboard sees both at the same time.
#[test]
fn a_count_and_a_deletion_of_the_table() {
    for deleted_last in [true, false] {
        let folder = Fixture::new();
        let files = two_files(&folder);
        let (keyboard, app) = (&files[0], &files[1]);
        // The keyboard has an own change from before.
        put(keyboard, "月", 8);
        TIME.set(Some(common::clock() + 100));
        put(app, "日", 3);
        forget_table(app, "array").unwrap();
        if !deleted_last {
            put(app, "日", 4);
        }
        TIME.set(None);
        send(keyboard, app);
        bring(&folder, app, keyboard);
        let wanted: &[&str] = if deleted_last { &[] } else { &["@#array/a|日|4"] };
        assert_eq!((places(keyboard), places(app)), (places(app), wanted.iter().map(|text| text.to_string()).collect()));
        assert_eq!(forget::markers(&open_file(keyboard), "main"), forget::markers(&open_file(app), "main"));
        assert_eq!(number(app, "SELECT count(*) FROM lime_core WHERE key GLOB 'lime_place/*'"), wanted.len() as i32);
    }
}

#[test]
fn a_stop_does_not_bring_the_old_count_back() {
    let prepare = |folder: &Fixture| {
        let files = two_files(folder);
        put(&files[1], "日", 1);
        put(&files[0], "月", 6);
        files
    };
    let work = |folder: &Fixture, files: &[String]| {
        all(|| transfer(&files[0], &files[1]))?;
        std::fs::copy(&files[1], folder.path("copy.db")).unwrap();
        all(|| take(&folder.path("copy.db"), &files[0]))
    };
    let names = stop_everywhere(prepare, work);
    for name in ["name", "follow", "followed", "receive", "take"] {
        assert!(names.iter().any(|found| found == name), "{name}: {names:?}");
    }
    let folder = Fixture::new();
    let files = prepare(&folder);
    work(&folder, &files).unwrap();
    assert_eq!(state(&files[0]), state(&files[1]));
    assert_eq!(places(&files[1])[1..3], ["@#array/a|日|1", "@#array/a|月|6"]);
}

/// The user sets the count in the app while the keyboard sends its waiting uses.
#[test]
fn a_count_during_a_transfer() {
    let folder = Fixture::new();
    let files = two_files(&folder);
    let (keyboard, app) = (&files[0], files[1].clone());
    let mut done = false;
    let result = hooked(
        move |step| {
            if step == "marked" && !std::mem::replace(&mut done, true) {
                change_count(&app, "array", &wide("a"), &wide("日"), 1, -1)?;
            }
            Ok(())
        },
        || transfer(keyboard, &files[1]),
    );
    assert_eq!(result, Err(BUSY));
    send(keyboard, &files[1]);
    bring(&folder, &files[1], keyboard);
    assert_eq!((places(keyboard)[1].as_str(), state(keyboard)), ("@#array/a|日|1", state(&files[1])));
}

/// The cases of an empty list of pairs, for the count of a place: a copy from before the app has a name, and an older file of the
/// app that learns other places.
#[test]
fn an_old_copy_or_file_does_not_bring_the_old_count_back() {
    let folder = Fixture::new();
    let (keyboard, app) = (file(&folder, "keyboard.db"), file(&folder, "app.db"));
    sql(&app, ROWS);
    bring(&folder, &app, &keyboard);
    let old = folder.path("old.db");
    std::fs::copy(&app, &old).unwrap();
    put(&app, "日", 1);
    bring(&folder, &app, &keyboard);
    let wanted = ["@#array//x|左|2", "@#array/a|日|1", "@#array/ab|明日|7"];
    all(|| take(&old, &keyboard)).unwrap();
    assert_eq!(places(&keyboard), wanted);
    send(&keyboard, &app);
    assert_eq!(places(&app), wanted);
    // The older file has the old count and learns another place.
    std::fs::copy(&old, &app).unwrap();
    sql(&app, "INSERT INTO ngram(context,word,userscore) VALUES('@#array/a','月',4)");
    send(&keyboard, &app);
    bring(&folder, &app, &keyboard);
    let wanted = ["@#array//x|左|2", "@#array/a|日|1", "@#array/a|月|4", "@#array/ab|明日|7"];
    assert_eq!((places(&keyboard), places(&app)), (wanted.map(String::from).to_vec(), wanted.map(String::from).to_vec()));
}
