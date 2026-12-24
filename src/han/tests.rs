use super::*;

const OK: FileResult = FileResult { code: 0, sqlite: 0 };
const WRONG: FileResult = FileResult { code: ARGUMENT, sqlite: 0 };
const SIMPLIFIED: i32 = 1;
const TRADITIONAL: i32 = 2;
/// The FNV-1a value of the new UTF-8 text for a text with each character of Unicode in the order of the numbers.
/// tests/test_han_table.py calculates the same values with its own converter. The tests of a host can use them too.
const EVERY_CHARACTER: [(i32, u64); 3] =
    [(0, 0x957cc0987e6013e5), (SIMPLIFIED, 0xb92e4acc0714e3b4), (TRADITIONAL, 0xa0b6305aadcc24fa)];

fn view(text: &[u8]) -> Utf8 {
    Utf8 { data: text.as_ptr(), size: text.len() }
}

/// As a host does it: ask for the size, and then for the text.
fn in_utf8(direction: i32, text: &str) -> String {
    let mut needed = 0;
    let first = unsafe { lime_han_convert(direction, view(text.as_bytes()), std::ptr::null_mut(), 0, &mut needed) };
    assert_eq!(first, if text.is_empty() { OK } else { WRONG });
    let mut buffer = vec![0; needed];
    let second = unsafe {
        lime_han_convert(direction, view(text.as_bytes()), buffer.as_mut_ptr(), buffer.len(), &mut needed)
    };
    assert_eq!((second, needed), (OK, buffer.len()));
    String::from_utf8(buffer).unwrap()
}

/// Both functions must give the same text.
fn converted(direction: i32, text: &str) -> String {
    let (input, mut needed) = (text.encode_utf16().collect::<Vec<_>>(), 0);
    let mut buffer = vec![0; input.len()];
    let result = unsafe {
        lime_han_convert_utf16(direction, input.as_ptr(), input.len(), buffer.as_mut_ptr(), buffer.len(), &mut needed)
    };
    assert_eq!(result, OK);
    let output = in_utf8(direction, text);
    assert_eq!(String::from_utf16(&buffer[..needed]).unwrap(), output);
    output
}

#[test]
fn the_table_has_the_accepted_rows() {
    assert_eq!((TO_SIMPLIFIED.len(), TO_TRADITIONAL.len()), (3078, 3873));
    for (direction, rows) in [(SIMPLIFIED, &TO_SIMPLIFIED[..]), (TRADITIONAL, &TO_TRADITIONAL[..])] {
        assert!(rows.is_sorted_by(|a, b| a.0 < b.0));
        for &(key, result) in rows {
            assert_ne!(key, result);
            // No character of the BMP leaves the BMP, and no text grows.
            assert!(result.len_utf8() <= key.len_utf8() && result.len_utf16() <= key.len_utf16(), "{key}");
            assert_eq!(converted(direction, &key.to_string()), result.to_string());
        }
    }
}

#[test]
fn each_character_of_unicode_has_the_result_of_the_other_converter() {
    let text: String = ('\0'..=char::MAX).collect();
    for (direction, wanted) in EVERY_CHARACTER {
        let output = converted(direction, &text);
        assert_eq!(output.chars().count(), text.chars().count());
        let value = output.bytes().fold(0xcbf29ce484222325, |value, byte| (value ^ u64::from(byte)).wrapping_mul(0x100000001b3));
        assert_eq!(value, wanted, "direction {direction}: {value:#x}");
    }
}

#[test]
fn the_accepted_changes_of_lime_for_android() {
    let list = include_str!("../../txt/han_changes_android.txt");
    let mut counts = [0; 3];
    let mut direction = 0;
    for line in list.lines().filter(|line| !line.starts_with(['#', '\u{feff}'])) {
        match line {
            "[繁 to 簡]" => direction = 1,
            "[簡 to 繁]" => direction = 2,
            _ => {
                for pair in line.split_whitespace() {
                    let (key, result) = pair.split_at(pair.chars().next().unwrap().len_utf8());
                    assert_eq!(converted(direction as i32, key), result);
                    counts[direction] += 1;
                }
            }
        }
    }
    assert_eq!(counts, [0, 71, 256]);
}

