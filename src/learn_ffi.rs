//! The C interface of the learning for LIME on Android and iOS. `lime_learn.h` describes it.
//!
//! Safety: the host keeps each input alive until the call returns. It uses a batch in one thread at a time.
use crate::check::text;
use crate::failure::{Code, Result, fail};
use crate::ld;
use crate::ld_ffi::{Ld, lock, run, session};
use crate::learn::{self, Use};
use crate::lime_files::{FileResult, Utf8};
use crate::sqlite::Connection;
use std::path::PathBuf;

/// The phrases of some inputs. It needs no session.
pub struct Batch {
    uses: Vec<Use>,
    /// Drop a text that no source knows.
    known_only: bool,
    generation: i32,
    model: String,
    /// The uses are in the file.
    done: bool,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_ld_finish(ld: *const Ld, known_only: i32, output: *mut *mut Batch, dropped: *mut usize) -> FileResult {
    run(|| {
        if output.is_null() {
            return fail(Code::Argument, "batch");
        }
        unsafe { output.write(std::ptr::null_mut()) };
        let ld = unsafe { session(ld) }?;
        let (ended, lost, generation) = {
            let mut typing = lock(&ld.typing);
            let (ended, lost) = typing.take_ended();
            (ended, lost, typing.generation())
        };
        let known_only = known_only != 0;
        let uses = ended.iter().map(|one| Use { word: one.text(), generation: one.generation, known: one.known || !known_only });
        let uses = uses.filter(|one| learn::learnable(&one.word)).collect();
        let batch = Batch { uses, known_only, generation, model: ld.model.clone(), done: false };
        unsafe { output.write(Box::into_raw(Box::new(batch))) };
        if !dropped.is_null() {
            unsafe { dropped.write(lost) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learn_batch(learning: Utf8, model: Utf8, known_only: i32, output: *mut *mut Batch) -> FileResult {
    run(|| {
        if output.is_null() {
            return fail(Code::Argument, "batch");
        }
        unsafe { output.write(std::ptr::null_mut()) };
        let model = if model.is_empty() { String::new() } else { text(&file_named(model, "model")?)?.to_string() };
        let generation = crate::common::generation(&mut Connection::open(text(&file(learning)?)?, true)?)?;
        let batch = Batch { uses: Vec::new(), known_only: known_only != 0, generation, model, done: false };
        unsafe { output.write(Box::into_raw(Box::new(batch))) };
        Ok(())
    })
}

unsafe fn open_batch<'a>(batch: *mut Batch) -> Result<&'a mut Batch> {
    unsafe { batch.as_mut() }.map_or_else(|| fail(Code::Argument, "batch"), Ok)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learn_phrase(batch: *mut Batch, phrase: Utf8) -> FileResult {
    run(|| {
        let batch = unsafe { open_batch(batch) }?;
        let word: Vec<u16> = phrase.text("phrase")?.encode_utf16().collect();
        if batch.done || !learn::learnable(&word) {
            return fail(Code::Argument, "phrase");
        }
        batch.uses.push(Use { word, generation: batch.generation, known: !batch.known_only });
        Ok(())
    })
}

/// A live file. SQLite gives only a general error for a missing one.
fn file(path: Utf8) -> Result<PathBuf> {
    file_named(path, "learning")
}

fn file_named(path: Utf8, name: &'static str) -> Result<PathBuf> {
    let path = path.path()?;
    if path.is_file() { Ok(path) } else { fail(Code::NoDatabase, name) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learn_apply(learning: Utf8, batch: *mut Batch, waiting: i32) -> FileResult {
    run(|| {
        let batch = unsafe { open_batch(batch) }?;
        let path = file(learning)?;
        if batch.done {
            return Ok(());
        }
        let mut model = None;
        let known = |word: &[u16]| {
            // A batch without a session can have no model.
            if batch.model.is_empty() {
                return Ok(false);
            }
            if model.is_none() {
                model = Some(Connection::open_immutable(&batch.model)?);
            }
            ld::in_model(model.as_mut().unwrap(), word)
        };
        let present = learn::apply(text(&path)?, &batch.uses, waiting != 0, known)?;
        batch.done = true;
        if present { Ok(()) } else { fail(Code::Outdated, "generation") }
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learn_free(batch: *mut Batch) {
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
unsafe extern "C" fn lime_learn_transfer(keyboard: Utf8, app: Utf8, more: *mut i32) -> FileResult {
    unsafe { exchange(keyboard, app, more, learn::transfer) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learn_take(snapshot: Utf8, keyboard: Utf8, more: *mut i32) -> FileResult {
    unsafe { exchange(snapshot, keyboard, more, learn::take) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_reset(learning: Utf8) -> FileResult {
    run(|| Ok(learn::reset(text(&file(learning)?)?)?))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lime_learning_restored(copy: Utf8, live: Utf8) -> FileResult {
    run(|| {
        let (copy, live) = (file(copy)?, live.path()?);
        if copy == live {
            return fail(Code::Argument, "The paths are equal.");
        }
        Ok(learn::restored(text(&copy)?, text(&live)?)?)
    })
}

#[cfg(test)]
pub(crate) mod tests;
