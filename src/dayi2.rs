//! The rules of the Dayi 二碼模式: the marks, the keys, and a table in memory.
//! docs/LIME_CORE_DAYI2.md defines the behavior. The host supplies the state and performs the action.
use crate::dayi::short_code;

/// The mark, its two-key code, and its single key. The single keys also select candidates 1 to 10.
const MARKS: [(char, [u8; 2], u8); 10] = [
    ('，', *b",m", b'\''),
    ('「', *b"rm", b'['),
    ('」', *b"tm", b']'),
    ('。', *b".m", b'-'),
    ('：', *b"=:", b'\\'),
    ('、', *b"mm", b'"'),
    ('（', *b"wm", b'{'),
    ('）', *b"em", b'}'),
    ('？', *b"jm", b'_'),
    ('；', *b"dm", b'|'),
];
/// This key starts a symbol. The second key follows the symbol table of the host.
const SYMBOL: char = '=';

/// The mark of a two-key code. It is before the characters with the same code.
pub fn mark(code: &[u16]) -> Option<char> {
    MARKS
        .iter()
        .find(|(_, keys, _)| code.iter().copied().eq(keys.iter().map(|&k| u16::from(k))))
        .map(|m| m.0)
}

fn slot(key: char) -> Option<usize> {
    MARKS.iter().position(|m| char::from(m.2) == key)
}

fn code_key(key: char) -> bool {
    key.is_ascii_lowercase() || key.is_ascii_digit() || matches!(key, ',' | '.' | '/' | ';')
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// A printed key. Codes use lowercase letters.
    Char(char),
    /// A digit of the numeric keypad.
    Keypad(u32),
    /// Another key of the numeric keypad. It is never a code key or a selection key.
    Typed(char),
    Space,
    Enter,
    Escape,
    Backspace,
    Delete,
    Home,
    End,
    Left,
    Right,
    Up,
    Down,
    Tab,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// The first key of a code that is not complete.
    pub open: Option<char>,
    /// The text is not empty.
    pub text: bool,
    /// The number of candidates on the page. It is zero if the list is not visible.
    pub page: u32,
    /// Down opened the list. This is possible only if 即時選字 is off.
    pub opened: bool,
    /// The setting 即時選字.
    pub live: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// The application gets the key.
    Pass,
    /// The key has no effect.
    Nothing,
    Beep,
    /// Start a code with this key.
    Open(char),
    /// Convert the open key and this key. A code without characters gives a sound and is cleared.
    Convert(char),
    /// Convert the open key alone.
    ConvertOne,
    /// Put this mark or typed character into the text.
    Insert(char),
    Send,
    ClearCode,
    DeleteBefore,
    DeleteAt,
    /// Home, End, Left and Right are 0 to 3.
    Move(u32),
    Boundary,
    /// Select this candidate of the page. The first candidate is 0.
    Select(u32),
    NextPage,
    PreviousPage,
    ShowList,
    HideList,
}

fn with_code(open: char, key: Key) -> Action {
    match key {
        Key::Escape | Key::Backspace => Action::ClearCode,
        Key::Tab => Action::Nothing,
        Key::Char(c) if open == SYMBOL || code_key(c) => Action::Convert(c),
        Key::Space if open == SYMBOL => Action::Convert(' '),
        Key::Space => Action::ConvertOne,
        _ => Action::Beep,
    }
}

/// Each key has one action. The host uses the same result to decide if it takes the key.
pub fn decide(state: State, key: Key) -> Action {
    if let Some(open) = state.open {
        return with_code(open, key);
    }
    let select = |n: u32| if n < state.page { Action::Select(n) } else { Action::Beep };
    let text = |action| if state.text { action } else { Action::Pass };
    match key {
        Key::Char(c) => {
            if let Some(n) = slot(c)
                && (n as u32) < state.page
            {
                return Action::Select(n as u32);
            }
            if state.opened {
                return match c.to_digit(10) {
                    Some(n) => select((n + 9) % 10),
                    None => Action::Nothing,
                };
            }
            if let Some(n) = slot(c) {
                Action::Insert(MARKS[n].0)
            } else if code_key(c) || c == SYMBOL {
                Action::Open(c)
            } else if c.is_ascii_uppercase() {
                Action::Insert(c)
            } else {
                text(Action::Insert(c))
            }
        }
        Key::Keypad(n) if state.page > 0 => select((n + 9) % 10),
        Key::Keypad(n) => text(Action::Insert(char::from_digit(n, 10).unwrap_or('0'))),
        Key::Typed(_) | Key::Space if state.opened => Action::Nothing,
        Key::Typed(c) => text(Action::Insert(c)),
        Key::Space => text(Action::Insert(' ')),
        Key::Enter => text(Action::Send),
        Key::Escape if state.opened => Action::HideList,
        Key::Escape => text(Action::Nothing),
        Key::Backspace => text(Action::DeleteBefore),
        Key::Delete => text(Action::DeleteAt),
        Key::Home => text(Action::Move(0)),
        Key::End => text(Action::Move(1)),
        Key::Left => text(Action::Move(2)),
        Key::Right => text(Action::Move(3)),
        Key::Tab => text(Action::Boundary),
        Key::Down if state.page > 0 => Action::NextPage,
        Key::Up if state.page > 0 => Action::PreviousPage,
        Key::Down if !state.live => text(Action::ShowList),
        Key::Up | Key::Down => text(Action::Nothing),
    }
}

/// The two-key codes of rows that are not in the database. A row needs eight bytes.
pub struct Table(Vec<([u16; 2], char)>);

impl Table {
    /// The rows are in source order. Codes are in lowercase.
    pub fn new<'a>(rows: impl Iterator<Item = (&'a [u16], &'a [u16])>) -> Self {
        let mut table: Vec<_> = rows
            .filter_map(|(code, word)| {
                let code = match short_code(code, word)[..] {
                    [a] => [a, 0],
                    [a, b] => [a, b],
                    _ => return None,
                };
                let word = char::decode_utf16(word.iter().copied()).next()?.ok()?;
                Some((code, word))
            })
            .collect();
        table.sort_by_key(|row| row.0); // A stable sort keeps the source order.
        table.shrink_to_fit();
        Self(table)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Visit each character one time, at the position of its first row.
    pub fn find(&self, code: &[u16], mut visit: impl FnMut(char)) {
        let code = match *code {
            [a] => [a, 0],
            [a, b] => [a, b],
            _ => return,
        };
        let first = self.0.partition_point(|row| row.0 < code);
        let end = first + self.0[first..].partition_point(|row| row.0 == code);
        let rows = &self.0[first..end];
        for (i, &(_, word)) in rows.iter().enumerate() {
            if !rows[..i].iter().any(|row| row.1 == word) {
                visit(word);
            }
        }
    }
}

#[cfg(test)]
mod tests;
