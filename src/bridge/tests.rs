//! The daily sync between databases with different models and tables. Each run takes the common file, and writes it again only if the device has
//! something new.
use super::*;
use crate::common::PRETENDED_TIME;
use crate::fixture::{Fixture, make_common, open as open_text, rows};
use crate::lime_files::{Bridge as Run, FileResult, Utf8, lime_bridge_check, lime_bridge_done, lime_bridge_merge, lime_bridge_write, lime_data_changed, lime_merge_files};
use crate::model::{ANY_GENERATION, Model};
use crate::pairs;
use crate::phrases_ffi::{Unit, lime_phrase_add, lime_phrase_block};
use std::ptr::null_mut;

const OK: FileResult = FileResult { code: 0, sqlite: 0 };

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// A folder with the databases of the devices and the versions of the common file
struct Cloud {
    folder: Fixture,
    version: u32,
}

impl Cloud {
    fn new() -> Self {
        Self { folder: Fixture::new(), version: 0 }
    }

    fn file(&self) -> String {
        self.folder.path(&format!("{}.sync", self.version))
    }

    /// The date and the size of the file
    fn seen(&self) -> String {
        format!("{} {}", self.version, fs::metadata(self.file()).map_or(0, |data| data.len()))
    }

    /// A device with a supplied model and supplied tables
    fn device(&self, name: &str) -> String {
        let path = self.folder.database(name);
        make_common(&path);
        path
    }

    fn check(&self, device: &str, file: Option<&str>, seen: &str) -> Step {
        let mut run = Run::new(Step::Full);
        assert_eq!(unsafe { lime_bridge_check(Utf8::view(device), Utf8::view(file.unwrap_or("")), Utf8::view(seen), &mut run) }, OK);
        run.step()
    }

    /// What the next run of the device must do: first without the file, and then with it
    fn step(&self, device: &str) -> Step {
        let file = self.file();
        match self.check(device, None, &self.seen()) {
            Step::Read => self.check(device, Some(&file), &self.seen()),
            step => step,
        }
    }

    fn merge(&self, device: &str, file: &str) -> FileResult {
        unsafe { lime_bridge_merge(Utf8::view(device), Utf8::view(file), Utf8::view(&self.folder.path("")), None, None, null_mut()) }
    }

    fn write(&self, device: &str, old: &str, output: &str, run: &mut Run) -> FileResult {
        unsafe { lime_bridge_write(Utf8::view(device), Utf8::view(old), Utf8::view(output), Utf8::view(&self.folder.path("")), run, None, None, null_mut()) }
    }

    /// One complete run. Return true if the device wrote the file.
    fn sync(&mut self, device: &str) -> bool {
        let step = self.step(device);
        step != Step::Stop && self.work(device, step, || ())
    }

    /// The work of a run. The user can do something before its end.
    fn work(&mut self, device: &str, step: Step, user: impl FnOnce()) -> bool {
        let old = if self.version > 0 { self.file() } else { String::new() };
        let bytes = fs::read(&old).ok();
        if step == Step::Full && self.version > 0 {
            assert_eq!(self.merge(device, &old), OK);
        }
        let output = self.folder.path(&format!("{}.sync", self.version + 1));
        let mut run = Run::new(step);
        assert_eq!(self.write(device, &old, &output, &mut run), OK);
        assert_eq!((fs::read(&old).ok(), Path::new(&output).exists()), (bytes, run.changed()));
        assert!(!fs::read_dir(&self.folder.0).unwrap().any(|entry| entry.unwrap().path().is_dir()));
        self.version += u32::from(run.changed());
        user();
        assert_eq!(unsafe { lime_bridge_done(Utf8::view(device), Utf8::view(&self.seen()), &run) }, OK);
        run.changed()
    }

    /// Run the sync on each device until no device writes. This must end after a few rounds.
    fn settle(&mut self, devices: &[&String]) {
        for round in 0..4 {
            let written = devices.iter().map(|device| self.sync(device)).collect::<Vec<_>>();
            if !written.contains(&true) {
                assert!(round > 0);
                return;
            }
        }
        panic!("The devices still write.");
    }

    /// All entries of the present file
    fn entries(&self) -> Vec<(String, Vec<u8>)> {
        let reader = Reader::open(File::open(self.file()).unwrap()).unwrap();
        let read = |entry: &crate::package::Entry| {
            let mut data = Vec::new();
            reader.extract(entry, &mut data).unwrap();
            (entry.name.clone(), data)
        };
        reader.entries.iter().map(read).collect()
    }

    fn manifest(&self) -> Value {
        serde_json::from_slice(&self.entries().into_iter().find(|entry| entry.0 == MANIFEST).unwrap().1).unwrap()
    }

    /// The database of the present file
    fn database(&self) -> String {
        let path = self.folder.path(&format!("read-{}.db", fs::read_dir(&self.folder.0).unwrap().count()));
        fs::write(&path, self.entries().into_iter().find(|entry| entry.0 == DATABASE).unwrap().1).unwrap();
        path
    }

