//! The C interface of the 連打 search for LIME on Android and iOS. `lime_ld.h` describes it.
//!
//! Safety: the host keeps each input alive until the call returns, and it uses a session only before `lime_ld_close`.
//! The callbacks must not throw.
use crate::check::text;
use crate::codes::{Column, Row, Word};
use crate::failure::{Code, Failure, Result, fail};
use crate::keys::Keyboard;
use crate::ld::table::Tables;
use crate::ld::{Found, HOST, HOST_BUSY, Host, HostRow, Options as Settings, Session, Stop};
use crate::lime_files::{FileResult, INTERNAL, Utf8};
use crate::selection::tail;
use crate::sqlite;
use crate::typing::{self, Refusal, Typing};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};

/// The longest permitted code of one character
const LONGEST: i32 = 64;
/// The answers of the callback. Each other number is an error.
const ANSWER_OK: i32 = 0;
const ANSWER_BUSY: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostRowView {
    asked: usize,
    code: Utf8,
    word: Utf8,
    used: i32,
}

/// The rows of one request. The host sees only a pointer.
pub struct Answer {
    count: usize,
    rows: Vec<HostRow>,
    bad: bool,
}

type Read = unsafe extern "C" fn(*mut c_void, i32, *const Utf8, usize, *mut Answer) -> i32;

#[repr(C)]
pub struct Options {
    database: Utf8,
    phonetic: i32,
    keyboard: i32,
    build: i32,
    longest_code: i32,
    longest_code3r: i32,
    read: Option<Read>,
    context: *mut c_void,
    quick: i32,
    near: i32,
}

/// The options of a session that reads the table itself
#[repr(C)]
pub struct TableOptions {
    database: Utf8,
    table: Utf8,
    keyboard: i32,
    build: i32,
    quick: i32,
    sort: i32,
    near: i32,
}

#[repr(C)]
pub struct View {
    text: Utf8,
    cuts: *const i32,
    cut_count: usize,
    keys: i32,
    source: u32,
    flags: u32,
    code: Utf8,
}

type Visit = unsafe extern "C" fn(*mut c_void, *const View, usize);

struct Caller {
    read: Read,
    context: *mut c_void,
    /// 1: the host knows the request for longer and shorter codes. 2: also the one for all characters with a longer code. An older
    /// callback would give an error for them.
    near: i32,
    /// The error number of the host
    error: i32,
}

impl Host for Caller {
    fn read(&mut self, column: Column, codes: &[Word]) -> crate::entry::Result<Vec<HostRow>> {
        if column == Column::Near && self.near == 0 || column == Column::Begun && self.near != 2 {
            return Ok(Vec::new());
        }
        let codes: Vec<String> = codes.iter().map(|code| String::from_utf16_lossy(code)).collect();
        let views: Vec<Utf8> = codes.iter().map(|code| Utf8::view(code)).collect();
        let column = match column {
            Column::Code => 0,
            Column::Code3r => 1,
            Column::Near => 2,
            Column::Readings => 3,
            Column::Begun => 4,
        };
        let mut answer = Answer { count: codes.len(), rows: Vec::new(), bad: false };
        self.error = unsafe { (self.read)(self.context, column, views.as_ptr(), views.len(), &mut answer) };
        // A row with an error makes the answer incomplete, also if the host does not look at the result.
        match self.error {
            ANSWER_OK if !answer.bad => Ok(answer.rows),
            ANSWER_BUSY => Err(HOST_BUSY),
            _ => Err(HOST),
        }
    }
}

/// Where the rows of the table come from
enum Origin {
    Caller(Caller),
    Table(Tables),
}

impl Origin {
    fn error(&self) -> i32 {
        if let Self::Caller(caller) = self { caller.error } else { 0 }
    }
}

impl Host for Origin {
    fn read(&mut self, column: Column, codes: &[Word]) -> crate::entry::Result<Vec<HostRow>> {
        match self {
            Self::Caller(caller) => caller.read(column, codes),
            Self::Table(table) => table.read(column, codes),
        }
    }

    fn near(&mut self, keys: &Word, most: usize) -> crate::entry::Result<(Vec<HostRow>, bool)> {
        match self {
            Self::Caller(caller) => Ok((caller.read(Column::Near, std::slice::from_ref(keys))?, true)),
            Self::Table(table) => table.near(keys, most),
        }
    }