#[test]
fn words_and_other_characters() {
    for (text, simplified) in [("檔案發展", "档案发展"), ("著名的軟體", "着名的软体"), ("頭髮", "头发"), ("綪", "綪")] {
        assert_eq!(converted(SIMPLIFIED, text), simplified);
    }
    // The check with the official tables: another form of a character has the 簡 character of the common form.
    for (text, simplified) in [
        ("揹包", "背包"), ("甦醒", "苏醒"), ("車伕", "车夫"), ("糢糊", "模糊"), ("鉋刀", "刨刀"), ("彊化", "强化"), ("頴", "颖"),
        ("篠田", "筱田"), ("衹", "只"),
    ] {
        assert_eq!(converted(SIMPLIFIED, text), simplified);
    }
    // A standard character and a character for names do not change. No word becomes another word.
    for text in ["蒜薹", "扞格", "矽", "鍅", "甘迺迪", "甯", "孟頫", "林碧炤", "煇", "佐祐", "碕"] {
        assert_eq!(converted(SIMPLIFIED, text), text);
    }
    for (text, traditional) in [("发展", "發展"), ("个别", "個別"), ("出版", "出版"), ("台湾", "台灣"), ("里", "裡")] {
        assert_eq!(converted(TRADITIONAL, text), traditional);
    }
    // The check of common words
    for (text, traditional) in [
        ("岳父", "岳父"), ("岳飞", "岳飛"), ("占卜", "占卜"), ("吉凶", "吉凶"), ("虱目鱼", "虱目魚"), ("伙食", "伙食"), ("祢", "祢"),
        ("苧麻", "苧麻"), ("哗啦", "嘩啦"), ("凄凉", "淒涼"),
    ] {
        assert_eq!(converted(TRADITIONAL, text), traditional);
    }
    // A character outside the BMP can become one of the BMP.
    assert_eq!(converted(TRADITIONAL, "𠆲"), "儣");
    // Emoji with a skin tone, a joiner, a selector, a flag, and a keycap. Then private use, a compatibility character, a
    // separate mark, a noncharacter, 注音, and control characters.
    let same = "👍🏽 👨‍👩‍👧 ❤️ 🇹🇼 1️⃣ \u{e000}\u{f8ff}\u{f0000}\u{10fffd} \u{f900} e\u{301} \u{ffff} ㄅㄆˋ，。 a\0b\r\n\t";
    for direction in 0..=2 {
        assert_eq!(converted(direction, same), same);
        assert_eq!(converted(direction, ""), "");
    }
    assert_eq!(converted(0, "發发"), "發发");
}

#[test]
fn an_error_changes_no_buffer() {
    let call = |direction, text: &[u8]| {
        let (mut buffer, mut needed) = ([7; 16], 9);
        let result = unsafe { lime_han_convert(direction, view(text), buffer.as_mut_ptr(), buffer.len(), &mut needed) };
        assert_eq!((result, buffer, needed), (WRONG, [7; 16], 0), "{text:x?}");
    };
    // A wrong byte, a part of a character, a surrogate in UTF-8, the zero of JNI, and a number above U+10FFFF.
    for text in [&b"\xff"[..], b"\xe7\x99\xbc\xe7\x99", b"\xed\xa1\x82\xed\xbe\xb7", b"\xc0\x80", b"\xf4\x90\x80\x80", b"\x80"] {
        (0..=2).for_each(|direction| call(direction, text));
    }
    for direction in [-1, 3, i32::MIN, i32::MAX] {
        call(direction, "發".as_bytes());
        call(direction, b"");
    }
    for text in [&[0xd842][..], &[0x767c, 0xdfb7], &[0xdfb7, 0xd842], &[0xd842, 0x767c]] {
        let (mut buffer, mut needed) = ([7; 4], 9);
        let result = unsafe {
            lime_han_convert_utf16(1, text.as_ptr(), text.len(), buffer.as_mut_ptr(), buffer.len(), &mut needed)
        };
        assert_eq!((result, buffer, needed), (WRONG, [7; 4], 0), "{text:x?}");
    }
}

