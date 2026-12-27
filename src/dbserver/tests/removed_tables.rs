//! An input method that the user removed on one device goes away on each device, and a later installation wins over an older removal.
use super::common_database::{sql, upgraded};
use super::lime_package::lime;
use super::merge_backups::{Device, content, learned, view};
use super::*;
use crate::common::PRETENDED_TIME;
use crate::common::tests::rows;
use crate::lime_files::{Utf8, lime_table_decide};
use crate::table_decision::{PRETENDED, Side};

/// The input methods with an own place in DIME and in LIME on a Mac
pub const OWN: [&str; 5] = ["dayi", "array", "array40", "phonetic", "cj"];
const EMPTY: &str = "INSERT INTO ngram(context,word,userscore) VALUES('','自己',4)";
const EZ: &str = "INSERT INTO ez(code,word,score,basescore) VALUES('ab','字',0,9),('ab','子',0,5),('ac','詞',0,1)";

pub fn decide(device: &Device, table: &str, removed: bool, time: i32) {
    PRETENDED_TIME.set(Some(time));
    let result = unsafe { lime_table_decide(view(&device.database()), Utf8::view(table), removed.into()) };
    PRETENDED_TIME.set(None);
    assert_eq!((result.code, result.sqlite), (0, 0));
}

/// The user imports 輕鬆. The host writes the decision before the rows.
pub fn install(device: &Device, time: i32) {
    decide(device, "ez", false, time);
    sql(&device.database(), "DELETE FROM ez");
    sql(&device.database(), EZ);
    sql(&device.database(), "INSERT INTO im(code,title,desc) VALUES('ez','name','輕鬆'),('ez','version','ez-1')");
}

/// The user removes an input method. The host writes the decision after the rows went away.
pub fn remove(device: &Device, table: &str, time: i32) {
    sql(&device.database(), &format!("DELETE FROM [{table}]"));
    sql(&device.database(), &format!("DELETE FROM im WHERE code='{table}'"));
    decide(device, table, true, time);
}

pub fn phone() -> Device {
    Device::new("LIME 7", &[EMPTY])
}

pub fn computer() -> Device {
    Device::Dime(upgraded(&[("天氣", 40)]))
}

pub fn count(device: &Device, table: &str) -> i32 {
    let db = open(&device.database());
    if common::exists(&db, "main", table).unwrap() { common::count(&db, &format!("SELECT count(*) FROM [{table}]")).unwrap() } else { 0 }
}

pub fn decisions(device: &Device) -> Vec<String> {
    rows(&open(&device.database()), "SELECT name,removed,time FROM table_decision ORDER BY name")
}

/// The words of 輕鬆 in the order of the list
fn ez(device: &Device) -> Vec<String> {
    rows(&open(&device.database()), "SELECT word FROM ez ORDER BY _id")
}

pub fn same(state: &[Vec<String>], device: &Device) {
    let now = content(&device.database());
    let differs: Vec<_> = state.iter().zip(&now).filter(|(one, two)| one != two).collect();
    assert!(differs.is_empty() && state.len() == now.len(), "{differs:?}");
}

/// The common file
struct Bridge(Folder, u32);

impl Bridge {
    fn new() -> Self {
        Self(Folder::new(), 0)
    }

    fn file(&self) -> PathBuf {
        self.0.join(&format!("{}.limedb", self.1))
    }

    /// One run of the sync: take the file, and write it again.
    fn sync(&mut self, device: &Device) {
        if self.1 > 0 {
            device.merge(&self.file());
        }
        self.1 += 1;
        match device {
            Device::Dime(computer) => computer.share(&self.file()),
            other => other.package(&self.file()),
        }
    }
}

