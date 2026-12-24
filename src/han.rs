//! The 繁簡 conversion of a text for the application, and its C interface. `lime_text.h` describes it. The part `scores`
//! reads the model of the host, and `lime_files.h` describes it.
//!
//! The table is a part of the library. The functions of this file have no state, so each thread can call them at any time.
//!
//! Safety: the host keeps the text and the buffer alive until the call returns, and they do not overlap.
use crate::ffi::{ARGUMENT, FileResult, INTERNAL, Utf8};
use std::panic::{AssertUnwindSafe, catch_unwind};
use table::{TO_SIMPLIFIED, TO_TRADITIONAL};

#[cfg(feature = "backup")]
mod scores;
#[rustfmt::skip]
mod table;

type Pairs = [(char, char)];

/// The numbers are a part of the C interface.
fn pairs(direction: i32) -> Option<&'static Pairs> {
    match direction {
        0 => Some(&[]),
        1 => Some(&TO_SIMPLIFIED),
        2 => Some(&TO_TRADITIONAL),
        _ => None,
    }
}

/// A character that is not in the table does not change.
fn convert(pairs: &Pairs, character: char) -> char {
    pairs.binary_search_by_key(&character, |pair| pair.0).map_or(character, |place| pairs[place].1)
}

fn convert_utf8(pairs: &Pairs, text: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(text).ok()?;
    Some(text.chars().map(|ch| convert(pairs, ch)).collect::<String>().into_bytes())
}

fn convert_utf16(pairs: &Pairs, text: &[u16]) -> Option<Vec<u16>> {
    let characters = char::decode_utf16(text.iter().copied());
    let text: String = characters.map(|ch| ch.map(|ch| convert(pairs, ch))).collect::<Result<_, _>>().ok()?;
    Some(text.encode_utf16().collect())
}

/// Convert the complete text first. Then write all of it, or only its size.
unsafe fn run<T: Copy>(
    direction: i32,
    text: *const T,
    length: usize,
    convert: fn(&Pairs, &[T]) -> Option<Vec<T>>,
    buffer: *mut T,
    size: usize,
    needed: *mut usize,
) -> FileResult {
    let result = |code| FileResult { code, sqlite: 0 };
    if needed.is_null() {
        return result(ARGUMENT);
    }
    unsafe { needed.write(0) };
    if buffer.is_null() && size != 0 {
        return result(ARGUMENT);
    }
    let work = AssertUnwindSafe(|| {
        let text = match length {
            0 => &[],
            _ if text.is_null() || length > isize::MAX as usize / size_of::<T>() => return None,
            _ => unsafe { std::slice::from_raw_parts(text, length) },
        };
        convert(pairs(direction)?, text)
    });
    match catch_unwind(work) {
        Ok(Some(output)) => {
            unsafe { needed.write(output.len()) };
            if size < output.len() {
                return result(ARGUMENT);
            }
            if !output.is_empty() {
                unsafe { buffer.copy_from_nonoverlapping(output.as_ptr(), output.len()) };
            }
            result(0)
        }
        Ok(None) => result(ARGUMENT),
        Err(_) => result(INTERNAL),
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_han_convert(
    direction: i32, text: Utf8, buffer: *mut u8, size: usize, needed: *mut usize,
) -> FileResult {
    unsafe { run(direction, text.data, text.size, convert_utf8, buffer, size, needed) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_han_convert_utf16(
    direction: i32, text: *const u16, length: usize, buffer: *mut u16, size: usize, needed: *mut usize,
) -> FileResult {
    unsafe { run(direction, text, length, convert_utf16, buffer, size, needed) }
}

#[cfg(test)]
mod tests;
