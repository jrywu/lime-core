//! The C interface of the next words for LIME on Android and iOS. `lime_next.h` describes it.
//!
//! Safety: the host keeps each input alive until the call returns, and it uses a handle only before `lime_next_close`.
//! The callback must not throw.
use crate::check::text;
use crate::failure::{Code, fail};
use crate::ld::Files;
use crate::ld_ffi::{lock, run};
use crate::lime_files::{FileResult, Utf8};
use crate::next::{self, CONTEXT, LONGEST, Pair};
use crate::sqlite;
use std::ffi::c_void;
use std::sync::Mutex;

pub struct Handle(Mutex<Files>);

#[repr(C)]
pub struct PairView {
    word: Utf8,
    before: i32,
    uses: i32,
}

#[repr(C)]
pub struct View {
    text: Utf8,
    before: i32,
    kind: i32,
}

type Visit = unsafe extern "C" fn(*mut c_void, *const View, usize);

pub(crate) const LIMIT: i32 = 1000;
const PAIRS: usize = 10_000;

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_next_open(database: Utf8, output: *mut *mut Handle) -> FileResult {
    run(|| {
        if output.is_null() {
            return fail(Code::Argument, "next");
        }
        unsafe { output.write(std::ptr::null_mut()) };
        sqlite::version()?;
        // SQLite has the general error 1 for a file without the table.
        let files = Files::open(text(&database.path()?)?, false)
            .or_else(|error| if error == 1 { fail(Code::OtherSchema, "ngram") } else { Err(error.into()) })?;
        unsafe { output.write(Box::into_raw(Box::new(Handle(Mutex::new(files))))) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_next_words(
    handle: *const Handle,
    text: Utf8,
    last: i32,
    pairs: *const PairView,
    count: usize,
    limit: i32,
    visit: Option<Visit>,
    context: *mut c_void,
) -> FileResult {
    run(|| {
        let Some(handle) = (unsafe { handle.as_ref() }) else { return fail(Code::Argument, "next") };
        let Some(visit) = visit else { return fail(Code::Argument, "visit") };
        let Some(text) = (unsafe { text.read() }) else { return fail(Code::Argument, "text") };
        if last < 0 || !(1..=LIMIT).contains(&limit) {
            return fail(Code::Argument, "limit");
        }
        if count > PAIRS || count != 0 && pairs.is_null() {
            return fail(Code::Argument, "pairs");
        }
        let views = if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(pairs, count) } };
        let mut own = Vec::with_capacity(count);
        for view in views {
            let word = view.word.text("word")?;
            if view.before < 1 || word.chars().count() > LONGEST {
                return fail(Code::Argument, "word");
            }
            own.push(Pair { word: word.encode_utf16().collect(), before: view.before as usize, uses: view.uses });
        }
        // The search uses only the last characters, or the last commit. The text before the cursor can be a complete document.
        let most = CONTEXT.max((last as usize).min(LONGEST));
        let start = text.char_indices().rev().nth(most - 1).map_or(0, |(i, _)| i);
        let units: Vec<u16> = text[start..].encode_utf16().collect();
        let found = {
            let mut files = lock(&handle.0);
            // A panic of an earlier call can have left the transaction open.
            files.end();
            let find = |files: &mut Files| {
                let found = files.begin().and_then(|()| next::find(files, &units, last as usize, &own, limit as usize));
                files.end();
                found
            };
            let mut found = find(&mut files);
            if found.as_ref().is_err_and(|&error| files.distrust(error)) {
                found = find(&mut files);
            }
            found?
        };
        // No lock is active, so the host can call each function in the callback.
        let texts: Vec<String> = found.iter().map(|one| String::from_utf16_lossy(&one.text)).collect();
        let views = found.iter().zip(&texts);
        let list: Vec<View> =
            views.map(|(one, text)| View { text: Utf8::view(text), before: one.before as i32, kind: one.kind }).collect();
        unsafe { visit(context, list.as_ptr(), list.len()) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_next_close(handle: *mut Handle) {
    if !handle.is_null() {
        let _ = run(|| {
            drop(unsafe { Box::from_raw(handle) });
            Ok(())
        });
    }
}

#[cfg(test)]
pub(crate) mod tests;
