//! The types of the C interface for LIME that `lime_files.h` describes. Each build has them, also one without features.

/// UTF-8 text with its length in bytes. A null pointer with the length 0 is an empty text.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Utf8 {
    pub(crate) data: *const u8,
    pub(crate) size: usize,
}

impl Utf8 {
    pub(crate) fn view(text: &str) -> Self {
        Self { data: text.as_ptr(), size: text.len() }
    }

    /// The text, also an empty one. None: a null pointer with a size, or no correct UTF-8.
    ///
    /// # Safety
    /// The host keeps the text alive during `'a`.
    pub(crate) unsafe fn read<'a>(&self) -> Option<&'a str> {
        match self.size {
            0 => Some(""),
            size if self.data.is_null() || size > isize::MAX as usize => None,
            size => std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data, size) }).ok(),
        }
    }
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct FileResult {
    pub code: i32,
    pub sqlite: i32,
}

/// `Code` in failure.rs has the same numbers. That file needs the feature `backup`.
pub(crate) const DAMAGED: i32 = 6;
pub(crate) const NEWER: i32 = 7;
pub(crate) const ARGUMENT: i32 = 18;
pub(crate) const INTERNAL: i32 = 100;
