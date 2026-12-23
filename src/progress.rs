//! Progress and cancellation for one call of the host. All work is in the thread of the caller, so the
//! state belongs to this thread. Without a callback, these functions do nothing.
use crate::sqlite::Result;
use std::cell::RefCell;
use std::ffi::c_void;

/// The values are a part of the C interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Check the files and unpack the package. The unit is one byte of the unpacked files.
    Package = 0,
    /// Read or write the learning. The unit is one step.
    Learning,
    /// Merge the tables. The unit is one table.
    Tables,
}

/// Return 0 to continue, or another value to stop.
pub type Callback = unsafe extern "C" fn(*mut c_void, i32, u64, u64) -> i32;

struct State {
    callback: Callback,
    context: *mut c_void,
    last: (Phase, u64, u64),
    stopped: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// The callback is active while this value exists. A callback can start a second call of the library with its own
/// callback. Then the end of the second call makes the first callback active again.
pub struct Active(Option<State>);

impl Active {
    pub fn new(callback: Option<Callback>, context: *mut c_void) -> Self {
        let state = callback.map(|callback| State { callback, context, last: (Phase::Package, 0, 0), stopped: false });
        Self(STATE.replace(state))
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        STATE.replace(self.0.take());
    }
}

/// Tell the host the position. Return error 9 (SQLITE_INTERRUPT) if the host stops the work.
pub fn tell(phase: Phase, done: u64, total: u64) -> Result<()> {
    send(Some((phase, done, total)))
}

/// Repeat the last position. SQLite calls this function during long statements.
pub fn again() -> Result<()> {
    send(None)
}

/// Add bytes to the position of the package.
pub fn bytes(count: u64) -> Result<()> {
    let last = STATE.with_borrow(|state| state.as_ref().map(|s| s.last));
    match last {
        Some((Phase::Package, done, total)) => tell(Phase::Package, (done + count).min(total), total),
        _ => again(),
    }
}

fn send(position: Option<(Phase, u64, u64)>) -> Result<()> {
    // Do not keep the borrow during the call, because the host can call another function of the library.
    let call = STATE.with_borrow_mut(|state| {
        let state = state.as_mut()?;
        state.last = position.unwrap_or(state.last);
        Some((state.callback, state.context, state.last, state.stopped))
    });
    let Some((callback, context, (phase, done, total), stopped)) = call else {
        return Ok(());
    };
    if stopped || unsafe { callback(context, phase as i32, done, total) } != 0 {
        STATE.with_borrow_mut(|state| state.iter_mut().for_each(|s| s.stopped = true));
        return Err(9);
    }
    Ok(())
}
