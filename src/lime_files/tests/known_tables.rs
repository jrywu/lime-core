//! Databases with the rows of a known supplied table, but without a list that describes them. The tables are generated.
use super::*;
use crate::merge::pairs::{TABLE, know, packed, seal, stored_number};
use std::collections::{BTreeMap, HashSet};

type Rows = Vec<(String, String, i64)>;
/// The number of a first word and of a second word
type Key = (usize, usize);
/// `score` and `basescore`
type Now = BTreeMap<Key, (i32, i32)>;

const WORDS: usize = 200;

/// The number of a pair in the released table, in the new one, and in a later one. The tables have different scales. The
/// words 3 to 5 are in the first two tables. Word 1 is not in the new table, and the later table has it again.
fn number(table: usize, (first, second): Key) -> Option<i32> {
    let (first, place) = (first as i32, second as i32);
    match table {
        0 if second < 6 => Some(700 - 100 * place + first % 7),
        1 if (3..10).contains(&second) => Some(60_000 - 5000 * place + first),
        2 if second == 1 => Some(90 + first % 5),
        2 if (4..10).contains(&second) => Some(3000 - 250 * place + first % 11),
        _ => None,
    }
}

fn keys(table: usize) -> impl Iterator<Item = Key> {
    (0..WORDS).flat_map(|first| (0..10).map(move |second| (first, second))).filter(move |key| number(table, *key).is_some())
}

/// The released table has some pairs two times.
const TWICE: (Key, i32) = ((9, 3), 450);

fn rows(table: usize) -> Rows {
    let all = keys(table).map(|key| (key, number(table, key).unwrap())).chain((table == 0).then_some(TWICE));
    all.map(|(key, base)| (format!("前{}", key.0), format!("後{}", key.1), base.into())).collect()
}

/// What the user did with one pair of each first word
#[derive(Clone, Copy, Debug, PartialEq)]
enum Did {
    Use,
    Raise,
    Lower,
    Delete,
}

/// The pair that the user changed. The first words 0 to 3 have a pair of both tables, and 4 to 7 have a pair of one table.
fn change(table: usize, first: usize) -> Option<(Key, Did)> {
    let did = [Did::Use, Did::Raise, Did::Lower, Did::Delete];
    let both = [3, 5, 3, 4];
    let one = if table == 0 { [0, 2, 0, 1] } else { [7, 8, 7, 8] };
    match first % 10 {
        n @ 0..4 => Some(((first, both[n]), did[n])),
        n @ 4..8 => Some(((first, one[n - 4]), did[n - 4])),
        _ => None,
    }
}

struct Database(Fixture);

impl Database {
    /// A database with the rows of a table and the changes of the user
    fn new(table: usize) -> Self {
        know(&[&rows(0), &rows(1)]);
        let f = Fixture::new();
        for (name, table) in [("new.db", 1), ("later.db", 2)] {
            let db = Connection::create(&f.path(name)).unwrap();
            create_tables(&db).unwrap();
            fill(&db, keys(table).map(|key| (key, number(table, key).unwrap())));
            drop(db);
            f.publish(name);
        }
        let db = f.open("lime.db");
        sql_run(&db, "DELETE FROM related").unwrap();
        fill(&db, keys(table).map(|key| (key, number(table, key).unwrap())).chain((table == 0).then_some(TWICE)));
        sql_run(&db, "BEGIN").unwrap();
        for ((first, second), did) in (0..WORDS).filter_map(|first| change(table, first)) {
            let action = match did {
                Did::Use => "UPDATE related SET score=4",
                Did::Raise => "UPDATE related SET basescore=900000",
                Did::Lower => "UPDATE related SET basescore=1",
                Did::Delete => "DELETE FROM related",
            };
            sql_run(&db, &format!("{action} WHERE pword='前{first}' AND cword='後{second}'")).unwrap();
        }
        sql_run(&db, "INSERT INTO related(pword,cword,score,basescore) VALUES('前8','自訂',1,0)").unwrap();
        sql_run(&db, "COMMIT").unwrap();
        drop(db);
        Self(f)
    }

