use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{LazyLock, Mutex};

const OK: i32 = 0;
const INVALID_ARGUMENT: i32 = 1;
const INVALID_HANDLE: i32 = 2;
const INVALID_UTF16: i32 = 3;
const BUFFER_TOO_SMALL: i32 = 4;
const INTERNAL_ERROR: i32 = 5;

// The store needs SQLite. Windows and Apple systems have it. The feature `backup` adds it on Android and Linux.
#[cfg(feature = "backup")]
mod check;
#[cfg_attr(not(all(windows, feature = "backup")), allow(dead_code))] // Only the learning uses all functions.
mod chinese;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod cj;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod common;
#[cfg(feature = "backup")]
mod converter;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod dayi;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod dayi2;
#[cfg(feature = "continuous")]
#[cfg_attr(not(all(test, windows)), allow(dead_code))] // Only the feature `backup` has the C functions.
mod codes;
#[cfg(feature = "continuous")]
#[cfg_attr(not(test), allow(dead_code))] // The session will use it.
mod continuous;
#[cfg(feature = "continuous")]
#[cfg_attr(not(feature = "backup"), allow(dead_code))]
mod ways;
#[cfg(any(windows, target_vendor = "apple", feature = "backup", feature = "continuous"))]
#[cfg_attr(not(windows), allow(dead_code))] // Other systems use a part of it.
mod entry;
#[cfg(feature = "continuous")]
#[cfg_attr(not(test), allow(dead_code))] // The session will use it.
mod keys;
#[cfg(all(feature = "backup", feature = "continuous"))]
mod ld;
#[cfg(all(feature = "backup", feature = "continuous"))]
mod ld_ffi;
#[cfg(all(feature = "backup", feature = "continuous"))]
mod learn_ffi;
#[cfg(all(feature = "backup", feature = "continuous"))]
mod quick;
#[cfg(any(windows, target_vendor = "apple", feature = "backup", feature = "continuous"))]
#[cfg_attr(not(windows), allow(dead_code))] // Other systems use a part of it.
mod rank;
#[cfg(any(windows, target_vendor = "apple", feature = "backup", feature = "continuous"))]
#[cfg_attr(not(windows), allow(dead_code))] // Other systems use a part of it.
mod spoken;
#[cfg(all(feature = "backup", feature = "continuous"))]
mod typing;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
// Without the learning of LIME, only a part is in use.
#[cfg_attr(not(feature = "continuous"), allow(dead_code))]
mod uses;
#[cfg(all(windows, feature = "backup"))]
mod dbserver;
#[cfg(all(windows, feature = "backup"))]
mod dbserver_ffi;
#[cfg(feature = "backup")]
mod failure;
mod emoji;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The C functions of DIME. The other systems have only their tests.
mod emoji_use;
mod ffi;
#[cfg(all(windows, feature = "backup"))]
mod files;
#[cfg(feature = "backup")]
mod first_model;
#[cfg(all(test, any(windows, target_vendor = "apple", feature = "backup")))]
mod fixture;
#[cfg(feature = "backup")]
#[cfg_attr(not(feature = "continuous"), allow(dead_code))] // The functions of learn_ffi.rs need the session.
mod forget;
mod han;
#[cfg(feature = "backup")]
#[cfg_attr(not(feature = "continuous"), allow(dead_code))] // The functions of learn_ffi.rs need the session.
mod learn;
#[cfg(feature = "backup")]
mod lime_files;
#[cfg(feature = "backup")]
mod lime_package;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod maintenance;
#[cfg(test)]
mod memory;
#[cfg(feature = "backup")]
mod merge;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod model;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The C functions of DIME. The other systems have only their tests.
mod model_ffi;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod next;
#[cfg(all(feature = "backup", feature = "continuous"))]
mod next_ffi;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod ngram;
#[cfg(feature = "backup")]
mod own_folder;
#[cfg(feature = "backup")]
mod package;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
// Without the merge and the functions for LIME, only a part is in use.
#[cfg_attr(not(all(feature = "backup", feature = "continuous")), allow(dead_code))]
mod pairs;
#[cfg(all(feature = "backup", feature = "continuous"))]
mod pairs_ffi;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
mod sync_state;
#[cfg(feature = "backup")]
mod bridge;
#[cfg(feature = "backup")]
#[cfg_attr(not(feature = "continuous"), allow(dead_code))] // Only LIME writes a decision.
mod table_decision;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod phrases;
#[cfg(feature = "backup")]
mod phrases_ffi;
#[cfg(feature = "backup")]
mod progress;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[allow(dead_code)] // Each program uses only some of the searches.
mod reader;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod renew;
#[cfg(any(windows, target_vendor = "apple", feature = "backup", feature = "continuous"))]
#[cfg_attr(not(windows), allow(dead_code))] // The phones use only a part of it.
mod selection;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The C functions of DIME. The other systems have only their tests.
mod selection_ffi;
#[cfg(any(windows, target_vendor = "apple", feature = "backup", feature = "continuous"))]
#[cfg_attr(not(windows), allow(dead_code))] // Other systems use a part of it.
mod search;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The C functions of DIME. The other systems have only their tests.
mod session;
#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
#[cfg_attr(not(windows), allow(dead_code))] // The desktop session of LIME will use the other parts.
mod sqlite;
#[cfg(all(any(windows, target_vendor = "apple", feature = "backup"), feature = "continuous"))]
#[cfg_attr(not(test), allow(dead_code))] // The session will use it.
mod table;
mod version;
#[cfg(all(test, feature = "continuous-cases"))]
mod cases;

