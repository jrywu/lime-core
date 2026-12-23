//! One maintenance task at a time for each user. Reading and learning do not use this lock.
//!
//! The lock is a file in the data folder. The holder opens it without sharing. Windows closes and
//! deletes it when the process ends, so an interrupted task cannot leave a lock behind.
use std::fs::{File, OpenOptions};
use std::io::{Error, Result};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

const NAME: &str = "maintenance.lock";
const GENERIC_WRITE: u32 = 0x4000_0000;
const DELETE: u32 = 0x0001_0000;
const DELETE_ON_CLOSE: u32 = 0x0400_0000;
// The second code occurs while Windows deletes the file of the previous holder.
const SHARING_VIOLATION: i32 = 32;
const ACCESS_DENIED: i32 = 5;

/// The lock ends when this value is dropped.
pub struct Lock {
    _file: File,
}

/// Get the lock for the data folder. Return `None` if another task holds it after `wait`.
pub fn lock(folder: &Path, wait: Duration) -> Result<Option<Lock>> {
    let end = Instant::now() + wait;
    loop {
        let result = OpenOptions::new()
            .access_mode(GENERIC_WRITE | DELETE)
            .write(true)
            .create(true)
            .share_mode(0)
            .custom_flags(DELETE_ON_CLOSE)
            .open(folder.join(NAME));
        match result {
            Ok(file) => return Ok(Some(Lock { _file: file })),
            Err(e) if busy(&e) && Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) if busy(&e) => return Ok(None),
            Err(e) => return Err(e),
        }
    }
}

fn busy(error: &Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(SHARING_VIOLATION | ACCESS_DENIED)
    )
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
        assert!(!folder.join(NAME).exists());
        assert!(lock(&folder.join("missing"), Duration::ZERO).is_err());
    }
}