    fn sql(&self, sql: &str) {
        sql_run(&self.0.open("lime.db"), sql).unwrap();
    }

    /// Write the parts of a list as another program would do it.
    fn carry(&self, data: &[u8]) {
        self.sql(&format!("CREATE TABLE {TABLE}(part INTEGER PRIMARY KEY, data BLOB NOT NULL)"));
        for (part, data) in data.chunks(2000).enumerate() {
            let digits: String = data.iter().map(|byte| format!("{byte:02x}")).collect();
            self.sql(&format!("INSERT INTO {TABLE} VALUES({part},x'{digits}')"));
        }
    }

    fn now(&self) -> Now {
        let all = "SELECT substr(pword,2)||' '||substr(cword,2)||' '||score||' '||basescore FROM related WHERE cword<>'自訂'";
        let numbers = |text: String| text.split(' ').map(|n| n.parse::<i32>().unwrap()).collect::<Vec<_>>();
        let row = |n: Vec<i32>| ((n[0] as usize, n[1] as usize), (n[2], n[3]));
        crate::fixture::rows(&self.0.open("lime.db"), all).into_iter().map(|text| row(numbers(text))).collect()
    }

    /// Two calls. The second one must not change the file.
    fn update(&self, name: &str) -> Now {
        assert_eq!(self.0.update(&mut Seen::default(), name), OK);
        let file = fs::read(self.0.path("lime.db")).unwrap();
        assert_eq!(self.0.update(&mut Seen::default(), name), OK);
        assert!(fs::read(self.0.path("lime.db")).unwrap() == file, "The second call changed the file.");
        assert_eq!(self.0.count("lime.db", "SELECT count(*) FROM related WHERE cword='自訂' AND score=1 AND basescore=0"), 1);
        self.now()
    }

    /// Update with the new and the later table, or only with the later one, and check each pair.
    fn check(&self, start: usize, back: bool, text: &str) {
        let file = fs::read(self.0.path("lime.db")).unwrap();
        for names in [&[("new.db", 1), ("later.db", 2)][..], &[("later.db", 2)]] {
            fs::write(self.0.path("lime.db"), &file).unwrap();
            for (name, table) in names {
                check(&self.update(name), start, *table, back, &format!("{text}, {name} of {}", names.len()));
            }
        }
    }
}

fn fill(db: &Connection, rows: impl Iterator<Item = (Key, i32)>) {
    let values: Vec<_> = rows.map(|((first, second), base)| format!("('前{first}','後{second}',{base})")).collect();
    sql_run(db, &format!("INSERT INTO related(pword,cword,basescore) VALUES {}", values.join(","))).unwrap();
}

/// How many pairs of the same first word are before this pair, or behind it
fn place(now: &Now, key: Key, before: bool) -> usize {
    let base = now[&key].1;
    now.range((key.0, 0)..(key.0 + 1, 0)).filter(|(_, row)| if before { row.1 > base } else { row.1 < base }).count()
}

/// The table has the data of the user, and each other pair is the supplied one. `back` is true if an import brought the
/// deleted pairs of both tables again.
fn check(now: &Now, start: usize, table: usize, back: bool, text: &str) {
    let mut wanted: HashSet<Key> = keys(table).collect();
    for ((first, second), did) in (0..WORDS).filter_map(|first| change(start, first)) {
        let key = (first, second);
        if did == Did::Delete {
            if !(back && second == 4) {
                assert!(!now.contains_key(&key), "{text}: {key:?} came back");
                wanted.remove(&key);
            }
            continue;
        }
        wanted.insert(key);
        let row = now.get(&key).unwrap_or_else(|| panic!("{text}: no {key:?}"));
        match did {
            Did::Use => assert_eq!(row.0, 4, "{text}: {key:?}"),
            Did::Raise => assert_eq!(place(now, key, true), 0, "{text}: {key:?} {row:?}"),
            _ => assert_eq!(place(now, key, false), 0, "{text}: {key:?} {row:?}"),
        }
        if did != Did::Use {
            wanted.remove(&key);
            assert!(row.0 == 0 && Some(row.1) != number(table, key), "{text}: {key:?} {row:?}");
        } else if number(table, key).is_none() {
            wanted.remove(&key);
        }
    }
    for key in &wanted {
        assert_eq!(now.get(key).map(|row| Some(row.1)), Some(number(table, *key)), "{text}: {key:?}");
    }
    let edited: HashSet<_> = (0..WORDS).filter_map(|first| change(start, first)).map(|change| change.0).collect();
    let other = now.keys().find(|key| !wanted.contains(key) && !edited.contains(key));
    assert_eq!(other, None, "{text}: an old pair stayed");
}

