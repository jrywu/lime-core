//! The types of the C interface for LIME that `lime_files.h` describes. Each build has them, also one without features.

/// UTF-8 text with its length in bytes. A null pointer with the length 0 is an empty text.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Utf8 {
    pub(crate) data: *const u8,
    pub(crate) size: usize,
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct FileResult {
    pub code: i32,
    pub sqlite: i32,
}

/// `Code::Argument` in failure.rs has the same number. That file needs the feature `backup`.
pub(crate) const ARGUMENT: i32 = 18;
pub(crate) const INTERNAL: i32 = 100;
