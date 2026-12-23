//! Backup and restore of the common database inside DIME.
use super::*;
use crate::common::tests::{make_common, rows};

pub fn sql(path: &Path, text: &str) {
    common::run(&open(path), text).unwrap();
}

/// A computer with a new installation. The live database is still a model only.
pub fn new_release(words: &[(&str, i32)]) -> Computer {
    let computer = Computer::new(words);
    make_common(computer.path("installed/lime.db").to_str().unwrap());
    computer
}

pub fn upgraded(words: &[(&str, i32)]) -> Computer {
    let computer = new_release(words);
    let [live, seed] = ["data/lime.db", "installed/lime.db"].map(|p| computer.path(p));
    assert_eq!(common::upgrade(live.to_str().unwrap(), seed.to_str().unwrap()), Ok(true));
    computer
}

fn read(file: &Path) -> (Manifest, String) {
    let reader = Reader::open(File::open(file).unwrap()).unwrap();
    let mut text = Vec::new();
    let entry = reader.entries.iter().find(|e| e.name == package::MANIFEST).unwrap();
    reader.extract(entry, &mut text).unwrap();
    (Manifest::read(&reader).unwrap(), String::from_utf8(text).unwrap())
}

#[test]
fn a_package_of_the_common_database() {
    let first = upgraded(&[("天氣", 40)]);
    sql(&first.path("data/lime.db"), "UPDATE cj SET score=6 WHERE word='冐'");
    // The upgraded profile has the number of the seed.
    assert_eq!(common::ngram_data(&open(&first.path("data/lime.db"))), Ok(2));
    sql(&first.path("data/lime.db"), "UPDATE metadata SET value='7' WHERE key='ngram_data'");
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    let (manifest, text) = read(&file);
    assert_eq!((manifest.schema.as_str(), manifest.schema_version, manifest.ngram_schema), ("common", 105, 3));
    assert_eq!(manifest.ngram_data, 7);
    assert_eq!(manifest.database, "databases/dime.sqlite");
    let names: Vec<_> = manifest.tables.iter().map(|t| (t.name.as_str(), t.rows, t.version.as_str())).collect();
    assert_eq!(names, [("cj", 3, "cj-1"), ("dayi", 2, ""), ("related", 2, "")]);
    assert!(text.contains("\"format\": 2") && text.contains("\"model\": \"included\""), "{text}");

    let second = upgraded(&[("天氣", 2), ("乙", 5)]);
    second.restore(&file).0.unwrap();
    assert_eq!((second.uses("天氣"), second.uses("乙")), (40, -1));
    let live = open(&second.path("data/lime.db"));
    assert_eq!(rows(&live, "SELECT score FROM cj WHERE word='冐'"), ["6"]);
    assert!(common::is_common(&live).unwrap());
    assert_eq!(common::ngram_data(&live), Ok(7));
    // The safety backup has the same format.
    let safety = second.path("data/Backup").join(&names_of(&second)[0]);
    second.restore(&safety).0.unwrap();
    assert_eq!((second.uses("天氣"), second.uses("乙")), (2, 5));
}

fn names_of(computer: &Computer) -> Vec<String> {
    names(&computer.path("data/Backup"))
}

#[test]
fn a_package_of_a_trial_version_gets_the_upgrade() {
    for version in 1..=3 {
        // The file has format 1 and the former name of the database.
        let old = Folder::new();
        database(&old.join("old.db"), version, &[("天氣", 40)]);
        let data = fs::read(old.join("old.db")).unwrap();
        let mut content = manifest(&data, &[]);
        content.schema_version = version;
        content.database = "databases/dime.db".into();
        content.files[0].path = content.database.clone();
        let mut value: serde_json::Value = serde_json::from_slice(&content.write()).unwrap();
        for name in ["model", "converter", "tables"] {
            value.as_object_mut().unwrap().remove(name);
        }
        value["format"] = 1.into();
        value["database"].as_object_mut().unwrap().remove("ngram_schema");
        let file = old.join("old.limedb");
        build(&file, &[("databases/dime.db", &data), (package::MANIFEST, value.to_string().as_bytes())]);

        let computer = upgraded(&[("天氣", 1)]);
        computer.restore(&file).0.unwrap();
        assert_eq!(computer.uses("天氣"), 40);
        let live = open(&computer.path("data/lime.db"));
        assert!(common::is_common(&live).unwrap());
        assert_eq!(rows(&live, "SELECT word FROM cj ORDER BY _id"), ["日", "明", "冐"]);
        assert_eq!(rows(&live, "SELECT word FROM dayi ORDER BY _id"), ["日", "月"]);

        // A supplied database without a needed table stops the restore before a change.
        let broken = upgraded(&[("天氣", 1)]);
        sql(&broken.path("installed/lime.db"), "DROP TABLE cj");
        let before = broken.state();
        assert_eq!(code(broken.restore(&file).0), Code::Upgrade);
        assert_eq!(broken.state(), before);
    }
}