    fn phonetic_near(&mut self, keys: &Word, meanings: &[Word], most: usize) -> crate::entry::Result<(Vec<HostRow>, bool)> {
        match self {
            Self::Caller(_) => self.near(keys, most),
            Self::Table(table) => table.phonetic_near(keys, meanings, most),
        }
    }

    fn longer_without_tones(&mut self, typed: &Word, codes: &[Word]) -> crate::entry::Result<Vec<HostRow>> {
        match self {
            Self::Caller(_) => Ok(self.near(typed, usize::MAX)?.0),
            Self::Table(table) => table.longer_without_tones(typed, codes),
        }
    }

    fn rows_of_codes(&mut self, codes: &[Word]) -> crate::entry::Result<Vec<HostRow>> {
        match self {
            Self::Caller(caller) => {
                let mut rows = caller.read(Column::Code, codes)?;
                rows.sort_by_key(|one| one.asked);
                Ok(rows)
            }
            Self::Table(table) => table.rows_of_codes(codes),
        }
    }

    fn ranks(&mut self, codes: &[&[u16]]) -> crate::entry::Result<Option<Vec<(i32, i32)>>> {
        match self {
            Self::Caller(_) => Ok(None),
            Self::Table(table) => table.ranks(codes),
        }
    }

    fn lime_shorter(&mut self, codes: &[Word], toned: bool) -> crate::entry::Result<Option<Vec<Word>>> {
        match self {
            Self::Caller(_) => Ok(None),
            Self::Table(table) => table.lime_shorter(codes, toned),
        }
    }

    fn lime_dual(&mut self, keyboard: Keyboard, keys: &[u16]) -> crate::entry::Result<Option<Vec<HostRow>>> {
        match self {
            Self::Caller(_) => Ok(None),
            Self::Table(table) => table.lime_dual(keyboard, keys),
        }
    }

    fn lime_front(&self) -> bool {
        matches!(self, Self::Table(_))
    }

    fn has_code(&mut self, code: &[u16]) -> crate::entry::Result<bool> {
        match self {
            Self::Caller(_) => Ok(true),
            Self::Table(table) => table.has_code(code),
        }
    }

    fn has_near(&self) -> bool {
        match self {
            Self::Caller(caller) => caller.near != 0,
            Self::Table(table) => table.has_near(),
        }
    }

    fn lime_order(&mut self, code: &[u16]) -> crate::entry::Result<Vec<HostRow>> {
        match self {
            Self::Caller(_) => Ok(Vec::new()),
            Self::Table(table) => table.lime_order(code),
        }
    }

    fn phrases(&mut self, keys: &[u16], starts: &[Word], count: usize) -> crate::entry::Result<Vec<HostRow>> {
        match self {
            Self::Caller(_) => Ok(Vec::new()),
            Self::Table(table) => table.phrases(keys, starts, count),
        }
    }

    fn removes_tones(&self) -> bool {
        matches!(self, Self::Caller(_))
    }

    fn refresh(&mut self, told: i32, longest: usize) -> crate::entry::Result<(i32, usize)> {
        match self {
            Self::Caller(caller) => caller.refresh(told, longest),
            Self::Table(table) => table.refresh(told, longest),
        }
    }
}

/// A session and the parts that other threads can change. The pointer of the host counts as one owner, see `keep`.
pub struct Ld {
    /// The thread that uses `inner` now
    owner: Mutex<Option<ThreadId>>,
    /// The number of the last change in the upper half, and the longest code in the lower half
    table: AtomicU64,
    phonetic: bool,
    /// lime-core reads the table, so the host does not tell the longest code.
    own: bool,
    quick: i32,
    /// The most results of a list. 0 is no limit.
    most: AtomicI32,
    /// The list has only rows of the table.
    rows_only: AtomicBool,
    stop: Stop,
    /// The keys and the picks. Hold this lock only for a moment, and never together with a wait for `inner`.
    pub(crate) typing: Mutex<Typing>,
    /// `lime_ld_close` empties it.
    inner: Mutex<Option<(Session, Origin)>>,
}

/// One call that uses the session. A call of another thread waits for its end.
struct Use<'a> {
    owner: &'a Mutex<Option<ThreadId>>,
    inner: Option<MutexGuard<'a, Option<(Session, Origin)>>>,
}

/// The parts that a panic cannot leave incomplete
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Ld {
    /// A call from the callback of the same session would wait for itself, so it is an error.
    fn outside(&self) -> Result<()> {
        if *lock(&self.owner) == Some(thread::current().id()) { fail(Code::Argument, "callback") } else { Ok(()) }
    }
}

