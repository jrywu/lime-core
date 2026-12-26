//! Desktop composition edits. The caller supplies a private copy of unit metadata.
//! All strings are borrowed UTF-16 views. No reference survives a host call.
use crate::model_ffi::{Text, boundary, given, slice, slice_mut};
use crate::selection::tail;
use std::sync::atomic::{AtomicU64, Ordering};

/// No result. As a cursor, it is the place before the first unit.
const NONE: usize = usize::MAX;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
#[derive(Clone, Copy)]
struct Cell {
    key: Text,
    value: Text,
    count: usize,
    span: usize,
    selected: u32,
    initial: u32,
    locked: i32,
    end: i32,
    /// A phrase boundary of the user follows this unit.
    boundary: i32,
}
#[repr(C)]
struct Item {
    start: usize,
    indices: *const u32,
    count: usize,
}
impl Item {
    fn indices(&self) -> &[u32] {
        unsafe { slice(self.indices, self.count) }
    }
}
#[repr(C)]
struct State {
    cursor: usize,
    anchor: usize,
    phonetic: i32,
    reset_graph: i32,
    clear_menu: i32,
    /// The cursor can be before the first unit.
    front: i32,
}
impl State {
    fn mark(&mut self, units: &[Cell], right: bool) -> bool {
        if self.cursor >= units.len() || units[self.cursor].key.units().is_empty() {
            return false;
        }
        let next = if right {
            self.cursor + 1
        } else {
            self.cursor.wrapping_sub(1)
        };
        let origin = if self.anchor < units.len() {
            self.anchor
        } else {
            self.cursor
        };
        if next >= units.len() || next.abs_diff(origin) >= 8 || units[next].key.units().is_empty() {
            return false;
        }
        self.anchor = if next == origin { NONE } else { origin };
        self.cursor = next;
        true
    }

