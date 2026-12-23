//! File identities and the names of private files for backup and restore.
use std::fs::{self, File, OpenOptions};
use std::io::{Error, Result};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandle(file: *mut std::ffi::c_void, information: *mut [u32; 13]) -> i32;
    fn CompareStringOrdinal(a: *const u16, a_size: i32, b: *const u16, b_size: i32, ignore_case: i32) -> i32;
    fn GetLocalTime(time: *mut [u16; 8]);
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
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

/// Move a file on one volume. This function never replaces a file.
pub fn move_new(from: &Path, to: &Path) -> Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } == 0 {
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

/// Delete `<target>.<process>.tmp` files that no task uses. `target` selects the names.
pub fn sweep(folder: &Path, keep: Option<Identity>, target: impl Fn(&str) -> bool) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let old = name
            .to_str()
            .and_then(|name| name.strip_suffix(".tmp")?.rsplit_once('.'))
            .is_some_and(|(name, process)| digits(process) && target(name));
        if old && entry.path().is_file() {
            remove(&entry.path(), keep);
        }
    }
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
