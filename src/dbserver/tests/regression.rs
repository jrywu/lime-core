//! Each test shows a defect that a review found. The numbers are the numbers of that review.
use super::*;

/// Restore and return the path of the safety backup too.
fn restore(computer: &Computer, file: &Path) -> (Result<()>, Vec<String>, Option<PathBuf>) {
    let (mut lines, mut safety) = (Vec::new(), None);
    let result = Prepared::open(computer.profile(), file).and_then(|mut prepared| {
        prepared.apply(&mut |part, status, name, detail| {
            if part == Part::Safety && status == Status::Done {
                safety = Some(PathBuf::from(name));
            }
            lines.push(line(part, status, name, detail));
        })
    });
    (result, lines, safety)
}

/// A package with different data than the computer of the user.
fn wrong_package(computer: &Computer) -> PathBuf {
    let other = Computer::new(&[("錯", 1)]);
    other.write("Phrase.cin", b"other phrases");
    let file = computer.path("wrong.limedb");
    other.backup(&file).0.unwrap();
    file
}

fn safety_names(computer: &Computer) -> Vec<String> {
    names(&computer.path("data/Backup"))
}

pub fn read_only(path: &Path, value: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(value);
    fs::set_permissions(path, permissions).unwrap();
}

fn share(path: &Path, mode: u32) -> File {
    OpenOptions::new().read(true).share_mode(mode).open(path).unwrap()
}

// 1, scenario A
#[test]
fn a_failed_undo_keeps_the_original_data() {
    let user = Computer::new(&[("天氣", 40)]);
    let original = restore(&user, &wrong_package(&user)).2.unwrap();
    let content = fs::read(&original).unwrap();
    let mut model = Model::open(user.path("data/lime.db").to_str().unwrap(), "", false, false).unwrap();
    model.begin().unwrap();
    model.lookup(&[], &wide("x")).unwrap();
    assert_eq!(code(restore(&user, &original).0), Code::DatabaseBusy);
    model.end().unwrap();
    assert_eq!(user.uses("錯"), 1);
    assert_eq!(fs::read(&original).unwrap(), content);
    restore(&user, &original).0.unwrap();
    assert_eq!((user.uses("天氣"), user.uses("錯")), (40, -1));
}

// 1, scenario B
#[test]
fn a_stopped_undo_keeps_the_original_data() {
    for stop in ["safety-written", "database-written", "database-restored"] {
        let user = Computer::new(&[("天氣", 40)]);
        let original = restore(&user, &wrong_package(&user)).2.unwrap();
        let content = fs::read(&original).unwrap();
        assert!(!child(&user, original.to_str().unwrap(), stop).wait().unwrap().success());
        assert_eq!(fs::read(&original).unwrap(), content, "{stop}");
        restore(&user, &original).0.unwrap();
        assert_eq!((user.uses("天氣"), user.uses("錯")), (40, -1), "{stop}");
    }
}

// 1, scenario C
#[test]
fn a_second_try_keeps_the_original_data() {
    let user = Computer::new(&[("天氣", 40)]);
    user.write("Phrase.cin", b"my phrases");
    let package = wrong_package(&user);
    let held = share(&user.path("user/Phrase.cin"), 1);
    let (result, lines, original) = restore(&user, &package);
    result.unwrap();
    assert!(lines.iter().any(|l| l.starts_with("Table Failed Phrase.cin")));
    drop(held);
    restore(&user, &package).0.unwrap();
    assert_eq!(user.read("Phrase.cin"), b"other phrases");
    restore(&user, &original.unwrap()).0.unwrap();
    assert_eq!((user.uses("天氣"), user.read("Phrase.cin")), (40, b"my phrases".to_vec()));
}

// 1: the backup of an earlier version has a fixed name.
#[test]
fn the_former_safety_name_stays() {
    let user = Computer::new(&[("天氣", 40)]);
    let old = user.path("data/Backup/BeforeRestore.limedb");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::copy(wrong_package(&user), &old).unwrap();
    let content = fs::read(&old).unwrap();
    for _ in 0..7 {
        restore(&user, &old).0.unwrap();
        assert_eq!(fs::read(&old).unwrap(), content);
    }
    assert_eq!(user.uses("錯"), 1);
    assert_eq!(safety_names(&user).len(), 6);
}

