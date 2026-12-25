//! The rows of the language model. This module does not depend on a platform or on a SQLite provider.

/// The error is a SQLite result code.
pub type Result<T> = std::result::Result<T, i32>;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub base: f64,
    pub uses: i32,
    pub order: i32,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            base: -100.0,
            uses: 0,
            order: 0,
        }
    }
}

impl Entry {
    /// The user imported, learned, or selected this word.
    pub fn personal(&self) -> bool {
        self.uses != 0 || self.order != 0
    }
}

pub type Rows = Vec<(Vec<u16>, Entry)>;

/// This character in a pattern accepts each character.
pub(crate) const FORGET_ANY: u16 = b'?' as u16;
/// The keys of the two-key mode start with this text.
pub(crate) const TWO_KEY: [u16; 3] = [b'#' as u16, b'e' as u16, b'/' as u16];