#[test]
fn null_pointers_and_wrong_sizes() {
    let null = std::ptr::null_mut::<u8>();
    let text = view("發".as_bytes());
    let mut needed = 9;
    unsafe {
        assert_eq!(lime_han_convert(1, text, null, 0, std::ptr::null_mut()), WRONG);
        assert_eq!(lime_han_convert(1, text, null, 3, &mut needed), WRONG);
        assert_eq!(needed, 0);
        for size in [1, usize::MAX] {
            needed = 9;
            assert_eq!(lime_han_convert(1, Utf8 { data: null, size }, null, 0, &mut needed), WRONG);
            assert_eq!(needed, 0);
        }
        for size in [isize::MAX as usize + 1, usize::MAX] {
            assert_eq!(lime_han_convert(1, Utf8 { data: text.data, size }, null, 0, &mut needed), WRONG);
            assert_eq!(lime_han_convert_utf16(1, [0x767c].as_ptr(), size / 2 + 1, null.cast(), 0, &mut needed), WRONG);
            assert_eq!(needed, 0);
        }
        // An empty text needs no pointers.
        assert_eq!(lime_han_convert(1, Utf8 { data: null, size: 0 }, null, 0, &mut needed), OK);
        assert_eq!(lime_han_convert_utf16(2, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut needed), OK);
        assert_eq!(needed, 0);
    }
}

#[test]
fn a_small_buffer_gets_nothing() {
    let (text, wanted) = ("龍👍𪚏", "龙👍𪚏".as_bytes());
    for size in 0..=wanted.len() + 2 {
        let (mut buffer, mut needed) = ([7; 16], 0);
        let result = unsafe { lime_han_convert(1, view(text.as_bytes()), buffer.as_mut_ptr(), size, &mut needed) };
        let written = if size < wanted.len() { 0 } else { wanted.len() };
        assert_eq!((result, needed), (if written == 0 { WRONG } else { OK }, wanted.len()));
        assert_eq!(buffer[..written], wanted[..written]);
        assert!(buffer[written..].iter().all(|&byte| byte == 7));
    }
    let (input, wanted) = ([0x9f8d, 0xd83d, 0xdc4d], [0x9f99, 0xd83d, 0xdc4d]);
    for size in 0..=4 {
        let (mut buffer, mut needed) = ([7; 4], 0);
        let result = unsafe { lime_han_convert_utf16(1, input.as_ptr(), 3, buffer.as_mut_ptr(), size, &mut needed) };
        let output = if size < 3 { [7; 3] } else { wanted };
        assert_eq!((result, needed), (if size < 3 { WRONG } else { OK }, 3));
        assert_eq!((&buffer[..3], buffer[3]), (&output[..], 7));
    }
}

#[test]
fn a_long_text_in_several_threads() {
    let part = "發展👍里a";
    let text = part.repeat(50_000);
    std::thread::scope(|scope| {
        for direction in [0, 1, 2, 0, 1, 2] {
            let text = &text;
            scope.spawn(move || assert_eq!(converted(direction, text), converted(direction, part).repeat(50_000)));
        }
    });
}

#[test]
#[cfg(feature = "backup")]
fn the_number_of_a_wrong_argument_is_the_same_in_each_header() {
    assert_eq!(ARGUMENT, crate::failure::Code::Argument as i32);
}

/// Use: cargo test --release measure_the_conversion -- --ignored --nocapture
#[test]
#[ignore]
fn measure_the_conversion() {
    println!("table: {} bytes", size_of_val(&TO_SIMPLIFIED) + size_of_val(&TO_TRADITIONAL));
    for (name, count) in [("1 word", 1), ("1,000 characters", 250), ("1,000,000 characters", 250_000)] {
        let runs = 1_000_000 / count;
        for (direction, word) in [(SIMPLIFIED, "發展檔案"), (TRADITIONAL, "发展档案")] {
            let (text, mut needed) = (word.repeat(count), 0);
            let mut buffer = vec![0; text.len()];
            let start = std::time::Instant::now();
            for _ in 0..runs {
                let result = unsafe {
                    lime_han_convert(direction, view(text.as_bytes()), buffer.as_mut_ptr(), buffer.len(), &mut needed)
                };
                assert_eq!(result, OK);
            }
            println!("{name}, direction {direction}: {:.3} µs", start.elapsed().as_secs_f64() * 1e6 / runs as f64);
        }
    }
}