    /// Another program changes the content. The name of the version stays if `change` does not change it.
    fn rebuild(&mut self, statements: &[&str], change: impl FnOnce(&mut Value, &mut Vec<(String, Vec<u8>)>)) {
        let (database, mut manifest) = (self.database(), self.manifest());
        statements.iter().for_each(|statement| run(&open_text(&database), statement).unwrap());
        let mut entries = vec![(DATABASE.to_string(), fs::read(&database).unwrap())];
        change(&mut manifest, &mut entries);
        manifest["files"] = entries.iter().map(|(name, data)| {
            let (size, sha256) = crate::package::copy(&mut &data[..], &mut std::io::sink(), u64::MAX).unwrap();
            json!({"path": name, "size": size, "sha256": sha256, "later": 5})
        }).collect();
        entries.push((MANIFEST.into(), manifest.to_string().into_bytes()));
        let mut writer = Writer::new(File::create(self.file()).unwrap());
        entries.iter().for_each(|(name, data)| drop(writer.add(name, &mut &data[..], true).unwrap()));
        writer.finish().unwrap();
    }
}

/// Learn a word as each program does it.
fn learn(device: &str, word: &str) {
    Model::open(device, "", false, false).unwrap().learn(&[(&[], &wide(word))], 1, ANY_GENERATION).unwrap();
}

/// Change the data as a program does it that has its own SQL.
fn edit(device: &str, statement: &str) {
    run(&open_text(device), statement).unwrap();
    assert_eq!(unsafe { lime_data_changed(Utf8::view(device)) }, OK);
}

const LEARNED: &str = "SELECT context,word,userscore,customorder FROM ngram WHERE userscore>0 OR customorder IS NOT NULL ORDER BY 1,2";

fn learned(path: &str) -> Vec<String> {
    let db = open_text(path);
    [LEARNED, "SELECT first,second,removed,time FROM pair_decision ORDER BY 1,2", "SELECT word,time FROM phrase_time ORDER BY 1",
        "SELECT name,removed,time FROM table_decision ORDER BY 1"].iter().flat_map(|sql| rows(&db, sql)).collect()
}

fn uses(path: &str, word: &str) -> i32 {
    count(&open_text(path), &format!("SELECT coalesce(sum(userscore),0) FROM ngram WHERE context='' AND word='{word}'")).unwrap()
}

