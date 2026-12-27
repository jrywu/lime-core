//! The daily sync of a computer with DIME and a phone. `crate::bridge` has the other tests.
use super::common_database::{sql, upgraded};
use super::merge_backups::{Device, content, learned, view};
use super::removed_tables::{OWN, computer, count, decide, decisions, install, phone, remove, same};
use super::*;
use crate::bridge::{self, Step};
use crate::common::tests::rows;
use crate::lime_files::{Bridge, FileResult, Folder as Private, Utf8, lime_bridge_check, lime_bridge_merge, lime_data_changed};
use crate::table_decision::{PRETENDED, Side};

/// One run of the sync for each kind of device
fn sync(folder: &Folder, database: &Path, old: Option<&Path>, new: &str) -> bool {
    let (output, temp) = (folder.join(new), folder.join("temp"));
    let _ = fs::create_dir(&temp);
    if let Some(old) = old {
        let result = unsafe { lime_bridge_merge(view(database), view(old), view(&temp), None, None, std::ptr::null_mut()) };
        assert_eq!(result, FileResult { code: 0, sqlite: 0 });
    }
    let written = bridge::write(database, old, Step::Full, &output, &Private::new(&temp).unwrap()).unwrap();
    bridge::done(database, &written.last, "1").unwrap();
    written.changed
}

/// The common file of several devices
struct Daily(Folder, u32);

impl Daily {
    fn new() -> Self {
        Self(Folder::new(), 0)
    }

    fn file(&self) -> PathBuf {
        self.0.join(&self.1.to_string())
    }

    /// One run on a device of this kind. Return true if the device wrote the file.
    fn sync(&mut self, side: Side, device: &Device) -> bool {
        let old = (self.1 > 0).then(|| self.file());
        PRETENDED.set(side);
        let changed = sync(&self.0, &device.database(), old.as_deref(), &(self.1 + 1).to_string());
        PRETENDED.set(Side::Phone);
        self.1 += u32::from(changed);
        changed
    }
}

/// DIME and LIME on a Mac write the file between the two phones. An input method that the user removed on one phone goes away on the other one.
/// The own ones of DIME and of the Mac stay there.
#[test]
fn a_removal_goes_through_dime_and_a_mac() {
    let (a, b, mac, dime, mut daily) = (phone(), phone(), phone(), computer(), Daily::new());
    let all = [(Side::Phone, &a), (Side::Dime, &dime), (Side::Mac, &mac), (Side::Phone, &b)];
    for (_, device) in all {
        install(device, 5);
        ["array", "array40"].iter().for_each(|table| sql(&device.database(), &format!("INSERT INTO [{table}](code,word) VALUES('q','子')")));
    }
    sql(&b.database(), "UPDATE ez SET score=3 WHERE word='子'");
    for (side, device) in all.into_iter().chain(all) {
        daily.sync(side, device);
    }
    let own = |device: &Device| OWN.map(|table| rows(&open(&device.database()), &format!("SELECT * FROM [{table}]")));
    let list = |device: &Device| rows(&open(&device.database()), "SELECT value FROM metadata WHERE key='removed_tables'");
    let (before, words) = ([own(&dime), own(&mac)], learned(&b.database()));
    let step = |device: &Device| bridge::check(&device.database(), Some(&daily.file()), "1").unwrap().0;
    assert_eq!(all.map(|(_, device)| step(device)), [Step::Stop; 4]);
    OWN.into_iter().chain(["ez"]).for_each(|table| remove(&a, table, 50));
    // The removal alone starts the next run.
    assert_eq!(step(&a), Step::Write);
    assert!(daily.sync(Side::Phone, &a));
    for (i, (side, device)) in [(Side::Dime, &dime), (Side::Mac, &mac)].into_iter().enumerate() {
        sql(&device.database(), &format!("INSERT INTO ngram(context,word,userscore) VALUES('','電腦{i}',2)"));
        assert!(daily.sync(side, device));
        assert_eq!((own(device), count(device, "ez"), list(device)), (before[i].clone(), 0, vec!["ez".to_string()]));
    }
    assert!(!daily.sync(Side::Phone, &b));
    let removed = ["array", "array40", "cj", "dayi", "ez", "phonetic"].map(|table| format!("{table}|1|50"));
    for (_, device) in all {
        assert_eq!(decisions(device), removed);
    }
    for table in ["array", "cj", "dayi", "ez", "phonetic"] {
        assert_eq!((count(&b, table), rows(&open(&b.database()), &format!("SELECT * FROM im WHERE code='{table}'"))), (0, vec![]), "{table}");
    }
    // The learned words stay, and LIME offers the learned rows at the next import.
    assert!(words.iter().all(|(word, uses)| learned(&b.database()).get(word) == Some(uses)));
    assert_eq!(rows(&open(&b.database()), "SELECT word,score FROM ez_user"), ["子|3"]);
    let result = unsafe { crate::lime_files::lime_convert_files(view(&b.database()), None, None, std::ptr::null_mut()) };
    assert_eq!((result.code, learned(&b.database()).len()), (0, words.len() + 2));
    // Nobody has something new, and nothing comes back.
    assert!(all.iter().all(|(side, device)| !daily.sync(*side, device)));
    assert_eq!(([own(&dime), own(&mac)], count(&a, "ez"), count(&b, "ez")), (before, 0, 0));
}