/// The list of the new table in the present format, and in the format of d21a50a
fn lists() -> [Vec<u8>; 2] {
    let packed = packed(&rows(1));
    [seal(1, &packed), packed]
}

#[test]
fn the_new_table_without_a_good_list() {
    let [sealed, old_format] = lists();
    let flip = |bit: usize| {
        let mut data = sealed.clone();
        data[bit / 8] ^= 1 << (bit % 8);
        data
    };
    let cases: [(&str, Option<Vec<u8>>, &str); 13] = [
        ("no list", None, ""),
        ("correct", Some(sealed.clone()), ""),
        ("d21a50a", Some(old_format.clone()), ""),
        ("changed bit", Some(flip(20_000)), ""),
        ("changed version", Some(flip(25)), ""),
        ("d21a50a with a changed start", Some([&[2], &old_format[..]].concat()), ""),
        ("short", Some(sealed[..sealed.len() - 9].to_vec()), ""),
        ("no second part", Some(sealed.clone()), "DELETE FROM lime_related_base WHERE part=1"),
        ("no part", Some(sealed.clone()), "DELETE FROM lime_related_base"),
        ("one more part", Some(sealed.clone()), "INSERT INTO lime_related_base VALUES(-1,x'02')"),
        ("damaged marks", Some(sealed.clone()), "INSERT INTO lime_related_base VALUES(1000000,x'ffff')"),
        ("one more column", Some(sealed.clone()), "ALTER TABLE lime_related_base ADD COLUMN more"),
        ("other columns", None, "CREATE TABLE lime_related_base(version INTEGER, body BLOB)"),
    ];
    let good = Database::new(1);
    let file = fs::read(good.0.path("lime.db")).unwrap();
    for (text, list, sql) in cases {
        fs::write(good.0.path("lime.db"), &file).unwrap();
        if let Some(list) = list {
            good.carry(&list);
        }
        if !sql.is_empty() {
            good.sql(sql);
        }
        good.check(1, false, text);
        // The call always leaves a list in the present format.
        assert_eq!(good.0.count("lime.db", "SELECT count(*) FROM pragma_table_info('lime_related_base')"), 2, "{text}");
        assert_eq!(good.0.count("lime.db", "SELECT hex(substr(data,1,4))='4C524201' FROM lime_related_base WHERE part=0"), 1, "{text}");
    }
}

#[test]
fn the_released_table_with_the_list_of_the_new_one() {
    let f = Database::new(0);
    let file = fs::read(f.0.path("lime.db")).unwrap();
    f.check(0, false, "no list");
    for list in lists() {
        fs::write(f.0.path("lime.db"), &file).unwrap();
        f.carry(&list);
        f.check(0, false, "a restore or an import of related");
    }
}

