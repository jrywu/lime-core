//! 自建 of DIME can use each input table of `lime.db`. These tests go through each table: the list, the searches, the learning, the
//! backup, the restore, and the merge.
use super::common_database::sql;
use super::merge_backups::{Device, merge_into_lime};
use super::*;
use crate::common::tests::rows;
use crate::reader::{self, Order, Search, Source, State};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The rows of a table. 二 has the first place of its code although 一 is older.
const ROWS: &str = "('ab','一',0,1),('ab','二',0,9),('abc','三',0,5),('b','四',0,5),('abcdef','五六',0,2)";

/// The lists of one table: one code, the longer codes, two patterns, and the codes of a word
fn lists(model: &mut Model, table: &str) -> Vec<String> {
    let source = [Source::new(table, Order::Table, false).unwrap()];
    [(Search::Exact, "ab"), (Search::Beginning, "a"), (Search::Codes, "a*"), (Search::Pattern, "a?"), (Search::Word, "三")].map(|(search, text)| {
        let mut found = Vec::new();
        let state = reader::rows(&mut model.db, &source, search, &[&wide(text)], |row| {
            found.push(format!("{}{}", String::from_utf16_lossy(row.code), String::from_utf16_lossy(row.word)));
            true
        });
        assert_eq!(state, Ok(State::Complete), "{table}");
        found.join(" ")
    }).to_vec()
}

const LISTS: [&str; 5] = ["ab二 ab一", "ab二 abc三 abcdef五六 ab一", "ab二 ab一 abc三 abcdef五六", "ab二 ab一", "abc三"];

fn open_model(path: &Path) -> Model {
    Model::open(path.to_str().unwrap(), "", false, false).unwrap()
}

/// Check the list and the searches of each table, and return the tables with their methods.
fn check(path: &Path, tables: &[&str]) -> Vec<(&'static str, &'static str)> {
    let mut model = open_model(path);
    let found = reader::tables(&mut model.db).unwrap();
    let mut names = Vec::new();
    for table in tables {
        let one = found.iter().find(|one| one.table == *table).unwrap_or_else(|| panic!("{table} is not in the list"));
        assert_eq!((one.rows, one.longest, one.ready), (5, 6, true), "{table}");
        assert_eq!(one.values[0], Some(wide(&format!("名稱 {}", one.method))), "{table}");
        assert_eq!(lists(&mut model, table), LISTS, "{table}");
        names.push((one.table, one.method));
    }
    names
}

fn picks(path: &Path) -> Vec<String> {
    rows(&open(path), "SELECT context,word,userscore FROM ngram WHERE context GLOB '@#*/ab' ORDER BY 1")
}

/// A user of LIME has rows in each table. The backup goes to DIME, to a second DIME, and back to LIME.
#[test]
fn each_input_table_works_in_dime_and_goes_to_each_device() {
    let phone = Device::new("LIME 7", &["SELECT 1"]);
    for table in common::TABLES {
        for text in [
            format!("DELETE FROM [{table}]"),
            format!("INSERT INTO [{table}](code,word,score,basescore) VALUES{ROWS}"),
            format!("DELETE FROM im WHERE code='{table}'"),
            format!("INSERT INTO im(code,title,desc) VALUES('{table}','name','名稱 {table}'),('{table}','version','mine.cin')"),
        ] {
            sql(&phone.database(), &text);
        }
    }
    check(&phone.database(), &common::TABLES);
    let folder = Folder::new();
    let package = |device: &Device, name: &str| {
        let path = folder.join(name);
        device.package(&path);
        path
    };
    let from_phone = package(&phone, "phone.limedb");

    // DIME has its own tables of some methods, and it keeps the ones of the phone beside them.
    let dime = Device::new("DIME", &["SELECT 1"]);
    dime.merge(&from_phone);
    let tables = common::TABLES.map(|table| common::KEPT.iter().find(|kept| kept.0 == table).map_or(table, |kept| kept.1));
    let methods = check(&dime.database(), &tables);
    assert_eq!(methods, std::array::from_fn::<_, 24, _>(|i| (tables[i], common::TABLES[i])));

    // A selection counts for the method, and it moves no row.
    let mut model = open_model(&dime.database());
    for (_, method) in &methods {
        let context = wide(&format!("^#{method}/ab"));
        // The table does not have 七, so nothing counts.
        model.learn(&[(&context, &wide("一")), (&context, &wide("一")), (&context, &wide("七"))], 0, common::ANY_GENERATION).unwrap();
    }
    drop(model);
    check(&dime.database(), &tables);
    let mut wanted: Vec<_> = common::TABLES.iter().map(|method| format!("@#{method}/ab|一|2")).collect();
    wanted.sort();
    assert_eq!(picks(&dime.database()), wanted);

    // The merge and the restore on a second computer, and the merge on the phone
    let from_dime = package(&dime, "dime.limedb");
    let second = Device::new("DIME", &["SELECT 1"]);
    second.merge(&from_dime);
    check(&second.database(), &tables);
    assert_eq!(picks(&second.database()), wanted);
    let Device::Dime(third) = Device::new("DIME", &["SELECT 1"]) else { unreachable!() };
    third.restore(&from_dime).0.unwrap();
    check(&third.path("data/lime.db"), &tables);
    assert_eq!(picks(&third.path("data/lime.db")), wanted);
    let other = Device::new("LIME 7", &["SELECT 1"]);
    for table in common::TABLES {
        sql(&other.database(), &format!("DELETE FROM [{table}]"));
        sql(&other.database(), &format!("DELETE FROM im WHERE code='{table}'"));
    }
    assert_eq!(merge_into_lime(&other.database(), &from_dime).code, 0);
    check(&other.database(), &common::TABLES);
    assert_eq!(picks(&other.database()), wanted);
}
