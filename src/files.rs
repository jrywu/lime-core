//! File identities and the names of private files for backup and restore.
use std::fs::{self, File, OpenOptions};
use std::io::{Error, Result, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandle(file: *mut std::ffi::c_void, information: *mut [u32; 13]) -> i32;
    fn CompareStringOrdinal(a: *const u16, a_size: i32, b: *const u16, b_size: i32, ignore_case: i32) -> i32;
    fn GetLocalTime(time: *mut [u16; 8]);
    fn MoveFileExW(from: *const u16, to: *const u16, options: u32) -> i32;
}

/// The volume and the number of a file. All names of one file have the same identity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Identity([u32; 3]);

pub fn identity(file: &File) -> Result<Identity> {
    // BY_HANDLE_FILE_INFORMATION: item 7 is the volume. Items 11 and 12 are the file number.
    let mut data = [0; 13];
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut data) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(Identity([data[7], data[11], data[12]]))
}

pub fn identify(path: &Path) -> Result<Identity> {
    // No access right is necessary. FILE_FLAG_BACKUP_SEMANTICS also opens a folder.
    identity(&OpenOptions::new().access_mode(0).custom_flags(0x0200_0000).open(path)?)
}

/// Compare two paths as Windows compares names. This also works for files that do not exist.
fn same_text(a: &Path, b: &Path) -> bool {
    let wide = |p: &Path| {
        std::path::absolute(p).map(|p| p.components().as_path().as_os_str().encode_wide().collect::<Vec<_>>())
    };
    let (Ok(a), Ok(b)) = (wide(a), wide(b)) else {
        return false;
    };
    const EQUAL: i32 = 2;
    unsafe { CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1) == EQUAL }
}

pub fn same(a: &Path, b: &Path) -> bool {
    same_text(a, b) || matches!((identify(a), identify(b)), (Ok(a), Ok(b)) if a == b)
}

/// Find out if `path` is in `folder` or in one of its subfolders. A junction, a short name, and a
/// network name of the folder give the same result.
pub fn inside(path: &Path, folder: &Path) -> bool {
    let within = |path: &Path| path.ancestors().any(|p| same(p, folder));
    let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
    let real = path.ancestors().skip(1).find_map(|p| fs::canonicalize(p).ok());
    within(&path) || real.is_some_and(|p| within(&p))
}

/// Move a file on one volume. This function never replaces a file. The new name is on the disk when it returns.
pub fn move_new(from: &Path, to: &Path) -> Result<()> {
    const WRITE_THROUGH: u32 = 8;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), WRITE_THROUGH) } == 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

pub fn append(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `staging-<process>-<number>`
pub fn is_staging(name: &str) -> bool {
    name.strip_prefix("staging-")
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(process, number)| digits(process) && digits(number))
}

/// This file shows that lime-core made a folder. A name does not show it, because a user can use each name.
const OWNER: &str = "lime-core.txt";
const OWNER_TEXT: &[u8] = b"lime-core made this folder for a backup or a restore, and it deletes the folder after that.\r\n";

/// Mark a new folder as a folder of lime-core.
pub fn own(folder: &Path) -> Result<()> {
    let mut file = File::create_new(folder.join(OWNER))?;
    file.write_all(OWNER_TEXT)?;
    file.sync_all()
}

pub fn is_own(folder: &Path) -> bool {
    fs::read(folder.join(OWNER)).is_ok_and(|text| text == OWNER_TEXT)
}

/// Delete an own folder with its private files. `private` selects their names. A file with another name is from the user, so it stays,
/// and then the folder stays too.
pub fn clear(folder: &Path, private: &dyn Fn(&str) -> bool) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            clear(&path, private);
        } else if entry.file_name().to_str().is_some_and(private) {
            let _ = fs::remove_file(path);
        }
    }
    // The last file is the proof.
    if fs::read_dir(folder).is_ok_and(|rest| rest.flatten().all(|entry| entry.file_name() == OWNER)) {
        let _ = fs::remove_file(folder.join(OWNER));
        let _ = fs::remove_dir(folder);
    }
}

