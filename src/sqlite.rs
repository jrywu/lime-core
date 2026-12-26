//! The SQLite provider. On Windows, each connection keeps `winsqlite3.dll` loaded until its last statement
//! closes. Apple systems link the system library. Android and Linux link an own copy, because the library
//! of Android is not public and can be too old.
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};

type Ptr = *mut c_void;
pub type Result<T> = std::result::Result<T, i32>;
const ROW: i32 = 100;
const DONE: i32 = 101;
const SQL_NULL: i32 = 5;
const TRANSIENT: isize = -1;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: Ptr, flags: u32) -> Ptr;
    fn GetProcAddress(module: Ptr, name: *const c_char) -> Ptr;
    fn FreeLibrary(module: Ptr) -> i32;
}

#[cfg(windows)]
struct Module(Ptr);

#[cfg(windows)]
impl Drop for Module {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

// The Windows SDK declares SQLITE_APICALL as stdcall on 32-bit Windows.
#[cfg(windows)]
macro_rules! provider {
    ($($(#[$meta:meta])* $name:ident($($arg:ty),*) -> $ret:ty;)+) => {
        struct Api {
            _module: Module,
            $($(#[$meta])* $name: unsafe extern "system" fn($($arg),*) -> $ret,)+
        }
        impl Api {
            fn load() -> Result<Self> {
                const SEARCH_SYSTEM32: u32 = 0x800;
                let name: Vec<_> = "winsqlite3.dll\0".encode_utf16().collect();
                let handle = unsafe { LoadLibraryExW(name.as_ptr(), null_mut(), SEARCH_SYSTEM32) };
                if handle.is_null() { return Err(1); }
                let module = Module(handle);
                $(
                    $(#[$meta])*
                    let $name = {
                    let symbol = concat!("sqlite3_", stringify!($name), "\0");
                    let address = unsafe { GetProcAddress(handle, symbol.as_ptr().cast()) };
                    if address.is_null() { return Err(1); }
                    unsafe { std::mem::transmute::<Ptr, unsafe extern "system" fn($($arg),*) -> $ret>(address) }
                    };
                )+
                Ok(Self { _module: module, $($(#[$meta])* $name,)+ })
            }
        }
    };
}

/// The names of the linked functions. The macro cannot put the prefix in front of a name.
#[cfg(not(windows))]
mod native {
    use super::{Ptr, c_char, c_void};
    #[cfg(not(target_vendor = "apple"))]
    use libsqlite3_sys as _;

    pub type Progress = Option<unsafe extern "C" fn(Ptr) -> i32>;

    #[cfg_attr(target_vendor = "apple", link(name = "sqlite3"))]
    unsafe extern "C" {
        pub fn sqlite3_open_v2(path: *const c_char, db: *mut Ptr, flags: i32, vfs: *const c_char) -> i32;
        pub fn sqlite3_close(db: Ptr) -> i32;
        pub fn sqlite3_prepare_v2(db: Ptr, sql: *const c_char, size: i32, stmt: *mut Ptr, tail: *mut *const c_char) -> i32;
        pub fn sqlite3_step(stmt: Ptr) -> i32;
        pub fn sqlite3_reset(stmt: Ptr) -> i32;
        pub fn sqlite3_finalize(stmt: Ptr) -> i32;
        pub fn sqlite3_bind_text16(stmt: Ptr, index: i32, text: *const c_void, size: i32, free: isize) -> i32;
        pub fn sqlite3_column_text16(stmt: Ptr, column: i32) -> *const u16;
        pub fn sqlite3_column_bytes16(stmt: Ptr, column: i32) -> i32;
        pub fn sqlite3_column_int(stmt: Ptr, column: i32) -> i32;
        pub fn sqlite3_column_double(stmt: Ptr, column: i32) -> f64;
        pub fn sqlite3_column_type(stmt: Ptr, column: i32) -> i32;
        pub fn sqlite3_progress_handler(db: Ptr, steps: i32, handler: Progress, context: Ptr);
        pub fn sqlite3_file_control(db: Ptr, name: *const c_char, operation: i32, value: Ptr) -> i32;
        #[cfg(test)]
        pub fn sqlite3_column_count(stmt: Ptr) -> i32;
    }
}

#[cfg(not(windows))]
macro_rules! linked {
    ($($(#[$meta:meta])* $name:ident = $symbol:ident($($arg:ty),*) -> $ret:ty;)+) => {
        struct Api { $($(#[$meta])* $name: unsafe extern "C" fn($($arg),*) -> $ret,)+ }
        impl Api {
            fn load() -> Result<Self> {
                Ok(Self { $($(#[$meta])* $name: native::$symbol,)+ })
            }
        }
    };
}

#[cfg(not(windows))]
linked! {
    open_v2 = sqlite3_open_v2(*const c_char, *mut Ptr, i32, *const c_char) -> i32;
    close = sqlite3_close(Ptr) -> i32;
    prepare_v2 = sqlite3_prepare_v2(Ptr, *const c_char, i32, *mut Ptr, *mut *const c_char) -> i32;
    step = sqlite3_step(Ptr) -> i32;
    reset = sqlite3_reset(Ptr) -> i32;
    finalize = sqlite3_finalize(Ptr) -> i32;
    bind_text16 = sqlite3_bind_text16(Ptr, i32, *const c_void, i32, isize) -> i32;
    column_text16 = sqlite3_column_text16(Ptr, i32) -> *const u16;
    column_bytes16 = sqlite3_column_bytes16(Ptr, i32) -> i32;
    column_int = sqlite3_column_int(Ptr, i32) -> i32;
    column_double = sqlite3_column_double(Ptr, i32) -> f64;
    column_type = sqlite3_column_type(Ptr, i32) -> i32;
    progress_handler = sqlite3_progress_handler(Ptr, i32, Progress, Ptr) -> ();
    file_control = sqlite3_file_control(Ptr, *const c_char, i32, Ptr) -> i32;
    #[cfg(test)]
    column_count = sqlite3_column_count(Ptr) -> i32;
}

#[cfg(windows)]
#[cfg(feature = "backup")]
type Progress = Option<unsafe extern "system" fn(Ptr) -> i32>;
#[cfg(not(windows))]
use native::Progress;

#[cfg(windows)]
provider! {
    open_v2(*const c_char, *mut Ptr, i32, *const c_char) -> i32;
    close(Ptr) -> i32;
    prepare_v2(Ptr, *const c_char, i32, *mut Ptr, *mut *const c_char) -> i32;
    step(Ptr) -> i32;
    reset(Ptr) -> i32;
    finalize(Ptr) -> i32;
    bind_text16(Ptr, i32, *const c_void, i32, isize) -> i32;
    column_text16(Ptr, i32) -> *const u16;
    column_bytes16(Ptr, i32) -> i32;
    column_int(Ptr, i32) -> i32;
    column_double(Ptr, i32) -> f64;
    column_type(Ptr, i32) -> i32;
    #[cfg(test)]
    column_count(Ptr) -> i32;
    #[cfg(feature = "backup")]
    backup_init(Ptr, *const c_char, Ptr, *const c_char) -> Ptr;
    #[cfg(feature = "backup")]
    backup_step(Ptr, i32) -> i32;
    #[cfg(feature = "backup")]
    backup_finish(Ptr) -> i32;
    #[cfg(feature = "backup")]
    errcode(Ptr) -> i32;
    #[cfg(feature = "backup")]
    progress_handler(Ptr, i32, Progress, Ptr) -> ();
    #[cfg(feature = "backup")]
    file_control(Ptr, *const c_char, i32, Ptr) -> i32;
}

fn check(code: i32) -> Result<()> {
    if code == 0 { Ok(()) } else { Err(code) }
}

pub struct Connection {
    api: Api,
    db: Ptr,
    prepared: HashMap<CString, Ptr>,
}

impl Connection {
    pub fn open(path: &str, read_only: bool) -> Result<Self> {
        // SQLITE_OPEN_READONLY or SQLITE_OPEN_READWRITE. Never create an empty database.
        Self::with_flags(path, if read_only { 1 } else { 2 })
    }

    /// Create a private copy target. Do not use this function for a live database.
    #[cfg(feature = "backup")]
    pub fn create(path: &str) -> Result<Self> {
        Self::with_flags(path, 6)
    }

    fn with_flags(path: &str, flags: i32) -> Result<Self> {
        let api = Api::load()?;
        let path = CString::new(path).map_err(|_| 14)?;
        let mut db = null_mut();
        // SQLITE_OPEN_URI permits a mode in the name of an attached file. No path of a host starts with "file:".
        let rc = unsafe { (api.open_v2)(path.as_ptr(), &mut db, flags | 0x40, null()) };
        let connection = Self {
            api,
            db,
            prepared: HashMap::new(),
        };
        check(rc)?;
        // The own copy of SQLite has foreign keys on. The other providers have them off, and LIME data can
        // have rows without their parent.
        #[cfg(not(windows))]
        connection.execute(c"PRAGMA foreign_keys=OFF", &[])?;
        Ok(connection)
    }

    /// Change the journal to one file that SQLite deletes after each transaction. Return false if another
    /// connection uses the file.
    #[cfg(feature = "backup")]
    pub fn delete_journal(&mut self) -> Result<bool> {
        // The library of Apple systems keeps the WAL file after the last connection closes. A later open
        // then uses the WAL again. SQLITE_FCNTL_PERSIST_WAL has the number 10.
        let mut keep = 0i32;
        unsafe { (self.api.file_control)(self.db, null(), 10, (&raw mut keep).cast()) };
        let mut stmt = self.query(c"PRAGMA journal_mode=DELETE", &[])?;
        Ok(stmt.next()? && String::from_utf16_lossy(&stmt.text(0)?) == "delete")
    }

    /// Ask the host during long statements if the work must continue.
    #[cfg(feature = "backup")]
    pub fn watch(&self) {
        #[cfg(windows)]
        unsafe extern "system" fn ask(_: Ptr) -> i32 {
            i32::from(crate::progress::again().is_err())
        }
        #[cfg(not(windows))]
        unsafe extern "C" fn ask(_: Ptr) -> i32 {
            i32::from(crate::progress::again().is_err())
        }
        // The number of steps of the SQLite machine between two calls. It is some milliseconds.
        const STEPS: i32 = 200_000;
        unsafe { (self.api.progress_handler)(self.db, STEPS, Some(ask), null_mut()) };
    }

    /// Close the file and return the result. Drop ignores an error.
    #[cfg(feature = "backup")]
    pub fn close(mut self) -> Result<()> {
        for (_, stmt) in self.prepared.drain() {
            unsafe { (self.api.finalize)(stmt) };
        }
        let db = std::mem::replace(&mut self.db, null_mut());
        check(unsafe { (self.api.close)(db) })
    }

    fn prepare(&self, sql: &CStr) -> Result<Ptr> {
        let mut raw = null_mut();
        check(unsafe { (self.api.prepare_v2)(self.db, sql.as_ptr(), -1, &mut raw, null_mut()) })?;
        if raw.is_null() {
            return Err(1);
        }
        Ok(raw)
    }

    /// Keep the statement for the next call. A text from a host must be in `values` and not in `sql`.
    pub fn query(&mut self, sql: &CStr, values: &[&[u16]]) -> Result<Statement<'_>> {
        let raw = if let Some(&raw) = self.prepared.get(sql) {
            raw
        } else {
            let raw = self.prepare(sql)?;
            self.prepared.insert(sql.to_owned(), raw);
            raw
        };
        let mut stmt = Statement {
            api: &self.api,
            raw,
            cached: true,
        };
        stmt.bind(values)?;
        Ok(stmt)
    }

    pub fn once(&self, sql: &CStr) -> Result<Statement<'_>> {
        Ok(Statement {
            api: &self.api,
            raw: self.prepare(sql)?,
            cached: false,
        })
    }

    pub fn number(&self, sql: &CStr) -> Result<i32> {
        let mut stmt = self.once(sql)?;
        if !stmt.next()? {
            return Err(1);
        }
        Ok(stmt.int(0))
    }

    pub fn execute(&self, sql: &CStr, values: &[&[u16]]) -> Result<()> {
        let mut stmt = self.once(sql)?;
        stmt.bind(values)?;
        stmt.finish()
    }

    pub fn write(&mut self, operation: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.execute(c"BEGIN IMMEDIATE", &[])?;
        let result = operation(self).and_then(|_| self.execute(c"COMMIT", &[]));
        if result.is_err() {
            let _ = self.execute(c"ROLLBACK", &[]);
        }
        result
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            for &stmt in self.prepared.values() {
                (self.api.finalize)(stmt);
            }
            if !self.db.is_null() {
                (self.api.close)(self.db);
            }
        }
    }
}

/// A copy of all pages of one database into another one, in one transaction of the target.
#[cfg(all(windows, feature = "backup"))]
pub struct DbCopy<'a> {
    api: &'a Api,
    raw: Ptr,
}

#[cfg(all(windows, feature = "backup"))]
impl<'a> DbCopy<'a> {
    pub fn new(from: &'a Connection, to: &'a mut Connection) -> Result<Self> {
        let main = c"main".as_ptr();
        let raw = unsafe { (to.api.backup_init)(to.db, main, from.db, main) };
        if raw.is_null() {
            return Err(unsafe { (to.api.errcode)(to.db) });
        }
        Ok(Self { api: &to.api, raw })
    }

    /// Lock the target, so no other program can write it until the end of the copy. The target does not change.
    pub fn lock(&mut self) -> Result<()> {
        match unsafe { (self.api.backup_step)(self.raw, 0) } {
            DONE => Ok(()), // The source is empty.
            rc => check(rc),
        }
    }

    /// Copy the pages. After a busy error, the caller can try again.
    pub fn run(&mut self) -> Result<()> {
        match unsafe { (self.api.backup_step)(self.raw, -1) } {
            DONE => Ok(()),
            rc => Err(rc),
        }
    }

    pub fn finish(mut self) -> Result<()> {
        let raw = std::mem::replace(&mut self.raw, null_mut());
        check(unsafe { (self.api.backup_finish)(raw) })
    }
}

#[cfg(all(windows, feature = "backup"))]
impl Drop for DbCopy<'_> {
    fn drop(&mut self) {
        // Without a complete copy, SQLite restores the previous pages of the target.
        if !self.raw.is_null() {
            unsafe { (self.api.backup_finish)(self.raw) };
        }
    }
}

pub struct Statement<'a> {
    api: &'a Api,
    raw: Ptr,
    cached: bool,
}

impl Statement<'_> {
    fn bind(&mut self, values: &[&[u16]]) -> Result<()> {
        for (i, text) in values.iter().enumerate() {
            let bytes = i32::try_from(std::mem::size_of_val(*text)).map_err(|_| 18)?;
            // TRANSIENT makes SQLite copy the buffer before this call returns.
            check(unsafe {
                (self.api.bind_text16)(
                    self.raw,
                    (i + 1) as i32,
                    text.as_ptr().cast(),
                    bytes,
                    TRANSIENT,
                )
            })?;
        }
        Ok(())
    }

    /// Run the statement again with other values.
    #[cfg(feature = "backup")]
    pub fn again(&mut self, values: &[&[u16]]) -> Result<()> {
        unsafe { (self.api.reset)(self.raw) };
        self.bind(values)?;
        self.finish()
    }

    pub fn next(&mut self) -> Result<bool> {
        match unsafe { (self.api.step)(self.raw) } {
            ROW => Ok(true),
            DONE => Ok(false),
            rc => Err(rc),
        }
    }

    pub fn finish(&mut self) -> Result<()> {
        while self.next()? {}
        Ok(())
    }

    #[cfg(test)]
    pub fn columns(&self) -> i32 {
        unsafe { (self.api.column_count)(self.raw) }
    }

    pub fn int(&self, column: i32) -> i32 {
        unsafe { (self.api.column_int)(self.raw, column) }
    }

    pub fn base(&self, column: i32) -> f64 {
        unsafe {
            if (self.api.column_type)(self.raw, column) == SQL_NULL {
                -100.0
            } else {
                (self.api.column_double)(self.raw, column)
            }
        }
    }

    pub fn text(&self, column: i32) -> Result<Vec<u16>> {
        self.units(column).map(<[u16]>::to_vec)
    }

    /// The text without a copy. It is valid until the next row.
    pub fn units(&self, column: i32) -> Result<&[u16]> {
        unsafe {
            let data = (self.api.column_text16)(self.raw, column);
            if data.is_null() {
                return Err(1);
            }
            let len = (self.api.column_bytes16)(self.raw, column) as usize / 2;
            Ok(std::slice::from_raw_parts(data, len))
        }
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.cached {
                (self.api.reset)(self.raw);
            } else {
                (self.api.finalize)(self.raw);
            }
        }
    }
}