#[test]
fn an_unknown_common_database_is_refused() {
    let computer = upgraded(&[("天氣", 1)]);
    let before = computer.state();
    let file = computer.path("bad.limedb");
    for (change, version, wanted) in [
        ("DELETE FROM metadata WHERE key='ngram_schema'", 105, Code::OtherSchema),
        ("UPDATE metadata SET value='4' WHERE key='ngram_schema'", 105, Code::Newer),
        ("PRAGMA user_version=106", 105, Code::Newer),
        ("PRAGMA user_version=104", 104, Code::Newer),
        ("CREATE VIRTUAL TABLE other USING fts4(a)", 105, Code::OtherSchema),
        ("CREATE TRIGGER t AFTER INSERT ON cj BEGIN DELETE FROM cj; END", 105, Code::OtherSchema),
        ("CREATE VIEW v AS SELECT 1", 105, Code::OtherSchema),
        ("DROP TABLE metadata", 105, Code::OtherSchema),
    ] {
        let source = computer.path("bad.db");
        let _ = fs::remove_file(&source);
        database(&source, 3, &[]);
        make_common(source.to_str().unwrap());
        sql(&source, change);
        let data = fs::read(&source).unwrap();
        let mut content = manifest(&data, &[]);
        content.schema = SCHEMA.into();
        content.schema_version = version;
        build(&file, &[(DATABASE, &data), (package::MANIFEST, &content.write())]);
        assert_eq!(code(computer.restore(&file).0), wanted, "{change}");
        assert_eq!(computer.state(), before, "{change}");
    }
}

#[test]
fn an_entry_without_compression() {
    let folder = Folder::new();
    let file = OpenOptions::new().read(true).write(true).create_new(true).open(folder.join("a.zip")).unwrap();
    let data = vec![0; 40_000];
    let mut writer = Writer::new(file);
    writer.add("databases/learning.sqlite", &mut &data[..], false).unwrap();
    writer.add("packed", &mut &data[..], true).unwrap();
    writer.finish().unwrap();
    assert!(fs::metadata(folder.join("a.zip")).unwrap().len() > 40_000);
    let reader = Reader::open(File::open(folder.join("a.zip")).unwrap()).unwrap();
    for entry in &reader.entries {
        let mut found = Vec::new();
        reader.extract(entry, &mut found).unwrap();
        assert_eq!(found, data);
    }
}

/// An upgrade stopped in a table. The package has no such part, and a restore or a merge completes the tables.
#[test]
fn a_part_of_a_table_never_counts_as_a_table() {
    let stopped = |words: &[(&str, i32)]| {
        let computer = new_release(words);
        let [live, seed] = ["data/lime.db", "installed/lime.db"].map(|p| computer.path(p).to_str().unwrap().to_string());
        common::tests::parts::stop_in_a_table(&live, &seed);
        computer
    };
    let complete = |computer: &Computer| {
        let live = open(&computer.path("data/lime.db"));
        assert!(common::is_common(&live).unwrap());
        assert_eq!(rows(&live, "SELECT word FROM cj WHERE code IN ('a','ab') ORDER BY _id"), ["日", "明", "冐"]);
        assert_eq!(rows(&live, "SELECT count(*) FROM related"), ["2"]);
    };
    let first = stopped(&[("天氣", 40)]);
    let file = first.path("one.limedb");
    first.backup(&file).0.unwrap();
    let (manifest, _) = read(&file);
    assert_eq!((manifest.schema_version, manifest.tables.len()), (3, 0));
    let copy = first.path("copy.db");
    let reader = Reader::open(File::open(&file).unwrap()).unwrap();
    let entry = reader.entries.iter().find(|e| e.name == manifest.database).unwrap();
    reader.extract(entry, &mut File::create(&copy).unwrap()).unwrap();
    // The table `dayi` is from the user. The upgrade adds no part of the other tables to the package.
    assert_eq!(rows(&open(&copy), "SELECT name FROM sqlite_master WHERE type='table' ORDER BY 1"), ["dayi", "metadata", "ngram", "sqlite_sequence"]);
    assert_eq!(rows(&open(&copy), "SELECT key FROM metadata WHERE key LIKE 'unfin%'"), [""; 0]);

    // The package of the stopped computer goes to a second stopped computer.
    let second = stopped(&[("乙", 5)]);
    second.restore(&file).0.unwrap();
    assert_eq!((second.uses("天氣"), second.uses("乙")), (40, -1));
    complete(&second);

    // The first computer still has its part. The next start completes it.
    let [live, seed] = ["data/lime.db", "installed/lime.db"].map(|p| first.path(p));
    assert_eq!(common::upgrade(live.to_str().unwrap(), seed.to_str().unwrap()), Ok(true));
    assert_eq!(first.uses("天氣"), 40);
    complete(&first);
}
