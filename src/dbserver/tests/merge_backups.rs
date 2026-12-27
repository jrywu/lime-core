//! The manual merge of a backup, in each direction: DIME and LIME 7 each take a backup of DIME, LIME 6, and LIME 7.
use super::common_database::{new_release, sql, upgraded};
use super::lime_package::lime;
use super::*;
use crate::common::tests::rows;
use crate::lime_files::{FileResult, Utf8, lime_convert_files, lime_merge_files, lime_package_write};
use std::collections::BTreeMap;

/// The learning of the user on two devices. The second one has more uses of 天氣, and later decisions about some phrases and pairs.
const FIRST: [&str; 4] = [
    "INSERT INTO ngram(context,word,userscore) VALUES('','天氣',3),('','甲乙',7),('','只有一',1),('今天','天氣',2),('@>今天','晴',4),
        ('@xup6 m4','林育',1),('林','@m4:育',2),('@#cj/a','日',5),('@#later/x','後',6)
        ON CONFLICT(context,word) DO UPDATE SET userscore=max(userscore,excluded.userscore)",
    "INSERT INTO ngram(context,word,userscore,customorder) VALUES('@a b','移除',0,-2),('@a c','加入',0,-1),('@a d','只有加',0,-1),('','移除',9,NULL)",
    "INSERT INTO phrase_time VALUES('移除',50),('加入',10),('只有加',10)",
    "INSERT INTO pair_decision VALUES('今天','天氣',1,5),('大','家',0,9),('只','有',1,3)",
];
const SECOND: [&str; 4] = [
    "INSERT INTO ngram(context,word,userscore) VALUES('','天氣',8),('','甲乙',2),('','只有二',1),('今天','天氣',1),('明天','天氣',2),
        ('@#cj/a','日',2),('@#cj/b','月',3),
        ('@#cj5/ab','字',2),('@#cj5/ab #cj5/','自',1),('@#array40/cd','字',2),('@#array40/cd #array40/','自',1)
        ON CONFLICT(context,word) DO UPDATE SET userscore=max(userscore,excluded.userscore)",
    "INSERT INTO ngram(context,word,userscore,customorder) VALUES('@a b','移除',0,-1),('@a c','加入',0,-2),('@a e','只有移',0,-2)",
    "INSERT INTO phrase_time VALUES('移除',40),('加入',20),('只有移',10)",
    "INSERT INTO pair_decision VALUES('今天','天氣',0,6),('大','家',1,2),('也','有',0,3)",
];

/// The rows with learning: context, word -> uses
pub fn learned(path: &Path) -> BTreeMap<String, i32> {
    let found = rows(&open(path), "SELECT context||'|'||word,userscore FROM ngram WHERE userscore>0");
    found.into_iter().map(|row| row.rsplit_once('|').map(|(key, uses)| (key.to_string(), uses.parse().unwrap())).unwrap()).collect()
}

fn decisions(path: &Path) -> (Vec<String>, Vec<String>) {
    let db = open(path);
    (
        rows(&db, "SELECT context,word,customorder,time FROM ngram JOIN phrase_time USING(word) WHERE customorder<0 ORDER BY 1,2"),
        rows(&db, "SELECT first,second,removed,time FROM pair_decision ORDER BY 1,2"),
    )
}