// 1: the number of safety backups
#[test]
fn only_a_complete_restore_deletes_old_safety_backups() {
    let user = Computer::new(&[("天氣", 40)]);
    let package = wrong_package(&user);
    let folder = user.path("data/Backup");
    fs::create_dir(&folder).unwrap();
    // Names that are similar, but not from DIME.
    let foreign = [
        "BeforeRestore-20200101-000000 (2).limedb",
        "BeforeRestore-20200101-000000-1.limedb",
        "BeforeRestore-20200101-000000-02.limedb",
        "BeforeRestore-20200101.limedb",
        "BeforeRestore-2020010a-000000.limedb",
        "BeforeRestore.limedb",
        "DIME-2020-01-01.limedb",
        "my BeforeRestore-20200101-000000.limedb",
    ];
    let old: Vec<_> = (1..=7).map(|day| format!("BeforeRestore-2020010{day}-000000.limedb")).collect();
    for name in foreign.iter().copied().chain(old.iter().map(String::as_str)) {
        fs::copy(&package, folder.join(name)).unwrap();
    }
    let missing = |names: &[String]| -> Vec<String> {
        old.iter().filter(|n| !names.contains(n)).cloned().collect()
    };
    // A failed, a stopped, and a partial restore delete nothing.
    let mut model = Model::open(user.path("data/lime.db").to_str().unwrap(), "", false, false).unwrap();
    model.begin().unwrap();
    model.lookup(&[], &wide("x")).unwrap();
    assert_eq!(code(restore(&user, &package).0), Code::DatabaseBusy);
    model.end().unwrap();
    drop(model);
    assert!(!child(&user, package.to_str().unwrap(), "file-phrase").wait().unwrap().success());
    let held = share(&user.path("user/Phrase.cin"), 1);
    restore(&user, &package).0.unwrap();
    drop(held);
    let before = safety_names(&user);
    assert_eq!(before.len(), foreign.len() + old.len() + 3, "{before:?}");
    // The oldest backup is the input. It stays, and the newest five stay too.
    let (result, _, current) = restore(&user, &folder.join(&old[0]));
    result.unwrap();
    let after = safety_names(&user);
    assert_eq!(missing(&after), old[1..6]);
    assert_eq!(after.len(), foreign.len() + 1 + 5);
    assert!(current.unwrap().exists());
    assert!(foreign.iter().all(|name| after.contains(&name.to_string())));
    // The next restore has a different input.
    restore(&user, &package).0.unwrap();
    assert_eq!(missing(&safety_names(&user)), old);
    assert_eq!(safety_names(&user).len(), foreign.len() + 5);
}

// 1: several restores in one second
#[test]
fn safety_names_never_collide() {
    let user = Computer::new(&[("天氣", 40)]);
    let package = wrong_package(&user);
    let mut all = HashSet::new();
    let mut last = Vec::new();
    for _ in 0..9 {
        let path = restore(&user, &package).2.unwrap();
        assert!(all.insert(path.clone()), "{path:?}");
        last.push(path);
    }
    let mut found: Vec<_> = safety_names(&user).iter().map(|n| user.path("data/Backup").join(n)).collect();
    let mut expected = last[4..].to_vec();
    found.sort();
    expected.sort();
    assert_eq!(found, expected);
}

/// The bytes of one file in a package.
fn unpack(package: &Path, name: &str) -> Vec<u8> {
    let reader = Reader::open(File::open(package).unwrap()).unwrap();
    let mut data = Vec::new();
    reader.extract(reader.entries.iter().find(|e| e.name == name).unwrap(), &mut data).unwrap();
    data
}

type Damage = fn(&[u8]) -> Vec<u8>;
const DAMAGE: [(&str, Damage); 4] = [
    ("only zeros", |good| vec![0; good.len()]),
    ("no header", |good| [&[0; 4096], &good[4096..]].concat()),
    ("half of the file", |good| good[..good.len() / 2].to_vec()),
    ("text", |_| b"This is not a database. ".repeat(500)),
];