/// The later decision wins in each order of the devices. The common file has no input table, so a later installation keeps the table where it
/// is, and the next merge of a backup brings it to the other device.
#[test]
fn a_later_installation_wins_in_the_daily_sync() {
    for (removed, installed, stays) in [(20, 30, true), (20, 15, false), (20, 20, false)] {
        for first in [0, 1] {
            let (devices, mut daily) = ([phone(), phone()], Daily::new());
            devices.iter().for_each(|device| install(device, 5));
            for turn in [0, 1, 0] {
                daily.sync(Side::Phone, &devices[turn]);
            }
            remove(&devices[0], "ez", removed);
            install(&devices[1], installed);
            for turn in 0..4 {
                daily.sync(Side::Phone, &devices[(first + turn) % 2]);
            }
            let decision = if stays { format!("ez|0|{installed}") } else { format!("ez|1|{removed}") };
            for (device, rows) in devices.iter().zip([0, if stays { 3 } else { 0 }]) {
                assert_eq!((count(device, "ez"), decisions(device)), (rows, vec![decision.clone()]), "{removed} {installed} {first}");
                assert_eq!(self::rows(&open(&device.database()), "SELECT 1 FROM metadata WHERE key='removed_tables'").is_empty(), stays);
            }
            if stays {
                let backup = daily.0.join("backup.limedb");
                devices[1].package(&backup);
                devices[0].merge(&backup);
                assert_eq!(count(&devices[0], "ez"), 3);
            }
        }
    }
}

/// A new device without a table removes nothing, and the same file changes nothing.
#[test]
fn an_empty_device_and_the_same_file() {
    for (side, a) in [(Side::Phone, phone()), (Side::Mac, phone()), (Side::Dime, computer())] {
        let (new, other, mut daily) = (phone(), phone(), Daily::new());
        install(&a, 5);
        daily.sync(side, &a);
        for table in ["phonetic", "cj", "dayi", "im", "related"] {
            sql(&new.database(), &format!("DELETE FROM [{table}]"));
        }
        sql(&new.database(), "DROP TABLE ez");
        sql(&new.database(), "DROP TABLE table_decision");
        let state = content(&a.database());
        daily.sync(Side::Phone, &new);
        assert_eq!(decisions(&new), ["ez|0|5"]);
        let tables = |state: &[Vec<String>]| state.iter().filter(|table| !["ngram", "phrase_time"].contains(&table[0].as_str())).cloned().collect::<Vec<_>>();
        daily.sync(side, &a);
        assert_eq!(tables(&content(&a.database())), tables(&state));
        // A decision about a table that this device never had
        decide(&other, "wb", true, 40);
        remove(&other, "ez", 40);
        assert!(daily.sync(Side::Phone, &other));
        daily.sync(side, &a);
        let sync_state = || rows(&open(&a.database()), "SELECT value FROM lime_core WHERE key='sync_state'");
        let (state, number, file) = (content(&a.database()), sync_state(), fs::read(daily.file()).unwrap());
        assert_eq!((count(&a, "ez"), decisions(&a)), (0, vec!["ez|1|40".to_string(), "wb|1|40".to_string()]));
        for _ in 0..7 {
            assert!(!daily.sync(side, &a));
        }
        same(&state, &a);
        assert_eq!((sync_state(), fs::read(daily.file()).unwrap()), (number, file));
    }
}