/// 匯入預設字庫 of LIME 6 adds the new pairs and keeps the old ones, with the old number or with the new one.
#[test]
fn both_tables_in_one_database() {
    let f = Database::new(0);
    let old = f.now();
    let add = |all: bool| {
        let deleted: HashSet<_> = (0..WORDS).filter_map(|first| change(0, first)).map(|change| change.0).collect();
        let new = keys(1).filter(|key| !old.contains_key(key) && (all || !deleted.contains(key)));
        fill(&f.0.open("lime.db"), new.map(|key| (key, number(1, key).unwrap())));
    };
    let file = fs::read(f.0.path("lime.db")).unwrap();
    add(true);
    f.check(0, true, "old numbers");
    fs::write(f.0.path("lime.db"), &file).unwrap();
    add(true);
    f.carry(&lists()[0]);
    f.check(0, true, "old numbers and a list");

    // The new number only for a pair without an edit
    fs::write(f.0.path("lime.db"), &file).unwrap();
    let same: Vec<_> = keys(1).filter(|key| old.get(key).is_some_and(|row| Some(row.1) == number(0, *key))).collect();
    let values: Vec<_> = same.iter().map(|key| format!("('前{}','後{}',{})", key.0, key.1, number(1, *key).unwrap())).collect();
    f.sql(&format!(
        "WITH new(a,b,n) AS (VALUES {}) UPDATE related SET basescore=(SELECT n FROM new WHERE a=pword AND b=cword)
        WHERE (pword,cword) IN (SELECT a,b FROM new)",
        values.join(",")
    ));
    add(false);
    f.check(0, false, "new numbers");
}

/// LIME 6 calculates a number for an edited pair, so that it keeps its place between the new numbers. No table has it. The
/// pair can be in both tables, only in the released one, or in no table.
#[test]
fn a_number_that_no_table_has_is_an_edit() {
    let f = Database::new(1);
    f.sql("DELETE FROM related");
    let mut rows: BTreeMap<Key, i32> = keys(0).map(|key| (key, number(1, key).or(number(0, key)).unwrap())).collect();
    let edits: Vec<(Key, i32)> = (0..WORDS)
        .filter(|first| first % 4 != 3)
        .map(|first| {
            let second = |raised, lowered| match first % 4 {
                0 if first % 12 < 8 => raised,
                0 => lowered,
                // The later table does not have these pairs either.
                1 => [0, 2][first / 4 % 2],
                _ => 10,
            };
            // The first place, the second one, and the last one
            let base = match first % 12 / 4 {
                0 => number(1, (first, 3)).unwrap() + 17,
                1 => number(1, (first, 4)).unwrap() + 17,
                _ => number(1, (first, 9)).unwrap() - 17,
            };
            ((first, second(5, 3)), base)
        })
        .collect();
    rows.extend(edits.iter().copied());
    fill(&f.0.open("lime.db"), rows.iter().map(|(key, base)| (*key, *base)));
    fill(&f.0.open("lime.db"), keys(1).filter(|key| !rows.contains_key(key)).map(|key| (key, number(1, key).unwrap())));
    f.sql("INSERT INTO related(pword,cword,score,basescore) VALUES('前8','自訂',1,0)");

    let places = |now: &Now| edits.iter().map(|(key, _)| place(now, *key, key.0 % 12 < 8)).collect::<Vec<_>>();
    let wanted: Vec<_> = edits.iter().map(|(key, _)| usize::from(key.0 % 12 / 4 == 1)).collect();
    let now = f.update("new.db");
    for (key, base) in &edits {
        assert_eq!(now[key], (0, *base), "{key:?}");
    }
    assert_eq!(places(&now), wanted);
    let others = |now: &Now, table: usize| {
        let edited: HashSet<_> = edits.iter().map(|edit| edit.0).collect();
        now.iter().filter(|(key, row)| !edited.contains(key) && Some(row.1) != number(table, **key)).count()
    };
    let more = edits.iter().filter(|(key, _)| number(1, *key).is_none()).count();
    assert_eq!((more, now.len(), others(&now, 1)), (100, keys(1).count() + 100, 0));
    let later = f.update("later.db");
    assert_eq!(places(&later), wanted);
    assert_eq!(others(&later, 2), 0);
    for (key, _) in &edits {
        assert!(Some(later[key].1) != number(2, *key), "{key:?}");
    }
}

