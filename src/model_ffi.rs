//! Private ABI for the C++ Model owner. All buffers use UTF-16 code units.
//!
//! Safety: each live pointer comes from the matching open operation. One thread at a time uses
//! it. The C++ owner closes once, and keeps each input array alive until return. The functions
//! find a null pointer and an impossible length, and no other wrong pointer.
use crate::cj;
use crate::common;
use crate::dayi::{Import, Search, State};
use crate::dayi2::{self, Action, Key, Table};
use crate::emoji;
use crate::han::scores::{Scores, WORDS};
use crate::model::{Entry, Model, Rows};
use crate::next;
use crate::phrases::{self, Change, Method, Phrase};
use crate::reader::{self, Order, Source};
use crate::sqlite::Result;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Text {
    data: *const u16,
    len: usize,
}

impl Text {
    pub(crate) fn view(data: &[u16]) -> Self {
        Self {
            data: data.as_ptr(),
            len: data.len(),
        }
    }

    pub(crate) fn units(&self) -> &[u16] {
        // The adapter borrows a std::wstring for the entire operation.
        unsafe { slice(self.data, self.len) }
    }

    /// The path of a file. Windows permits a name that is not valid UTF-16. Another name would then open another file.
    fn path(&self) -> Option<String> {
        String::from_utf16(self.units()).ok()
    }
}

/// The host gave a null pointer or an impossible length. Nothing changed, so the model stays valid.
struct Misuse;

fn misuse() -> ! {
    // This is no error of the library, so it writes no message.
    std::panic::resume_unwind(Box::new(Misuse))
}

/// The value that the host must give. Call this function and the next two only inside `boundary` or `call`.
pub(crate) fn given<T>(value: Option<T>) -> T {
    value.unwrap_or_else(|| misuse())
}

fn possible<T>(data: *const T, count: usize) -> bool {
    !data.is_null() && data.is_aligned() && count <= isize::MAX as usize / size_of::<T>()
}

pub(crate) unsafe fn slice<'a, T>(data: *const T, count: usize) -> &'a [T] {
    match count {
        0 => &[],
        _ if !possible(data, count) => misuse(),
        _ => unsafe { std::slice::from_raw_parts(data, count) },
    }
}

pub(crate) unsafe fn slice_mut<'a, T>(data: *mut T, count: usize) -> &'a mut [T] {
    match count {
        0 => &mut [],
        _ if !possible(data, count) => misuse(),
        _ => unsafe { std::slice::from_raw_parts_mut(data, count) },
    }
}

#[repr(C)]
struct Pair {
    context: Text,
    word: Text,
}

#[repr(C)]
struct Row {
    word: Text,
    entry: Entry,
}

struct Batch {
    _storage: Rows,
    rows: Vec<Row>,
}

pub(crate) fn boundary<T>(fallback: T, operation: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or(fallback)
}

/// The same with another result for a mistake of the host
#[cfg(feature = "backup")]
pub(crate) fn boundary_or<T>(misuse: T, fallback: T, operation: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or_else(|cause| if cause.is::<Misuse>() { misuse } else { fallback })
}