/// A new file outside of the own folder. After a stop, its path and its identity show that it is still the same file.
pub fn record(path: &Path, file: &File) -> Result<Vec<u8>> {
    let mut data: Vec<_> = identity(file)?.0.iter().flat_map(|part| part.to_le_bytes()).collect();
    data.extend(std::path::absolute(path)?.as_os_str().encode_wide().flat_map(u16::to_le_bytes));
    Ok(data)
}

/// Delete the file of a record if it is still the same one. Return false if it is there and Windows refuses the deletion.
pub fn remove_recorded(record: &[u8], keep: Option<Identity>) -> bool {
    let Some((number, path)) = record.split_at_checked(12) else { return true };
    let part = |i: usize| u32::from_le_bytes([number[i], number[i + 1], number[i + 2], number[i + 3]]);
    let wanted = Identity([part(0), part(4), part(8)]);
    let text: Vec<_> = path.chunks_exact(2).map(|ch| u16::from_le_bytes([ch[0], ch[1]])).collect();
    let path = PathBuf::from(std::ffi::OsString::from_wide(&text));
    let same = || identify(&path).is_ok_and(|found| found == wanted && Some(found) != keep);
    if same() {
        let _ = fs::remove_file(&path);
    }
    !same()
}

/// Delete a file, but never the file `keep`. A file without a known identity also stays.
pub fn remove(path: &Path, keep: Option<Identity>) {
    if keep.is_none() || identify(path).is_ok_and(|found| Some(found) != keep) {
        let _ = fs::remove_file(path);
    }
}

/// The place of the old file while a new file gets its name.
pub fn aside(target: &Path) -> PathBuf {
    append(target, ".dime-old")
}

/// A task can stop after it moved the old file aside. Bring the file back if no new file exists.
/// If a new file has different content, the old file can be the only copy. It gets a name that no task uses.
pub fn recover(target: &Path) {
    let old = aside(target);
    if !old.exists() {
        return;
    }
    if !target.exists() {
        let _ = move_new(&old, target);
    } else if matches!((fs::read(&old), fs::read(target)), (Ok(a), Ok(b)) if a == b) {
        let _ = fs::remove_file(old);
    } else {
        for number in 1..1000 {
            let kept = append(&old, &format!("-{number}"));
            if move_new(&old, &kept).is_ok() || !kept.exists() {
                break;
            }
        }
    }
}

const SAFETY: &str = "BeforeRestore";
const PACKAGE: &str = ".limedb";

/// The local time in the form 20261223-090502.
pub fn stamp() -> String {
    let mut t = [0; 8];
    unsafe { GetLocalTime(&mut t) };
    let [year, month, _, day, hour, minute, second, _] = t;
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// The name of a safety backup. The first one of a second has no number.
pub fn safety_name(stamp: &str, number: u32) -> String {
    match number {
        1 => format!("{SAFETY}-{stamp}{PACKAGE}"),
        n => format!("{SAFETY}-{stamp}-{n}{PACKAGE}"),
    }
}

/// Read a name that `safety_name` made. Each other name gives None.
pub fn read_safety_name(name: &str) -> Option<(String, u32)> {
    let rest = name.strip_prefix(SAFETY)?.strip_prefix('-')?.strip_suffix(PACKAGE)?;
    let (stamp, number) = rest.split_at_checked(15)?;
    let (day, time) = stamp.split_once('-')?;
    if day.len() != 8 || !digits(day) || !digits(time) {
        return None;
    }
    let number = if number.is_empty() { 1 } else { number.strip_prefix('-')?.parse().ok()? };
    (safety_name(stamp, number) == name).then(|| (stamp.to_string(), number))
}

/// All safety backups with a date in the name, from the oldest to the newest.
pub fn safety_backups(folder: &Path) -> Vec<((String, u32), PathBuf)> {
    let mut result: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((read_safety_name(entry.file_name().to_str()?)?, entry.path())))
        .collect();
    result.sort();
    result
}