// 2
#[test]
fn a_restore_repairs_a_live_database_without_a_header() {
    let user = Computer::new(&[("天氣", 40)]);
    user.write("Dayi.cin", b"my table");
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    let live = user.path("data/lime.db");
    let good = fs::read(&live).unwrap();
    for (what, damage) in DAMAGE {
        let bad = damage(&good);
        fs::write(&live, &bad).unwrap();
        fs::write(user.path("data/lime.db-wal"), b"old wal").unwrap();
        user.write("Dayi.cin", b"newer table");
        let (result, lines, safety) = restore(&user, &package);
        assert_eq!(result, Ok(()), "{what}");
        assert_eq!(lines[0], "Safety Done safety.limedb damaged", "{what}");
        assert_eq!(user.uses("天氣"), 40);
        assert!(user.generation() > 1000);
        // The safety backup has the bytes of the damaged files and the other data of the user.
        let safety = safety.unwrap();
        assert_eq!(unpack(&safety, DATABASE), bad, "{what}");
        assert_eq!(unpack(&safety, "databases/dime.sqlite-wal"), b"old wal");
        assert_eq!(unpack(&safety, "tables/Dayi.cin"), b"newer table");
        assert_eq!(names(&user.path("data")), ["Backup", "lime.db"], "{what}");
        // This backup is only for a repair by hand. DIME refuses it without a change.
        let state = user.state();
        assert_eq!(code(restore(&user, &safety).0), Code::Damaged);
        assert_eq!(user.state(), state);
    }
}

// 2: an empty file and a stale journal
#[test]
fn a_restore_repairs_an_empty_live_database() {
    let user = Computer::new(&[("天氣", 40)]);
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    fs::write(user.path("data/lime.db"), b"").unwrap();
    restore(&user, &package).0.unwrap();
    assert_eq!(user.uses("天氣"), 40);
    // A journal of the damaged database must not change the new one.
    fs::write(user.path("data/lime.db"), [0; 8192]).unwrap();
    fs::write(user.path("data/lime.db-journal"), [0; 512]).unwrap();
    restore(&user, &package).0.unwrap();
    assert_eq!(user.uses("天氣"), 40);
    assert_eq!(names(&user.path("data")), ["Backup", "lime.db"]);
}

// 2: `Phrase.db` is the former name.
#[test]
fn a_restore_repairs_a_database_with_the_former_name() {
    let user = Computer::new(&[]);
    fs::write(user.path("data/Phrase.db"), [0; 8192]).unwrap();
    restore(&user, &wrong_package(&user)).0.unwrap();
    assert_eq!(user.uses("錯"), 1);
    assert_eq!(names(&user.path("data")), ["Backup", "lime.db"]);
}

// 2: only proven damage permits a move of the live file.
#[test]
fn a_used_or_locked_live_database_does_not_move() {
    let user = Computer::new(&[("天氣", 40)]);
    let package = wrong_package(&user);
    let live = user.path("data/lime.db");
    let good = fs::read(&live).unwrap();
    // Another program permits no access to the good database.
    let held = share(&live, 0);
    let result = restore(&user, &package).0;
    assert!(matches!(code(result), Code::Sqlite | Code::DatabaseBusy));
    drop(held);
    assert_eq!(fs::read(&live).unwrap(), good);
    assert!(!user.path("data/Backup").exists() || safety_names(&user).is_empty());
    // An application has the damaged database open.
    let bad = vec![0; good.len()];
    fs::write(&live, &bad).unwrap();
    let held = OpenOptions::new().read(true).write(true).share_mode(3).open(&live).unwrap();
    assert_eq!(code(restore(&user, &package).0), Code::DatabaseBusy);
    drop(held);
    assert_eq!(fs::read(&live).unwrap(), bad);
    assert!(safety_names(&user).is_empty());
    assert_eq!(names(&user.path("data")), ["Backup", "lime.db"]);
    // Now the file is free.
    restore(&user, &package).0.unwrap();
    assert_eq!(user.uses("錯"), 1);
}

