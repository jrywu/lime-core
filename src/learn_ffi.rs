//! The C interface of the learning for LIME on Android and iOS. `lime_learn.h` describes it.
//!
//! Safety: the host keeps each input alive until the call returns. It uses a batch in one thread at a time.
use crate::check::text;
use crate::chinese;
use crate::failure::{Code, Result, fail};
use crate::ld_ffi::{Ld, lock, run, session};
use crate::learn::{self, Use};
use crate::lime_files::{FileResult, Utf8};
use crate::pairs;
use crate::sqlite::Connection;
use crate::typing::Ended;
use crate::uses::{self, Switches};
use std::path::PathBuf;

/// The switches of the user in `options`
const KNOWN_ONLY: i32 = 1;
const NO_PAIRS: i32 = 2;
const NO_ORDER: i32 = 4;

fn switches(options: i32) -> Result<Switches> {
    if options & !(KNOWN_ONLY | NO_PAIRS | NO_ORDER) != 0 {
        return fail(Code::Argument, "options");
    }
    let on = |bit| options & bit == 0;
    Ok(Switches { order: on(NO_ORDER), phrases: on(KNOWN_ONLY), pairs: on(NO_PAIRS) })
}

/// The uses of some inputs. It needs no session.
pub struct Batch {
    uses: Vec<Use>,
    switches: Switches,
    generation: i32,
    /// The uses are in the file.
    done: bool,
}