/// All data of the file, and the order of each table
pub fn content(path: &Path) -> Vec<Vec<String>> {
    let db = open(path);
    let tables = rows(&db, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'emoji_fts%' ORDER BY name");
    tables.iter().map(|table| {
        let columns = rows(&db, &format!("SELECT group_concat('quote(['||name||'])','||''|''||') FROM pragma_table_info('{table}')")).remove(0);
        // The state of the exchange on iOS says that a merge ran.
        let rule = if table == "lime_core" { " WHERE key NOT IN ('learning_state','sync_state','sync_last','sync_seen')" } else { "" };
        let mut found = vec![table.clone()];
        found.extend(rows(&db, &format!("SELECT {columns} FROM [{table}]{rule}")));
        found
    }).collect()
}

/// The rows of the input tables in the order of the lists, without the scores
pub fn order(path: &Path) -> Vec<String> {
    let db = open(path);
    let mut found = Vec::new();
    for table in common::TABLES.into_iter().chain(["lime_cj", "lime_dayi", "lime_phonetic"]) {
        if common::exists(&db, "main", table).unwrap() {
            found.extend(rows(&db, &format!("SELECT '{table}',_id,code,word FROM [{table}] ORDER BY code,basescore DESC,_id")));
        }
    }
    found
}

pub fn view(path: &Path) -> Utf8 {
    Utf8::view(path.to_str().unwrap())
}

/// Merge a package into a database of LIME as LIME does it: convert the live file, and merge into a copy of it.
pub fn merge_into_lime(database: &Path, package: &Path) -> FileResult {
    let temp = database.with_extension("temp");
    let _ = fs::create_dir(&temp);
    let result = unsafe { lime_merge_files(view(database), view(package), view(&temp), None, None, std::ptr::null_mut()) };
    assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
    result
}

/// A device with one product and the given learning
pub enum Device {
    Dime(Computer),
    Seven(Folder),
    /// LIME 6 has its learning only in the tables.
    Six(Folder),
}

impl Device {
    pub fn new(kind: &str, learning: &[&str]) -> Self {
        let first = learning[0] == FIRST[0];
        let add = |path: &Path| learning.iter().for_each(|text| sql(path, text));
        if kind == "DIME" {
            let computer = new_release(&[]);
            fs::copy(computer.path("installed/lime.db"), computer.path("data/lime.db")).unwrap();
            add(&computer.path("data/lime.db"));
            return Self::Dime(computer);
        }
        let folder = Folder::new();
        let path = folder.join("lime.db");
        lime(&path);
        let (word, uses) = if first { ("只有一", 1) } else { ("只有二", 1) };
        let text = format!("INSERT INTO phonetic(code,word,score) VALUES('x1','{word}',{uses}),('x2','天氣',{}),('x3','甲乙',{})", if first { 3 } else { 8 }, if first { 7 } else { 2 });
        sql(&path, &text);
        if kind == "LIME 6" {
            return Self::Six(folder);
        }
        let result = unsafe { lime_convert_files(view(&path), None, None, std::ptr::null_mut()) };
        assert_eq!(result.code, 0);
        add(&path);
        Self::Seven(folder)
    }

    pub fn database(&self) -> PathBuf {
        match self {
            Self::Dime(computer) => computer.path("data/lime.db"),
            Self::Seven(folder) | Self::Six(folder) => folder.join("lime.db"),
        }
    }

    /// Write the backup of this product.
    pub fn package(&self, output: &Path) {
        match self {
            Self::Dime(computer) => computer.backup(output).0.unwrap(),
            Self::Seven(folder) => {
                let result = unsafe { lime_package_write(view(&folder.join("lime.db")), Utf8::view(""), view(output), None, None, std::ptr::null_mut()) };
                assert_eq!(result.code, 0);
            }
            Self::Six(folder) => {
                let data = fs::read(folder.join("lime.db")).unwrap();
                build(output, &[("databases/lime.db", &data), ("shared_prefs.bak", b"old settings")]);
            }
        }
    }

    pub fn merge(&self, package: &Path) {
        match self {
            Self::Dime(computer) => {
                let (result, lines) = computer.merge(package);
                result.unwrap_or_else(|e| panic!("{e:?} {lines:?}"));
                assert_eq!(lines[0], "Safety Done safety.limedb");
            }
            Self::Seven(folder) => assert_eq!(merge_into_lime(&folder.join("lime.db"), package), FileResult { code: 0, sqlite: 0 }),
            Self::Six(_) => unreachable!("LIME 6 has no merge"),
        }
    }
}

/// Each merge has all learned words of both sides with the larger count and the later decision. A second merge changes nothing, and no
/// row of a table moves.
#[test]
fn no_learned_word_gets_lost_in_any_direction() {
    for (from, to) in [("DIME", "LIME 7"), ("LIME 7", "DIME"), ("DIME", "DIME"), ("LIME 7", "LIME 7"), ("LIME 6", "LIME 7"), ("LIME 6", "DIME")] {
        for (source, target) in [(FIRST, SECOND), (SECOND, FIRST)] {
            let (source, target) = (Device::new(from, &source), Device::new(to, &target));
            let case = format!("{from} to {to}");
            let folder = Folder::new();
            let package = folder.join("backup.limedb");
            source.package(&package);
            let own = learned(&target.database());
            let mut other = if from == "LIME 6" { BTreeMap::new() } else { learned(&source.database()) };
            if from == "LIME 6" {
                for (key, uses) in [("|天氣", 3), ("|甲乙", 2), ("|你好", 5), ("你|好", 6), ("@#cj/a|日", 4), ("@#dayi/1f|詩", 3), ("@#phonetic/x2|天氣", 3)] {
                    other.insert(key.to_string(), uses);
                }
            }
            let before = order(&target.database());
            target.merge(&package);
            let after = learned(&target.database());
            for (key, uses) in own.iter().chain(&other) {
                assert!(after.get(key).is_some_and(|found| found >= uses), "{case}: {key} {uses} {:?}", after.get(key));
            }
            if from != "LIME 6" {
                for (key, uses) in &after {
                    let wanted = own.get(key).max(other.get(key));
                    // LIME counts a new place also from its tables.
                    assert!(wanted == Some(uses) || key.starts_with("@#"), "{case}: {key} {uses}");
                }
                let (phrases, pairs) = decisions(&target.database());
                assert_eq!(phrases, ["@a b|移除|-2|50", "@a c|加入|-2|20", "@a d|只有加|-1|10", "@a e|只有移|-2|10"], "{case}");
                assert_eq!(pairs, ["也|有|0|3", "今天|天氣|0|6", "只|有|1|3", "大|家|0|9"], "{case}");
            }
            let found = order(&target.database());
            let place = |row: &String| found.iter().position(|one| one == row).unwrap_or_else(|| panic!("{case}: {row} is gone"));
            assert!(before.iter().map(place).is_sorted(), "{case}: a row moved");
            let state = content(&target.database());
            // A merge without news does not start a sync.
            let counter = || rows(&open(&target.database()), "SELECT value FROM lime_core WHERE key='sync_state'");
            let number = counter();
            for _ in 0..2 {
                target.merge(&package);
                assert_eq!(counter(), number, "{case}");
                let again = content(&target.database());
                for (one, two) in state.iter().zip(&again) {
                    assert_eq!(one, two, "{case}");
                }
                assert_eq!(state.len(), again.len(), "{case}");
            }
        }
    }
}

/// Two computers with DIME take the backup of each other. Then both have the same learning.
#[test]
fn two_computers_with_dime_have_the_same_learning_after_a_merge() {
    let (first, second) = (Device::new("DIME", &FIRST), Device::new("DIME", &SECOND));
    let folder = Folder::new();
    let packages = [folder.join("first.limedb"), folder.join("second.limedb")];
    first.package(&packages[0]);
    second.package(&packages[1]);
    first.merge(&packages[1]);
    second.merge(&packages[0]);
    assert_eq!(learned(&first.database()), learned(&second.database()));
    assert_eq!(decisions(&first.database()), decisions(&second.database()));
}

/// A merge changes the database and 自建詞庫. The other table files and the settings stay, and the report names each different one.
#[test]
fn a_merge_keeps_the_tables_and_the_settings() {
    let (first, second) = (upgraded(&[("天氣", 40), ("甲", 1)]), upgraded(&[("天氣", 2), ("乙", 5)]));
    first.write("Dayi.cin", b"my table");
    first.write("DayiConfig.ini", b"settings of the first computer");
    first.write("Phrase.cin", b"phrases");
    second.write("DayiConfig.ini", b"settings of the second computer");
    second.write("Phrase.cin", b"phrases");
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    let generation = second.generation();
    let supplied = || rows(&open(&second.path("data/lime.db")), "SELECT context,word,basescore FROM ngram WHERE basescore IS NOT NULL ORDER BY 1,2");
    let before = supplied();
    let (result, lines) = second.merge(&package);
    result.unwrap();
    assert_eq!((second.uses("天氣"), second.uses("甲"), second.uses("乙")), (40, 1, 5));
    assert_eq!((second.generation(), supplied()), (generation, before));
    assert_eq!(second.read("DayiConfig.ini"), b"settings of the second computer");
    assert_eq!(names(&second.path("user")), ["DayiConfig.ini", "Phrase.cin"]);
    for wanted in ["Rows Done ngram merged", "Database Done dime.sqlite", "Table Ignored Dayi.cin not-merged", "Table Kept Phrase.cin", "Settings Ignored DayiConfig.ini not-merged"] {
        assert!(lines.contains(&wanted.to_string()), "{wanted}: {lines:?}");
    }
    // The safety backup brings the earlier state back.
    let safety = files::safety_backups(&second.path("data/Backup")).pop().unwrap().1;
    second.restore(&safety).0.unwrap();
    assert_eq!((second.uses("天氣"), second.uses("甲"), second.uses("乙")), (2, -1, 5));
    assert_eq!(names(&second.path("data")), ["Backup", "lime.db"]);
}

/// 自建詞庫 gets the lines of the other computer at its end, and no line moves. A second merge changes nothing.
#[test]
fn a_merge_adds_the_missing_lines_of_the_own_phrases() {
    let (first, second) = (upgraded(&[("天氣", 4)]), upgraded(&[("天氣", 2)]));
    first.write("DAYI-CUSTOM.txt", "a 甲\r\nb 乙\r\n".as_bytes());
    first.write("DAYI-CUSTOM.cin", "%chardef begin\r\n\"a\"\t\"甲\"\r\n\"b\"\t\"乙\"\r\n%chardef end\r\n".as_bytes());
    first.write("Generic.cin", b"%chardef begin\r\na b\r\n%chardef end\r\n");
    second.write("DAYI-CUSTOM.txt", "z 後\r\na 甲\r\n".as_bytes());
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    let (result, lines) = second.merge(&package);
    result.unwrap();
    assert_eq!(second.read("DAYI-CUSTOM.txt"), "z 後\r\na 甲\r\nb 乙\r\n".as_bytes());
    for name in ["DAYI-CUSTOM.cin", "Generic.cin"] {
        assert_eq!(second.read(name), first.read(name), "{name}");
    }
    for wanted in ["Table Done DAYI-CUSTOM.txt added 1", "Table Done DAYI-CUSTOM.cin added 4", "Table Done Generic.cin added 3"] {
        assert!(lines.contains(&wanted.to_string()), "{wanted}: {lines:?}");
    }
    // The change counter of the database goes up with each merge.
    let state = || (content(&second.path("data/lime.db")), second.read("DAYI-CUSTOM.txt"), second.read("DAYI-CUSTOM.cin"), second.read("Generic.cin"));
    let before = state();
    let (result, lines) = second.merge(&package);
    result.unwrap();
    assert!(before == state() && lines.contains(&"Table Kept DAYI-CUSTOM.txt".to_string()), "{lines:?}");
    // The safety backup brings the earlier file back.
    let safety = files::safety_backups(&second.path("data/Backup")).remove(0).1;
    second.restore(&safety).0.unwrap();
    assert_eq!(second.read("DAYI-CUSTOM.txt"), "z 後\r\na 甲\r\n".as_bytes());
}

/// Another program changes the file during the merge. Its change stays, and the report says it.
#[test]
fn a_merge_does_not_replace_own_phrases_that_changed() {
    let (first, second) = (upgraded(&[("天氣", 4)]), upgraded(&[("天氣", 2)]));
    first.write("DAYI-CUSTOM.txt", "a 甲\r\n".as_bytes());
    second.write("DAYI-CUSTOM.txt", "b 乙\r\n".as_bytes());
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    let path = second.path("user/DAYI-CUSTOM.txt");
    let other = move |name: &str| if name == "file-written" { fs::write(&path, "c 丙\r\n").unwrap() };
    let (result, lines) = with_other(other, || second.merge(&package));
    result.unwrap();
    assert_eq!(second.read("DAYI-CUSTOM.txt"), "c 丙\r\n".as_bytes());
    assert!(lines.contains(&"Table Failed DAYI-CUSTOM.txt changed".to_string()), "{lines:?}");
}

/// A new computer, a database of an earlier version, and a package of an earlier version
#[test]
fn a_merge_upgrades_both_sides() {
    let old = Computer::new(&[("天氣", 40)]);
    let package = old.path("old.limedb");
    old.backup(&package).0.unwrap();
    for computer in [new_release(&[]), new_release(&[("乙", 5)]), upgraded(&[("乙", 5)])] {
        let own = computer.path("data/lime.db").exists();
        computer.merge(&package).0.unwrap();
        assert_eq!(computer.uses("天氣"), 40);
        assert!(!own || computer.uses("乙") == 5);
        assert!(common::is_common(&open(&computer.path("data/lime.db"))).unwrap());
    }
    // The earlier version had the selections of 倉頡 in the table.
    let (first, second) = (new_release(&[]), upgraded(&[("乙", 5)]));
    fs::copy(first.path("installed/lime.db"), first.path("data/lime.db")).unwrap();
    let live = first.path("data/lime.db");
    sql(&live, "UPDATE cj SET score=6 WHERE word='冐'");
    sql(&live, "DELETE FROM metadata WHERE key='common_schema'");
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    second.merge(&package).0.unwrap();
    assert_eq!(rows(&open(&second.path("data/lime.db")), "SELECT context,userscore FROM ngram WHERE word='冐'"), ["@#cj/ab|6"]);
}

/// Each error leaves the live data as it was.
#[test]
fn a_failed_merge_changes_nothing() {
    let first = upgraded(&[("天氣", 40)]);
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    let computer = upgraded(&[("乙", 5)]);
    let before = computer.state();
    // An application reads the database.
    let live = computer.path("data/lime.db");
    let reader = open(&live);
    reader.execute(c"BEGIN", &[]).unwrap();
    reader.number(c"SELECT count(*) FROM ngram").unwrap();
    assert_eq!(code(computer.merge(&package).0), Code::DatabaseBusy);
    reader.execute(c"ROLLBACK", &[]).unwrap();
    drop(reader);
    assert_eq!(computer.state(), before);
    // The disk is full.
    PAGES.set(common::count(&open(&live), "PRAGMA page_count").unwrap());
    sql(&first.path("data/lime.db"), "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<5000) INSERT INTO ngram(context,word,userscore) SELECT '','詞'||n,1 FROM c");
    let large = first.path("large.limedb");
    first.backup(&large).0.unwrap();
    let result = computer.merge(&large).0;
    PAGES.set(0);
    assert_eq!(code(result), Code::DiskFull);
    assert_eq!(computer.state(), before);
    // The safety copy of a computer without a database has nothing to merge.
    let empty = Computer::new(&[]);
    fs::remove_file(empty.path("installed/lime.db")).unwrap();
    empty.write("Dayi.cin", b"my table");
    let content = Computer::new(&[("天氣", 1)]);
    content.write("Dayi.cin", b"other table");
    let source = content.path("source.limedb");
    content.backup(&source).0.unwrap();
    empty.restore(&source).0.unwrap();
    let safety = files::safety_backups(&empty.path("data/Backup")).pop().unwrap().1;
    assert_eq!(code(computer.merge(&safety).0), Code::NoDatabase);
    assert_eq!(computer.state(), before);
    computer.merge(&large).0.unwrap();
    assert_eq!((computer.uses("天氣"), computer.uses("詞5000"), computer.uses("乙")), (40, 1, 5));
}

/// The process stops at each step, and the user merges again.
#[test]
fn a_stop_at_each_step_of_a_merge() {
    let first = upgraded(&[("天氣", 40)]);
    let package = first.path("one.limedb");
    first.backup(&package).0.unwrap();
    for (stop, complete) in [("restore-prepared", false), ("safety-written", false), ("tables-merged", false), ("database-restored", true)] {
        let computer = upgraded(&[("乙", 5)]);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "dbserver::tests::child_process"])
            .envs([("LIME_MERGE_CHILD", "1"), ("LIME_RESTORE_CHILD", package.to_str().unwrap()), ("LIME_STOP_AT", stop)])
            .env("LIME_RESTORE_ROOT", &computer.root.0)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        assert!(!child.wait().unwrap().success(), "{stop}");
        assert_eq!((computer.uses("天氣"), computer.uses("乙")), (if complete { 40 } else { -1 }, 5), "{stop}");
        computer.merge(&package).0.unwrap();
        assert_eq!((computer.uses("天氣"), computer.uses("乙")), (40, 5), "{stop}");
        assert_eq!(names(&computer.path("data")), ["Backup", "lime.db"], "{stop}");
    }
}

