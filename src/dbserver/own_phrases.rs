//! 自建詞庫 of DIME in a merge. DIME keeps it in two files: a text file with `key value` lines that the user edits, and a table with
//! `"key"<Tab>"value"` lines that DIME makes from it. All present lines stay in their order, and each missing line goes to the end.
use std::collections::HashSet;

/// The files with these roles are 自建詞庫.
const TEXT: &str = "-custom";
const TABLE: &str = "-custom-table";
/// The table of the 自建 input method. The installer has no such file.
const OWN_TABLE: &str = "generic-main";

/// What a merge does with a file of the package
#[derive(Debug, PartialEq)]
pub enum Joined {
    /// The file here has each line.
    Same,
    /// The new content, and the number of new lines
    New(Vec<u8>, usize),
    /// The merge does not take the file.
    No,
}

const UTF16: [u8; 2] = [0xFF, 0xFE];

/// The text without its byte order mark. None for another encoding.
fn decode(data: &[u8]) -> Option<Vec<u16>> {
    match data.strip_prefix(&UTF16) {
        Some(text) if text.len() % 2 == 0 => Some(text.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect()),
        Some(_) => None,
        None => {
            let text = std::str::from_utf8(data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data)).ok()?;
            (!text.contains('\0')).then(|| text.encode_utf16().collect())
        }
    }
}

/// The text in the encoding of `like`
fn encode(text: &[u16], like: &[u8]) -> Option<Vec<u8>> {
    if like.starts_with(&UTF16) {
        return Some(UTF16.into_iter().chain(text.iter().flat_map(|unit| unit.to_le_bytes())).collect());
    }
    let mark: &[u8] = if like.starts_with(b"\xEF\xBB\xBF") { b"\xEF\xBB\xBF" } else { b"" };
    Some([mark, String::from_utf16(text).ok()?.as_bytes()].concat())
}

fn is_space(ch: u16) -> bool {
    matches!(ch, 9 | 10 | 13 | 32)
}

fn trim(mut text: &[u16]) -> &[u16] {
    while let [first, rest @ ..] = text && is_space(*first) {
        text = rest;
    }
    while let [rest @ .., last] = text && is_space(*last) {
        text = rest;
    }
    text
}

/// A quoted field without its quotes, and the text after it
fn quoted(text: &[u16]) -> Option<(Vec<u16>, &[u16])> {
    let mut rest = text.strip_prefix(&[b'"' as u16])?;
    let mut field = Vec::new();
    loop {
        match rest {
            [92, ch @ (34 | 92), more @ ..] => (field.push(*ch), rest = more).1,
            [34, more @ ..] => return Some((field, more)),
            [ch, more @ ..] => (field.push(*ch), rest = more).1,
            [] => return None,
        }
    }
}

/// The key and the value of a line. Two lines with the same pair are one entry, also with other spaces or quotes.
fn entry(line: &[u16], table: bool) -> (Vec<u16>, Vec<u16>) {
    let line = trim(line);
    if table
        && let Some((key, rest)) = quoted(line)
        && let Some((value, [])) = quoted(trim(rest))
    {
        return (key, value);
    }
    // A key with spaces ends at a tab.
    let end = line.iter().position(|&ch| ch == 9).or_else(|| line.iter().position(|&ch| is_space(ch))).unwrap_or(line.len());
    (trim(&line[..end]).to_vec(), trim(&line[end..]).to_vec())
}

/// Is this the line `%chardef begin` or `%chardef end`?
fn is_mark(line: &[u16], word: &str) -> bool {
    let line = String::from_utf16_lossy(line).to_ascii_lowercase();
    line.split_ascii_whitespace().eq(["%chardef", word])
}

/// The lines with their ends
fn lines(text: &[u16]) -> impl Iterator<Item = &[u16]> {
    text.split_inclusive(|&ch| ch == 10)
}

