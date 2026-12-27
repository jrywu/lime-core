//! The common file of several devices: the supplied input tables, and the package that DIME writes for the other products.
use super::common_database::{new_release, sql, upgraded};
use super::merge_backups::{Device, content, learned};
use super::*;
use crate::common::tests::rows;

const EMPTY: &str = "INSERT INTO ngram(context,word,userscore) VALUES('','自己',4)";

/// Fill a supplied table as a program does it. The rows of the user are not in it.
fn supply(path: &Path, table: &str, version: &str, values: &str) {
    sql(path, &format!("DELETE FROM [{table}]"));
    let columns = if common::PLACED.contains(&table) { "code,position,word" } else { "code,word,basescore" };
    sql(path, &format!("INSERT INTO [{table}]({columns}) VALUES {values}"));
    let amount = values.matches('(').count();
    sql(path, &format!("DELETE FROM im WHERE code='{table}'"));
    sql(path, &format!("INSERT INTO im(code,title,desc) VALUES('{table}','version','lime-core-{version}'),('{table}','amount','{amount}'),('{table}','name','名稱'),
        ('{table}','selkey','1234567890'),('{table}','endkey','3467'),('{table}','imkeys','ab'),('{table}','imkeynames','甲|乙')"));
}

const PHONETIC: &str = "('a','甲',50),('a','乙',40),('a','丙',NULL),('b','丁',7)";
const ARRAY: &str = "('q','子',9),('w','丑',8)";

/// DIME with all supplied tables of 行列 and 注音, a settings file, and a table file
fn computer(words: &[(&str, i32)]) -> Computer {
    let computer = upgraded(words);
    let live = computer.path("data/lime.db");
    supply(&live, "phonetic", "phonetic-1", PHONETIC);
    supply(&live, "array", "array-1", ARRAY);
    supply(&live, "array40", "array-40", "('z','寅',1)");
    supply(&live, "array_shortcode", "array-s", "('q',1,'簡'),('q',2,'碼')");
    supply(&live, "array_special", "array-p", "('w',1,'特')");
    supply(&live, "array_ext_b", "array-b", "('w',1,'擴')");
    supply(&live, "phonetic_symbol", "phonetic-symbol-1", "('<',1,'，')");
    sql(&live, "UPDATE im SET desc='dime-dayi-1' WHERE code='dayi' AND title='version'");
    sql(&live, "INSERT INTO im(code,title,desc) VALUES('dayi','version','dime-dayi-1')");
    computer.write("DayiConfig.ini", b"settings");
    computer.write("Dayi.cin", b"table");
    computer
}

/// Unpack the database of a package.
fn database_of(package: &Path, folder: &Folder) -> (PathBuf, Manifest) {
    let reader = Reader::open(File::open(package).unwrap()).unwrap();
    let manifest = Manifest::read(&reader).unwrap();
    let path = folder.join(&format!("{}.db", fs::read_dir(&folder.0).unwrap().count()));
    let entry = reader.entries.iter().find(|entry| entry.name == manifest.database).unwrap();
    reader.extract(entry, &mut File::create_new(&path).unwrap()).unwrap();
    (path, manifest)
}

/// The usual backup of DIME keeps its content. The common file has no supplied row of the model, and it has the tables that a phone can lack.
#[test]
fn the_common_file_has_the_supplied_tables_and_no_model() {
    let (user, folder) = (computer(&[("天氣", 40)]), Folder::new());
    let [usual, common, settings] = ["usual", "common", "settings"].map(|name| folder.join(&format!("{name}.limedb")));
    user.backup(&usual).0.unwrap();
    user.share(&common);
    backup(&user.profile(), &settings, Options { shared: true, without_settings: false }, &mut |_, _, _, _| ()).unwrap();
    // The host can also give a list without the settings.
    let listed = folder.join("listed.limedb");
    let mut profile = user.profile();
    profile.items.retain(|item| item.part != Part::Settings);
    backup(&profile, &listed, Options::default(), &mut |_, _, _, _| ()).unwrap();
    let state = |package: &Path| {
        let (path, manifest) = database_of(package, &folder);
        let db = open(&path);
        let tables = ["phonetic", "array", "array_shortcode", "array_special", "array40", "array_ext_b", "phonetic_symbol", "cj", "dayi"].map(|table| {
            if common::exists(&db, "main", table).unwrap() { common::count(&db, &format!("SELECT count(*) FROM [{table}]")).unwrap() } else { 0 }
        });
        let model = common::count(&db, "SELECT count(*) FROM ngram WHERE basescore IS NOT NULL").unwrap() > 0;
        let words = rows(&db, "SELECT word,userscore FROM ngram WHERE userscore>0");
        let roles: Vec<_> = manifest.files.iter().map(|file| file.role.clone()).collect();
        assert_eq!(manifest.model, model);
        assert_eq!(words, ["天氣|40"]);
        (tables, model, roles.join(" "))
    };
    assert_eq!(state(&usual), ([0, 0, 0, 0, 0, 0, 0, 3, 2], true, "database dayi-main dayi-settings".into()));
    assert_eq!(state(&common), ([4, 2, 2, 1, 0, 0, 0, 3, 2], false, "database dayi-main".into()));
    assert_eq!(state(&settings), ([4, 2, 2, 1, 0, 0, 0, 3, 2], false, "database dayi-main dayi-settings".into()));
    assert_eq!(state(&listed), ([0, 0, 0, 0, 0, 0, 0, 3, 2], true, "database dayi-main".into()));
    let info = "SELECT title,desc FROM im WHERE code='phonetic' ORDER BY title";
    assert_eq!(rows(&open(&database_of(&common, &folder).0), info), rows(&open(&user.path("data/lime.db")), info));
    // DIME can restore it. The rows of the model come from the installation.
    let other = new_release(&[("乙", 5)]);
    other.restore(&common).0.unwrap();
    assert_eq!((other.uses("天氣"), other.uses("乙")), (40, -1));
    let live = open(&other.path("data/lime.db"));
    assert_eq!(rows(&live, "SELECT word,basescore FROM ngram WHERE context='@seed'"), ["詞|-1.0"]);
}

/// The input methods 注音 and 行列 of DIME are usable on a device without them, and the Windows table 大易 never comes to LIME.
#[test]
fn lime_gets_the_supplied_tables_of_dime() {
    let (user, folder) = (computer(&[("天氣", 40)]), Folder::new());
    let [usual, common] = ["usual", "common"].map(|name| folder.join(&format!("{name}.limedb")));
    user.backup(&usual).0.unwrap();
    user.share(&common);
    let phone = Device::new("LIME 7", &[EMPTY]);
    let path = phone.database();
    for table in ["phonetic", "array", "dayi", "cj"] {
        sql(&path, &format!("DELETE FROM [{table}]"));
        sql(&path, &format!("DELETE FROM im WHERE code='{table}'"));
    }
    sql(&path, "INSERT INTO keyboard(code,name,desc) VALUES('phonetic','注音','注音輸入法鍵盤'),('array','行列','行列輸入法鍵盤')");
    // A usual backup has no 行列 and no 注音. This is not a removal, and nothing comes.
    phone.merge(&usual);
    let filled = || ["phonetic", "array", "dayi", "array_shortcode", "array_special", "array40", "array_ext_b"].map(|table| {
        let db = open(&path);
        if common::exists(&db, "main", table).unwrap() { common::count(&db, &format!("SELECT count(*) FROM [{table}]")).unwrap() } else { 0 }
    });
    assert_eq!(filled(), [0; 7]);
    phone.merge(&common);
    assert_eq!(filled(), [4, 2, 0, 2, 1, 0, 0]);
    let db = open(&path);
    assert_eq!(rows(&db, "SELECT word FROM phonetic WHERE code='a' ORDER BY coalesce(basescore,0) DESC,_id"), ["甲", "乙", "丙"]);
    for table in ["phonetic", "array"] {
        let titles = rows(&db, &format!("SELECT title||coalesce(':'||keyboard,'') FROM im WHERE code='{table}' ORDER BY 1"));
        assert_eq!(titles, ["amount", "endkey", "imkeynames", "imkeys", &format!("keyboard:{table}"), "name", "selkey", "version"]);
    }
    // LIME shows each code of `im` as an input method.
    assert_eq!(rows(&db, "SELECT DISTINCT code FROM im WHERE code LIKE 'array%' OR code='dayi'"), ["array"]);
    drop(db);
    let state = content(&path);
    phone.merge(&common);
    assert_eq!(content(&path), state);
    // The user removed a row, and the table is the same. The row comes back to its place.
    sql(&path, "DELETE FROM phonetic WHERE word='乙'");
    phone.merge(&common);
    assert_eq!(rows(&open(&path), "SELECT word FROM phonetic WHERE code='a' ORDER BY coalesce(basescore,0) DESC,_id"), ["甲", "乙", "丙"]);
}

/// A present 行列 without the small tables keeps its lists.
#[test]
fn the_small_tables_come_only_with_a_new_array_table() {
    let (user, folder) = (computer(&[("天氣", 1)]), Folder::new());
    let common = folder.join("common.limedb");
    user.share(&common);
    let phone = Device::new("LIME 7", &[EMPTY]);
    supply(&phone.database(), "array", "array-2", "('q','子',9)");
    phone.merge(&common);
    let count = |table: &str| common::count(&open(&phone.database()), &format!("SELECT count(*) FROM {table}"));
    assert_eq!((count("array"), count("array_shortcode")), (Ok(1), Ok(0)));
}

/// The rows that the user added or scored in a supplied table reach each device, also through DIME and also with another version of the
/// table. A new row goes behind the present rows, and no present row moves.
#[test]
fn the_rows_of_the_user_in_a_supplied_table_reach_each_device() {
    let folder = Folder::new();
    let first = Device::new("LIME 7", &[EMPTY]);
    supply(&first.database(), "phonetic", "phonetic-1", PHONETIC);
    // A new row with a score and one without, a score of a supplied row, and a supplied row that the other version does not have
    sql(&first.database(), "INSERT INTO phonetic(code,word,score,basescore) VALUES('a','我',3,900),('a','你',0,NULL)");
    sql(&first.database(), "UPDATE phonetic SET score=6 WHERE word='丁'");
    let package = folder.join("first.limedb");
    first.package(&package);
    let list = "SELECT word FROM phonetic WHERE code='a' ORDER BY coalesce(basescore,0) DESC,_id";
    let other = "('a','乙',90),('a','甲',10),('b','丁',7)";
    let user = computer(&[("天氣", 40)]);
    // DIME keeps the table of LIME for its rows, and its own table stays.
    user.merge(&package).0.unwrap();
    let live = user.path("data/lime.db");
    assert_eq!(rows(&open(&live), list), ["甲", "乙", "丙"]);
    assert_eq!(rows(&open(&live), "SELECT count(*) FROM lime_phonetic"), ["6"]);
    let shared = folder.join("shared.limedb");
    user.share(&shared);
    for package in [&package, &shared] {
        let same = Device::new("LIME 7", &[EMPTY]);
        supply(&same.database(), "phonetic", "phonetic-1", PHONETIC);
        let newer = Device::new("LIME 7", &[EMPTY]);
        supply(&newer.database(), "phonetic", "phonetic-2", other);
        let none = Device::new("LIME 7", &[EMPTY]);
        sql(&none.database(), "DELETE FROM phonetic");
        sql(&none.database(), "DELETE FROM im");
        for (device, wanted) in [(same, &["我", "甲", "乙", "丙", "你"][..]), (newer, &["乙", "甲", "我", "你"]), (none, &["我", "甲", "乙", "丙", "你"])] {
            for _ in 0..2 {
                device.merge(package);
                assert_eq!(rows(&open(&device.database()), list), wanted, "{package:?}");
                assert_eq!(rows(&open(&device.database()), "SELECT score FROM phonetic WHERE word='丁'"), ["6"]);
                assert_eq!(learned(&device.database()).get("@#phonetic/b|丁"), Some(&6));
            }
        }
    }
    // Without a row of the user, DIME needs no second table.
    let plain = Device::new("LIME 7", &[EMPTY]);
    supply(&plain.database(), "phonetic", "phonetic-1", PHONETIC);
    let package = folder.join("plain.limedb");
    plain.package(&package);
    let user = computer(&[("天氣", 40)]);
    user.merge(&package).0.unwrap();
    assert_eq!(rows(&open(&user.path("data/lime.db")), "SELECT count(*) FROM sqlite_master WHERE name='lime_phonetic'"), ["0"]);
}

/// The backup of LIME has the supplied tables with their `im` rows, so 行列 of one phone reaches another one.
#[test]
fn a_supplied_table_of_one_phone_reaches_another_one() {
    let folder = Folder::new();
    let first = Device::new("LIME 7", &[EMPTY]);
    supply(&first.database(), "phonetic", "phonetic-1", PHONETIC);
    supply(&first.database(), "array", "array-1", ARRAY);
    sql(&first.database(), "INSERT INTO im(code,title,desc,keyboard) VALUES('array','keyboard','我的鍵盤','arraynum')");
    let package = folder.join("first.limedb");
    first.package(&package);
    let second = Device::new("LIME 7", &[EMPTY]);
    sql(&second.database(), "DELETE FROM phonetic");
    sql(&second.database(), "DELETE FROM im");
    second.merge(&package);
    for query in ["SELECT code,word,basescore FROM phonetic ORDER BY _id", "SELECT code,word,basescore FROM array ORDER BY _id",
        "SELECT code,title,desc,keyboard FROM im WHERE code IN ('array','phonetic') ORDER BY 1,2"] {
        assert_eq!(rows(&open(&first.database()), query), rows(&open(&second.database()), query));
    }
}