/// The packages of the test versions of LIME 7 with a second file for the learning. Before, LIME 7 refused them. DIME reads them with the
/// same functions, so both programs get the same learning.
#[test]
fn lime_takes_a_package_with_a_second_learning_file() {
    let real = Folder::new();
    let written = real.join("written.limedb");
    fs::write(&written, include_bytes!("../../../txt/lime7_package.limedb")).unwrap();
    let mut packages = vec![(written, vec![("|你好", 5), ("|手機", 3), ("|新詞", 2), ("你|好", 5)])];
    let folders = [lime_package::Place::File, lime_package::Place::Both].map(|place| (Folder::new(), place));
    for (folder, place) in &folders {
        let file = lime_package::lime_seven(folder, *place, &lime_package::LEARNING_ROWS);
        packages.push((file, vec![("|新詞", 7), ("|天氣", 41), ("你|們", 6), ("@#cj/a|日", 4)]));
    }
    for (package, wanted) in packages {
        let device = Device::new("LIME 7", &["INSERT INTO ngram(context,word,userscore) VALUES('','自己',4)"]);
        device.merge(&package);
        let found = learned(&device.database());
        for (key, uses) in wanted.iter().chain(&[("|自己", 4)]) {
            assert!(found.get(*key) >= Some(uses), "{key} {found:?}");
        }
        let computer = upgraded(&[("自己", 4)]);
        computer.merge(&package).0.unwrap();
        let phrases = |path: &Path| rows(&open(path), "SELECT context,word,customorder,time FROM ngram JOIN phrase_time USING(word) WHERE customorder<0 ORDER BY 1,2");
        assert_eq!(phrases(&device.database()), phrases(&computer.path("data/lime.db")));
        assert!(!phrases(&device.database()).is_empty());
        let state = content(&device.database());
        device.merge(&package);
        assert_eq!(content(&device.database()), state);
    }
}