#[test]
fn a_removal_goes_to_each_device() {
    for second in [phone as fn() -> Device, computer] {
        let (a, b, mut bridge) = (phone(), second(), Bridge::new());
        install(&a, 10);
        sql(&a.database(), "INSERT INTO ngram(context,word,userscore) VALUES('@#ez/ac','詞',2)");
        bridge.sync(&a);
        bridge.sync(&b);
        assert_eq!((ez(&b).len(), decisions(&b)), (3, vec!["ez|0|10".to_string()]));
        sql(&b.database(), "UPDATE ez SET score=3 WHERE word='子'");
        remove(&a, "ez", 20);
        (0..2).for_each(|_| [&a, &b, &a].into_iter().for_each(|device| bridge.sync(device)));
        for device in [&a, &b] {
            assert_eq!((count(device, "ez"), decisions(device)), (0, vec!["ez|1|20".to_string()]));
            assert_eq!(rows(&open(&device.database()), "SELECT * FROM im WHERE code='ez'"), [""; 0]);
            assert_eq!(rows(&open(&device.database()), "SELECT value FROM metadata WHERE key='removed_tables'"), ["ez"]);
            // The learning stays.
            assert_eq!(learned(&device.database()).get("@#ez/ac|詞"), Some(&2));
        }
        // LIME offers the learned rows at the next import.
        let mut kept = rows(&open(&b.database()), "SELECT word,score FROM ez_user");
        kept.sort();
        assert_eq!(kept, ["子|3", "詞|0"]);
        // Two merges of one package
        let states = [&a, &b].map(|device| content(&device.database()));
        for device in [&a, &b] {
            device.merge(&bridge.file());
            device.merge(&bridge.file());
        }
        states.iter().zip([&a, &b]).for_each(|(state, device)| same(state, device));
    }
}

/// The later decision wins. With equal times, the removal wins on each device, in each order.
#[test]
fn a_later_installation_wins_over_a_removal() {
    for (removed, installed, stays) in [(20, 30, true), (20, 15, false), (20, 20, false)] {
        for first in [0, 1] {
            let (devices, mut bridge) = ([phone(), phone()], Bridge::new());
            install(&devices[0], 5);
            bridge.sync(&devices[0]);
            bridge.sync(&devices[1]);
            remove(&devices[0], "ez", removed);
            install(&devices[1], installed);
            for turn in 0..4 {
                bridge.sync(&devices[(first + turn) % 2]);
            }
            let (rows, decision) = if stays { (3, format!("ez|0|{installed}")) } else { (0, format!("ez|1|{removed}")) };
            for device in &devices {
                assert_eq!((count(device, "ez"), decisions(device)), (rows, vec![decision.clone()]), "{removed} {installed} {first}");
                assert_eq!(rows == 0, self::rows(&open(&device.database()), "SELECT 1 FROM metadata WHERE key='removed_tables'") == ["1"]);
            }
        }
    }
}

/// The device was off, and it has only the old installation, or no decision at all. Then the user installs the input method again.
#[test]
fn a_device_that_was_off_for_a_long_time() {
    for known in [true, false] {
        let (a, old, mut bridge) = (phone(), phone(), Bridge::new());
        install(&a, 5);
        install(&old, 6);
        if !known {
            sql(&old.database(), "DROP TABLE table_decision");
        }
        remove(&a, "ez", 1_000);
        bridge.sync(&a);
        bridge.sync(&old);
        bridge.sync(&a);
        assert_eq!((count(&old, "ez"), count(&a, "ez")), (0, 0));
        // The clock of this device is behind. The next decision is later all the same.
        install(&old, 7);
        assert_eq!(decisions(&old), ["ez|0|1001"]);
        bridge.sync(&old);
        bridge.sync(&a);
        assert_eq!((count(&old, "ez"), count(&a, "ez")), (3, 3));
    }
}

/// An empty table, a missing table and a table that a package does not have are no removal.
#[test]
fn only_an_action_of_the_user_is_a_removal() {
    let a = phone();
    install(&a, 5);
    let state = content(&a.database());
    // LIME has 還原預設資料庫: the complete database is a new and empty one. The other device keeps its tables, and gives them back.
    let (reset, mut bridge) = (phone(), Bridge::new());
    bridge.sync(&a);
    bridge.sync(&reset);
    fs::remove_file(reset.database()).unwrap();
    lime(&reset.database());
    for table in ["phonetic", "cj", "dayi", "im", "related"] {
        sql(&reset.database(), &format!("DELETE FROM [{table}]"));
    }
    let empty = bridge.0.join("empty.limedb");
    reset.package(&empty);
    a.merge(&empty);
    same(&state, &a);
    bridge.sync(&reset);
    assert_eq!(ez(&reset), ["字", "子", "詞"]);
    assert_eq!((count(&reset, "phonetic"), count(&reset, "cj")), (count(&a, "phonetic"), count(&a, "cj")));
    assert_eq!(rows(&open(&reset.database()), "SELECT desc FROM im WHERE code='ez' AND title='name'"), ["輕鬆"]);
    // Without the table itself
    sql(&reset.database(), "DROP TABLE ez");
    reset.package(&bridge.0.join("dropped.limedb"));
    a.merge(&bridge.0.join("dropped.limedb"));
    assert_eq!(count(&a, "ez"), 3);
    // The usual backup of DIME has no 行列 and no 注音.
    let dime = upgraded(&[("天氣", 40)]);
    for table in ["array", "phonetic"] {
        sql(&dime.path("data/lime.db"), &format!("INSERT INTO [{table}](code,word) VALUES('a','甲')"));
        sql(&dime.path("data/lime.db"), &format!("INSERT INTO im(code,title,desc) VALUES('{table}','version','lime-core-{table}-1')"));
    }
    let usual = bridge.0.join("usual.limedb");
    dime.backup(&usual).0.unwrap();
    sql(&a.database(), "INSERT INTO array(code,word) VALUES('q','子')");
    let before = [count(&a, "array"), count(&a, "phonetic")];
    a.merge(&usual);
    assert_eq!([count(&a, "array"), count(&a, "phonetic")], before);
}

