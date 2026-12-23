use super::*;

const TEXT: State = State { open: None, text: true, page: 3, opened: false, live: true };
const EMPTY: State = State { text: false, page: 0, ..TEXT };
const HIDDEN: State = State { page: 0, live: false, ..TEXT };
const OPENED: State = State { opened: true, live: false, ..TEXT };
const CODE: State = State { open: Some('a'), ..TEXT };

fn keys(text: &str) -> impl Iterator<Item = Key> {
    text.chars().map(Key::Char)
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[test]
fn marks_have_two_keys_or_one_key() {
    let table = "，,m'「rm[」tm]。.m-：=:\\、mm\"（wm{）em}？jm_；dm|";
    let table: Vec<char> = table.chars().collect();
    for row in table.chunks(4) {
        let code: String = row[1..3].iter().collect();
        assert_eq!(mark(&wide(&code)), Some(row[0]));
        assert_eq!(decide(EMPTY, Key::Char(row[3])), Action::Insert(row[0]));
        assert_eq!(decide(HIDDEN, Key::Char(row[3])), Action::Insert(row[0]));
    }
    assert_eq!(table.len(), 40);
    assert_eq!(mark(&wide("am")), None);
    assert_eq!(mark(&wide(",")), None);
}

#[test]
fn two_keys_make_a_code() {
    for key in "abcxyz0123456789,./;=".chars() {
        for state in [EMPTY, TEXT, HIDDEN] {
            assert_eq!(decide(state, Key::Char(key)), Action::Open(key));
        }
    }
    for key in "abcxyz0123456789,./;".chars() {
        assert_eq!(decide(CODE, Key::Char(key)), Action::Convert(key));
    }
    assert_eq!(decide(CODE, Key::Space), Action::ConvertOne);
}

#[test]
fn an_open_code_takes_no_other_key() {
    for state in [CODE, State { text: false, page: 0, ..CODE }, State { page: 0, live: false, ..CODE }] {
        for key in keys("'[]-\\\"{}_|!<?A=`").chain([
            Key::Enter, Key::Delete, Key::Home, Key::End, Key::Left, Key::Right, Key::Up, Key::Down, Key::Keypad(1),
        ]) {
            assert_eq!(decide(state, key), Action::Beep, "{key:?}");
        }
        assert_eq!(decide(state, Key::Escape), Action::ClearCode);
        assert_eq!(decide(state, Key::Backspace), Action::ClearCode);
        assert_eq!(decide(state, Key::Tab), Action::Nothing);
    }
}

#[test]
fn the_symbol_key_takes_each_second_key() {
    let state = State { open: Some('='), ..TEXT };
    for key in "'[]-\\\"{}_|!<?A=`:a1".chars() {
        assert_eq!(decide(state, Key::Char(key)), Action::Convert(key));
    }
    assert_eq!(decide(state, Key::Space), Action::Convert(' '));
    assert_eq!(decide(state, Key::Enter), Action::Beep);
}

#[test]
fn the_list_uses_a_selection_key_first() {
    let full = State { page: 10, ..TEXT };
    for (i, key) in keys("'[]-\\\"{}_|").enumerate() {
        assert_eq!(decide(full, key), Action::Select(i as u32));
    }
    assert_eq!(decide(TEXT, Key::Char(']')), Action::Select(2));
    assert_eq!(decide(TEXT, Key::Char('-')), Action::Insert('。'));
    assert_eq!(decide(TEXT, Key::Keypad(3)), Action::Select(2));
    assert_eq!(decide(TEXT, Key::Keypad(4)), Action::Beep);
    assert_eq!(decide(full, Key::Keypad(0)), Action::Select(9));
    assert_eq!(decide(TEXT, Key::Char('1')), Action::Open('1'));
}

#[test]
fn a_list_from_down_takes_digits() {
    assert_eq!(decide(HIDDEN, Key::Down), Action::ShowList);
    assert_eq!(decide(OPENED, Key::Char('1')), Action::Select(0));
    assert_eq!(decide(OPENED, Key::Char('4')), Action::Beep);
    assert_eq!(decide(State { page: 10, ..OPENED }, Key::Char('0')), Action::Select(9));
    assert_eq!(decide(OPENED, Key::Char(']')), Action::Select(2));
    assert_eq!(decide(OPENED, Key::Escape), Action::HideList);
    for key in keys("a,=A!-").chain([Key::Space]) {
        assert_eq!(decide(OPENED, key), Action::Nothing, "{key:?}");
    }
}

#[test]
fn text_and_no_text() {
    for (key, action) in [
        (Key::Space, Action::Insert(' ')),
        (Key::Enter, Action::Send),
        (Key::Escape, Action::Nothing),
        (Key::Backspace, Action::DeleteBefore),
        (Key::Delete, Action::DeleteAt),
        (Key::Home, Action::Move(0)),
        (Key::End, Action::Move(1)),
        (Key::Left, Action::Move(2)),
        (Key::Right, Action::Move(3)),
        (Key::Tab, Action::Boundary),
        (Key::Down, Action::NextPage),
        (Key::Up, Action::PreviousPage),
        (Key::Char('!'), Action::Insert('!')),
        (Key::Char(':'), Action::Insert(':')),
    ] {
        assert_eq!(decide(TEXT, key), action);
        assert_eq!(decide(EMPTY, key), Action::Pass, "{key:?}");
    }
    assert_eq!(decide(EMPTY, Key::Char('A')), Action::Insert('A'));
    assert_eq!(decide(EMPTY, Key::Keypad(1)), Action::Pass);
    assert_eq!(decide(HIDDEN, Key::Keypad(1)), Action::Insert('1'));
    // A mark has no list.
    assert_eq!(decide(State { page: 0, ..TEXT }, Key::Down), Action::Nothing);
}

#[test]
fn an_operator_of_the_keypad_is_only_text() {
    for c in ['-', '/', '.', '+'] {
        let key = Key::Typed(c);
        assert_eq!(decide(TEXT, key), Action::Insert(c));
        assert_eq!(decide(State { page: 10, ..TEXT }, key), Action::Insert(c));
        assert_eq!(decide(EMPTY, key), Action::Pass);
        assert_eq!(decide(State { open: Some('a'), ..TEXT }, key), Action::Beep);
        assert_eq!(decide(State { open: Some('='), ..TEXT }, key), Action::Beep);
        assert_eq!(decide(State { page: 10, opened: true, ..HIDDEN }, key), Action::Nothing);
    }
}

#[test]
fn a_table_in_memory_has_each_character_once() {
    let rows = [("ant", "你"), ("lbg", "好"), ("at", "他"), ("at", "你"), ("a", "人"), ("a", "亻"), ("axt", "你們"), ("lg", "好"), ("a1t", "𠀀")];
    let rows = rows.map(|(code, word)| (wide(code), wide(word)));
    let table = Table::new(rows.iter().map(|(code, word)| (&code[..], &word[..])));
    let find = |code: &str| {
        let mut found = String::new();
        table.find(&wide(code), |word| found.push(word));
        found
    };
    assert_eq!(table.len(), 8);
    assert_eq!(find("at"), "你他𠀀");
    assert_eq!(find("lg"), "好");
    assert_eq!(find("a"), "人亻");
    assert_eq!(find("t"), "");
    assert_eq!(find("ant"), "");
}