/// The backup comes from a copy of the supplied file that DIME never opened, so it has no table of the common schema, form 3. The restored database
/// learns at once. DIMESettings then runs the upgrade, as after each restore, and the database merges and syncs.
#[test]
fn a_restored_database_works_at_once() {
    const FORM: [&str; 4] = ["lime_core", "pair_decision", "phrase_time", "table_decision"];
    let computer = || match Device::new("DIME", &["DELETE FROM ngram WHERE word=''"]) {
        Device::Dime(computer) => computer,
        _ => unreachable!(),
    };
    let (source, target, cloud) = (computer(), computer(), Folder::new());
    for database in ["data/lime.db", "installed/lime.db"].iter().flat_map(|path| [source.path(path), target.path(path)]) {
        FORM.iter().for_each(|table| sql(&database, &format!("DROP TABLE IF EXISTS {table}")));
        sql(&database, "DELETE FROM metadata WHERE key='common_schema'");
    }
    let (from, live, seed) = (source.path("data/lime.db"), target.path("data/lime.db"), target.path("installed/lime.db"));
    sql(&from, "INSERT OR REPLACE INTO ngram(context,word,userscore) VALUES('','天氣',3)");
    let backup = source.path("backup.limedb");
    source.backup(&backup).0.unwrap();
    fs::remove_file(&live).unwrap();
    target.restore(&backup).0.unwrap();
    let form = || rows(&open(&live), "SELECT name FROM sqlite_master WHERE type='table' ORDER BY 1").into_iter().filter(|name| FORM.contains(&name.as_str())).collect::<Vec<_>>();
    assert!(form().is_empty());
    let learn = |word: &str| {
        let mut model = crate::model::Model::open(live.to_str().unwrap(), "", false, false).unwrap();
        model.learn(&[(&[], &wide(word))], 1, common::ANY_GENERATION).unwrap();
        assert!(model.count_next(common::ANY_GENERATION, |db| crate::uses::typed(db, &wide("今天"), 2, &wide(word))).unwrap());
    };
    learn("學習");
    assert_eq!(common::upgrade(live.to_str().unwrap(), seed.to_str().unwrap()), Ok(true));
    assert_eq!(form(), FORM);
    PRETENDED.set(Side::Dime);
    assert!(sync(&cloud, &live, None, "1"));
    let step = || bridge::check(&live, Some(&cloud.join("1")), "1").unwrap().0;
    assert_eq!(step(), Step::Stop);
    target.merge(&backup).0.unwrap();
    assert_eq!((step(), uses(&live, "天氣"), uses(&live, "學習")), (Step::Stop, 3, 1));
    learn("天氣");
    assert_eq!((step(), uses(&live, "天氣")), (Step::Write, 4));
    PRETENDED.set(Side::Phone);
}