impl<'a> Use<'a> {
    fn new(ld: &'a Ld) -> Result<Self> {
        ld.outside()?;
        let inner = ld.inner.lock().unwrap_or_else(|error| {
            // A panic can leave the search incomplete. Start it again.
            let mut inner = error.into_inner();
            if let Some(inner) = inner.as_mut() {
                inner.0.end_input();
            }
            ld.inner.clear_poison();
            inner
        });
        if inner.is_none() {
            return fail(Code::Argument, "session");
        }
        *lock(&ld.owner) = Some(thread::current().id());
        Ok(Self { owner: &ld.owner, inner: Some(inner) })
    }

    fn inner(&mut self) -> &mut (Session, Origin) {
        self.inner.as_mut().and_then(|inner| inner.as_mut()).expect("a session in use is open")
    }
}

impl Drop for Use<'_> {
    fn drop(&mut self) {
        *lock(self.owner) = None;
        self.inner = None;
    }
}

pub(crate) fn run(work: impl FnOnce() -> Result<()>) -> FileResult {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(())) => FileResult { code: 0, sqlite: 0 },
        Ok(Err(Failure { code, sqlite, .. })) => FileResult { code: code as i32, sqlite },
        Err(_) => FileResult { code: INTERNAL, sqlite: 0 },
    }
}

pub(crate) unsafe fn session<'a>(ld: *const Ld) -> Result<&'a Ld> {
    unsafe { ld.as_ref() }.map_or_else(|| fail(Code::Argument, "session"), Ok)
}

/// The same for a function that uses the session after a callback. The host can close the session there, so the function is also an
/// owner until its end.
unsafe fn keep(ld: *const Ld) -> Result<Arc<Ld>> {
    unsafe {
        session(ld)?;
        Arc::increment_strong_count(ld);
        Ok(Arc::from_raw(ld))
    }
}

