//! File identities and the names of private files for backup and restore.
use std::fs::{self, File, OpenOptions};
use std::io::{Error, ErrorKind, Result};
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

/// The end of a complete record
const COMPLETE: [u8; 4] = *b"END\n";

/// A record about files outside of the own folder. The task writes it before the first of these files exists, so a stop leaves no file
/// without a record. A path has a random name, so only the task can have made the file.
/// The number of the volume shows later if the disk with the files is there.
pub fn record(paths: &[&Path]) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    for path in paths {
        let path = std::path::absolute(path)?;
        if data.is_empty() {
            data.extend(identify(path.parent().ok_or(ErrorKind::InvalidInput)?)?.0[0].to_le_bytes());
        }
        data.extend(path.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes));
    }
    data.extend(COMPLETE);
    Ok(data)
}

/// None for a part of a record. The task stopped before it made a file.
fn read_record(record: &[u8]) -> Option<(u32, Vec<PathBuf>)> {
    let (volume, paths) = record.strip_suffix(&COMPLETE)?.split_first_chunk()?;
    let text: Vec<_> = paths.chunks_exact(2).map(|ch| u16::from_le_bytes([ch[0], ch[1]])).collect();
    let paths = text.split_inclusive(|ch| *ch == 0).map(|path| std::ffi::OsString::from_wide(&path[..path.len() - 1]).into()).collect();
    Some((u32::from_le_bytes(*volume), paths))
}

fn missing(path: &Path) -> bool {
    path.symlink_metadata().is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

/// The file does not exist. If its disk is absent, the disk can come back with the file.
fn gone(volume: u32, path: &Path) -> bool {
    missing(path) && path.ancestors().skip(1).find_map(|folder| identify(folder).ok()).is_some_and(|folder| folder.0[0] == volume)
}

/// Delete the file of a record, but never the file `keep`. Return false if the record is still necessary.
pub fn remove_recorded(record: &[u8], keep: Option<Identity>) -> bool {
    let Some((volume, paths)) = read_record(record) else { return true };
    paths.iter().all(|path| {
        remove(path, keep);
        gone(volume, path)
    })
}

/// Delete a file, but never the file `keep`. A file without a known identity also stays.
pub fn remove(path: &Path, keep: Option<Identity>) {
    if keep.is_none() || identify(path).is_ok_and(|found| Some(found) != keep) {
        let _ = fs::remove_file(path);
    }
}

/// A name next to `target` that no other program uses
pub fn beside(target: &Path, kind: &str) -> PathBuf {
    append(target, &format!(".{:016x}.{kind}", crate::own_folder::random()))
}

/// A task can stop after it moved the old file aside. Bring the file back if no new file exists.
/// If a new file has different content, the old file can be the only copy. It gets a name that no task uses.
/// The record has the place of the old file and its first path. Return false if the record is still necessary.
pub fn recover(record: &[u8], keep: Option<Identity>) -> bool {
    let Some((volume, paths)) = read_record(record) else { return true };
    let [old, target] = &paths[..] else { return true };
    if missing(old) {
        return gone(volume, old);
    }
    if move_new(old, target).is_ok() {
        return true;
    }
    if matches!((fs::read(old), fs::read(target)), (Ok(a), Ok(b)) if a == b) {
        remove(old, keep);
        return gone(volume, old);
    }
    if missing(target) {
        return false;
    }
    for number in 1..1000 {
        let kept = append(target, &format!(".dime-old-{number}"));
        if move_new(old, &kept).is_ok() {
            return true;
        }
        if missing(&kept) {
            break;
        }
    }
    false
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
