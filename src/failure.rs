//! The results of the maintenance functions. The numbers are a part of the C interface.
use crate::common;
use crate::merge::pairs::{NEWER, OLDER};
use crate::sqlite::OLD;
use std::io;

/// The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(all(windows, feature = "continuous")), allow(dead_code))]
pub enum Code {
    /// Another backup, restore, or import is active.
    Busy = 1,
    NoDatabase,
    Io,
    DiskFull,
    NotBackup,
    Damaged,
    Newer,
    Unsafe,
    TooLarge,
    /// The database belongs to a different product.
    OtherSchema,
    /// An application kept the database in use.
    DatabaseBusy,
    Sqlite,
    /// The selected file is one of the live files.
    LivePath,
    /// The upgrade needs the supplied database.
    Upgrade,
    /// The live database is damaged, or a restore would refuse it.
    LiveDatabase,
    /// The system does not permit a change of the database.
    ReadOnly,
    /// The host stopped the work.
    Cancelled,
    /// A path is empty, is not UTF-8, or occurs two times.
    Argument,
    /// Earlier versions refused a package of LIME 6 in a merge with this number. No function gives it now.
    #[allow(dead_code)]
    SameProduct,
    /// A restore or an import changed the generation.
    Outdated,
    /// Another process replaces the supplied rows of the database. This can need some minutes on a slow disk.
    Updating,
    /// A callback of the host returned an error. `sqlite` has the number of the host.
    Host,
    /// The SQLite library is older than the oldest version that lime-core can use.
    OldSqlite,
}

#[derive(Debug, PartialEq)]
pub struct Failure {
    pub code: Code,
    /// The result code of SQLite, or 0
    pub sqlite: i32,
    pub detail: String,
}

pub type Result<T> = std::result::Result<T, Failure>;

pub fn fail<T>(code: Code, detail: &str) -> Result<T> {
    Err(Failure {
        code,
        sqlite: 0,
        detail: detail.to_string(),
    })
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        let full = if cfg!(windows) {
            // ERROR_HANDLE_DISK_FULL, ERROR_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED
            matches!(error.raw_os_error(), Some(39 | 112 | 1295))
        } else {
            matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded)
        };
        Self {
            code: if full { Code::DiskFull } else { Code::Io },
            sqlite: 0,
            detail: error.to_string(),
        }
    }
}

impl From<i32> for Failure {
    fn from(error: i32) -> Self {
        let code = match error & 255 {
            5 | 6 => Code::DatabaseBusy,
            11 | 26 => Code::Damaged,
            13 => Code::DiskFull,
            21 => Code::Argument,
            8 => Code::ReadOnly,
            9 => Code::Cancelled,
            _ if error == NEWER => return Self { code: Code::Newer, sqlite: 0, detail: "lime_related_base".into() },
            _ if error == OLDER => return Self { code: Code::Newer, sqlite: 0, detail: "related".into() },
            _ if error == OLD => return Self { code: Code::OldSqlite, sqlite: 0, detail: "sqlite".into() },
            _ if error == common::OUTDATED => return Self { code: Code::Outdated, sqlite: 0, detail: String::new() },
            _ => Code::Sqlite,
        };
        Self {
            code,
            sqlite: error,
            detail: format!("SQLite {error}"),
        }
    }
}
