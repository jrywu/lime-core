//! The search for emoji and its C interface. `lime_emoji.h` describes it.
//!
//! The host gives the bytes of the data and says which emoji the device can show. It also gives the recent emoji of the
//! user, because the counts stay in its database. Nothing here reads a file.
//!
//! Safety: the host keeps the bytes alive until `lime_emoji_close`, and each other input until the call returns. The
//! callbacks must not throw.
use crate::ffi::{ARGUMENT, FileResult, INTERNAL, Utf8};
use data::{Data, GROUPS, Row};
use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, MutexGuard, PoisonError};

mod data;

const CANDIDATE: i32 = 0;
const PANEL: i32 = 1;

/// The small letters with accents of the Latin alphabet, after their letter without an accent. tests/test_emoji_data.py
/// compares them with Unicode.
const ACCENTS: [&str; 25] = [
    "aàáâãäåāăąǎǟǡǻȁȃȧḁạảấầẩẫậắằẳẵặ", "bḃḅḇ", "cçćĉċčḉ", "dďḋḍḏḑḓ", "eèéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệ", "fḟ", "gĝğġģǧǵḡ", "hĥȟḣḥḧḩḫẖ",
    "iìíîïĩīĭįǐȉȋḭḯỉị", "jĵǰ", "kķǩḱḳḵ", "lĺļľḷḹḻḽ", "mḿṁṃ", "nñńņňǹṅṇṉṋ", "oòóôõöōŏőơǒǫǭȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợ", "pṕṗ",
    "rŕŗřȑȓṙṛṝṟ", "sśŝşšșṡṣṥṧṩ", "tţťțṫṭṯṱẗ", "uùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữự", "vṽṿ", "wŵẁẃẅẇẉẘ", "xẋẍ", "yýÿŷȳẏẙỳỵỷỹ", "zźżžẑẓẕ",
];

/// A set of rows, one bit for each row
#[derive(Clone)]
struct Rows(Vec<u64>);

impl Rows {
    fn new(count: usize, all: bool) -> Self {
        Self(vec![if all { u64::MAX } else { 0 }; count.div_ceil(64)])
    }

    fn add(&mut self, row: usize) {
        self.0[row / 64] |= 1 << (row % 64);
    }

    fn has(&self, row: usize) -> bool {
        self.0[row / 64] >> (row % 64) & 1 != 0
    }

    fn remove(&mut self, row: usize) {
        self.0[row / 64] &= !(1 << (row % 64));
    }

    fn join(&mut self, other: &Self, change: fn(u64, u64) -> u64) {
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a = change(*a, *b));
    }
}

/// The parts that the host can change
struct Host {
    shown: Rows,
    /// The rows of the recent emoji, the last use first
    used: Vec<usize>,
}

pub struct Session {
    data: Data<'static>,
    host: Mutex<Host>,
}

/// A small letter without its accent
fn fold(character: char) -> impl Iterator<Item = char> {
    character
        .to_lowercase()
        // A letter can have its accent as a character of its own.
        .filter(|letter| !matches!(letter, '\u{300}'..='\u{36f}'))
        .map(|letter| {
            let place = if letter < '\u{c0}' { None } else { ACCENTS.iter().find(|list| list.contains(letter)) };
            place.map_or(letter, |list| list.chars().next().unwrap())
        })
}

/// The ranges of `isCjkCodePoint` in LimeDB.java, with the small gaps between them
fn is_chinese(character: char) -> bool {
    matches!(character as u32, 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2ebef | 0x30000..=0x3134f)
}

/// The rows with this typed word, or None if it has no letter and no digit. `_` divides a word. All its parts must
/// match, and only the last one can be the start of a word.
fn rows_with(data: &Data, word: &str) -> Option<Rows> {
    let mut result: Option<Rows> = None;
    let last = word.split('_').count() - 1;
    for (number, part) in word.split('_').enumerate() {
        let part: String = part.chars().flat_map(fold).collect();
        if part.is_empty() {
            continue;
        }
        let mut found = Rows::new(data.row_count(), false);
        data.places(data.find(&part, number < last)).for_each(|row| found.add(row));
        match &mut result {
            Some(result) => result.join(&found, |a, b| a & b),
            None => result = Some(found),
        }
    }
    result
}