/// The present test versions of LIME 7 write their backups without a manifest. Android takes the database of `lime_package_write`. The iPhone
/// copies its live file with the supplied model and the state of its exchange, and an empty journal can be next to it. Each one gives the
/// same result as the package with a manifest.
#[test]
fn the_test_backups_of_lime_7_have_no_manifest() {
    for target in ["LIME 7", "DIME"] {
        let folder = Folder::new();
        let device = Device::new("LIME 7", &FIRST);
        let live = device.database();
        // A phrase that the user deleted after the conversion. The old score in the table must not bring it back.
        sql(&live, "INSERT INTO phonetic(code,word,score) VALUES('x9','刪掉',9)");
        let package = folder.join("package.limedb");
        device.package(&package);
        let reader = Reader::open(File::open(&package).unwrap()).unwrap();
        let mut android = Vec::new();
        reader.extract(reader.entries.iter().find(|entry| entry.name == "databases/lime.db").unwrap(), &mut android).unwrap();
        for text in [
            "INSERT INTO ngram(context,word,basescore) VALUES('','供應',-3.0),('@xup6','供',-2.0),('供','應',-1.0) ON CONFLICT DO NOTHING",
            "INSERT OR REPLACE INTO metadata VALUES('ngram_data','3'),('model','3')",
            "CREATE TABLE learn_changed(number INTEGER PRIMARY KEY, context TEXT, word TEXT)",
            "INSERT INTO learn_changed VALUES(1,'','天氣')",
            "INSERT OR REPLACE INTO lime_core(key,value) VALUES('learning_state','7')",
        ] {
            sql(&live, text);
        }
        let iphone = fs::read(&live).unwrap();
        let (one, two) = (folder.join("android.zip"), folder.join("iphone.zip"));
        build(&one, &[("databases/lime.db", &android), ("shared_prefs.bak", b"settings"), ("preferences/lime_prefs.json", b"{}")]);
        build(&two, &[("lime.db", &iphone), ("lime.db-journal", b""), ("shared_prefs.bak", b"settings"), ("preferences/lime_prefs.json", b"{}")]);
        let result = [&package, &one, &two].map(|package| {
            let target = Device::new(target, &SECOND);
            target.merge(package);
            let state = content(&target.database());
            target.merge(package);
            assert_eq!(content(&target.database()), state);
            assert_eq!(learned(&target.database()).get("|供應"), None);
            // Each conversion has a random identity.
            state.into_iter().map(|rows| rows.into_iter().filter(|row| !row.contains("lime_learning")).collect::<Vec<_>>()).collect::<Vec<_>>()
        });
        assert_eq!(result[0], result[1], "{target}");
        assert_eq!(result[0], result[2], "{target}");
        assert!(result[0].iter().flatten().any(|row| row.contains("'天氣'")));
    }
}