#[derive(Default)]
struct Registry {
    last: u64,
    texts: HashMap<u64, Vec<u16>>,
}

static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn boundary(operation: impl FnOnce(&mut Registry) -> i32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| match REGISTRY.lock() {
        Ok(mut registry) => operation(&mut registry),
        Err(_) => INTERNAL_ERROR,
    }))
    .unwrap_or(INTERNAL_ERROR)
}

/// # Safety
/// A non-null output must point to a writable handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lime_text_create(output: *mut u64) -> i32 {
    if output.is_null() {
        return INVALID_ARGUMENT;
    }
    boundary(|registry| {
        let Some(handle) = registry.last.checked_add(1) else {
            return INTERNAL_ERROR;
        };
        registry.last = handle;
        registry.texts.insert(handle, Vec::new());
        unsafe { output.write(handle) };
        OK
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn lime_text_release(handle: u64) -> i32 {
    boundary(|registry| {
        if registry.texts.remove(&handle).is_some() {
            // Release the allocation before the host unloads the library.
            if registry.texts.is_empty() {
                registry.texts = HashMap::new();
            }
            OK
        } else {
            INVALID_HANDLE
        }
    })
}

/// # Safety
/// Supply a readable UTF-16 array and a separate writable offset.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lime_text_append(
    handle: u64,
    text: *const u16,
    length: usize,
    end_offset: *mut usize,
) -> i32 {
    if text.is_null() || end_offset.is_null() || length == 0 || length > isize::MAX as usize / 2 {
        return INVALID_ARGUMENT;
    }
    boundary(|registry| {
        let Some(buffer) = registry.texts.get_mut(&handle) else {
            return INVALID_HANDLE;
        };
        let input = unsafe { std::slice::from_raw_parts(text, length) };
        if char::decode_utf16(input.iter().copied()).any(|ch| ch.is_err()) {
            return INVALID_UTF16;
        }
        if buffer.try_reserve(length).is_err() {
            return INTERNAL_ERROR;
        }
        buffer.extend_from_slice(input);
        unsafe { end_offset.write(buffer.len()) };
        OK
    })
}

/// # Safety
/// Supply separate writable storage for the output array and length.
/// The output array may be null when capacity is zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lime_text_copy(
    handle: u64,
    output: *mut u16,
    capacity: usize,
    required: *mut usize,
) -> i32 {
    if required.is_null() || (output.is_null() && capacity != 0) {
        return INVALID_ARGUMENT;
    }
    boundary(|registry| {
        let Some(buffer) = registry.texts.get(&handle) else {
            return INVALID_HANDLE;
        };
        unsafe { required.write(buffer.len()) };
        if capacity < buffer.len() {
            return BUFFER_TOO_SMALL;
        }
        if !buffer.is_empty() {
            unsafe { output.copy_from_nonoverlapping(buffer.as_ptr(), buffer.len()) };
        }
        OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_handles_are_independent() {
        std::thread::scope(|scope| {
            for value in 1..=16u16 {
                scope.spawn(move || {
                    let (mut handle, mut length, mut output) = (0, 0, 0);
                    unsafe {
                        assert_eq!(lime_text_create(&mut handle), OK);
                        assert_eq!(lime_text_append(handle, &value, 1, &mut length), OK);
                        assert_eq!(lime_text_copy(handle, &mut output, 1, &mut length), OK);
                    }
                    assert_eq!((length, output), (1, value));
                    assert_eq!(lime_text_release(handle), OK);
                    assert_eq!(lime_text_release(handle), INVALID_HANDLE);
                });
            }
        });
    }
}