// 2: a stop between the move and the new database
#[test]
fn a_stop_after_the_move_keeps_the_damaged_data() {
    for (stop, moved) in [("safety-written", false), ("damaged-moved", true), ("first-database", true)] {
        let user = Computer::new(&[("天氣", 40)]);
        let package = wrong_package(&user);
        let live = user.path("data/lime.db");
        let bad = vec![0; 8192];
        fs::write(&live, &bad).unwrap();
        assert!(!child(&user, package.to_str().unwrap(), stop).wait().unwrap().success());
        assert_eq!(live.exists(), !moved, "{stop}");
        let safety = user.path("data/Backup").join(&safety_names(&user)[0]);
        assert_eq!(unpack(&safety, DATABASE), bad);
        restore(&user, &package).0.unwrap();
        assert_eq!(user.uses("錯"), 1);
        assert_eq!(names(&user.path("data")), ["Backup", "lime.db"]);
    }
}

// 2: the message for a backup
#[test]
fn a_backup_names_the_damaged_live_database() {
    const LIVE_DATABASE: i32 = 15;
    let user = Computer::new(&[("天氣", 40)]);
    let live = user.path("data/lime.db");
    let good = fs::read(&live).unwrap();
    for (what, damage) in DAMAGE {
        fs::write(&live, damage(&good)).unwrap();
        assert_eq!(code(user.backup(&user.path("one.limedb")).0) as i32, LIVE_DATABASE, "{what}");
        assert!(!user.path("one.limedb").exists());
    }
}

// 3
#[test]
fn a_read_only_target_gets_the_new_content() {
    let user = Computer::new(&[("天氣", 40)]);
    user.write("Dayi.cin", b"content of the package");
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    user.write("Dayi.cin", b"content before the restore");
    let table = user.path("user/Dayi.cin");
    read_only(&table, true);
    let (result, lines, safety) = restore(&user, &package);
    result.unwrap();
    assert!(lines.contains(&"Table Done Dayi.cin".to_string()), "{lines:?}");
    assert_eq!(user.read("Dayi.cin"), b"content of the package");
    assert_eq!(names(&user.path("user")), ["Dayi.cin"]);
    // A read-only safety backup does not stop the next restore.
    read_only(&safety.unwrap(), true);
    restore(&user, &package).0.unwrap();
    // A backup over a read-only file
    let before = fs::read(&package).unwrap();
    user.write("Dayi.cin", b"third content");
    read_only(&package, true);
    user.backup(&package).0.unwrap();
    assert_ne!(fs::read(&package).unwrap(), before);
    assert_eq!(names(&user.root.0), ["data", "installed", "one.limedb", "user"]);
}