    fn split(units: &mut [Cell], pos: usize) {
        for (i, u) in units[..pos].iter_mut().rev().take(8).enumerate() {
            if u.span > i + 1 {
                u.span = 0;
            }
        }
    }
    fn choose(&mut self, units: &mut [Cell], menu: &[Item], index: u32) -> bool {
        let (start, indices) = if menu.is_empty() {
            (self.target(units), std::slice::from_ref(&index))
        } else if let Some(item) = menu.get(index as usize) {
            (item.start, item.indices())
        } else {
            return false;
        };
        if indices.is_empty()
            || start >= units.len()
            || indices.len() > units.len() - start
            || units[start..]
                .iter()
                .zip(indices)
                .any(|(u, &i)| i as usize >= u.count)
        {
            return false;
        }
        Self::split(units, start);
        for (u, &i) in units[start..].iter_mut().zip(indices) {
            u.selected = i;
            u.locked = 1;
            u.span = 0;
        }
        units[start].span = indices.len();
        if self.front == 0 {
            self.cursor = start + indices.len() - 1;
        } else if start > 0 && indices.len() > 1 {
            // In the two-key mode, the cursor stays. A phrase that does not start the text is closed.
            units[start - 1].boundary = 1;
            units[start + indices.len() - 1].boundary = 1;
        }
        self.reset_graph = 1;
        self.clear_menu = 1;
        true
    }
    /// The unit of the candidate list. In the two-key mode, it follows the cursor.
    /// At the end of the text, it is the last unit.
    fn target(&self, units: &[Cell]) -> usize {
        if self.front != 0 && !units.is_empty() {
            self.cursor.wrapping_add(1).min(units.len() - 1)
        } else {
            self.cursor
        }
    }
    fn highlight(&self, units: &[Cell], menu: &[Item]) -> usize {
        let cursor = self.target(units);
        let Some(current) = units.get(cursor) else {
            return 0;
        };
        if menu.is_empty() {
            return current.selected as usize;
        }
        let mut start = cursor;
        let mut end = cursor;
        while start > 0 && units[start - 1].end == 0 {
            start -= 1;
        }
        while end + 1 < units.len() && units[end].end == 0 {
            end += 1;
        }
        let mut single = 0;
        let mut characters = false;
        for (i, item) in menu.iter().enumerate() {
            let indices = item.indices();
            // A phrase after the characters is a learned phrase of a menu with a fixed order. The highlight stays on the
            // character, so the menu opens on its usual page.
            if characters && indices.len() > 1 {
                break;
            }
            characters |= indices.len() == 1;
            if item.start == cursor && indices == [current.selected] {
                single = i;
            }
            if item.start == start
                && indices
                    .iter()
                    .copied()
                    .eq(units[start..=end].iter().map(|u| u.selected))
            {
                return i;
            }
        }
        single
    }
    fn insert(&mut self, units: &mut [Cell]) -> usize {
        let pos = units.len().min(self.cursor.wrapping_add(1));
        if pos < units.len() {
            Self::split(units, pos);
            self.reset_graph = 1;
        }
        self.cursor = pos;
        self.anchor = NONE;
        self.clear_menu = 1;
        pos
    }
    fn erase(&mut self, units: &mut [Cell]) -> usize {
        self.clear_menu = 1;
        self.anchor = NONE;
        if self.cursor >= units.len() {
            return NONE;
        }
        let pos = self.cursor;
        self.reset_graph = 1;
        Self::split(units, pos);
        self.cursor = if pos == 0 && self.front != 0 && units.len() > 1 {
            NONE
        } else {
            pos.saturating_sub(1)
        };
        let previous = if pos == 0 { 1 } else { pos - 1 };
        if self.phonetic == 0
            && let Some(u) = units.get_mut(previous)
            && u.locked == 0
        {
            u.selected = u.initial;
        }
        pos
    }
    /// Remove the unit after the cursor.
    fn erase_next(&mut self, units: &mut [Cell]) -> usize {
        let pos = self.cursor.wrapping_add(1);
        if pos >= units.len() {
            return NONE;
        }
        self.clear_menu = 1;
        self.anchor = NONE;
        self.reset_graph = 1;
        Self::split(units, pos);
        if units.len() == 1 {
            self.cursor = 0;
        }
        pos
    }
    /// Set or remove the phrase boundary before the cursor.
    fn boundary(&mut self, units: &mut [Cell]) -> bool {
        let Some(unit) = units.get_mut(self.cursor) else {
            return false;
        };
        unit.boundary = i32::from(unit.boundary == 0);
        if unit.boundary != 0 {
            Self::split(units, self.cursor + 1);
        }
        self.reset_graph = 1;
        self.clear_menu = 1;
        true
    }
    fn lock_phrase(&mut self, units: &mut [Cell]) -> bool {
        let first = self.anchor.min(self.cursor);
        let last = self.anchor.max(self.cursor);
        if last >= units.len() || first == last || last - first >= 8 {
            return false;
        }
        let valid = units[first..=last].iter().all(|u| {
            let value = u.value.units();
            !u.key.units().is_empty() && !value.is_empty() && tail(value, 1) == value
        });
        if !valid {
            return false;
        }
        Self::split(units, first);
        for u in &mut units[first..=last] {
            u.locked = 1;
            u.span = 0;
            u.end = 0;
        }
        units[first].span = last - first + 1;
        units[last].end = 1;
        self.cursor = last;
        self.anchor = NONE;
        self.reset_graph = 1;
        true
    }
    /// The size of the first phrase, if the host can send it alone. The insertion point keeps its place in the text.
    /// With NONE, nothing changes. include/session.h tells the host what to do then.
    fn release(&mut self, units: &[Cell], segment: usize) -> usize {
        let count = if segment == 0 {
            units.iter().position(|u| u.end != 0).map_or(1, |i| i + 1)
        } else {
            segment
        };
        // The number of units before the insertion point. Only the two-key mode has a place before the first unit, so only
        // this mode can send a phrase that ends at the insertion point.
        let place = self.cursor.wrapping_add(1);
        if count >= units.len() || place < count + usize::from(self.front == 0) {
            return NONE;
        }
        self.cursor = self.cursor.wrapping_sub(count);
        self.anchor = NONE;
        self.reset_graph = 1;
        self.clear_menu = 1;
        count
    }
}

