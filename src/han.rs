//! The 繁簡 conversion of a text for the application, and its C interface. `lime_text.h` describes it. The part `scores`
//! reads the model of the host, and `lime_files.h` describes it.
//!
//! The table and the words are a part of the library. The functions of this file have no state, so each thread can call
//! them at any time.
//!
//! Safety: the host keeps the text and the buffer alive until the call returns, and they do not overlap.
use crate::ffi::{ARGUMENT, FileResult, INTERNAL, Utf8};
use std::panic::{AssertUnwindSafe, catch_unwind};
use table::{TO_SIMPLIFIED, TO_TRADITIONAL};

#[cfg(any(windows, target_vendor = "apple", feature = "backup"))]
pub(crate) mod scores;
#[rustfmt::skip]
mod table;
mod words;

type Pairs = [(char, char)];
/// One character of the table, or the words too
type Convert = fn(i32, &[char]) -> Option<Vec<char>>;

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

fn characters(direction: i32, text: &[char]) -> Option<Vec<char>> {
    let pairs = pairs(direction)?;
    Some(text.iter().map(|&character| convert(pairs, character)).collect())
}

/// The two encodings of the interface
trait Unit: Copy {
    fn read(text: &[Self]) -> Option<Vec<char>>;
    fn write(text: Vec<char>) -> Vec<Self>;
}

impl Unit for u8 {
    fn read(text: &[u8]) -> Option<Vec<char>> {
        Some(std::str::from_utf8(text).ok()?.chars().collect())
    }

    fn write(text: Vec<char>) -> Vec<u8> {
        text.into_iter().collect::<String>().into_bytes()
    }
}

impl Unit for u16 {
    fn read(text: &[u16]) -> Option<Vec<char>> {
        char::decode_utf16(text.iter().copied()).collect::<Result<_, _>>().ok()
    }

    fn write(text: Vec<char>) -> Vec<u16> {
        text.into_iter().collect::<String>().encode_utf16().collect()
    }
}

/// Convert the complete text first. Then write all of it, or only its size.
unsafe fn run<T: Unit>(
    direction: i32,
    text: *const T,
    length: usize,
    convert: Convert,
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
        Some(T::write(convert(direction, &T::read(text)?)?))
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
    unsafe { run(direction, text.data, text.size, characters, buffer, size, needed) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_han_convert_utf16(
    direction: i32, text: *const u16, length: usize, buffer: *mut u16, size: usize, needed: *mut usize,
) -> FileResult {
    unsafe { run(direction, text, length, characters, buffer, size, needed) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_han_convert_words(
    direction: i32, text: Utf8, buffer: *mut u8, size: usize, needed: *mut usize,
) -> FileResult {
    unsafe { run(direction, text.data, text.size, words::convert, buffer, size, needed) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_han_convert_words_utf16(
    direction: i32, text: *const u16, length: usize, buffer: *mut u16, size: usize, needed: *mut usize,
) -> FileResult {
    unsafe { run(direction, text, length, words::convert, buffer, size, needed) }
}

#[cfg(test)]
mod tests;
