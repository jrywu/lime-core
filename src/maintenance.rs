//! One maintenance task at a time for each user. Reading and learning do not use this lock.
//!
//! The lock is a file in the data folder. On Windows, the holder opens it without sharing. Windows closes and
//! deletes it when the process ends, so an interrupted task cannot leave a lock behind.
//!
//! On the other systems, the holder has an advisory lock on the open file. The system releases it when the process ends. The file
//! stays. If a holder deleted it, two tasks could each lock a different file with the same name.
use std::fs::{File, OpenOptions};
use std::io::{Error, Result};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

const NAME: &str = "maintenance.lock";
/// This file is open while the holder of the lock changes the database to a new version.
const UPDATE: &str = "database-update.lock";
#[cfg(windows)]
const GENERIC_WRITE: u32 = 0x4000_0000;
#[cfg(windows)]
const DELETE: u32 = 0x0001_0000;
#[cfg(windows)]
const DELETE_ON_CLOSE: u32 = 0x0400_0000;
// The second code occurs while Windows deletes the file of the previous holder.
#[cfg(windows)]
const SHARING_VIOLATION: i32 = 32;
#[cfg(windows)]
const ACCESS_DENIED: i32 = 5;

/// The lock ends when this value is dropped.
pub struct Lock {
    _file: File,
}

/// Get the lock for the data folder. Return `None` if another task holds it after `wait`.
pub fn lock(folder: &Path, wait: Duration) -> Result<Option<Lock>> {
    let end = Instant::now() + wait;
    loop {
        match hold(folder, NAME) {
            Ok(lock) => return Ok(Some(lock)),
            Err(e) if busy(&e) && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) if busy(&e) => return Ok(None),
            Err(e) => return Err(e),
        }
    }
}

#[cfg(windows)]
fn hold(folder: &Path, name: &str) -> Result<Lock> {
    let file = OpenOptions::new()
        .access_mode(GENERIC_WRITE | DELETE)
        .write(true)
        .create(true)
        .share_mode(0)
        .custom_flags(DELETE_ON_CLOSE)
        .open(folder.join(name))?;
    Ok(Lock { _file: file })
}

#[cfg(unix)]
fn hold(folder: &Path, name: &str) -> Result<Lock> {
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(folder.join(name))?;
    file.try_lock()?;
    Ok(Lock { _file: file })
}

// A new process has a copy of each open file until it starts its program. The end of the file here does not release the lock
// for this copy, but `unlock` does.
#[cfg(unix)]
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self._file.unlock();
    }
}

/// Show other tasks that the holder of the lock updates the database. The work can continue without this mark.
pub fn mark_update(folder: &Path) -> Option<Lock> {
    hold(folder, UPDATE).ok()
}

/// The holder of the lock updates the database.
#[cfg(feature = "backup")]
pub fn updating(folder: &Path) -> bool {
    // A file without an owner can stay: always on Unix, and after a power failure on Windows. Windows deletes it with
    // this call.
    folder.join(UPDATE).exists() && hold(folder, UPDATE).is_err_and(|e| busy(&e))
}

#[cfg(windows)]
fn busy(error: &Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(SHARING_VIOLATION | ACCESS_DENIED)
    )
}

#[cfg(unix)]
fn busy(error: &Error) -> bool {
    error.kind() == std::io::ErrorKind::WouldBlock
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::Fixture;

    #[test]
    fn one_holder_at_a_time() {
        let tmp = Fixture::new();
        let folder = Path::new(&tmp.path("x")).parent().unwrap().to_path_buf();
        let held = lock(&folder, Duration::ZERO).unwrap().unwrap();
        assert!(lock(&folder, Duration::from_millis(20)).unwrap().is_none());
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| lock(&folder, Duration::from_secs(5)).unwrap().is_some());
            std::thread::sleep(Duration::from_millis(50));
            drop(held);
            assert!(waiting.join().unwrap());
        });
        assert_eq!(folder.join(NAME).exists(), cfg!(unix));
        assert!(lock(&folder.join("missing"), Duration::ZERO).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_of_the_file_in_a_new_process_does_not_keep_the_lock() {
        let tmp = Fixture::new();
        let folder = Path::new(&tmp.path("x")).parent().unwrap().to_path_buf();
        let held = lock(&folder, Duration::ZERO).unwrap().unwrap();
        let _copy = held._file.try_clone().unwrap();
        drop(held);
        assert!(lock(&folder, Duration::ZERO).unwrap().is_some());
    }
}