// SQLite errors during a read invalidate the model. A failed write can be retried.
fn call(ptr: *mut Model, invalidate: bool, op: impl FnOnce(&mut Model) -> Result<()>) -> i32 {
    if ptr.is_null() {
        return 0;
    }
    let model = unsafe { &mut *ptr };
    if !model.valid {
        return 0;
    }
    match catch_unwind(AssertUnwindSafe(|| op(model))) {
        Ok(Ok(())) => 1,
        Ok(Err(_)) if !invalidate => 0,
        Err(cause) if cause.is::<Misuse>() => 0,
        _ => {
            model.valid = false;
            0
        }
    }
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_open(
    file: Text,
    seed: Text,
    read_only: i32,
    first_use: i32,
) -> *mut Model {
    boundary(null_mut(), || {
        let (Some(file), Some(seed)) = (file.path(), seed.path()) else { return null_mut() };
        Model::open(&file, &seed, read_only != 0, first_use != 0)
            .map(|model| Box::into_raw(Box::new(model)))
            .unwrap_or(null_mut())
    })
}

/// Upgrade a personal database to the common tables of DIME and LIME.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_upgrade(file: Text, seed: Text) -> i32 {
    boundary(0, || {
        let (Some(file), Some(seed)) = (file.path(), seed.path()) else { return 0 };
        match common::upgrade(&file, &seed) {
            Ok(false) => 1,
            Ok(true) => 2,
            Err(_) => 0,
        }
    })
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_close(ptr: *mut Model) {
    if !ptr.is_null() {
        boundary((), || drop(unsafe { Box::from_raw(ptr) }));
    }
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_valid(ptr: *mut Model) -> i32 {
    i32::from(!ptr.is_null() && unsafe { (*ptr).valid })
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_begin(ptr: *mut Model) -> i32 {
    call(ptr, false, Model::begin)
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_end(ptr: *mut Model) {
    if !ptr.is_null() {
        let model = unsafe { &mut *ptr };
        if !boundary(false, || model.end().is_ok()) {
            model.valid = false;
        }
    }
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_lookup(
    ptr: *mut Model,
    context: Text,
    word: Text,
    out: *mut Entry,
) -> i32 {
    call(ptr, true, |m| {
        let out = given((!out.is_null()).then_some(out));
        let entry = m.lookup(context.units(), word.units())?;
        unsafe { out.write(entry) };
        Ok(())
    })
}

// An empty result has no batch. Leave the output unchanged.
unsafe fn publish(mut storage: Rows, data: *mut *const Row, count: *mut usize) -> *mut Batch {
    if storage.is_empty() {
        return null_mut();
    }
    // Visitors may start a second scan. Each batch owns its strings independently.
    let rows: Vec<_> = storage
        .iter_mut()
        .map(|(word, entry)| {
            let len = word.len();
            word.push(0);
            Row {
                word: Text {
                    data: word.as_ptr(),
                    len,
                },
                entry: *entry,
            }
        })
        .collect();
    let result = Box::new(Batch {
        _storage: storage,
        rows,
    });
    unsafe {
        data.write(result.rows.as_ptr());
        count.write(result.rows.len());
    }
    Box::into_raw(result)
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_scan(
    ptr: *mut Model,
    context: Text,
    head: Text,
    complete: i32,
    data: *mut *const Row,
    count: *mut usize,
) -> *mut Batch {
    let mut batch = null_mut();
    if data.is_null() || count.is_null() {
        return batch;
    }
    call(ptr, complete == 0, |m| {
        let storage = if complete == 0 {
            m.scan(context.units(), head.units())?
        } else {
            #[cfg(feature = "model-tests")]
            {
                m.complete(head.units())?
            }
            #[cfg(not(feature = "model-tests"))]
            {
                return Err(1);
            }
        };
        batch = unsafe { publish(storage, data, count) };
        Ok(())
    });
    batch
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_free_rows(ptr: *mut Batch) {
    if !ptr.is_null() {
        boundary((), || drop(unsafe { Box::from_raw(ptr) }));
    }
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_generation(ptr: *mut Model) -> i32 {
    if ptr.is_null() { 0 } else { unsafe { (*ptr).generation } }
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_add(
    ptr: *mut Model,
    reading: Text,
    word: Text,
    generation: i32,
) -> i32 {
    call(ptr, false, |m| m.add(reading.units(), word.units(), generation))
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_learn(
    ptr: *mut Model,
    data: *const Pair,
    count: usize,
    word_count: usize,
    generation: i32,
) -> i32 {
    if count == 0 {
        return 0;
    }
    call(ptr, false, |m| {
        let input = unsafe { slice(data, count) };
        let values: Vec<_> = input
            .iter()
            .map(|p| (p.context.units(), p.word.units()))
            .collect();
        m.learn(&values, word_count, generation)
    })
}

#[repr(C)]
struct NextPair {
    word: Text,
    before: i32,
    uses: i32,
}

#[repr(C)]
struct NextWord {
    text: Text,
    before: i32,
    kind: i32,
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_next(
    ptr: *mut Model,
    text: Text,
    last: i32,
    own: *const NextPair,
    count: usize,
    limit: i32,
    visit: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *const NextWord, usize)>,
    context: *mut std::ffi::c_void,
) -> i32 {
    let Some(visit) = visit.filter(|_| last >= 0 && (0..=1000).contains(&limit) && (count == 0 || !own.is_null())) else { return 0 };
    let mut found = Vec::new();
    let done = call(ptr, false, |m| {
        let own = unsafe { slice(own, count) };
        // A pair with a wrong number belongs to no end of the text.
        let own: Vec<_> =
            own.iter().map(|one| next::Pair { word: one.word.units().to_vec(), before: one.before.max(0) as usize, uses: one.uses }).collect();
        // The text before the cursor can be a complete document. The search uses only its end.
        let most = next::CONTEXT.max((last as usize).min(next::LONGEST));
        let units = text.units();
        let start = units.len().saturating_sub(2 * most);
        // 0: no limit
        let limit = if limit == 0 { usize::MAX } else { limit as usize };
        found = m.next(&units[start..], last as usize, &own, limit)?;
        Ok(())
    });
    if done != 0 {
        let list: Vec<_> =
            found.iter().map(|one| NextWord { text: Text::view(&one.text), before: one.before as i32, kind: one.kind }).collect();
        unsafe { visit(context, list.as_ptr(), list.len()) };
    }
    done
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_next_typed(ptr: *mut Model, before: Text, word: Text, generation: i32) -> i32 {
    call(ptr, false, |m| m.typed_next(before.units(), word.units(), generation).map(drop))
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_next_picked(
    ptr: *mut Model,
    before: Text,
    characters: i32,
    word: Text,
    kind: i32,
    generation: i32,
) -> i32 {
    call(ptr, false, |m| m.picked_next(before.units(), characters.max(0) as usize, word.units(), kind, generation).map(drop))
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_sync(
    ptr: *mut Model,
    head: Text,
    data: *const Text,
    count: usize,
) -> i32 {
    call(ptr, false, |m| {
        let input = unsafe { slice(data, count) };
        let suffixes: Vec<_> = input.iter().map(Text::units).collect();
        m.sync(head.units(), &suffixes)
    })
}

unsafe fn pairs<'a>(data: *const Pair, count: usize) -> Vec<(&'a [u16], &'a [u16])> {
    unsafe { slice(data, count) }
        .iter()
        .map(|p| (p.context.units(), p.word.units()))
        .collect()
}

/// A new phrase, or a phrase that can be in the file.
type Make = fn(Method, &[(String, String)]) -> Option<Phrase>;

unsafe fn phrase(make: Make, method: i32, units: *const Pair, count: usize) -> Result<Phrase> {
    if units.is_null() || count > phrases::UNITS {
        return Err(phrases::MISUSE);
    }
    let units: Vec<_> = unsafe { pairs(units, count) }
        .iter()
        .map(|(key, ch)| (String::from_utf16_lossy(key), String::from_utf16_lossy(ch)))
        .collect();
    Method::from_number(method).and_then(|m| make(m, &units)).ok_or(phrases::MISUSE)
}

fn phrase_state(ptr: *mut Model, work: impl FnOnce(&mut Model) -> Result<phrases::State>) -> i32 {
    let mut state = -1;
    call(ptr, false, |m| {
        state = work(m)? as i32;
        Ok(())
    });
    state
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_phrase_add(
    ptr: *mut Model,
    method: i32,
    units: *const Pair,
    count: usize,
    options: i32,
    generation: i32,
) -> i32 {
    phrase_state(ptr, |m| m.change_phrase(&unsafe { phrase(Phrase::new, method, units, count) }?, Change::Add, options, generation))
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_phrase_remove(
    ptr: *mut Model,
    method: i32,
    units: *const Pair,
    count: usize,
    options: i32,
    generation: i32,
) -> i32 {
    phrase_state(ptr, |m| m.change_phrase(&unsafe { phrase(Phrase::stored, method, units, count) }?, Change::Remove, options, generation))
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_phrase_state(ptr: *mut Model, method: i32, units: *const Pair, count: usize) -> i32 {
    phrase_state(ptr, |m| unsafe { phrase(Phrase::stored, method, units, count) }?.state(&mut m.db))
}

type PhraseVisit = unsafe extern "C" fn(*mut std::ffi::c_void, i32, i32, *const Pair, usize);

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_phrase_list(
    ptr: *mut Model,
    visit: Option<PhraseVisit>,
    context: *mut std::ffi::c_void,
) -> i32 {
    call(ptr, false, |m| {
        let visit = given(visit);
        for phrase in phrases::list(&mut m.db)? {
            let texts: Vec<_> = phrase
                .units
                .iter()
                .map(|(key, ch)| (key.encode_utf16().collect::<Vec<_>>(), ch.encode_utf16().collect::<Vec<_>>()))
                .collect();
            let units: Vec<_> =
                texts.iter().map(|(key, ch)| Pair { context: Text::view(key), word: Text::view(ch) }).collect();
            unsafe { visit(context, phrase.method as i32, phrases::State::Added as i32, units.as_ptr(), units.len()) };
        }
        Ok(())
    })
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_dayi_state(ptr: *mut Model, version: Text) -> i32 {
    dayi_state(ptr, |m| m.dayi_state(version.units()))
}
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_dayi_rule(ptr: *mut Model, rule: u32) -> i32 {
    dayi_state(ptr, |m| m.dayi_rule(rule))
}
fn dayi_state(ptr: *mut Model, read: impl FnOnce(&mut Model) -> State) -> i32 {
    let mut state = State::Reserved;
    call(ptr, false, |m| {
        state = read(m);
        Ok(())
    });
    match state {
        State::Reserved => -1,
        State::Outdated => 0,
        State::Ready => 1,
    }
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_dayi_store(
    ptr: *mut Model,
    version: Text,
    metadata: *const Pair,
    metadata_count: usize,
    rows: *const Pair,
    count: usize,
    native: usize,
) -> i32 {
    call(ptr, false, |m| {
        m.dayi_store(&Import {
            version: version.units(),
            metadata: &unsafe { pairs(metadata, metadata_count) },
            rows: &unsafe { pairs(rows, count) },
            native,
        })
    })
}

// The visitor must not throw and must not use the model.
type Visit = unsafe extern "C" fn(*mut std::ffi::c_void, i32, Text, Text);

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_dayi_rows(
    ptr: *mut Model,
    version: Text,
    search: i32,
    text: Text,
    visit: Option<Visit>,
    context: *mut std::ffi::c_void,
) -> i32 {
    call(ptr, false, |m| {
        let visit = given(visit);
        let search = match search {
            0 => Search::Exact,
            1 => Search::Shortcut,
            2 => Search::Pattern,
            3 => Search::Word,
            _ => return Err(1),
        };
        let current = m.dayi_rows(version.units(), search, text.units(), |id, code, word| unsafe {
            visit(context, id, Text::view(code), Text::view(word))
        })?;
        if current { Ok(()) } else { Err(1) }
    })
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_cj_ready(ptr: *mut Model) -> i32 {
    let mut ready = false;
    call(ptr, false, |m| {
        ready = m.cj_ready();
        Ok(())
    });
    i32::from(ready)
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_cj_rows(
    ptr: *mut Model,
    search: i32,
    text: Text,
    visit: Option<Visit>,
    context: *mut std::ffi::c_void,
) -> i32 {
    call(ptr, false, |m| {
        let visit = given(visit);
        let search = cj::Search::from_number(search).ok_or(phrases::MISUSE)?;
        m.cj_rows(search, text.units(), |id, code, word| unsafe {
            visit(context, id, Text::view(code), Text::view(word))
        })
    })
}

#[repr(C)]
struct TableSource {
    name: Text,
    order: i32,
    supplied: i32,
}

#[repr(C)]
struct TableRow {
    table: usize,
    text: usize,
    id: i32,
    place: i32,
    score: i32,
    base: i32,
    code: Text,
    word: Text,
}

type VisitRow = unsafe extern "C" fn(*mut std::ffi::c_void, *const TableRow) -> i32;

/// Return 1 for a complete list, 0 for a table that is not ready, and -1 for an error. A busy database is an error too.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_table_rows(
    ptr: *mut Model,
    sources: *const TableSource,
    count: usize,
    search: i32,
    text: Text,
    visit: Option<VisitRow>,
    context: *mut std::ffi::c_void,
) -> i32 {
    let mut result = -1;
    call(ptr, false, |m| {
        let sources = unsafe { slice(sources, count) };
        let source = |s: &TableSource| Source::new(&String::from_utf16_lossy(s.name.units()), Order::for_desktop(s.order)?, s.supplied != 0);
        let sources: Vec<_> = sources.iter().map(source).collect::<Option<_>>().ok_or(phrases::MISUSE)?;
        let search = reader::Search::from_number(search).ok_or(phrases::MISUSE)?;
        result = table_rows(m, &sources, search, text, visit, context)?;
        Ok(())
    });
    result
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_array_rows(
    ptr: *mut Model,
    mode: i32,
    extensions: i32,
    text: Text,
    visit: Option<VisitRow>,
    context: *mut std::ffi::c_void,
) -> i32 {
    let mut result = -1;
    call(ptr, false, |m| {
        let (sources, search, query) = reader::array_query(mode, extensions, text.units()).ok_or(phrases::MISUSE)?;
        result = table_rows(m, &sources, search, Text::view(query), visit, context)?;
        Ok(())
    });
    result
}

fn table_rows(
    m: &mut Model,
    sources: &[Source],
    search: reader::Search,
    text: Text,
    visit: Option<VisitRow>,
    context: *mut std::ffi::c_void,
) -> Result<i32> {
    let state = m.read(|m| match visit {
        Some(visit) => reader::rows(&mut m.db, sources, search, &[text.units()], |row| {
            let (code, word) = (Text::view(row.code), Text::view(row.word));
            let row = TableRow { table: row.table, text: row.text, id: row.id, place: row.place, score: row.score, base: row.base, code, word };
            unsafe { visit(context, &row) != 0 }
        }),
        None => reader::state(&mut m.db, sources),
    })?;
    Ok(i32::from(state == reader::State::Complete))
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_emoji_use(ptr: *mut Model, emoji: Text, seconds: i64) -> i32 {
    call(ptr, false, |m| m.use_emoji(emoji.units(), seconds))
}

/// Return a session for the functions of `lime_emoji.h`, or null if the database has no emoji or after an error.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_emoji_open(ptr: *mut Model) -> *mut emoji::Session {
    let mut result = std::ptr::null_mut();
    call(ptr, false, |m| {
        result = Box::into_raw(m.emoji_session()?);
        Ok(())
    });
    result
}

/// Return the scores of the characters for `lime_scores_order`, or null if the database has no model or after an error.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_scores_open(ptr: *mut Model) -> *mut Scores {
    let mut result = null_mut();
    call(ptr, false, |m| {
        // `once` does not keep the statement. A host calls this function one time.
        if let Some(scores) = Scores::read(m.db.once(WORDS)?)? {
            result = Box::into_raw(Box::new(scores));
        }
        Ok(())
    });
    result
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_emoji_recent(
    ptr: *mut Model,
    limit: usize,
    visit: Option<unsafe extern "C" fn(*mut std::ffi::c_void, Text, i64)>,
    context: *mut std::ffi::c_void,
) -> i32 {
    call(ptr, false, |m| {
        let visit = given(visit);
        for (emoji, seconds) in m.recent_emoji(limit)? {
            unsafe { visit(context, Text::view(&emoji), seconds) };
        }
        Ok(())
    })
}

#[repr(C)]
struct InputTable {
    table: Text,
    code: Text,
    /// In the order of `reader::VALUES`
    values: [Text; 5],
    missing: i32,
    rows: i32,
    longest: i32,
    ready: i32,
}

/// Visit each input method with rows.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_tables(
    ptr: *mut Model,
    visit: Option<unsafe extern "C" fn(*mut std::ffi::c_void, *const InputTable)>,
    context: *mut std::ffi::c_void,
) -> i32 {
    let mut found = Vec::new();
    let done = call(ptr, false, |m| {
        given(visit);
        found = m.read(|m| reader::tables(&mut m.db))?;
        Ok(())
    });
    if done != 0 && let Some(visit) = visit {
        for one in &found {
            let [table, code] = [one.table, one.method].map(|name| name.encode_utf16().collect::<Vec<_>>());
            let missing = (0..).zip(&one.values).filter(|(_, value)| value.is_none()).map(|(place, _)| 1 << place).sum();
            let values = one.values.each_ref().map(|value| Text::view(value.as_deref().unwrap_or_default()));
            let (table, code) = (Text::view(&table), Text::view(&code));
            unsafe { visit(context, &InputTable { table, code, values, missing, rows: one.rows, longest: one.longest, ready: one.ready.into() }) };
        }
    }
    done
}

type Word = unsafe extern "C" fn(*mut std::ffi::c_void, Text);

/// Return 1 for a value, 0 if the table does not have it, and -1 for an error.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_table_info(ptr: *mut Model, name: Text, title: Text, visit: Option<Word>, context: *mut std::ffi::c_void) -> i32 {
    let mut result = -1;
    call(ptr, false, |m| {
        let visit = given(visit);
        let [name, title] = [name, title].map(|text| String::from_utf16_lossy(text.units()));
        let source = Source::new(&name, Order::Table, false).ok_or(phrases::MISUSE)?;
        let value = m.read(|m| reader::info(&mut m.db, &source, &title))?;
        result = i32::from(value.is_some());
        if let Some(value) = value {
            unsafe { visit(context, Text::view(&value)) }
        }
        Ok(())
    });
    result
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_dayi2_rows(
    ptr: *mut Model,
    rule: u32,
    code: Text,
    visit: Option<Word>,
    context: *mut std::ffi::c_void,
) -> i32 {
    let Some(visit) = visit else { return 0 };
    // The visits come after the work with the model, so the visitor can use or close it.
    let mut words = Vec::new();
    let result = call(ptr, false, |m| {
        let found = m.dayi_two_keys(rule, code.units(), |word| words.push(word.to_vec()))?;
        if found { Ok(()) } else { Err(1) }
    });
    if result != 0 {
        words.iter().for_each(|word| unsafe { visit(context, Text::view(word)) });
    }
    result
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_dayi2_table(rows: *const Pair, count: usize) -> *mut Table {
    boundary(null_mut(), || {
        let rows = unsafe { pairs(rows, count) };
        let table = Table::new(rows.into_iter());
        if table.len() == 0 { null_mut() } else { Box::into_raw(Box::new(table)) }
    })
}
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_dayi2_table_free(ptr: *mut Table) {
    if !ptr.is_null() {
        boundary((), || drop(unsafe { Box::from_raw(ptr) }));
    }
}
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_dayi2_table_rows(
    table: *const Table,
    code: Text,
    visit: Option<Word>,
    context: *mut std::ffi::c_void,
) {
    boundary((), || {
        let (table, visit) = (given(unsafe { table.as_ref() }), given(visit));
        // The visitor can free the table.
        let mut words = Vec::new();
        table.find(code.units(), |word| words.push(word));
        for word in words {
            unsafe { visit(context, Text::view(word.encode_utf16(&mut [0; 2]))) };
        }
    });
}

/// The mark of a two-key code, or 0.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
extern "C" fn lime_dayi2_mark(code: Text) -> u32 {
    boundary(0, || dayi2::mark(code.units()).map_or(0, u32::from))
}

#[repr(C)]
struct TwoKeyState {
    open: u32,
    text: i32,
    page: u32,
    opened: i32,
    live: i32,
}
#[repr(C)]
struct TwoKeyAction {
    kind: i32,
    value: u32,
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
extern "C" fn lime_dayi2_key(state: TwoKeyState, kind: i32, value: u32) -> TwoKeyAction {
    let (kind, value) = boundary((0, 0), || {
        let state = dayi2::State {
            open: char::from_u32(state.open).filter(|&c| c != '\0'),
            text: state.text != 0,
            page: state.page,
            opened: state.opened != 0,
            live: state.live != 0,
        };
        let key = match kind {
            0 => match char::from_u32(value) {
                Some(' ') => Key::Space,
                Some(c) => Key::Char(c),
                None => return (0, 0),
            },
            1 => Key::Keypad(value),
            2 => Key::Enter,
            3 => Key::Escape,
            4 => Key::Backspace,
            5 => Key::Delete,
            6 => Key::Home,
            7 => Key::End,
            8 => Key::Left,
            9 => Key::Right,
            10 => Key::Up,
            11 => Key::Down,
            12 => Key::Tab,
            13 => match char::from_u32(value) {
                Some(c) => Key::Typed(c),
                None => return (0, 0),
            },
            _ => return (0, 0),
        };
        match dayi2::decide(state, key) {
            Action::Pass => (0, 0),
            Action::Nothing => (1, 0),
            Action::Beep => (2, 0),
            Action::Open(c) => (3, c.into()),
            Action::Convert(c) => (4, c.into()),
            Action::ConvertOne => (5, 0),
            Action::Insert(c) => (6, c.into()),
            Action::Send => (7, 0),
            Action::ClearCode => (8, 0),
            Action::DeleteBefore => (9, 0),
            Action::DeleteAt => (10, 0),
            Action::Move(n) => (11, n),
            Action::Boundary => (12, 0),
            Action::Select(n) => (13, n),
            Action::NextPage => (14, 0),
            Action::PreviousPage => (15, 0),
            Action::ShowList => (16, 0),
            Action::HideList => (17, 0),
        }
    });
    TwoKeyAction { kind, value }
}

#[cfg(feature = "model-tests")]
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_clear(ptr: *mut Model) -> i32 {
    call(ptr, false, Model::clear)
}

#[cfg(feature = "model-tests")]
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_model_number(ptr: *mut Model, sql: *const std::ffi::c_char) -> i32 {
    let mut result = -1;
    call(ptr, false, |m| {
        result = m.db.number(unsafe { std::ffi::CStr::from_ptr(sql) })?;
        Ok(())
    });
    result
}

#[cfg(test)]
mod tests;