/// Test versions of LIME 7 have a list and marks without a start. Here the list is the only source for the later table.
#[test]
fn a_list_and_marks_of_d21a50a_have_the_same_effect() {
    let f = Database::new(1);
    f.update("later.db");
    f.sql("DELETE FROM related WHERE pword='前9' AND cword='後6'");
    f.sql("UPDATE related SET basescore=2 WHERE pword='前9' AND cword='後7'");
    let file = fs::read(f.0.path("lime.db")).unwrap();
    let wanted = f.update("new.db");
    assert!(!wanted.contains_key(&(9, 6)) && place(&wanted, (9, 7), false) == 0);
    fs::write(f.0.path("lime.db"), &file).unwrap();
    f.sql("UPDATE lime_related_base SET data=substr(data,37) WHERE part IN (0,1000000)");
    assert_eq!(f.0.count("lime.db", "SELECT count(*) FROM lime_related_base WHERE substr(data,1,3)=x'4C5242'"), 0);
    assert_eq!(f.update("new.db"), wanted);
    assert_eq!(f.0.count("lime.db", "SELECT count(*) FROM lime_related_base WHERE substr(data,1,4)=x'4C524201'"), 2);
}

#[test]
fn a_list_of_a_later_version_changes_nothing() {
    let f = Database::new(1);
    f.carry(&seal(2, b"The content is not known."));
    let mut seen = Seen::default();
    let file = fs::read(f.0.path("lime.db")).unwrap();
    assert_eq!(f.0.update(&mut seen, "new.db"), FileResult { code: Code::Newer as i32, sqlite: 0 });
    assert_eq!(seen.lines, ["4 1  0/0/0 lime_related_base"]);
    let supplied = f.0.path("new.db");
    let renewed = f.0.call(&mut seen, |p, c| unsafe { lime_model_renew(p("lime.db"), Utf8::view(&supplied), None, Some(on_report), c) });
    assert_eq!(renewed.code, Code::Newer as i32);
    assert!(fs::read(f.0.path("lime.db")).unwrap() == file);

    // The marks have their own version.
    let f = Database::new(1);
    f.carry(&lists()[0]);
    f.sql(&format!("INSERT INTO {TABLE} VALUES(1000000,x'{}')", seal(2, b"x").iter().map(|b| format!("{b:02x}")).collect::<String>()));
    let file = fs::read(f.0.path("lime.db")).unwrap();
    assert_eq!(f.0.update(&mut Seen::default(), "new.db").code, Code::Newer as i32);
    assert!(fs::read(f.0.path("lime.db")).unwrap() == file);

    // A merge of a backup changes the other tables only.
    f.0.package();
    let before = f.now();
    let mut seen = Seen::default();
    assert_eq!(f.0.merge(&mut seen), OK);
    assert!(seen.lines.contains(&"5 1 related 0/0/0 newer-list".to_string()), "{:?}", seen.lines);
    assert_eq!(f.now(), before);
}

/// The database has no list, an own list, or the rows of both tables. The table that no version knows has no age.
#[test]
fn an_older_known_table_changes_nothing() {
    let newer = FileResult { code: Code::Newer as i32, sqlite: 0 };
    for case in ["no list", "list", "both"] {
        let d = Database::new(1);
        let db = Connection::create(&d.0.path("released.db")).unwrap();
        create_tables(&db).unwrap();
        fill(&db, keys(0).map(|key| (key, number(0, key).unwrap())).chain(Some(TWICE)));
        drop(db);
        match case {
            "list" => assert_eq!(d.0.update(&mut Seen::default(), "new.db"), OK),
            "both" => fill(&d.0.open("lime.db"), keys(0).filter(|key| number(1, *key).is_none()).map(|key| (key, number(0, key).unwrap()))),
            _ => {}
        }
        let file = fs::read(d.0.path("lime.db")).unwrap();
        let mut seen = Seen::default();
        assert_eq!(d.0.update(&mut seen, "released.db"), newer, "{case}");
        assert_eq!(seen.lines, ["4 1  0/0/0 related"], "{case}");
        assert!(fs::read(d.0.path("lime.db")).unwrap() == file, "{case}");
        // A table without a number has the same effect as before, in both directions.
        for (name, number) in [("later.db", 0), ("released.db", 1), ("new.db", 2)] {
            d.update(name);
            assert_eq!(stored_number(&d.0.path("lime.db")), number, "{case}, {name}");
        }
    }
}