// 4
#[test]
fn a_second_name_of_a_live_file_is_not_a_target() {
    use std::os::windows::process::CommandExt;
    let user = Computer::new(&[("天氣", 40)]);
    // The data folder has a Greek name, because the case of ASCII letters is only a part.
    let folder = user.path("Δεδομένα of the user");
    fs::rename(user.path("data"), &folder).unwrap();
    let profile = || {
        let mut profile = user.profile();
        profile.database = folder.join("lime.db");
        profile.legacy = folder.join("Phrase.db");
        profile
    };
    user.write("Dayi.cin", b"my table");
    let live = fs::read(folder.join("lime.db")).unwrap();
    let link = user.path("link");
    let run = |line: String| {
        let output = Command::new("cmd").raw_arg(line).output().unwrap();
        assert!(output.status.success());
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    run(format!("/c mklink /J \"{}\" \"{}\"", link.display(), folder.display()));
    fs::hard_link(folder.join("lime.db"), user.path("hard.limedb")).unwrap();
    let mut targets = vec![
        link.join("lime.db"),
        link.join("new.limedb"),
        user.path("hard.limedb"),
        user.path("ΔΕΔΟΜΈΝΑ OF THE USER").join("lime.db"),
        user.path("ΔΕΔΟΜΈΝΑ OF THE USER").join("lime.db-journal"),
        folder.join("new.limedb"),
        folder.join("Backup").join("new.limedb"),
        user.path("user/new.limedb"),
        user.path("USER/../user/dayi.CIN"),
    ];
    fs::create_dir(folder.join("Backup")).unwrap();
    let text = run(format!("/c for %I in (\"{}\") do @echo %~nxsI", folder.display()));
    // The volume can have no short names.
    if text.is_ascii() && text.contains('~') {
        targets.push(user.path(&text).join("lime.db"));
    }
    for target in targets {
        let result = backup(&profile(), &target, Options::default(), &mut |_, _, _, _| ());
        assert_eq!(result.err().map(|e| e.code), Some(Code::LivePath), "{target:?}");
    }
    assert_eq!(fs::read(folder.join("lime.db")).unwrap(), live);
    assert_eq!(names(&folder), ["Backup", "lime.db"]);
    // A folder with a similar name is a correct target.
    fs::create_dir(user.path("user2")).unwrap();
    backup(&profile(), &user.path("user2/new.limedb"), Options::default(), &mut |_, _, _, _| ()).unwrap();
}

// 5
#[test]
fn private_files_do_not_stay_after_a_power_loss() {
    let user = Computer::new(&[("天氣", 40)]);
    user.write("Dayi.cin", b"my table");
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    let data = user.path("data");
    let leftover = |name: &str, own: bool| {
        let folder = data.join(name);
        fs::create_dir(&folder).unwrap();
        // Windows did not delete the marker, because the power was off.
        let files = ["prepared.db", MARKER];
        let own = own.then(|| OwnFolder::new(&folder).unwrap());
        let files = files.map(|name| own.as_ref().map_or_else(|| folder.join(name), |own| own.file(name)));
        files.iter().for_each(|path| fs::write(path, b"words").unwrap());
        own
    };
    leftover("staging-1-0", true);
    leftover("staging-notes-1", true);
    // The user made one folder, and a file in the folder of a stopped task.
    leftover("staging-2-0", false);
    let third = leftover("staging-3-0", true).unwrap();
    fs::write(data.join("staging-3-0/notes.txt"), b"file of the user").unwrap();
    // A stop leaves a temporary safety backup, table, and backup file.
    for stop in ["backup-written", "file-written"] {
        assert!(!child(&user, package.to_str().unwrap(), stop).wait().unwrap().success());
    }
    assert!(!child(&user, "backup", "backup-written").wait().unwrap().success());
    // A stopped task did not complete this record, so it made no file. The file is from the user.
    user.write("Dayi.cin.77.tmp", b"words");
    let record = files::record(&[&user.path("user/Dayi.cin.77.tmp")]).unwrap();
    fs::write(third.file("pending-1"), &record[..record.len() - 4]).unwrap();
    user.write("Notes.txt.77.tmp", b"file of the user");
    user.write("Dayi.cin.x7.tmp", b"file of the user");
    user.backup(&user.path("two.limedb")).0.unwrap();
    restore(&user, &package).0.unwrap();
    assert_eq!(names(&data), ["Backup", "lime.db", "staging-2-0", "staging-3-0", "staging-notes-1"]);
    assert_eq!(names(&data.join("staging-3-0")), ["lime-core.txt", "notes.txt"]);
    assert_eq!(names(&data.join("staging-2-0")), ["in-use", "prepared.db"]);
    assert!(safety_names(&user).iter().all(|name| name.ends_with(".limedb")));
    assert_eq!(names(&user.path("user")), ["Dayi.cin", "Dayi.cin.77.tmp", "Dayi.cin.x7.tmp", "Notes.txt.77.tmp"]);
    assert_eq!(
        names(&user.root.0),
        ["data", "installed", "one.limedb", "two.limedb", "user"]
    );
}

// 5: an open window has a checked package. A second task must not delete it.
#[test]
fn private_files_in_use_stay() {
    let user = Computer::new(&[("天氣", 40)]);
    let package = wrong_package(&user);
    let mut prepared = Prepared::open(user.profile(), &package).unwrap();
    user.backup(&user.path("two.limedb")).0.unwrap();
    // Another computer can write a backup into the same folder.
    let staging = Staging::new(&user.path("data")).unwrap();
    let (pending, _file) = Pending::new(&user.path("three.limedb"), &staging).unwrap();
    user.backup(&user.path("two.limedb")).0.unwrap();
    pending.publish(&user.path("three.limedb"), &Seen::Missing).unwrap();
    prepared.apply(&mut |_, _, _, _| ()).unwrap();
    assert_eq!(user.uses("錯"), 1);
}

// 6
#[test]
fn a_damaged_generation_does_not_come_back() {
    let user = Computer::new(&[("天氣", 40)]);
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    restore(&user, &package).0.unwrap();
    let mut seen = HashSet::from([user.generation()]);
    let live = user.path("data/lime.db");
    // Damage each page except the first one.
    let mut data = fs::read(&live).unwrap();
    data[4096..].fill(0x5a);
    fs::write(&live, data).unwrap();
    for _ in 0..2 {
        restore(&user, &package).0.unwrap();
        assert!(seen.insert(user.generation()), "{seen:?}");
    }
}

// 7
#[test]
fn a_backup_refuses_a_database_that_a_restore_refuses() {
    for sql in [c"PRAGMA user_version=0", c"PRAGMA user_version=4", c"CREATE VIEW v AS SELECT 1", c"DROP TABLE metadata"] {
        let user = Computer::new(&[("天氣", 40)]);
        let good = wrong_package(&user);
        open(&user.path("data/lime.db")).execute(sql, &[]).unwrap();
        let file = user.path("one.limedb");
        assert!(user.backup(&file).0.is_err(), "{sql:?}");
        assert!(!file.exists());
        // A restore still works. The safety backup says that it is only for a repair by hand.
        let (result, lines, _) = restore(&user, &good);
        result.unwrap();
        assert_eq!(lines[0], "Safety Done safety.limedb damaged");
    }
}

// 8
#[test]
fn a_restore_keeps_similar_files_of_the_user() {
    let user = Computer::new(&[("天氣", 40)]);
    user.write("Dayi.cin", b"table");
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    user.write("Dayi.cin.old", b"copy of the user");
    user.write("Dayi.cin", b"other table");
    // The first name of the file does not become free in this mode, so the fallback runs.
    read_only(&user.path("user/Dayi.cin"), true);
    restore(&user, &package).0.unwrap();
    assert_eq!(user.read("Dayi.cin.old"), b"copy of the user");
    // A stop between the two new names
    user.write("Dayi.cin", b"other table");
    read_only(&user.path("user/Dayi.cin"), true);
    assert!(!child(&user, package.to_str().unwrap(), "file-aside").wait().unwrap().success());
    assert!(!user.path("user/Dayi.cin").exists());
    user.backup(&user.path("two.limedb")).0.unwrap();
    assert_eq!(user.read("Dayi.cin"), b"other table");
    assert_eq!(names(&user.path("user")), ["Dayi.cin", "Dayi.cin.old"]);
    read_only(&user.path("user/Dayi.cin"), false);
}

#[test]
fn a_new_table_does_not_delete_the_table_that_a_restore_moved() {
    let user = Computer::new(&[("天氣", 40)]);
    user.write("Dayi.cin", b"package table");
    let package = user.path("one.limedb");
    user.backup(&package).0.unwrap();
    let stop = |table: &[u8]| {
        user.write("Dayi.cin", table);
        read_only(&user.path("user/Dayi.cin"), true);
        assert!(!child(&user, package.to_str().unwrap(), "file-aside").wait().unwrap().success());
        assert_eq!(names(&user.path("user")).iter().filter(|n| n.starts_with("Dayi.cin.") && n.ends_with(".dime-old")).count(), 1);
    };
    // DIME or the user makes a new file before the next task.
    stop(b"my table");
    user.write("Dayi.cin", b"new");
    user.backup(&user.path("two.limedb")).0.unwrap();
    assert_eq!(user.read("Dayi.cin"), b"new");
    assert_eq!(user.read("Dayi.cin.dime-old-1"), b"my table");
    // A second time does not replace the first table.
    stop(b"my second table");
    user.write("Dayi.cin", b"new");
    user.backup(&user.path("two.limedb")).0.unwrap();
    assert_eq!(user.read("Dayi.cin.dime-old-1"), b"my table");
    assert_eq!(user.read("Dayi.cin.dime-old-2"), b"my second table");
    // The same content is not necessary.
    stop(b"my third table");
    user.write("Dayi.cin", b"my third table");
    user.backup(&user.path("two.limedb")).0.unwrap();
    assert_eq!(names(&user.path("user")), ["Dayi.cin", "Dayi.cin.dime-old-1", "Dayi.cin.dime-old-2"]);
    for name in ["Dayi.cin.dime-old-1", "Dayi.cin.dime-old-2"] {
        read_only(&user.path("user").join(name), false);
    }
}