/// The longest code in the column that the session uses
fn longest(phonetic: bool, code: i32, code3r: i32) -> Result<u64> {
    let used = if phonetic { code3r } else { code };
    if (1..=LONGEST).contains(&used) { Ok(used as u64) } else { fail(Code::Argument, "longest") }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_sqlite_version(version: *mut i32) -> FileResult {
    run(|| {
        let found = sqlite::version()?;
        if !version.is_null() {
            unsafe { version.write(found) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_open(options: *const Options, output: *mut *mut Ld) -> FileResult {
    run(|| {
        let (Some(options), false) = (unsafe { options.as_ref() }, output.is_null()) else {
            return fail(Code::Argument, "options");
        };
        unsafe { output.write(std::ptr::null_mut()) };
        let Some(read) = options.read else { return fail(Code::Argument, "read") };
        let keyboard = keyboard(options.keyboard, options.phonetic != 0)?;
        let phonetic = options.phonetic != 0;
        let longest = longest(phonetic, options.longest_code, options.longest_code3r)?;
        sqlite::version()?;
        let database = options.database.path()?;
        // A host that reads its own table is a desktop.
        let settings = Settings { phonetic, keyboard, build: options.build != 0, quick: options.quick != 0, more_keys_first: true };
        let ld = start(text(&database)?, settings, longest, Origin::Caller(Caller { read, context: options.context, near: options.near, error: 0 }))?;
        unsafe { output.write(Arc::into_raw(Arc::new(ld)).cast_mut()) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_open_table(options: *const TableOptions, output: *mut *mut Ld) -> FileResult {
    run(|| {
        let (Some(options), false) = (unsafe { options.as_ref() }, output.is_null()) else {
            return fail(Code::Argument, "options");
        };
        unsafe { output.write(std::ptr::null_mut()) };
        let name = options.table.text("table")?;
        let keyboard = keyboard(options.keyboard, name == "phonetic")?;
        sqlite::version()?;
        let database = options.database.path()?;
        let database = text(&database)?;
        let Some(table) = Tables::open(database, name, options.sort != 0, options.near != 0)? else { return fail(Code::Argument, "table") };
        // The phones have the sorted list.
        let more_keys_first = options.sort == 0 || name == "dayi";
        let settings = Settings { phonetic: table.is_phonetic(), keyboard, build: options.build != 0, quick: options.quick != 0, more_keys_first };
        let ld = start(database, settings, table.longest() as u64, Origin::Table(table))?;
        unsafe { output.write(Arc::into_raw(Arc::new(ld)).cast_mut()) };
        Ok(())
    })
}

fn keyboard(number: i32, phonetic: bool) -> Result<Keyboard> {
    Ok(match number {
        0 => Keyboard::Standard,
        1 => Keyboard::Eten,
        2 => Keyboard::Symbols,
        3 => Keyboard::Plain,
        4 if phonetic => Keyboard::Hsu,
        5 if phonetic => Keyboard::Eten26,
        _ => return fail(Code::Argument, "keyboard"),
    })
}

fn start(database: &str, settings: Settings, longest: u64, origin: Origin) -> Result<Ld> {
    let settings = Settings { quick: settings.quick && !settings.keyboard.dual(), ..settings };
    let session = Session::open(database, settings, longest as usize);
    // SQLite has the general error 1 for a file without the table.
    let mut session = session.or_else(|error| if error == 1 { fail(Code::OtherSchema, "ngram") } else { Err(error.into()) })?;
    let generation = session.generation()?;
    let quick = match (settings.phonetic && settings.quick, session.quick()) {
        (false, _) => QUICK_OFF,
        (_, true) => QUICK_READY,
        _ => QUICK_NO_INDEX,
    };
    Ok(Ld {
        owner: Mutex::new(None),
        table: AtomicU64::new(longest),
        phonetic: settings.phonetic,
        own: matches!(origin, Origin::Table(_)),
        quick,
        most: AtomicI32::new(0),
        rows_only: AtomicBool::new(false),
        stop: Stop::default(),
        typing: Mutex::new(Typing::new(settings.phonetic, generation)),
        inner: Mutex::new(Some((session, origin))),
    })
}

/// The states of 快拼
const QUICK_OFF: i32 = 0;
const QUICK_READY: i32 = 1;
const QUICK_NO_INDEX: i32 = 2;

/// The state stays the same for the whole session, so this function never waits.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_ld_quick(ld: *const Ld, state: *mut i32) -> FileResult {
    run(|| {
        let ld = unsafe { session(ld) }?;
        if state.is_null() {
            return fail(Code::Argument, "state");
        }
        unsafe { state.write(ld.quick) };
        Ok(())
    })
}

/// It never waits, and it counts from the next search.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_ld_limit(ld: *const Ld, most: i32) -> FileResult {
    run(|| {
        let ld = unsafe { session(ld) }?;
        if most < 0 {
            return fail(Code::Argument, "most");
        }
        ld.most.store(most, Ordering::Release);
        Ok(())
    })
}

/// It never waits, and it counts from the next search.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_ld_rows_only(ld: *const Ld, only: i32) -> FileResult {
    run(|| {
        unsafe { session(ld) }?.rows_only.store(only != 0, Ordering::Release);
        Ok(())
    })
}

/// The host calls this function in its callback.
#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_rows(answer: *mut Answer, rows: *const HostRowView, count: usize) -> FileResult {
    run(|| {
        let Some(answer) = (unsafe { answer.as_mut() }) else { return fail(Code::Argument, "answer") };
        if count == 0 {
            return Ok(());
        }
        let add = |answer: &mut Answer| -> Result<()> {
            if rows.is_null() || count > isize::MAX as usize / size_of::<HostRowView>() {
                return fail(Code::Argument, "rows");
            }
            for row in unsafe { std::slice::from_raw_parts(rows, count) } {
                if row.asked >= answer.count {
                    return fail(Code::Argument, "asked");
                }
                let wide = |text: &Utf8| {
                    if text.is_empty() { Ok(Word::new()) } else { text.text("row").map(|t| t.encode_utf16().collect()) }
                };
                let content = Row { code: wide(&row.code)?, word: wide(&row.word)? };
                answer.rows.push(HostRow { asked: row.asked, row: content, used: row.used != 0 });
            }
            Ok(())
        };
        add(answer).inspect_err(|_| answer.bad = true)
    })
}

/// Search for these keys. The numbers are the state of the table and the generation that the list belongs to.
fn search(ld: &Ld, stop: Stop, keys: &str, before: Word) -> Result<(u64, i32, Vec<Found>)> {
    let mut busy = Use::new(ld)?;
    // Read the number before the rows. A change during the search thus starts the next search again.
    let table = ld.table.load(Ordering::Acquire);
    let (session, caller) = busy.inner();
    session.most = match ld.most.load(Ordering::Acquire) {
        0 => usize::MAX,
        most => most as usize,
    };
    session.before = before;
    session.rows_only = ld.rows_only.load(Ordering::Acquire);
    let found = session.search(caller, (table >> 32) as i32, table as u32 as usize, stop, keys).or_else(|error| {
        match error {
            HOST => Err(Failure { code: Code::Host, sqlite: caller.error(), detail: "callback".into() }),
            HOST_BUSY => fail(Code::Busy, "callback"),
            _ => Err(error.into()),
        }
    })?;
    if ld.table.load(Ordering::Acquire) != table {
        return fail(Code::Outdated, "table");
    }
    Ok((table, session.searched_generation(), found))
}

/// Give the list to the host. No lock is active, so the host can call each function here.
unsafe fn give(found: &[Found], visit: Visit, context: *mut c_void) {
    let texts: Vec<String> = found.iter().map(|one| String::from_utf16_lossy(&one.text)).collect();
    let codes: Vec<String> = found.iter().map(|one| String::from_utf16_lossy(&one.code)).collect();
    let cuts: Vec<Vec<i32>> = found.iter().map(|one| one.cuts.iter().map(|&n| n as i32).collect()).collect();
    let list: Vec<View> = found
        .iter()
        .zip(texts.iter().zip(&codes).zip(&cuts))
        .map(|(one, ((text, code), cuts))| View {
            text: Utf8::view(text),
            cuts: cuts.as_ptr(),
            cut_count: cuts.len(),
            keys: one.keys as i32,
            source: one.source,
            flags: one.flags,
            code: Utf8::view(code),
        })
        .collect();
    unsafe { visit(context, list.as_ptr(), list.len()) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_search(ld: *const Ld, keys: Utf8, visit: Option<Visit>, context: *mut c_void) -> FileResult {
    run(|| {
        let ld = unsafe { session(ld) }?;
        let Some(visit) = visit else { return fail(Code::Argument, "visit") };
        let keys = if keys.is_empty() { "" } else { keys.text("keys")? };
        // A stop that comes while this call waits for another search is also valid.
        let stop = ld.stop.now();
        let before = lock(&ld.typing).before().to_vec();
        let (_, generation, found) = search(ld, stop, keys, before)?;
        lock(&ld.typing).saw(generation);
        unsafe { give(&found, visit, context) };
        Ok(())
    })
}

impl From<Refusal> for Failure {
    fn from(refusal: Refusal) -> Self {
        let (code, detail) = match refusal {
            Refusal::Outdated => (Code::Outdated, "revision"),
            Refusal::Unknown => (Code::Argument, "pick"),
            Refusal::Waiting => (Code::Argument, "confirm"),
        };
        Self { code, sqlite: 0, detail: detail.into() }
    }
}

/// Change the keys or the picks, and give the new revision.
unsafe fn typed(ld: *const Ld, revision: *mut u64, work: impl FnOnce(&mut Typing) -> std::result::Result<u64, Refusal>) -> FileResult {
    run(|| {
        let ld = unsafe { session(ld) }?;
        let new = work(&mut lock(&ld.typing))?;
        if !revision.is_null() {
            unsafe { revision.write(new) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_key(ld: *const Ld, keys: Utf8, revision: *mut u64) -> FileResult {
    let keys = match keys.text("keys") {
        Ok(keys) if !keys.is_empty() && keys.bytes().all(|key| (b' '..=b'~').contains(&key)) => keys,
        _ => return run(|| fail(Code::Argument, "keys")),
    };
    unsafe { typed(ld, revision, |typing| typing.key(keys)) }
}

/// The number of Chinese characters before the input that the search uses
const BEFORE: usize = 8;

/// Set the text before the input. It never waits, and it counts from the next search. No message contains the text.
#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_before(ld: *const Ld, text: Utf8, revision: *mut u64) -> FileResult {
    let text = if text.is_empty() { Ok("") } else { text.text("text") };
    let wide: Word = text.as_ref().map_or_else(|_| Word::new(), |text| text.encode_utf16().collect());
    // An incorrect text also removes the old one, because that one is not before the input any more.
    let result = unsafe { typed(ld, revision, |typing| Ok(typing.set_before(tail(&wide, BEFORE)))) };
    if text.is_err() { run(|| fail(Code::Argument, "text")) } else { result }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_backspace(ld: *const Ld, revision: *mut u64) -> FileResult {
    unsafe { typed(ld, revision, Typing::backspace) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_results(ld: *const Ld, visit: Option<Visit>, context: *mut c_void, revision: *mut u64) -> FileResult {
    run(|| {
        let ld = &*unsafe { keep(ld) }?;
        let (Some(visit), false) = (visit, revision.is_null()) else { return fail(Code::Argument, "visit") };
        let stop = ld.stop.now();
        let (now, keys, before) = {
            let typing = lock(&ld.typing);
            (typing.revision(), typing.keys().to_string(), typing.before().to_vec())
        };
        let (table, generation, found) = search(ld, stop.clone(), &keys, before)?;
        lock(&ld.typing).show(now, table, generation, found.clone())?;
        unsafe { revision.write(now) };
        unsafe { give(&found, visit, context) };
        // The user has the list now, so this work delays only the return of this function. `lime_ld_cancel` stops it, but a new key does
        // not. Without a result, no phrase loses uses. After a close in the callback, the revision is another one.
        if lock(&ld.typing).needs_plain(now) {
            let mut busy = Use::new(ld)?;
            let (session, caller) = busy.inner();
            if let Ok(Some(first)) = session.first_without_text(caller, stop, &keys) {
                lock(&ld.typing).without_text(now, first);
            }
        }
        Ok(())
    })
}

/// The effect of a pick
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edit {
    action: u64,
    pub(crate) keys: i32,
    pub(crate) rest: i32,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_pick(ld: *const Ld, revision: u64, index: usize, edit: *mut Edit) -> FileResult {
    run(|| {
        let ld = unsafe { session(ld) }?;
        if edit.is_null() {
            return fail(Code::Argument, "edit");
        }
        let typing::Edit { action, keys, rest } = lock(&ld.typing).pick(revision, ld.table.load(Ordering::Acquire), index)?;
        unsafe { edit.write(Edit { action, keys: keys as i32, rest: rest as i32 }) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_confirm(ld: *const Ld, action: u64, applied: i32, revision: *mut u64) -> FileResult {
    unsafe { typed(ld, revision, |typing| typing.confirm(action, applied != 0)) }
}

/// Stop the searches that started before this call. It never waits.
#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_cancel(ld: *const Ld) -> FileResult {
    run(|| {
        unsafe { session(ld) }?.stop.ask();
        Ok(())
    })
}

/// This function never waits. It can run at the same time as a search, also in the callback.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_ld_table_changed(ld: *const Ld, longest_code: i32, longest_code3r: i32) -> FileResult {
    run(|| {
        let ld = unsafe { session(ld) }?;
        let longest = if ld.own { 1 } else { longest(ld.phonetic, longest_code, longest_code3r)? };
        let mut old = ld.table.load(Ordering::Acquire);
        loop {
            let next = ((old >> 32).wrapping_add(1) << 32) | longest;
            match ld.table.compare_exchange(old, next, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(now) => old = now,
            }
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_end_input(ld: *const Ld) -> FileResult {
    run(|| {
        let ld = unsafe { session(ld) }?;
        ld.outside()?;
        // The keys end at once. The memory of a search waits for its end.
        lock(&ld.typing).end();
        let mut busy = Use::new(ld)?;
        let session = &mut busy.inner().0;
        session.end_input();
        // A host can use the session only for the learning. Without this number, its batches stay old after a reset. An
        // error has no effect here, because the next search reads the number too.
        if let Ok(generation) = session.generation() {
            lock(&ld.typing).saw(generation);
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_ld_close(ld: *mut Ld, dropped: *mut usize) -> FileResult {
    run(|| {
        let mut lost = 0;
        if !ld.is_null() {
            // A callback for rows cannot free the session that calls it. The callback with the list can, see `keep`. The connection ends
            // here in each case, so the host can delete the file.
            let mut busy = Use::new(unsafe { session(ld) }?)?;
            let content = busy.inner.as_mut().and_then(|inner| inner.take());
            drop(busy);
            drop(content);
            let mut typing = lock(unsafe { &(*ld).typing });
            typing.end();
            let (ended, earlier) = typing.take_ended();
            lost = ended.len() + earlier;
        }
        if !dropped.is_null() {
            unsafe { dropped.write(lost) };
        }
        if ld.is_null() {
            return Ok(());
        }
        drop(unsafe { Arc::from_raw(ld) });
        Ok(())
    })
}

#[cfg(test)]
pub(crate) mod tests;