// Each request uses one stack frame in the adapter. The pointers refer to
// disjoint arrays. The adapter discards the temporary state on failure.
#[repr(C)]
struct Request {
    state: State,
    cells: *mut Cell,
    count: usize,
    menu: *const Item,
    menu_count: usize,
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_session_edit(req: *mut Request, op: u32, arg: usize) -> usize {
    boundary(NONE, || {
        let req = given(unsafe { req.as_mut() });
        let units = unsafe { slice_mut(req.cells, req.count) };
        let menu = unsafe { slice(req.menu, req.menu_count) };
        let s = &mut req.state;
        let ok = match op {
            0 => s.mark(units, arg != 0),
            1 => return s.insert(units),
            2 => return s.erase(units),
            3 => s.choose(units, menu, arg as u32),
            4 => return s.highlight(units, menu),
            5 => s.lock_phrase(units),
            6 => return s.release(units, arg),
            7 => {
                return units
                    .iter()
                    .take(s.cursor.wrapping_add(1))
                    .map(|u| u.value.units().len())
                    .sum();
            }
            8 => {
                return units
                    .iter()
                    .skip(s.cursor.wrapping_add(1))
                    .map(|u| u.value.units().len())
                    .sum();
            }
            9 if !units.is_empty() => {
                s.cursor = match arg {
                    0 if s.front != 0 => NONE,
                    0 => 0,
                    1 => units.len() - 1,
                    2 if s.cursor == 0 && s.front != 0 => NONE,
                    2 if s.cursor > 0 && s.cursor != NONE => s.cursor - 1,
                    3 if s.cursor.wrapping_add(1) < units.len() => s.cursor.wrapping_add(1),
                    _ => return NONE,
                };
                true
            }
            13 => return s.target(units),
            10 if arg <= units.len() => {
                State::split(units, arg);
                true
            }
            11 => return s.erase_next(units),
            12 => s.boundary(units),
            _ => false,
        };
        if ok { 0 } else { NONE }
    })
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_session_slot(
    words: *const Text,
    count: usize,
    short: i32,
    slot: usize,
    keep: *mut u32,
    selected: *mut u32,
) -> usize {
    boundary(NONE, || {
        let selected = given(unsafe { selected.as_mut() });
        let keep = given((!keep.is_null()).then_some(keep));
        if slot >= count {
            return NONE;
        }
        let words = unsafe { slice(words, count) };
        let valid =
            |word: &Text| !word.units().is_empty() && (short == 0 || word.units() != [0x2394]);
        if !valid(&words[slot]) {
            return NONE;
        }
        let mut size = 0;
        for (i, word) in words.iter().enumerate() {
            if valid(word) {
                if slot == i {
                    *selected = size as u32;
                }
                unsafe { keep.add(size).write(i as u32) };
                size += 1;
            }
        }
        size
    })
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
extern "C" fn lime_session_context(text: Text) -> usize {
    boundary(0, || tail(text.units(), 8).len())
}

#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
extern "C" fn lime_session_begin() -> u64 {
    loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

// A replacement composition or a nested action invalidates the previous ID.
#[cfg_attr(any(windows, target_vendor = "apple"), unsafe(no_mangle))]
unsafe extern "C" fn lime_session_finish(pending: *mut u64, id: u64, accepted: i32) -> i32 {
    let Some(pending) = (unsafe { pending.as_mut() }) else { return 0 };
    if id == 0 || *pending != id {
        return 0;
    }
    *pending = 0;
    if accepted != 0 { 1 } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The largest buffer, as in include/session.h. The library itself has no limit.
    const MAXIMUM: usize = 64;
    /// Edit a text of `count` units. The result is the return value and the new cursor.
    fn edit(front: i32, cursor: usize, cells: &mut [Cell], op: u32, arg: usize) -> (usize, usize) {
        let mut request = Request {
            state: State { cursor, anchor: NONE, phonetic: 0, reset_graph: 0, clear_menu: 0, front },
            cells: cells.as_mut_ptr(),
            count: cells.len(),
            menu: std::ptr::null(),
            menu_count: 0,
        };
        let result = unsafe { lime_session_edit(&mut request, op, arg) };
        (result, request.state.cursor)
    }
    fn cells(count: usize) -> Vec<Cell> {
        let text = Text::view(&[0x4e00]);
        let cell = Cell {
            key: text, value: text, count: 1, span: 1, selected: 0, initial: 0, locked: 0, end: 1, boundary: 0,
        };
        vec![cell; count]
    }

    #[test]
    fn the_cursor_can_be_before_the_first_unit() {
        let c = &mut cells(3);
        assert_eq!(edit(1, 2, c, 9, 0), (0, NONE)); // Home
        assert_eq!(edit(1, 0, c, 9, 2), (0, NONE)); // Left
        assert_eq!(edit(1, NONE, c, 9, 2), (NONE, NONE));
        assert_eq!(edit(1, NONE, c, 9, 3), (0, 0)); // Right
        assert_eq!(edit(1, 2, c, 9, 3), (NONE, 2));
        assert_eq!(edit(1, NONE, c, 9, 1), (0, 2)); // End
        assert_eq!(edit(1, NONE, c, 1, 0), (0, 0)); // The new unit is the first unit.
        assert_eq!(edit(1, NONE, c, 7, 0).0, 0); // Text before and after the cursor
        assert_eq!(edit(1, NONE, c, 8, 0).0, 3);
        // 智慧選字 stops after the first unit.
        assert_eq!(edit(0, 2, c, 9, 0), (0, 0));
        assert_eq!(edit(0, 0, c, 9, 2), (NONE, 0));
        assert_eq!(edit(0, 0, c, 2, 0), (0, 0));
    }

    #[test]
    fn both_deletions_keep_the_cursor_in_place() {
        let c = &mut cells(3);
        assert_eq!(edit(1, 1, c, 2, 0), (1, 0)); // before the cursor
        assert_eq!(edit(1, 0, c, 2, 0), (0, NONE));
        assert_eq!(edit(1, NONE, c, 2, 0), (NONE, NONE));
        assert_eq!(edit(1, NONE, c, 11, 0), (0, NONE)); // at the cursor
        assert_eq!(edit(1, 0, c, 11, 0), (1, 0));
        assert_eq!(edit(1, 2, c, 11, 0), (NONE, 2));
        let c = &mut cells(1);
        assert_eq!(edit(1, 0, c, 2, 0), (0, 0));
        assert_eq!(edit(1, NONE, c, 11, 0), (0, 0));
    }

    #[test]
    fn the_list_belongs_to_the_unit_after_the_cursor() {
        let c = &mut cells(3);
        assert_eq!(edit(1, NONE, c, 13, 0).0, 0);
        assert_eq!(edit(1, 0, c, 13, 0).0, 1);
        assert_eq!(edit(1, 2, c, 13, 0).0, 2);
        assert_eq!(edit(0, 1, c, 13, 0).0, 1);
    }

    /// The text has the phrase of the first characters. In a menu with a fixed order, a learned phrase is after the characters.
    #[test]
    fn the_highlight_of_a_learned_phrase_is_on_its_character() {
        let c = &mut cells(2);
        c[0].end = 0;
        c[0].span = 2;
        let (phrase, first, second) = ([0u32, 0], [0u32], [1u32]);
        let item = |indices: &[u32]| Item { start: 0, indices: indices.as_ptr(), count: indices.len() };
        for (menu, wanted) in [
            ([item(&phrase), item(&second), item(&first)], 0),
            ([item(&second), item(&first), item(&phrase)], 1),
        ] {
            let mut request = Request {
                state: State { cursor: 0, anchor: NONE, phonetic: 0, reset_graph: 0, clear_menu: 0, front: 0 },
                cells: c.as_mut_ptr(),
                count: c.len(),
                menu: menu.as_ptr(),
                menu_count: menu.len(),
            };
            assert_eq!(unsafe { lime_session_edit(&mut request, 4, 0) }, wanted);
            // The entry at the end can be selected.
            let place = menu.iter().position(|item| item.count == 2).unwrap();
            assert_eq!(unsafe { lime_session_edit(&mut request, 3, place) }, 0);
            assert_eq!((c[0].span, c[0].locked), (2, 1));
        }
    }

    #[test]
    fn a_boundary_splits_a_selected_phrase() {
        let c = &mut cells(3);
        c[0].span = 3;
        assert_eq!(edit(1, NONE, c, 12, 0).0, NONE);
        assert_eq!(edit(1, 0, c, 12, 0), (0, 0));
        assert_eq!((c[0].boundary, c[0].span), (1, 0));
        assert_eq!(edit(1, 0, c, 12, 0), (0, 0));
        assert_eq!(c[0].boundary, 0);
    }

    #[test]
    fn a_selection_keeps_the_cursor_and_closes_a_phrase() {
        let select = |front, cursor, start, count: usize| {
            let c = &mut cells(4);
            let indices = vec![0; count];
            let menu = [Item { start, indices: indices.as_ptr(), count }];
            let mut request = Request {
                state: State { cursor, anchor: NONE, phonetic: 0, reset_graph: 0, clear_menu: 0, front },
                cells: c.as_mut_ptr(),
                count: 4,
                menu: menu.as_ptr(),
                menu_count: 1,
            };
            assert_eq!(unsafe { lime_session_edit(&mut request, 3, 0) }, 0);
            let boundaries: Vec<_> = c.iter().map(|u| u.boundary).collect();
            (request.state.cursor, boundaries)
        };
        assert_eq!(select(1, 0, 1, 2), (0, vec![1, 0, 1, 0]));
        assert_eq!(select(1, 3, 2, 2), (3, vec![0, 1, 0, 1]));
        assert_eq!(select(1, NONE, 0, 2), (NONE, vec![0; 4])); // The phrase starts the text.
        assert_eq!(select(1, 0, 1, 1), (0, vec![0; 4])); // one character
        assert_eq!(select(0, 0, 1, 2), (2, vec![0; 4])); // 智慧選字
    }

    #[test]
    fn the_first_part_leaves_the_cursor_in_place() {
        let c = &mut cells(4);
        assert_eq!(edit(1, 3, c, 6, 2), (2, 1));
        assert_eq!(edit(1, 1, c, 6, 2), (2, NONE)); // The new first place is before the first unit.
        assert_eq!(edit(0, 3, c, 6, 2), (2, 1));
        assert_eq!(edit(0, 2, c, 6, 2), (2, 0));
        // The first phrase stays with a cursor inside it, and 智慧選字 has no place before the first unit.
        assert_eq!(edit(1, 0, c, 6, 2), (NONE, 0));
        assert_eq!(edit(1, NONE, c, 6, 2), (NONE, NONE));
        assert_eq!(edit(0, 1, c, 6, 2), (NONE, 1));
        assert_eq!(edit(0, 0, c, 6, 2), (NONE, 0));
        assert_eq!(edit(0, 0, c, 6, 1), (NONE, 0));
        // Without a size, the first phrase ends at the first unit with the mark. The complete text is no first part.
        c[0].end = 0;
        assert_eq!(edit(0, 1, c, 6, 0), (NONE, 1));
        assert_eq!(edit(0, 2, c, 6, 0), (2, 0));
        assert_eq!(edit(0, 3, c, 6, 4), (NONE, 3));
    }

    /// A host as include/session.h describes it, with the text of the document around the buffer. A number is a unit.
    struct Host {
        front: i32,
        accepts: bool,
        before: Vec<usize>,
        units: Vec<usize>,
        after: Vec<usize>,
        cursor: usize,
    }
    impl Host {
        /// Type a unit. `first` is the size of the first phrase.
        fn insert(&mut self, unit: usize, limit: usize, first: usize) {
            let c = &mut cells(self.units.len());
            if self.units.len() >= limit {
                let (count, cursor) = edit(self.front, self.cursor, c, 6, first);
                if count != NONE && self.accepts {
                    self.before.extend(self.units.drain(..count));
                    c.truncate(self.units.len());
                    self.cursor = cursor;
                }
            }
            let (place, cursor) = edit(self.front, self.cursor, c, 1, 0);
            self.units.insert(place, unit);
            self.cursor = cursor;
            // The buffer had the largest size, so the complete text goes out after the insertion.
            if self.units.len() > MAXIMUM {
                let rest = self.units.split_off(cursor + 1);
                self.before.append(&mut self.units);
                self.after.splice(..0, rest);
                self.cursor = if self.front == 0 { 0 } else { NONE };
            }
        }
        fn document(&self) -> Vec<usize> {
            [&self.before[..], &self.units, &self.after].concat()
        }
    }

    #[test]
    fn a_refused_first_part_changes_nothing() {
        let c = &mut cells(4);
        let mut request = Request {
            state: State { cursor: 1, anchor: 2, phonetic: 0, reset_graph: 0, clear_menu: 0, front: 0 },
            cells: c.as_mut_ptr(),
            count: 4,
            menu: std::ptr::null(),
            menu_count: 0,
        };
        assert_eq!(unsafe { lime_session_edit(&mut request, 6, 2) }, NONE);
        let state = &request.state;
        assert_eq!((state.cursor, state.anchor, state.reset_graph, state.clear_menu), (1, 2, 0, 0));
    }

    #[test]
    fn a_full_buffer_gets_the_unit_at_the_cursor() {
        assert!(include_str!("../include/session.h").contains(&format!("MaximumUnits = {MAXIMUM};")));
        for (front, accepts, size) in [0, 1].into_iter().flat_map(|front| {
            [(front, true, 8), (front, false, 8), (front, true, MAXIMUM), (front, false, MAXIMUM)]
        }) {
            // In 智慧選字, the cursor is always after a unit. In the two-key mode, it can be before the first unit.
            for place in usize::from(front == 0)..=size {
                for first in 1..=size {
                    let mut host = Host {
                        front,
                        accepts,
                        before: vec![],
                        units: (0..size).collect(),
                        after: vec![],
                        cursor: place.wrapping_sub(1),
                    };
                    let mut wanted = host.units.clone();
                    for i in 0..3 {
                        host.insert(size + i, 8, first);
                        wanted.insert(place + i, size + i);
                        assert_eq!(host.document(), wanted, "{front} {accepts} {size}, place {place}, first phrase {first}");
                    }
                }
            }
        }
    }

    #[test]
    fn reject_duplicate_and_stale_callbacks() {
        let first = lime_session_begin();
        let mut pending = first;
        let finish = |pending: *mut u64, id, accepted| unsafe { lime_session_finish(pending, id, accepted) };
        assert_eq!(finish(&mut pending, first, 0), -1);
        assert_eq!(finish(&mut pending, first, 1), 0);
        let next = lime_session_begin();
        pending = next;
        assert_eq!(finish(&mut pending, first, 0), 0);
        assert_eq!(finish(&mut pending, next, 1), 1);
        assert_eq!(finish(&mut pending, next, 1), 0);
        assert_eq!(finish(std::ptr::null_mut(), next, 1), 0);
    }

    /// The host gives a null pointer or an impossible length.
    #[test]
    fn a_wrong_argument_has_no_effect() {
        let null = std::ptr::null_mut::<u8>();
        let state = State { cursor: 0, anchor: NONE, phonetic: 0, reset_graph: 0, clear_menu: 0, front: 0 };
        let mut request = Request { state, cells: null.cast(), count: 1, menu: null.cast(), menu_count: 0 };
        unsafe {
            assert_eq!(lime_session_edit(null.cast(), 0, 0), NONE);
            assert_eq!(lime_session_edit(&mut request, 0, 0), NONE);
            request.count = 0;
            request.menu_count = usize::MAX;
            assert_eq!(lime_session_edit(&mut request, 0, 0), NONE);
            let (mut keep, mut selected) = (0, 0);
            assert_eq!(lime_session_slot(null.cast(), 1, 0, 0, &mut keep, &mut selected), NONE);
            assert_eq!(lime_session_slot(null.cast(), 0, 0, 0, null.cast(), &mut selected), NONE);
            assert_eq!(lime_session_slot(null.cast(), 0, 0, 0, &mut keep, null.cast()), NONE);
        }
    }
}