/// The rows that match the text, in two groups. The list has the first group before the second one, and `ordered` gives the
/// order inside each group. A row can be in both groups. Then it belongs to the first one.
///
/// Panel: the first group has the rows that match all words, and the second one is empty.
/// Candidate: the first group has the rows that match one of the typed words. The second one has the rows that match only
/// the first character of a Chinese word.
///
/// The matches are the matches of LIME, `buildEmojiCandidateQuery` and `buildEmojiPanelSearchQuery` in LimeDB.java. The two
/// groups of the candidates are a decision of the owner. The complete rule for them is in this function.
fn search(data: &Data, panel: bool, text: &str) -> [Rows; 2] {
    let (mut words, mut characters) = (None::<Rows>, Rows::new(data.row_count(), false));
    for word in text.split_whitespace() {
        let word: String = word.chars().filter(|&ch| ch == '_' || ch.is_alphanumeric()).collect();
        let mut letters = word.chars();
        let (first, more) = (letters.next(), letters.next().is_some());
        if !panel && !more && first.is_some_and(|letter| letter.is_ascii_alphabetic()) {
            continue;
        }
        let Some(found) = rows_with(data, &word) else { continue };
        if let Some(first) = first.filter(|&first| !panel && more && is_chinese(first)) {
            characters.join(&rows_with(data, first.encode_utf8(&mut [0; 4])).unwrap(), |a, b| a | b);
        }
        match &mut words {
            Some(words) => words.join(&found, if panel { |a, b| a & b } else { |a, b| a | b }),
            None => words = Some(found),
        }
    }
    [words.unwrap_or_else(|| Rows::new(data.row_count(), false)), characters]
}

/// An emoji can occur with and without U+FE0F.
fn plain(emoji: &str, output: &mut String) {
    output.clear();
    output.extend(emoji.chars().filter(|&ch| ch != '\u{fe0f}'));
}

impl Session {
    fn host(&self) -> MutexGuard<'_, Host> {
        // No callback runs while this lock is held, so a panic cannot leave a part of a change.
        self.host.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_used<'a>(&self, used: impl Iterator<Item = (&'a str, i64)>) {
        let (mut newest, mut key) = (HashMap::<String, i64>::new(), String::new());
        for (emoji, time) in used {
            plain(emoji, &mut key);
            newest.entry(key.clone()).and_modify(|old| *old = time.max(*old)).or_insert(time);
        }
        let mut rows = Vec::new();
        for row in 0..self.data.row_count() {
            plain(self.data.row(row).emoji, &mut key);
            rows.extend(newest.get(&key).map(|&time| (time, row)));
        }
        // Two emoji of the same second stay in the order of Unicode.
        rows.sort_by_key(|&(time, _)| std::cmp::Reverse(time));
        let mut used: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
        used.shrink_to_fit();
        self.host().used = used;
    }

    /// The first rows of a search. Each group has the recent emoji first, and then the others in the order of Unicode. The
    /// limit counts all groups together.
    fn ordered(&self, groups: [Rows; 2], limit: usize) -> Vec<usize> {
        let host = self.host();
        let mut rows = Vec::new();
        for mut found in groups {
            found.join(&host.shown, |a, b| a & b);
            rows.iter().for_each(|&row| found.remove(row));
            let recent = rows.len();
            rows.extend(host.used.iter().copied().filter(|&row| found.has(row)).take(limit - recent));
            rows[recent..].iter().for_each(|&row| found.remove(row));
            let left = limit - rows.len();
            rows.extend((0..self.data.row_count()).filter(|&row| found.has(row)).take(left));
        }
        rows
    }
}

#[repr(C)]
pub struct RowView {
    emoji: Utf8,
    name_en: Utf8,
    name_tw: Utf8,
    group: i32,
    version: i32,
}

impl RowView {
    fn new(row: Row) -> Self {
        let [emoji, name_en, name_tw] = [row.emoji, row.name_en, row.name_tw].map(Utf8::view);
        Self { emoji, name_en, name_tw, group: row.group.into(), version: row.version.into() }
    }
}

#[repr(C)]
pub struct Use {
    emoji: Utf8,
    last_used: i64,
}

type Visit = unsafe extern "C" fn(*mut c_void, *const RowView, usize);
type CanShow = unsafe extern "C" fn(*mut c_void, *const RowView) -> i32;