/// All rows of the file that the sync does not carry, and the supplied scores
fn others(path: &str) -> Vec<Vec<String>> {
    let db = open_text(path);
    let tables = rows(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'emoji_fts%'
        AND name NOT IN ('ngram','pair_decision','phrase_time','table_decision','lime_core') ORDER BY 1");
    let mut found: Vec<_> = tables.iter().map(|table| rows(&db, table)).collect();
    found.push(rows(&db, "SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL ORDER BY 1,2"));
    found
}

fn database_state(path: &str) -> Vec<(String, Vec<String>)> {
    let db = open_text(path);
    rows(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'emoji_fts%' ORDER BY 1")
        .into_iter()
        .map(|table| (table.clone(), rows(&db, &table)))
        .collect()
}

/// The existing learned merge applies eligible rows and leaves supplied-only rows out.
#[test]
fn learned_merge_commits_eligible_rows_and_leaves_source_unchanged() {
    let folder = Fixture::new();
    let target = folder.database("target.db");
    make_common(&target);
    let source = folder.database("source.db");
    let pack = open_text(&source);
    run(
        &pack,
        "INSERT INTO ngram(context,word,basescore,userscore,customorder)
        VALUES('fixture','learned',-4,5,NULL),('fixture','supplied-only',-8,0,NULL)",
    )
    .unwrap();
    pack.close().unwrap();
    let before = fs::read(&source).unwrap();

    let mut db = open_text(&target);
    let (_, changed) = merge::merge_learned(&mut db, &source, table_decision::Side::File).unwrap();
    db.close().unwrap();

    assert!(changed);
    assert_eq!(rows(&open_text(&target), "SELECT userscore FROM ngram WHERE context='fixture' AND word='learned'"), ["5"]);
    assert_eq!(rows(&open_text(&target), "SELECT count(*) FROM ngram WHERE context='fixture' AND word='supplied-only'"), ["0"]);
    assert_eq!(fs::read(&source).unwrap(), before);
}

/// A later write failure rolls back the earlier learned-row insert.
#[test]
fn learned_merge_rolls_back_after_a_later_write_fails() {
    let folder = Fixture::new();
    let target = folder.database("target.db");
    make_common(&target);
    run(
        &open_text(&target),
        "CREATE TRIGGER reject_ordered_row BEFORE INSERT ON ngram
        WHEN NEW.word='later-row' AND NEW.customorder IS NOT NULL
        BEGIN SELECT RAISE(ABORT,'synthetic fixture failure'); END",
    )
    .unwrap();
    let before_target = database_state(&target);

    let source = folder.database("source.db");
    let pack = open_text(&source);
    run(
        &pack,
        "INSERT INTO ngram(context,word,basescore,userscore,customorder)
        VALUES('fixture','first-row',-4,5,NULL),('fixture','later-row',-8,0,1)",
    )
    .unwrap();
    pack.close().unwrap();
    let before_source = fs::read(&source).unwrap();

    let mut db = open_text(&target);
    assert!(merge::merge_learned(&mut db, &source, table_decision::Side::File).is_err());
    db.close().unwrap();

    assert_eq!(database_state(&target), before_target);
    assert_eq!(fs::read(&source).unwrap(), before_source);
}

/// The user adds 天狗, or removes it for all devices.
fn phrase(device: &str, add: bool) {
    let units = [("wu0", "天"), ("ck3", "狗")].map(|(key, word)| Unit { key: Utf8::view(key), character: Utf8::view(word) });
    let work = if add { lime_phrase_add } else { lime_phrase_block };
    assert_eq!(unsafe { work(Utf8::view(device), Utf8::view("phonetic"), units.as_ptr(), 2, 0, -1, null_mut()) }, OK);
}

/// Devices with other models and tables. After a few runs nobody writes, and each device has the learned data of all. The file has only this
/// data, and nothing else changes on a device.
#[test]
fn all_devices_have_the_same_learned_data() {
    let mut cloud = Cloud::new();
    let [a, b, c] = ["a.db", "b.db", "c.db"].map(|name| cloud.device(name));
    // Another model and another table
    run(&open_text(&b), "INSERT INTO ngram(context,word,basescore) VALUES('','甲乙',-3.5),('','只有B',-5)").unwrap();
    run(&open_text(&b), "UPDATE ngram SET basescore=-9 WHERE word='天氣'").unwrap();
    run(&open_text(&c), "DELETE FROM ngram WHERE basescore IS NOT NULL").unwrap();
    run(&open_text(&c), "INSERT INTO ez(code,word,score,basescore) VALUES('ab','字',3,9)").unwrap();
    for word in ["甲乙", "天氣"] {
        learn(&a, word);
    }
    learn(&b, "天氣");
    learn(&b, "天氣");
    learn(&c, "乙丙");
    edit(&c, "INSERT INTO ngram(context,word,userscore) VALUES('@#ez/ab','字',3),('今天','天氣',2),('@>你','好',4)");
    PRETENDED_TIME.set(Some(100));
    pairs::decide(&mut open_text(&a), &wide("今天"), &wide("天氣"), true, true).unwrap();
    PRETENDED_TIME.set(Some(200));
    pairs::decide(&mut open_text(&b), &wide("今天"), &wide("天氣"), false, true).unwrap();
    PRETENDED_TIME.set(None);
    let all = [&a, &b, &c];
    let before = all.map(|device| others(device));
    cloud.settle(&all);
    let state = learned(&a);
    // Two uses on one device and one on the other are two uses, because one use can be in both numbers.
    for row in ["|甲乙|1|~", "|天氣|2|~", "|乙丙|1|~", "@#ez/ab|字|3|~", "今天|天氣|2|~", "@>你|好|4|~"] {
        assert!(state.contains(&row.to_string()), "{row}: {state:?}");
    }
    assert_eq!(rows(&open_text(&a), "SELECT first,second,removed FROM pair_decision"), ["今天|天氣|0"]);
    assert_eq!((learned(&b), learned(&c), learned(&cloud.database())), (state.clone(), state.clone(), state));
    assert_eq!(all.map(|device| others(device)), before);
    // The file has no other table, no supplied row, and no text about a device.
    let db = open_text(&cloud.database());
    assert_eq!(rows(&db, "SELECT name FROM sqlite_master WHERE type='table' ORDER BY 1"), ["ngram", "pair_decision", "phrase_time", "table_decision"]);
    assert_eq!(rows(&db, "SELECT name FROM pragma_table_info('ngram')"), ["context", "word", "userscore", "customorder"]);
    assert_eq!(rows(&db, "SELECT count(*) FROM ngram WHERE userscore=0 AND customorder IS NULL"), ["0"]);
    assert_eq!(rows(&db, "SELECT count(*) FROM ngram WHERE word='只有B'"), ["0"]);
    let manifest = cloud.manifest();
    assert_eq!(manifest.as_object().unwrap().keys().collect::<Vec<_>>(), ["files", "format", "id", "kind"]);
    assert_eq!(manifest["id"].as_str().unwrap().len(), 32);
    // More uses on one device are the number on each device, and no device adds them again.
    for _ in 0..3 {
        learn(&c, "天氣");
    }
    assert_eq!([&c, &a, &b, &c, &a].map(|device| cloud.sync(device)), [true, false, false, false, false]);
    assert_eq!(all.map(|device| uses(device, "天氣")), [5; 3]);
}

/// A removed phrase stays away on each device, although the others added it. A later addition wins again.
#[test]
fn a_later_decision_wins() {
    let mut cloud = Cloud::new();
    let [a, b] = ["a.db", "b.db"].map(|name| cloud.device(name));
    let state = |device: &str| rows(&open_text(device), "SELECT DISTINCT customorder FROM ngram WHERE word='天狗' AND customorder IS NOT NULL");
    PRETENDED_TIME.set(Some(100));
    let each = |cloud: &Cloud, mark: &str| [state(&a), state(&b), state(&cloud.database())].iter().all(|found| *found == [mark]);
    phrase(&a, true);
    cloud.settle(&[&a, &b]);
    assert!(each(&cloud, "-1"));
    PRETENDED_TIME.set(Some(200));
    phrase(&b, false);
    cloud.settle(&[&a, &b]);
    assert!(each(&cloud, "-2"));
    PRETENDED_TIME.set(Some(300));
    phrase(&a, true);
    cloud.settle(&[&a, &b]);
    assert!(each(&cloud, "-1"));
    PRETENDED_TIME.set(None);
}

/// A new device gets everything with its first run, and it takes nothing away. The bytes of the file stay.
#[test]
fn a_new_device_gets_everything() {
    let mut cloud = Cloud::new();
    let a = cloud.device("a.db");
    learn(&a, "新詞");
    pairs::decide(&mut open_text(&a), &wide("今天"), &wide("天氣"), true, true).unwrap();
    assert!(cloud.sync(&a));
    let bytes = fs::read(cloud.file()).unwrap();
    let new = cloud.device("new.db");
    assert_eq!(cloud.step(&new), Step::Full);
    assert!(!cloud.sync(&new));
    assert_eq!((learned(&new), fs::read(cloud.file()).unwrap()), (learned(&a), bytes));
    assert_eq!([&a, &new].map(|device| cloud.step(device)), [Step::Stop; 2]);
    // The first device can be empty too.
    let mut empty = Cloud::new();
    let new = empty.device("new.db");
    assert!(empty.sync(&new) && !empty.sync(&new));
}

/// Most runs have nothing to do, and they do not even read the file.
#[test]
fn a_run_does_only_the_necessary_work() {
    let mut cloud = Cloud::new();
    let [device, other] = ["a.db", "b.db"].map(|name| cloud.device(name));
    assert!(cloud.sync(&device));
    let (file, seen) = (cloud.file(), cloud.seen());
    let known = |cloud: &Cloud, file: Option<&str>, seen: &str| cloud.check(&device, file, seen);
    assert_eq!((known(&cloud, None, &seen), known(&cloud, Some(&file), &seen)), (Step::Stop, Step::Stop));
    // Another date or no date: the name in the file decides.
    assert_eq!((known(&cloud, None, "other"), known(&cloud, None, ""), known(&cloud, Some(&file), "")), (Step::Read, Step::Read, Step::Stop));
    // Only this device has something new.
    learn(&device, "新詞");
    assert_eq!((known(&cloud, None, &seen), known(&cloud, Some(&file), &seen)), (Step::Read, Step::Write));
    assert!(cloud.sync(&device));
    assert_eq!((uses(&cloud.database(), "新詞"), cloud.step(&device)), (1, Step::Stop));
    // Another device wrote the file.
    learn(&other, "別的");
    assert!(cloud.sync(&other));
    assert_eq!(cloud.step(&device), Step::Full);
    assert!(!cloud.sync(&device));
    assert_eq!((uses(&device, "別的"), cloud.step(&device)), (1, Step::Stop));
    // The program changed a row itself, but nothing in it is new.
    edit(&device, "UPDATE ngram SET userscore=userscore WHERE word='新詞'");
    assert_eq!(cloud.step(&device), Step::Write);
    assert!(!cloud.sync(&device));
    // An unreadable text of the last run, an update of lime-core, and a missing counter
    for change in [
        "UPDATE lime_core SET value='wrong' WHERE key='sync_last'",
        "UPDATE lime_core SET value='1 1 ' || substr(value, 3 + instr(substr(value, 3), ' ')) WHERE key='sync_last'",
        "DELETE FROM lime_core WHERE key='sync_state'",
        "DELETE FROM lime_core WHERE key='sync_last'",
    ] {
        run(&open_text(&device), change).unwrap();
        assert_eq!(cloud.step(&device), Step::Full, "{change}");
        assert!(!cloud.sync(&device));
        assert_eq!(cloud.step(&device), Step::Stop, "{change}");
    }
}

/// Another device put an old copy of the file over the new one. Our data goes into it again, also if nothing changed here.
#[test]
fn a_replaced_file_gets_our_data_back() {
    let mut cloud = Cloud::new();
    let [device, other] = ["a.db", "b.db"].map(|name| cloud.device(name));
    cloud.sync(&other);
    let old = fs::read(cloud.file()).unwrap();
    learn(&device, "我們");
    cloud.sync(&device);
    assert_eq!(cloud.step(&device), Step::Stop);
    // The other device did not see the new file.
    learn(&other, "他們");
    cloud.version = 7;
    fs::write(cloud.file(), old).unwrap();
    assert!(cloud.sync(&other));
    assert_eq!(uses(&cloud.database(), "我們"), 0);
    assert!(cloud.sync(&device));
    let database = cloud.database();
    assert_eq!((uses(&database, "我們"), uses(&database, "他們")), (1, 1));
}

/// A word that the user learns during the run goes with the next run. A stop before the end of a run repeats the work.
#[test]
fn a_change_during_a_run_goes_with_the_next_one() {
    let mut cloud = Cloud::new();
    let device = cloud.device("a.db");
    cloud.sync(&device);
    learn(&device, "之前");
    let step = cloud.step(&device);
    cloud.work(&device, step, || learn(&device, "之中"));
    assert_eq!(uses(&cloud.database(), "之中"), 0);
    assert_eq!(cloud.step(&device), Step::Write);
    assert!(cloud.sync(&device));
    assert_eq!(uses(&cloud.database(), "之中"), 1);
    // The process stopped after the learning, and after a write without its end.
    learn(&device, "停止");
    let output = cloud.folder.path("50.sync");
    let mut run = Run::new(Step::Write);
    assert_eq!((cloud.write(&device, &cloud.file(), &output, &mut run), run.changed()), (OK, true));
    assert_eq!(cloud.step(&device), Step::Write);
    cloud.version = 50;
    assert_eq!(cloud.step(&device), Step::Full);
    assert!(!cloud.sync(&device));
    assert_eq!(uses(&cloud.database(), "停止"), 1);
}

/// A tool packed the file again with other content and the old name. The full run after seven days repairs it, also if the device wrote
/// something in between.
#[test]
fn a_full_run_comes_after_seven_days() {
    let mut cloud = Cloud::new();
    let device = cloud.device("a.db");
    learn(&device, "我們");
    PRETENDED_TIME.set(Some(1_000));
    cloud.sync(&device);
    cloud.rebuild(&["DELETE FROM ngram WHERE word='我們'"], |_, _| ());
    PRETENDED_TIME.set(Some(LONGEST));
    assert_eq!(cloud.step(&device), Step::Stop);
    learn(&device, "他們");
    assert_eq!(cloud.step(&device), Step::Write);
    PRETENDED_TIME.set(Some(LONGEST + 1_100));
    assert_eq!(cloud.step(&device), Step::Full);
    assert!(cloud.sync(&device));
    assert_eq!(uses(&cloud.database(), "我們"), 1);
    // A clock that went back does not stop the full run.
    PRETENDED_TIME.set(Some(5));
    assert_eq!(cloud.step(&device), Step::Full);
    PRETENDED_TIME.set(None);
}

/// A write does not start the time for the next full run again.
#[test]
fn a_write_keeps_the_time_of_the_last_full_run() {
    let mut cloud = Cloud::new();
    let device = cloud.device("a.db");
    PRETENDED_TIME.set(Some(1_000));
    cloud.sync(&device);
    PRETENDED_TIME.set(Some(LONGEST));
    learn(&device, "他們");
    assert_eq!(cloud.step(&device), Step::Write);
    assert!(cloud.sync(&device));
    PRETENDED_TIME.set(Some(LONGEST + 1_100));
    assert_eq!(cloud.step(&device), Step::Full);
    PRETENDED_TIME.set(None);
}

/// A later version adds a table, a column, a file and fields of the manifest. An older program uses the rest, and everything goes on. Only a
/// higher number of the format stops it, and then nothing changes.
#[test]
fn data_of_a_later_version_goes_through() {
    let mut cloud = Cloud::new();
    let [a, b] = ["a.db", "b.db"].map(|name| cloud.device(name));
    learn(&a, "後來");
    cloud.sync(&a);
    cloud.version = 2;
    fs::copy(cloud.folder.path("1.sync"), cloud.file()).unwrap();
    cloud.rebuild(&[
        "CREATE TABLE row_decision(name TEXT, code TEXT, word TEXT, removed INTEGER, time INTEGER)",
        "INSERT INTO row_decision VALUES('ez','ab','字',1,50)",
        "ALTER TABLE ngram ADD COLUMN later TEXT",
        "UPDATE ngram SET later='二'",
        "INSERT INTO ngram(context,word,customorder) VALUES('@wu0 ck3','天狗',-9)",
        "PRAGMA user_version=106",
    ], |manifest, entries| {
        manifest["later"] = json!({"part": [1, "二"]});
        manifest["id"] = "0123456789abcdef0123456789abcdef".into();
        entries.push(("later/settings.json".into(), b"{}".to_vec()));
    });
    learn(&b, "新詞");
    learn(&b, "後來");
    learn(&b, "後來");
    assert!(cloud.sync(&b));
    let (database, manifest) = (open_text(&cloud.database()), cloud.manifest());
    assert_eq!(rows(&database, "row_decision"), ["ez|ab|字|1|50"]);
    assert_eq!(rows(&database, "SELECT word,userscore,customorder,later FROM ngram ORDER BY word"), ["天狗|0|-9|~", "後來|2|~|二", "新詞|1|~|~"]);
    assert_eq!((count(&database, "PRAGMA user_version"), manifest["later"]["part"][1].as_str()), (Ok(106), Some("二")));
    assert!(manifest["files"].as_array().unwrap().iter().all(|file| file["later"] == 5));
    assert!(manifest["id"].as_str().unwrap() != "0123456789abcdef0123456789abcdef");
    assert!(cloud.entries().contains(&("later/settings.json".to_string(), b"{}".to_vec())));
    assert_eq!(rows(&open_text(&b), "SELECT count(*) FROM sqlite_master WHERE name='row_decision'"), ["0"]);
    // The first device still works with it.
    assert!(!cloud.sync(&a));
    assert_eq!(uses(&a, "新詞"), 1);
    refuse(&mut cloud, &a, |cloud| cloud.rebuild(&[], |manifest, _| manifest["format"] = 2.into()), Code::Newer);
}

/// A trial version wrote no `table_decision`. Its file stays as it is without a decision, and the first decision brings the table. A column
/// of a later version stays, and wrong rows do nothing.
#[test]
fn a_file_without_the_decisions_about_input_methods() {
    let mut cloud = Cloud::new();
    let [a, b] = ["a.db", "b.db"].map(|name| cloud.device(name));
    learn(&a, "新詞");
    cloud.sync(&a);
    cloud.rebuild(&["DROP TABLE table_decision"], |manifest, _| manifest["id"] = "0123456789abcdef0123456789abcdef".into());
    assert!(!cloud.sync(&b) && !cloud.sync(&a));
    assert_eq!((uses(&b, "新詞"), rows(&open_text(&cloud.database()), "SELECT count(*) FROM sqlite_master WHERE name='table_decision'")), (1, vec!["0".to_string()]));
    let decide = |device: &str, removed: i32, time: i32| {
        PRETENDED_TIME.set(Some(time));
        assert_eq!(unsafe { crate::lime_files::lime_table_decide(Utf8::view(device), Utf8::view("ez"), removed) }, OK);
        PRETENDED_TIME.set(None);
    };
    decide(&a, 1, 50);
    assert_eq!(cloud.step(&a), Step::Write);
    assert!(cloud.sync(&a) && !cloud.sync(&b));
    assert_eq!(rows(&open_text(&b), "table_decision"), ["ez|1|50"]);
    cloud.rebuild(&[
        "ALTER TABLE table_decision ADD COLUMN later TEXT",
        "UPDATE table_decision SET later='二'",
        "INSERT INTO table_decision(name,removed,time) VALUES('later9',1,90),('EZ',1,90),('cj''',1,90),('cj',2,90),('dayi','x',90)",
    ], |manifest, _| manifest["id"] = "fedcba9876543210fedcba9876543210".into());
    decide(&b, 0, 60);
    assert!(cloud.sync(&b) && !cloud.sync(&a));
    for device in [&a, &b] {
        assert_eq!(rows(&open_text(device), "table_decision"), ["ez|0|60", "later9|1|90"]);
        assert_eq!(rows(&open_text(device), "SELECT count(*) FROM cj"), ["3"]);
    }
    let file = open_text(&cloud.database());
    assert_eq!(rows(&file, "SELECT * FROM table_decision WHERE name IN ('ez','later9') ORDER BY 1"), ["ez|0|60|二", "later9|1|90|~"]);
}

/// Each function gives this error, and nothing changes.
fn refuse(cloud: &mut Cloud, device: &str, change: impl FnOnce(&mut Cloud), code: Code) {
    change(cloud);
    let before = (fs::read(cloud.file()).unwrap(), learned(device), rows(&open_text(device), "lime_core"));
    let (file, output) = (cloud.file(), cloud.folder.path("no.sync"));
    let mut run = Run::new(Step::Full);
    let checked = unsafe { lime_bridge_check(Utf8::view(device), Utf8::view(&file), Utf8::view("x"), &mut run) };
    // The check reads only the list, so it does not see a damaged database.
    assert!(checked.code == code as i32 || checked == OK && matches!(code, Code::Damaged | Code::OtherSchema), "{checked:?}");
    assert_eq!(cloud.merge(device, &file).code, code as i32);
    let mut run = Run::new(Step::Full);
    assert_eq!(cloud.write(device, &file, &output, &mut run).code, code as i32);
    assert!(!run.changed() && run.last().is_empty() && !Path::new(&output).exists());
    assert_eq!(unsafe { lime_bridge_done(Utf8::view(device), Utf8::view("x"), &run) }.code, Code::Argument as i32);
    assert_eq!((fs::read(cloud.file()).unwrap(), learned(device), rows(&open_text(device), "lime_core")), before);
}

/// A file that is cut, changed, of another kind, or not there: nothing is written, and the file stays as it is.
#[test]
fn a_bad_file_stops_the_run() {
    let mut cloud = Cloud::new();
    let [a, b] = ["a.db", "b.db"].map(|name| cloud.device(name));
    learn(&a, "新詞");
    cloud.sync(&a);
    learn(&b, "別的");
    let good = fs::read(cloud.file()).unwrap();
    type Bad = Box<dyn Fn(&mut Cloud, &[u8])>;
    let bytes = |change: fn(&mut Vec<u8>)| -> Bad {
        Box::new(move |cloud, good| {
            let mut data = good.to_vec();
            change(&mut data);
            fs::write(cloud.file(), data).unwrap();
        })
    };
    let content = |statement: &'static str| -> Bad { Box::new(move |cloud, _| cloud.rebuild(&[statement], |_, _| ())) };
    let cases: [(Bad, Code); 9] = [
        (bytes(|data| data.truncate(data.len() / 2)), Code::Damaged),
        (bytes(|data| data[200] ^= 1), Code::Damaged),
        (bytes(|data| data.clear()), Code::NotBackup),
        (bytes(|data| *data = b"no package, but some other text of a user".to_vec()), Code::NotBackup),
        (content("DROP TABLE phrase_time"), Code::Damaged),
        (content("ALTER TABLE table_decision RENAME COLUMN removed TO gone"), Code::Damaged),
        (content("CREATE TRIGGER t AFTER INSERT ON ngram BEGIN DELETE FROM pair_decision; END"), Code::OtherSchema),
        (Box::new(|cloud, _| cloud.rebuild(&[], |manifest, _| manifest["kind"] = "full-backup".into())), Code::NotBackup),
        (Box::new(|cloud, _| cloud.rebuild(&[], |manifest, _| manifest["format"] = 0.into())), Code::Damaged),
    ];
    for (change, code) in cases {
        fs::write(cloud.file(), &good).unwrap();
        refuse(&mut cloud, &b, |cloud| change(cloud, &good), code);
    }
    fs::write(cloud.file(), &good).unwrap();
    // A missing file is no new start.
    let (missing, output) = (cloud.folder.path("missing"), cloud.folder.path("no.sync"));
    assert!(cloud.merge(&b, &missing).code != 0 && cloud.write(&b, &missing, &output, &mut Run::new(Step::Full)).code != 0);
    assert!(!Path::new(&output).exists());
    // The output name is in use.
    fs::write(&output, b"mine").unwrap();
    assert!(cloud.write(&b, &cloud.file(), &output, &mut Run::new(Step::Full)).code != 0);
    assert_eq!(fs::read(&output).unwrap(), b"mine");
    // A merge of a backup does not take the common file for a backup, and LIME can tell the two files apart.
    let result = unsafe { lime_merge_files(Utf8::view(&b), Utf8::view(&cloud.file()), Utf8::view(&cloud.folder.path("")), None, None, null_mut()) };
    assert_eq!(result.code, Code::NotBackup as i32);
    assert_eq!(uses(&b, "新詞"), 0);
    // Wrong rows of an untrusted file do no harm.
    cloud.rebuild(&["INSERT INTO ngram(context,word,userscore) VALUES('','太多',2000000000),(x'00','乙',5),('','文字','abc')",
        "INSERT INTO pair_decision VALUES('甲','乙',7,1),('丙','丁',1,'x')"], |_, _| ());
    assert_eq!(cloud.merge(&b, &cloud.file()), OK);
    assert_eq!((uses(&b, "新詞"), uses(&b, "太多"), uses(&b, "文字")), (1, 1_000_000, 0));
}

/// A database of LIME 6 has no `ngram`. The program converts it first, and before that nothing happens.
#[test]
fn an_old_database_is_an_error() {
    let mut cloud = Cloud::new();
    let [a, old] = ["a.db", "old.db"].map(|name| cloud.device(name));
    cloud.sync(&a);
    run(&open_text(&old), "DROP TABLE ngram").unwrap();
    let code = Code::OtherSchema as i32;
    assert_eq!(cloud.merge(&old, &cloud.file()).code, code);
    assert_eq!(cloud.write(&old, &cloud.file(), &cloud.folder.path("no.sync"), &mut Run::new(Step::Full)).code, code);
    assert!(!Path::new(&cloud.folder.path("no.sync")).exists());
}

/// The time of each kind of run with the supplied database of a release and 100,000 learned rows. LIME_TEST_SEED is this database.
#[test]
#[ignore = "needs LIME_TEST_SEED and a release build"]
fn how_long_is_a_run() {
    let seed = std::env::var("LIME_TEST_SEED").expect("LIME_TEST_SEED");
    let mut cloud = Cloud::new();
    let time = |cloud: &mut Cloud, device: &str, text: &str| {
        let start = std::time::Instant::now();
        let step = cloud.step(device);
        let check = start.elapsed();
        let changed = step != Step::Stop && cloud.work(device, step, || ());
        println!("{text}: {step:?}, wrote {changed}, check {check:?}, all {:?}, file {} bytes", start.elapsed(), fs::metadata(cloud.file()).unwrap().len());
    };
    let [a, b] = [("a.db", 0), ("b.db", 50_000)].map(|(name, first)| {
        let path = cloud.folder.path(name);
        fs::copy(&seed, &path).unwrap();
        // Each device has half of the rows alone, and the other half is common.
        run(&open_text(&path), &format!(
            "WITH RECURSIVE n(i) AS (SELECT {first} UNION ALL SELECT i+1 FROM n WHERE i<{first}+99999)
            INSERT INTO ngram(context,word,userscore) SELECT CASE i%3 WHEN 0 THEN '' WHEN 1 THEN '測試' ELSE '@#phonetic/abc' END,'詞'||char(20000+i%20000)||char(20000+i/20000),i%50+1 FROM n",
        )).unwrap();
        path
    });
    time(&mut cloud, &a, "first file");
    time(&mut cloud, &b, "joins with 50,000 new rows");
    time(&mut cloud, &b, "nothing new");
    time(&mut cloud, &a, "takes 50,000 new rows");
    learn(&a, "一個新詞");
    time(&mut cloud, &a, "one new word here");
    time(&mut cloud, &b, "one new word there");
    // An earlier release has no table for the decisions.
    let all = |path: &str| rows(&open_text(path), LEARNED);
    assert_eq!((all(&a), uses(&b, "一個新詞")), (all(&b), 1));
}

/// The picks from a list and a correction of 智慧選字 with the same keys, on two devices. Each device gets both, and a deletion of the picks
/// keeps the correction.
#[test]
fn picks_and_corrections_of_the_same_keys_go_through() {
    let mut cloud = Cloud::new();
    let [a, b] = ["a.db", "b.db"].map(|name| cloud.device(name));
    let learn = |device: &str, context: &[u16], word: &str| {
        Model::open(device, "", false, false).unwrap().learn(&[(context, &wide(word))], 0, ANY_GENERATION).unwrap();
    };
    for (table, code) in [("cj5", "ab"), ("array40", "cd")] {
        let place = crate::uses::order(table, &wide(code));
        for (word, uses) in [("字", 2), ("次", 1)] {
            crate::uses::add(&mut open_text(&a), &place, &wide(word), uses).unwrap();
        }
        assert_eq!(unsafe { lime_data_changed(Utf8::view(&a)) }, OK);
        learn(&b, &crate::uses::correction(place), "自");
    }
    cloud.settle(&[&a, &b]);
    let picks = ["@#array40/cd|字|2|~", "@#array40/cd|次|1|~", "@#cj5/ab|字|2|~", "@#cj5/ab|次|1|~"];
    let corrections = ["@#array40/cd #array40/|自|1|~", "@#cj5/ab #cj5/|自|1|~"];
    for path in [&a, &b, &cloud.database()] {
        let state = learned(path);
        assert!(picks.iter().chain(&corrections).all(|row| state.contains(&row.to_string())), "{state:?}");
    }
    crate::learn::forget_table(&a, "cj5").unwrap();
    let state = learned(&a);
    assert!(!state.iter().any(|row| row.starts_with("@#cj5/ab|")) && corrections.iter().all(|row| state.contains(&row.to_string())), "{state:?}");
}

/// The texts of a pair can have each sign and each length. The sync copies the rows as they are, so a program that does not know the form with `@>`
/// keeps them too. docs/DESIGN_NEXT_WORD_ANY_TEXT.md has the form.
#[test]
fn each_text_of_a_pair_goes_through() {
    let mut cloud = Cloud::new();
    let [a, b, c] = ["a.db", "b.db", "c.db"].map(|name| cloud.device(name));
    let long = "長".repeat(5_000);
    let pairs = [("天", "@home"), ("@home", "天"), ("^^", "天"), ("天", "行\n二"), ("行\r\n", "\t"), ("天", &long), (&long, "+1"), ("~", "@>x"), ("天", "\u{1b}")];
    let reserved = |text: &str| text.starts_with(['@', '~', '*', '+', '-']);
    let form = |text: &str, first: bool| if reserved(text) || first && text == "^^" { format!("@>{text}") } else { text.to_string() };
    for (i, (first, second)) in pairs.iter().enumerate() {
        let db = open_text([&a, &b, &c][i % 3]);
        let row = [wide(&form(first, true)), wide(&form(second, false))];
        db.execute(c"INSERT INTO ngram(context,word,userscore) VALUES(?,?,3)", &[&row[0], &row[1]]).unwrap();
        db.execute(c"CREATE TABLE IF NOT EXISTS pair_decision(first TEXT NOT NULL,second TEXT NOT NULL,removed INTEGER NOT NULL,time INTEGER NOT NULL,PRIMARY KEY(first,second)) WITHOUT ROWID", &[]).unwrap();
        db.execute(c"INSERT INTO pair_decision VALUES(?,?,0,100)", &[&wide(first), &wide(second)]).unwrap();
    }
    for device in [&a, &b, &c] {
        assert_eq!(unsafe { lime_data_changed(Utf8::view(device)) }, OK);
    }
    cloud.settle(&[&a, &b, &c]);
    let mut wanted: Vec<_> = pairs.iter().map(|(first, second)| (first.to_string(), second.to_string(), 3, false)).collect();
    wanted.sort();
    let read = |path: &str| {
        let mut db = open_text(path);
        let list = pairs::all(&mut db).unwrap();
        let mut found: Vec<_> = list.iter().map(|one| {
            let [first, second] = [&one.first, &one.second].map(|text| String::from_utf16(text).unwrap());
            let row = [wide(&form(&first, true)), wide(&form(&second, false))];
            let mut stmt = db.query(c"SELECT userscore FROM ngram WHERE context=? AND word=?", &[&row[0], &row[1]]).unwrap();
            let uses = if stmt.next().unwrap() { stmt.int(0) } else { 0 };
            drop(stmt);
            (first, second, uses, one.removed)
        }).collect();
        found.sort();
        found
    };
    for path in [&a, &b, &c, &cloud.database()] {
        assert_eq!(read(path), wanted);
    }
    // A later deletion of one device counts on each one.
    PRETENDED_TIME.set(Some(200));
    pairs::decide(&mut open_text(&b), &wide("@home"), &wide("天"), true, true).unwrap();
    PRETENDED_TIME.set(None);
    assert_eq!(unsafe { lime_data_changed(Utf8::view(&b)) }, OK);
    cloud.settle(&[&a, &b, &c]);
    assert!([&a, &b, &c].iter().all(|path| read(path).iter().filter(|one| one.3).map(|one| &one.0[..]).eq(["@home"])));
}
