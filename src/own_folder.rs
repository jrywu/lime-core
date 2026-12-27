//! The private folders for the files of a task. A stopped task leaves its folder, and the next task deletes it.
use std::fs::{self, File};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{Read, Result, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// This file shows that lime-core made a folder. A name does not show it, because a user can use each name.
const OWNER: &str = "lime-core.txt";
const START: &str = "lime-core made this folder for a backup, a restore or a merge, and it deletes the folder after that.\r\n\
    The name of each private file starts with ";
const END: &str = ".\r\n";

/// A folder of lime-core. The name of each private file and folder in it starts with a random mark, and the proof in the folder has this
/// mark. So a file of the user is not private with any name, for example `prepared.db`, and also not in a private folder.
#[derive(Clone)]
pub struct OwnFolder {
    path: PathBuf,
    mark: String,
}

/// A random value. `RandomState` gets its keys from the system.
pub fn random() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    hasher.write_u32(std::process::id());
    hasher.finish()
}

impl OwnFolder {
    /// Mark a new folder as a folder of lime-core.
    pub fn new(path: &Path) -> Result<Self> {
        let mark = format!("{:016x}", random());
        let mut file = File::create_new(path.join(OWNER))?;
        file.write_all(format!("{START}{mark}{END}").as_bytes())?;
        file.sync_all()?;
        Ok(Self { path: path.to_path_buf(), mark })
    }

    /// The folder of a stopped task, or None for a folder of the user.
    pub fn find(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path.join(OWNER)).ok()?;
        let mark = text.strip_prefix(START)?.strip_suffix(END)?;
        let good = mark.len() == 16 && mark.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        good.then(|| Self { path: path.to_path_buf(), mark: mark.to_string() })
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path of a private file. `name` can contain private folders.
    pub fn file(&self, name: &str) -> PathBuf {
        name.split('/').fold(self.path.clone(), |path, part| path.join(format!("{}-{part}", self.mark)))
    }

    /// The name of a private file without the mark. A file of the user gives None.
    pub fn name<'a>(&self, file: &'a str) -> Option<&'a str> {
        file.strip_prefix(&self.mark)?.strip_prefix('-')
    }

    /// Delete the private files except the ones that `keep` selects, and then the folder. A file or a folder of the user stays, and then
    /// the folder stays too.
    pub fn clear(&self, keep: &dyn Fn(&str) -> bool) {
        self.clear_files(&self.path, keep);
        // The last file is the proof.
        if fs::read_dir(&self.path).is_ok_and(|mut rest| rest.all(|entry| entry.is_ok_and(|entry| entry.file_name() == OWNER))) {
            let _ = fs::remove_file(self.path.join(OWNER));
            let _ = fs::remove_dir(&self.path);
        }
    }

    fn clear_files(&self, folder: &Path, keep: &dyn Fn(&str) -> bool) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            if name.to_str().and_then(|name| self.name(name)).is_none_or(keep) {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                self.clear_files(&path, keep);
                let _ = fs::remove_dir(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// The content that a private file of an earlier version starts with. An empty file has no content of a user.
const SIGNS: [(&str, &[&[u8]]); 7] = [
    (".db", &[b"SQLite format 3\0"]),
    (".db-journal", &[&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7], &[0; 8]]),
    (".db-wal", &[&[0x37, 0x7f, 0x06, 0x82], &[0x37, 0x7f, 0x06, 0x83]]),
    (".db-shm", &[&3_007_000_u32.to_ne_bytes()]),
    (".limedb", &[b"PK\x03\x04"]),
    ("in-use", &[]),
    (OWNER, &[b"lime-core made this folder for a backup or a restore, and it"]),
];

/// Delete a folder of a version without the random mark. `names` has the exact private files of that version. Each file must have one of
/// these names and the content that belongs to it. If one file is different, all files stay, because a user can have made the folder.
pub fn remove_old(folder: &Path, names: &[&str]) {
    let (mut files, mut folders) = (Vec::new(), vec![(folder.to_path_buf(), String::new())]);
    let mut next = 0;
    while let Some((path, start)) = folders.get(next).cloned() {
        next += 1;
        let Ok(entries) = fs::read_dir(&path) else { return };
        for entry in entries {
            let Ok(entry) = entry else { return };
            let (Ok(kind), Some(name)) = (entry.file_type(), entry.file_name().to_str().map(|name| format!("{start}{name}"))) else { return };
            let own = entry.path();
            if kind.is_dir() && names.iter().any(|known| known.starts_with(&format!("{name}/"))) {
                folders.push((own, format!("{name}/")));
            } else if kind.is_file() && names.contains(&name.as_str()) && has_sign(&own, &name) {
                files.push(own);
            } else {
                return;
            }
        }
    }
    files.iter().for_each(|file| drop(fs::remove_file(file)));
    folders.iter().rev().for_each(|(folder, _)| drop(fs::remove_dir(folder)));
}

fn has_sign(path: &Path, name: &str) -> bool {
    let mut start = Vec::new();
    let read = File::open(path).and_then(|file| file.take(64).read_to_end(&mut start));
    let signs = SIGNS.iter().find(|sign| name.ends_with(sign.0)).map_or(&[][..], |sign| sign.1);
    read.is_ok() && (start.is_empty() || signs.iter().any(|sign| start.starts_with(sign)))
}