/// On iOS, a merge in the app that changes nothing gives the exchange with the keyboard a new state. The exchange then changes no counter of the
/// app, so no device starts a sync.
#[test]
fn a_merge_without_news_and_the_keyboard_start_no_sync() {
    let (app, folder, mut daily) = (phone(), Folder::new(), Daily::new());
    let (live, keyboard, copy) = (app.database(), folder.join("keyboard.db"), folder.join("copy.db"));
    sql(&live, "INSERT OR REPLACE INTO ngram(context,word,userscore) VALUES('','天氣',3),('@#cj/a','日',9)");
    let text = |path: &Path| path.to_str().unwrap().to_string();
    let exchange = || {
        while crate::learn::transfer(&text(&keyboard), &text(&live)).unwrap() {}
        fs::copy(&live, &copy).unwrap();
        while crate::learn::take(&text(&copy), &text(&keyboard)).unwrap() {}
    };
    let learn = |word: &str| {
        let one = crate::learn::Use { word: wide(word), known: true, ..Default::default() };
        crate::learn::apply(&text(&keyboard), &[one], true, crate::uses::Switches::ON).unwrap();
    };
    fs::copy(&live, &keyboard).unwrap();
    crate::learn::adopt(&text(&keyboard)).unwrap();
    learn("天氣");
    exchange();
    assert_eq!(uses(&live, "天氣"), 4);
    daily.sync(Side::Phone, &app);
    let file = daily.file();
    let sync_state = || rows(&open(&live), "SELECT value FROM lime_core WHERE key='sync_state'");
    let check = || {
        let mut bridge = Bridge::new(Step::Full);
        let result = unsafe { lime_bridge_check(view(&live), view(&file), Utf8::view("1"), &raw mut bridge) };
        assert_eq!(result, FileResult { code: 0, sqlite: 0 });
        bridge.step()
    };
    assert_eq!(check(), Step::Stop);
    let package = folder.join("backup.limedb");
    app.package(&package);
    for _ in 0..2 {
        let (number, state) = (sync_state(), content(&live));
        app.merge(&package);
        exchange();
        assert_eq!((sync_state(), check()), (number, Step::Stop));
        same(&state, &app);
    }
    // A word of the keyboard is news.
    let number = sync_state();
    learn("新詞");
    exchange();
    assert_ne!(sync_state(), number);
    assert_eq!(check(), Step::Write);
}

/// The learned words go in both directions, and the tables, the files and the settings of the computer stay. A backup has no state of the
/// sync, so a full run follows a restore.
#[test]
fn a_computer_and_a_phone_sync() {
    let (computer, phone, cloud) = (upgraded(&[("天氣", 40)]), Device::new("LIME 7", &["INSERT INTO ngram(context,word,userscore) VALUES('','自己',4)"]), Folder::new());
    computer.write("DAYI-CUSTOM.txt", "a 甲\r\n".as_bytes());
    let live = computer.path("data/lime.db");
    sql(&live, "INSERT INTO ngram(context,word,userscore) VALUES('@#dayi/a','日',2)");
    let tables = |path: &Path| ["dayi", "cj", "ez", "im", "table_decision"].map(|table| common::tests::rows(&open(path), &format!("SELECT * FROM {table}")));
    let before = (tables(&live), tables(&phone.database()));
    // DIME and LIME have the same functions, and each has its own rule for a removed input method.
    PRETENDED.set(Side::Dime);
    assert!(sync(&cloud, &live, None, "1"));
    assert!(sync(&cloud, &phone.database(), Some(&cloud.join("1")), "2"));
    assert!(!sync(&cloud, &live, Some(&cloud.join("2")), "3"));
    assert_eq!(learned(&live), learned(&phone.database()));
    assert!(["|天氣", "|自己", "@#dayi/a|日"].iter().all(|row| learned(&live).contains_key(*row)));
    assert_eq!((tables(&live), tables(&phone.database())), before);
    assert_eq!(computer.read("DAYI-CUSTOM.txt"), "a 甲\r\n".as_bytes());

    let step = || bridge::check(&live, None, "1").unwrap().0;
    assert_eq!(step(), Step::Stop);
    let backup = computer.path("backup.limedb");
    computer.backup(&backup).0.unwrap();
    computer.restore(&backup).0.unwrap();
    assert_eq!(step(), Step::Full);
    sync(&cloud, &live, Some(&cloud.join("2")), "3");
    // The computer knows all words of its own backup, so this merge starts no run.
    let (result, _) = computer.merge(&backup);
    result.unwrap();
    assert_eq!(step(), Step::Stop);
    // A merge of another backup brings new words, and the next run gives them to the others.
    let other = upgraded(&[("別人", 3)]);
    let news = other.path("backup.limedb");
    other.backup(&news).0.unwrap();
    let (result, _) = computer.merge(&news);
    result.unwrap();
    assert_eq!(step(), Step::Read);
    assert_eq!(bridge::check(&live, Some(&cloud.join("2")), "1").unwrap().0, Step::Write);
    assert_eq!(unsafe { lime_data_changed(Utf8::view("")) }.code, Code::Argument as i32);
    // A computer cannot restore or merge the common file as a backup.
    let error = |file: &str| Prepared::open(computer.profile(), &cloud.join(file)).err().unwrap().code;
    assert_eq!(error("2"), Code::NotBackup);
    PRETENDED.set(Side::Phone);
}