/// LIME 6 copied its files during a change. The journal repairs the copy before the merge.
#[test]
fn lime_repairs_a_backup_of_lime_6_from_an_interrupted_change() {
    let folder = Folder::new();
    let source = folder.join("source.db");
    lime(&source);
    let db = open(&source);
    for text in [
        "WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM c WHERE n<5000) INSERT INTO ez(code,word,score) SELECT 'c'||n,'詞'||n,1 FROM c",
        "PRAGMA cache_size=1", "BEGIN IMMEDIATE", "UPDATE ez SET score=77",
    ] {
        common::run(&db, text).unwrap();
    }
    let (mut data, journal) = (fs::read(&source).unwrap(), fs::read(files::append(&source, "-journal")).unwrap());
    drop(db);
    let file = folder.join("backup.zip");
    build(&file, &[("databases/lime.db", &data), ("databases/lime.db-journal", &journal)]);
    let device = Device::new("LIME 7", &["INSERT INTO ngram(context,word,userscore) VALUES('','自己',4)"]);
    device.merge(&file);
    let found = learned(&device.database());
    assert_eq!([found.get("|你好"), found.get("|自己"), found.get("@#ez/c1|詞1")], [Some(&5), Some(&4), Some(&1)]);
    assert!(!found.values().any(|uses| *uses == 77));
    // A damaged package changes nothing.
    let end = data.len() - 4096;
    data[4096..end].fill(0x55);
    build(&file, &[("databases/lime.db", &data), ("databases/lime.db-journal", &journal)]);
    let state = content(&device.database());
    assert_eq!(merge_into_lime(&device.database(), &file).code, Code::Damaged as i32);
    assert_eq!(content(&device.database()), state);
}
