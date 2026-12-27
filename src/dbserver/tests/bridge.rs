//! The daily sync of a computer with DIME and a phone. `crate::bridge` has the other tests.
use super::common_database::{sql, upgraded};
use super::merge_backups::{Device, learned, view};
use super::*;
use crate::bridge::{self, Step};
use crate::lime_files::{FileResult, Folder as Private, Utf8, lime_bridge_merge, lime_data_changed};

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
    // A merge of a backup can bring new words, and the next run gives them to the others.
    let (result, _) = computer.merge(&backup);
    result.unwrap();
    assert_eq!(step(), Step::Read);
    assert_eq!(bridge::check(&live, Some(&cloud.join("2")), "1").unwrap().0, Step::Write);
    assert_eq!(unsafe { lime_data_changed(Utf8::view("")) }.code, Code::Argument as i32);
    // A computer cannot restore or merge the common file as a backup.
    let error = |file: &str| Prepared::open(computer.profile(), &cloud.join(file)).err().unwrap().code;
    assert_eq!(error("2"), Code::NotBackup);
}
