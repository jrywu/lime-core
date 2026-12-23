//! The C interface for backup and restore. All text uses UTF-16 code units.
//!
//! Safety: the host keeps each input alive until the call returns. The report callback must not
//! throw. The host closes each restore one time.
use crate::dbserver::{self, Failure, Item, Part, Prepared, Profile, Status};
use crate::model_ffi::{Text, boundary};
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::null_mut;

/// The value after the last value of `dbserver::Code`: an internal error.
const INTERNAL: i32 = 100;

#[repr(C)]
struct HostFile {
    part: i32,
    role: Text,
    name: Text,
    path: Text,
}

#[repr(C)]
struct HostProfile {
    database: Text,
    legacy: Text,
    seed: Text,
    safety: Text,
    installed: Text,
    product: Text,
    version: Text,
    files: *const HostFile,
    file_count: usize,
    supplied: *const Text,
    supplied_count: usize,
}

type Callback = unsafe extern "C" fn(*mut c_void, i32, i32, Text, Text);

fn string(text: &Text) -> String {
    String::from_utf16_lossy(text.units())
}

fn path(text: &Text) -> PathBuf {
    OsString::from_wide(text.units()).into()
}

unsafe fn slice<'a, T>(data: *const T, count: usize) -> &'a [T] {
    if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(data, count) } }
}

impl HostProfile {
    fn read(&self) -> Profile {
        Profile {
            database: path(&self.database),
            legacy: path(&self.legacy),
            seed: path(&self.seed),
            safety: path(&self.safety),
            installed: path(&self.installed),
            product: string(&self.product),
            version: string(&self.version),
            supplied: unsafe { slice(self.supplied, self.supplied_count) }.iter().map(string).collect(),
            items: unsafe { slice(self.files, self.file_count) }
                .iter()
                .map(|file| Item {
                    part: if file.part == Part::Settings as i32 { Part::Settings } else { Part::Table },
                    role: string(&file.role),
                    name: string(&file.name),
                    path: path(&file.path),
                })
                .collect(),
        }
    }
}

struct Reporter(Callback, *mut c_void);

impl Reporter {
    fn send(&self, part: Part, status: Status, name: &str, detail: &str) {
        let name: Vec<_> = name.encode_utf16().collect();
        let detail: Vec<_> = detail.encode_utf16().collect();
        unsafe { (self.0)(self.1, part as i32, status as i32, Text::view(&name), Text::view(&detail)) };
    }

    fn code(&self, result: dbserver::Result<()>) -> i32 {
        match result {
            Ok(()) => 0,
            Err(Failure { code, detail, .. }) => {
                self.send(Part::Package, Status::Failed, "", &detail);
                code as i32
            }
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_backup_create(
    profile: &HostProfile,
    output: Text,
    report: Callback,
    context: *mut c_void,
) -> i32 {
    boundary(INTERNAL, || {
        let report = Reporter(report, context);
        let mut send = |part, status, name: &str, detail: &str| report.send(part, status, name, detail);
        report.code(dbserver::backup(&profile.read(), &path(&output), &mut send))
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_restore_open(
    profile: &HostProfile,
    input: Text,
    report: Callback,
    context: *mut c_void,
    code: &mut i32,
) -> *mut Prepared {
    *code = INTERNAL;
    boundary(null_mut(), || {
        let report = Reporter(report, context);
        match Prepared::open(profile.read(), &path(&input)) {
            Ok(prepared) => {
                prepared.describe(&mut |part, status, name, detail| report.send(part, status, name, detail));
                *code = 0;
                Box::into_raw(Box::new(prepared))
            }
            Err(e) => {
                *code = report.code(Err(e));
                null_mut()
            }
        }
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_restore_apply(
    restore: &mut Prepared,
    report: Callback,
    context: *mut c_void,
) -> i32 {
    boundary(INTERNAL, || {
        let report = Reporter(report, context);
        let mut send = |part, status, name: &str, detail: &str| report.send(part, status, name, detail);
        report.code(restore.apply(&mut send))
    })
}

/// This function also deletes the private temporary folder.
#[unsafe(no_mangle)]
unsafe extern "C" fn lime_restore_close(restore: *mut Prepared) {
    if !restore.is_null() {
        boundary((), || drop(unsafe { Box::from_raw(restore) }));
    }
}