/// 大易, 行列, 注音 and 倉頡 have an own place in DIME, so they stay there. The decision goes through DIME to the next phone.
#[test]
fn a_removal_goes_through_dime() {
    let (a, b, dime, mut bridge) = (phone(), phone(), computer(), Bridge::new());
    let own = OWN;
    for table in ["array", "array40"] {
        let add = format!("INSERT INTO [{table}](code,word) VALUES('q','子')");
        [&a, &b, &dime].iter().for_each(|device| sql(&device.database(), &add));
    }
    sql(&dime.database(), "INSERT INTO phonetic(code,word) VALUES('a','甲')");
    install(&a, 5);
    for device in [&a, &b, &dime] {
        bridge.sync(device);
    }
    let tables = || rows(&open(&dime.database()), "SELECT 'cj',_id,code,word FROM cj UNION ALL SELECT 'dayi',_id,code,word FROM dayi UNION ALL
        SELECT 'array',_id,code,word FROM array UNION ALL SELECT 'array40',_id,code,word FROM array40 UNION ALL SELECT 'phonetic',_id,code,word FROM phonetic");
    let before = tables();
    own.into_iter().chain(["ez"]).for_each(|table| remove(&a, table, 50));
    bridge.sync(&a);
    let (result, lines) = {
        let Device::Dime(computer) = &dime else { unreachable!() };
        computer.merge(&bridge.file())
    };
    result.unwrap();
    assert!(lines.contains(&"Rows Done ez removed".to_string()) && lines.contains(&"Rows Done table_decision merged".to_string()), "{lines:?}");
    assert_eq!((tables(), count(&dime, "ez")), (before, 0));
    assert_eq!(rows(&open(&dime.database()), "SELECT value FROM metadata WHERE key='removed_tables'"), ["ez"]);
    // Only the file of DIME reaches the second phone.
    bridge.sync(&dime);
    bridge.sync(&b);
    assert_eq!(decisions(&b), own.into_iter().chain(["ez"]).collect::<std::collections::BTreeSet<_>>().into_iter().map(|table| format!("{table}|1|50")).collect::<Vec<_>>());
    for table in ["dayi", "array", "phonetic", "cj", "ez"] {
        assert_eq!(count(&b, table), 0, "{table}");
    }
    // The safety backup of DIME has the removed table.
    let Device::Dime(computer) = &dime else { unreachable!() };
    // The last one is from the second merge of the same package.
    let mut all = files::safety_backups(&computer.path("data/Backup"));
    let safety = all.remove(all.len() - 2).1;
    computer.restore(&safety).0.unwrap();
    assert_eq!(ez(&dime), ["字", "子", "詞"]);
}

/// The names in `removed_tables` have no time. They keep their meaning in this file, a package cannot use them, and a decision with a
/// time wins.
#[test]
fn a_removal_without_a_time() {
    let (a, b, mut bridge) = (phone(), phone(), Bridge::new());
    sql(&a.database(), EZ);
    sql(&b.database(), "INSERT INTO metadata VALUES('removed_tables','ez,array40')");
    bridge.sync(&a);
    bridge.sync(&b);
    assert_eq!((count(&b, "ez"), decisions(&b)), (0, vec![]));
    bridge.sync(&a);
    assert_eq!(count(&a, "ez"), 3);
    install(&a, 9);
    bridge.sync(&a);
    bridge.sync(&b);
    assert_eq!(count(&b, "ez"), 3);
    assert_eq!(rows(&open(&b.database()), "SELECT value FROM metadata WHERE key='removed_tables'"), ["array40"]);
}

/// A package is untrusted: wrong names, types and columns do nothing. A decision about a table of a later version stays for the next device.
#[test]
fn unusual_decisions() {
    let (a, b, folder) = (phone(), phone(), Folder::new());
    install(&b, 5);
    sql(&a.database(), "INSERT INTO table_decision VALUES('ez''; DROP TABLE ez;--',1,90),('ngram',1,90),('later9',1,90),('EZ',1,90),('',1,90),('cj',2,90),('dayi','x',90)");
    a.package(&folder.join("1.limedb"));
    let before = count(&b, "ngram");
    b.merge(&folder.join("1.limedb"));
    assert_eq!(decisions(&b), ["ez|0|5", "later9|1|90", "ngram|1|90"]);
    // The merge adds the places of the other phone, and no table goes away.
    assert!(count(&b, "ez") == 3 && count(&b, "ngram") >= before && count(&b, "cj") == 2);
    sql(&a.database(), "DROP TABLE table_decision");
    sql(&a.database(), "CREATE TABLE table_decision(name TEXT, gone INTEGER)");
    sql(&a.database(), "INSERT INTO table_decision VALUES('ez',1)");
    a.package(&folder.join("2.limedb"));
    b.merge(&folder.join("2.limedb"));
    assert_eq!(count(&b, "ez"), 3);
    for (table, removed) in [("related", 1), ("ez", 2), ("", 1), ("ngram", 1)] {
        assert_eq!(unsafe { lime_table_decide(view(&b.database()), Utf8::view(table), removed) }.code, 18, "{table}");
    }
}

/// A later conversion of LIME finds nothing new after a removal.
#[test]
fn the_learning_stays_after_a_removal() {
    let (a, b, mut bridge) = (phone(), phone(), Bridge::new());
    install(&a, 5);
    bridge.sync(&a);
    bridge.sync(&b);
    let before = learned(&b.database());
    remove(&a, "ez", 9);
    remove(&a, "phonetic", 9);
    bridge.sync(&a);
    bridge.sync(&b);
    assert_eq!(learned(&b.database()), before);
    let state = content(&b.database());
    let result = unsafe { crate::lime_files::lime_convert_files(view(&b.database()), None, None, std::ptr::null_mut()) };
    assert_eq!(result.code, 0);
    assert_eq!(content(&b.database()), state);
}

/// The input methods with an own place on a Mac: a removal on a phone reaches each phone. It does not touch DIME or LIME on a Mac, and it goes
/// through both. Each other input method goes away on the Mac too, and a removal on the Mac itself is final there.
#[test]
fn a_mac_keeps_its_own_tables() {
    let on_mac = |work: &mut dyn FnMut()| {
        PRETENDED.set(Side::Mac);
        work();
        PRETENDED.set(Side::Phone);
    };
    let (a, b, mac, mut bridge) = (phone(), phone(), phone(), Bridge::new());
    for device in [&a, &b, &mac] {
        install(device, 5);
        ["array", "array40"].iter().for_each(|table| sql(&device.database(), &format!("INSERT INTO [{table}](code,word) VALUES('q','子')")));
    }
    let own = || OWN.map(|table| rows(&open(&mac.database()), &format!("SELECT * FROM [{table}]")));
    let before = own();
    OWN.into_iter().chain(["ez"]).for_each(|table| remove(&a, table, 9));
    bridge.sync(&a);
    on_mac(&mut || bridge.sync(&mac));
    assert_eq!((own(), count(&mac, "ez")), (before, 0));
    // An upgrade of the supplied tables still fills the own ones.
    assert_eq!(rows(&open(&mac.database()), "SELECT value FROM metadata WHERE key='removed_tables'"), ["ez"]);
    bridge.sync(&b);
    let all = ["array", "array40", "cj", "dayi", "ez", "phonetic"];
    assert_eq!(decisions(&b), all.map(|table| format!("{table}|1|9")));
    // The Mac still has the rows, and they do not come back to the phones.
    bridge.sync(&a);
    for device in [&a, &b] {
        assert_eq!(["array", "cj", "dayi", "ez", "phonetic"].map(|table| count(device, table)), [0; 5]);
    }
    remove(&mac, "dayi", 20);
    let other = phone();
    decide(&other, "dayi", false, 30);
    bridge.sync(&other);
    on_mac(&mut || bridge.sync(&mac));
    assert_eq!((count(&mac, "dayi"), decisions(&mac)), (0, all.map(|table| if table == "dayi" { "dayi|0|30".into() } else { format!("{table}|1|9") }).to_vec()));
}