/// Run one function of the interface. An error is a number of `lime_files.h`.
fn run(work: impl FnOnce() -> Result<(), i32>) -> FileResult {
    let code = match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => INTERNAL,
    };
    FileResult { code, sqlite: 0 }
}

unsafe fn session<'a>(session: *const Session) -> Result<&'a Session, i32> {
    unsafe { session.as_ref() }.ok_or(ARGUMENT)
}

/// Give the rows to the host. No lock is held, so the callback can use the session.
unsafe fn show(session: &Session, rows: &[usize], visit: Option<Visit>, context: *mut c_void) -> Result<(), i32> {
    let views: Vec<_> = rows.iter().map(|&row| RowView::new(session.data.row(row))).collect();
    unsafe { visit.ok_or(ARGUMENT)?(context, views.as_ptr(), views.len()) };
    Ok(())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_emoji_open(data: *const u8, size: usize, output: *mut *mut Session) -> FileResult {
    run(|| {
        if output.is_null() {
            return Err(ARGUMENT);
        }
        unsafe { output.write(std::ptr::null_mut()) };
        if data.is_null() || size > isize::MAX as usize {
            return Err(ARGUMENT);
        }
        let data = Data::open(unsafe { std::slice::from_raw_parts(data, size) })?;
        let host = Host { shown: Rows::new(data.row_count(), true), used: Vec::new() };
        unsafe { output.write(Box::into_raw(Box::new(Session { data, host: Mutex::new(host) }))) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_emoji_filter(
    this: *const Session, can_show: Option<CanShow>, context: *mut c_void,
) -> FileResult {
    run(|| {
        let this = unsafe { session(this) }?;
        let mut shown = Rows::new(this.data.row_count(), can_show.is_none());
        if let Some(can_show) = can_show {
            for row in 0..this.data.row_count() {
                if unsafe { can_show(context, &RowView::new(this.data.row(row))) } != 0 {
                    shown.add(row);
                }
            }
        }
        this.host().shown = shown;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_emoji_set_used(this: *const Session, used: *const Use, count: usize) -> FileResult {
    run(|| {
        let this = unsafe { session(this) }?;
        let used = match count {
            0 => &[],
            _ if used.is_null() || count > isize::MAX as usize / size_of::<Use>() => return Err(ARGUMENT),
            _ => unsafe { std::slice::from_raw_parts(used, count) },
        };
        this.set_used(used.iter().filter_map(|entry| Some((unsafe { entry.emoji.read() }?, entry.last_used))));
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_emoji_search(
    this: *const Session, mode: i32, text: Utf8, limit: usize, visit: Option<Visit>, context: *mut c_void,
) -> FileResult {
    run(|| {
        let this = unsafe { session(this) }?;
        let text = unsafe { text.read() }.ok_or(ARGUMENT)?;
        if !matches!(mode, CANDIDATE | PANEL) || visit.is_none() {
            return Err(ARGUMENT);
        }
        let found = search(&this.data, mode == PANEL, text);
        unsafe { show(this, &this.ordered(found, limit), visit, context) }
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_emoji_recent(
    this: *const Session, limit: usize, visit: Option<Visit>, context: *mut c_void,
) -> FileResult {
    run(|| {
        let this = unsafe { session(this) }?;
        let rows: Vec<_> = {
            let host = this.host();
            host.used.iter().copied().filter(|&row| host.shown.has(row)).take(limit).collect()
        };
        unsafe { show(this, &rows, visit, context) }
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_emoji_group(
    this: *const Session, group: i32, visit: Option<Visit>, context: *mut c_void,
) -> FileResult {
    run(|| {
        let this = unsafe { session(this) }?;
        if !(0..i32::from(GROUPS)).contains(&group) {
            return Err(ARGUMENT);
        }
        let rows: Vec<_> = {
            let host = this.host();
            let wanted = |&row: &usize| host.shown.has(row) && i32::from(this.data.row(row).group) == group;
            (0..this.data.row_count()).filter(wanted).collect()
        };
        unsafe { show(this, &rows, visit, context) }
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn lime_emoji_close(this: *mut Session) -> FileResult {
    run(|| {
        if !this.is_null() {
            drop(unsafe { Box::from_raw(this) });
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests;