/// The uses for one input. One pick for all keys can teach each phrase of the list. From several picks, only a short text can become a
/// phrase. If it does not count, each pick counts alone.
fn uses_of(ended: &Ended) -> Vec<Use> {
    let generation = ended.generation;
    let (word, rejected) = (ended.text(), ended.rejected.clone());
    if ended.phrase.0.len() == 1 {
        let one = Use { word, generation, known: ended.known, rejected, ..Use::default() };
        return if ended.teaches() && chinese::is_phrase(&one.word) { vec![one] } else { Vec::new() };
    }
    let parts = ended.phrase.0.iter().filter(|part| part.teaches() && chinese::is_phrase(&part.text));
    let parts = parts.map(|part| Use { word: part.text.clone(), generation, known: part.known(), ..Use::default() }).collect();
    if chinese::is_joined(&word) { vec![Use { word, generation, known: ended.known, rejected, parts, ..Use::default() }] } else { parts }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_finish(ld: *const Ld, options: i32, output: *mut *mut Batch, dropped: *mut usize) -> FileResult {
    run(|| {
        if output.is_null() {
            return fail(Code::Argument, "batch");
        }
        unsafe { output.write(std::ptr::null_mut()) };
        let (ld, switches) = (unsafe { session(ld) }?, switches(options)?);
        let (ended, lost, generation) = {
            let mut typing = lock(&ld.typing);
            let (ended, lost) = typing.take_ended();
            (ended, lost, typing.generation())
        };
        let uses = ended.iter().flat_map(uses_of).collect();
        let batch = Batch { uses, switches, generation, done: false };
        unsafe { output.write(Box::into_raw(Box::new(batch))) };
        if !dropped.is_null() {
            unsafe { dropped.write(lost) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learn_batch(database: Utf8, options: i32, output: *mut *mut Batch) -> FileResult {
    run(|| {
        if output.is_null() {
            return fail(Code::Argument, "batch");
        }
        unsafe { output.write(std::ptr::null_mut()) };
        let switches = switches(options)?;
        let generation = crate::common::generation(&mut Connection::open(text(&file(database)?)?, true)?)?;
        let batch = Batch { uses: Vec::new(), switches, generation, done: false };
        unsafe { output.write(Box::into_raw(Box::new(batch))) };
        Ok(())
    })
}

unsafe fn open_batch<'a>(batch: *mut Batch) -> Result<&'a mut Batch> {
    unsafe { batch.as_mut() }.map_or_else(|| fail(Code::Argument, "batch"), Ok)
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learn_phrase(batch: *mut Batch, phrase: Utf8, picked: i32) -> FileResult {
    run(|| {
        let batch = unsafe { open_batch(batch) }?;
        let word: Vec<u16> = if phrase.is_empty() { Vec::new() } else { phrase.text("phrase")?.encode_utf16().collect() };
        if batch.done || !matches!(picked, 0 | 1) {
            return fail(Code::Argument, "phrase");
        }
        // A list of the host has no joined text, so a source has each picked one.
        let known = picked != 0;
        if if known { chinese::is_phrase(&word) } else { chinese::is_joined(&word) } {
            batch.uses.push(Use { word, generation: batch.generation, known, ..Use::default() });
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learn_pair(batch: *mut Batch, first: Utf8, second: Utf8) -> FileResult {
    run(|| {
        let batch = unsafe { open_batch(batch) }?;
        let (context, word) = pair(first, second)?;
        if batch.done {
            return fail(Code::Argument, "batch");
        }
        let (context, word) = pairs::row(&context, &word);
        batch.uses.push(Use { context: context.into(), word: word.into(), generation: batch.generation, known: true, ..Use::default() });
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learn_place(batch: *mut Batch, table: Utf8, code: Utf8, word: Utf8) -> FileResult {
    unsafe { row_picked(batch, (table, code, word), false) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learn_word(batch: *mut Batch, table: Utf8, code: Utf8, word: Utf8) -> FileResult {
    unsafe { row_picked(batch, (table, code, word), true) }
}

/// The user picked this row of a table. `all_codes`: the word counts in the lists of all its codes.
unsafe fn row_picked(batch: *mut Batch, (table, code, word): (Utf8, Utf8, Utf8), all_codes: bool) -> FileResult {
    run(|| {
        let batch = unsafe { open_batch(batch) }?;
        let (table, code, word) = place(table, code, word)?;
        if batch.done {
            return fail(Code::Argument, "place");
        }
        let context = uses::order(&table, &code);
        batch.uses.push(Use { context, word, generation: batch.generation, known: true, all_codes, ..Use::default() });
        Ok(())
    })
}

/// The table, the code, and the text of a row
fn place(table: Utf8, code: Utf8, word: Utf8) -> Result<(String, Vec<u16>, Vec<u16>)> {
    let (table, code, word) = (table.text("table")?, code.text("code")?, word.text("word")?);
    let wrong = |text: &str| text.is_empty() || text.contains(char::is_control);
    let units: Vec<u16> = code.encode_utf16().collect();
    // The keys of a phrase are no code.
    if !uses::is_table(table) || wrong(code) || wrong(word) || uses::place(&uses::order(table, &units)).is_none() {
        return fail(Code::Argument, "place");
    }
    Ok((table.to_string(), units, word.encode_utf16().collect()))
}

/// The two texts of a pair, as the user sees them
pub(crate) fn pair(first: Utf8, second: Utf8) -> Result<(Vec<u16>, Vec<u16>)> {
    let wide = |text: Utf8| Ok::<Vec<u16>, crate::failure::Failure>(text.text("pair")?.encode_utf16().collect());
    let (first, second) = (wide(first)?, wide(second)?);
    let first = pairs::first(&first).to_vec();
    if pairs::valid(&first, &second) { Ok((first, second)) } else { fail(Code::Argument, "pair") }
}

/// A live file. SQLite gives only a general error for a missing one.
pub(crate) fn file(path: Utf8) -> Result<PathBuf> {
    let path = path.path()?;
    if path.is_file() { Ok(path) } else { fail(Code::NoDatabase, "database") }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learn_apply(database: Utf8, batch: *mut Batch, waiting: i32) -> FileResult {
    run(|| {
        let batch = unsafe { open_batch(batch) }?;
        let path = file(database)?;
        if batch.done {
            return Ok(());
        }
        let present = learn::apply(text(&path)?, &batch.uses, waiting != 0, batch.switches)?;
        batch.done = true;
        if present { Ok(()) } else { fail(Code::Outdated, "generation") }
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learn_free(batch: *mut Batch) {
    if !batch.is_null() {
        drop(unsafe { Box::from_raw(batch) });
    }
}

/// Run one part of the exchange between the two files.
unsafe fn exchange(from: Utf8, to: Utf8, more: *mut i32, work: fn(&str, &str) -> crate::sqlite::Result<bool>) -> FileResult {
    run(|| {
        if more.is_null() {
            return fail(Code::Argument, "more");
        }
        let (from, to) = (file(from)?, file(to)?);
        if from == to {
            return fail(Code::Argument, "The paths are equal.");
        }
        let left = work(text(&from)?, text(&to)?)?;
        unsafe { more.write(left.into()) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learn_transfer(keyboard: Utf8, app: Utf8, more: *mut i32) -> FileResult {
    unsafe { exchange(keyboard, app, more, learn::transfer) }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learn_take(snapshot: Utf8, keyboard: Utf8, more: *mut i32) -> FileResult {
    unsafe { exchange(snapshot, keyboard, more, learn::take) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_reset(database: Utf8) -> FileResult {
    run(|| Ok(learn::reset(text(&file(database)?)?)?))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learning_forget_table(database: Utf8, table: Utf8) -> FileResult {
    run(|| {
        let table = table.text("table")?;
        if !uses::is_table(table) {
            return fail(Code::Argument, "table");
        }
        Ok(learn::forget_table(text(&file(database)?)?, table)?)
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learning_move(
    database: Utf8, table: Utf8, old_first: Utf8, old_second: Utf8, new_first: Utf8, new_second: Utf8, generation: i32,
) -> FileResult {
    run(|| {
        let table = if table.is_empty() { None } else { Some(table.text("table")?) };
        let read = |first: Utf8, second: Utf8| match table {
            Some(name) => place(Utf8::view(name), first, second).map(|(_, code, word)| (code, word)),
            None => pair(first, second),
        };
        let (old, new) = (read(old_first, old_second)?, read(new_first, new_second)?);
        let change = learn::Correction { table, old: [&old.0, &old.1], new: [&new.0, &new.1], generation };
        Ok(change.write(text(&file(database)?)?)?)
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_learning_restored(copy: Utf8, live: Utf8) -> FileResult {
    run(|| {
        let (copy, live) = (file(copy)?, live.path()?);
        if copy == live {
            return fail(Code::Argument, "The paths are equal.");
        }
        Ok(learn::restored(text(&copy)?, text(&live)?)?)
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_adopt(database: Utf8) -> FileResult {
    run(|| Ok(learn::adopt(text(&file(database)?)?)?))
}

#[cfg(test)]
pub(crate) mod tests;