/// Merge the file `other` of a package into the file `own` with this role. Without a file here, the complete file of the package is
/// new, because the installer supplies none of these files.
pub fn join(role: &str, own: Option<&[u8]>, other: &[u8]) -> Joined {
    let table = role.ends_with(TABLE);
    if !table && !role.ends_with(TEXT) && role != OWN_TABLE {
        return Joined::No;
    }
    let Some(theirs) = decode(other) else { return Joined::No };
    let filled = |text: &[u16]| lines(text).filter(|line| !trim(line).is_empty()).count();
    let mine = match own.map(decode) {
        Some(None) => return Joined::No,
        Some(Some(text)) if filled(&text) > 0 => text,
        _ if filled(&theirs) == 0 => return Joined::Same,
        _ => return Joined::New(other.to_vec(), filled(&theirs)),
    };
    if role == OWN_TABLE {
        return if mine == theirs { Joined::Same } else { Joined::No };
    }
    let mut known: HashSet<_> = lines(&mine).map(|line| entry(line, table)).collect();
    let has = |text: &[u16], word| lines(text).any(|line| is_mark(line, word));
    let mut inside = !table || !has(&theirs, "begin");
    let mut added: Vec<&[u16]> = Vec::new();
    for line in lines(&theirs) {
        if table && (is_mark(line, "begin") || is_mark(line, "end")) {
            inside = is_mark(line, "begin");
        } else if inside && !trim(line).is_empty() && known.insert(entry(line, table)) {
            added.push(line);
        }
    }
    if added.is_empty() {
        return Joined::Same;
    }
    let end: &[u16] = if mine.contains(&10) && !mine.windows(2).any(|two| two == [13, 10]) { &[10] } else { &[13, 10] };
    let count = added.len();
    // The new rows of a table go before its last line `%chardef end`.
    let mut place = mine.len();
    if table {
        let mut start = 0;
        for line in lines(&mine) {
            if is_mark(line, "end") {
                place = start;
            }
            start += line.len();
        }
    }
    let mut text = mine[..place].to_vec();
    if text.last().is_some_and(|&ch| ch != 10) {
        text.extend(end);
    }
    for line in added {
        let content = line.strip_suffix(&[10]).unwrap_or(line);
        text.extend(content.strip_suffix(&[13]).unwrap_or(content));
        text.extend(end);
    }
    text.extend(&mine[place..]);
    match encode(&text, own.unwrap_or_default()) {
        Some(data) => Joined::New(data, count),
        None => Joined::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u8> {
        encode(&text.encode_utf16().collect::<Vec<_>>(), &UTF16).unwrap()
    }

    /// The new content, after a test that a second merge changes nothing
    fn new(role: &str, own: &[u8], other: &[u8]) -> (Vec<u8>, usize) {
        let Joined::New(data, count) = join(role, Some(own), other) else { panic!("{:?}", join(role, Some(own), other)) };
        assert_eq!(join(role, Some(&data), other), Joined::Same);
        assert_eq!(join(role, Some(&data), own), Joined::Same);
        (data, count)
    }

    #[test]
    fn each_present_line_stays_and_a_missing_line_goes_to_the_end() {
        let own = utf16("b 乙\r\na 甲\r\n\r\n# 我的\r\na 甲\r\nc d\t丙 丁");
        let other = utf16("a\t甲\r\nz 新\r\nb 乙\r\na 天\r\nz  新 \r\nc d\t丙 丁\r\n");
        assert_eq!(new("dayi-custom", &own, &other), (utf16("b 乙\r\na 甲\r\n\r\n# 我的\r\na 甲\r\nc d\t丙 丁\r\nz 新\r\na 天\r\n"), 2));
        // The file keeps its encoding and its line end.
        assert_eq!(new("array-custom", "a 甲\n".as_bytes(), &other).0, "a 甲\nz 新\nb 乙\na 天\nc d\t丙 丁\n".as_bytes());
        assert_eq!(new("array-custom", "\u{FEFF}a 甲\r\n".as_bytes(), &utf16("𩩪 𩩪")).0, "\u{FEFF}a 甲\r\n𩩪 𩩪\r\n".as_bytes());
    }

    #[test]
    fn a_row_of_a_table_goes_before_the_end_of_the_table() {
        let own = utf16("%chardef begin\r\n\"a\"\t\"甲\"\r\n\"\\\"\"\t\"\\\\\"\r\n%chardef end\r\n");
        let other = utf16("%chardef begin\n\"a\" \"甲\"\n\\\"\t\\\n\"b\"\t\"乙 丙\"\n\"\\\"\"\t\"\\\\\"\n%chardef end\n");
        let (data, count) = new("phonetic-custom-table", &own, &other);
        let wanted = "%chardef begin\r\n\"a\"\t\"甲\"\r\n\"\\\"\"\t\"\\\\\"\r\n\\\"\t\\\r\n\"b\"\t\"乙 丙\"\r\n%chardef end\r\n";
        assert_eq!((String::from_utf16(&decode(&data).unwrap()).unwrap(), count), (wanted.to_string(), 2));
    }

    #[test]
    fn a_missing_or_empty_file_gets_the_file_of_the_package() {
        let other = utf16("a 甲\r\n");
        for own in [None, Some(&b""[..]), Some(&UTF16[..]), Some(b"\r\n")] {
            assert_eq!(join("generic-custom", own, &other), Joined::New(other.clone(), 1));
        }
        assert_eq!(join("generic-custom", None, &UTF16), Joined::Same);
        assert_eq!(join("generic-main", None, b"%chardef begin\n"), Joined::New(b"%chardef begin\n".to_vec(), 1));
    }

    #[test]
    fn another_file_or_encoding_stays() {
        let text = utf16("a 甲\r\n");
        assert_eq!(join("generic-main", Some(&text), &utf16("b 乙\r\n")), Joined::No);
        assert_eq!(join("generic-main", Some(&text), &text), Joined::Same);
        assert_eq!(join("dayi-main", None, &text), Joined::No);
        for damaged in [&b"\xA7\xDA 8\r\n"[..], b"\xFF\xFEa", b"a\0 \0b\0"] {
            assert_eq!(join("dayi-custom", Some(damaged), &text), Joined::No);
            assert_eq!(join("dayi-custom", Some(&text), damaged), Joined::No);
        }
    }
}
