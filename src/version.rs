//! The version of the library for the hosts. `lime_version.h` describes it. `scripts/build_number.rs` writes it.

const HEADER: &[u8] = include_bytes!("../include/lime_build.h");
const NAME: &[u8] = b"#define LIME_CORE_VERSION ";

/// The number in the header. DIME compiles this library with rustc alone, so the values of Cargo are not there.
const fn number(header: &[u8]) -> i32 {
    let mut start = 0;
    loop {
        let mut same = 0;
        while same < NAME.len() && header[start + same] == NAME[same] {
            same += 1;
        }
        if same == NAME.len() {
            break;
        }
        start += 1;
    }
    let (mut value, mut i) = (0, start + NAME.len());
    while i < header.len() && header[i].is_ascii_digit() {
        value = value * 10 + (header[i] - b'0') as i32;
        i += 1;
    }
    value
}

const VERSION: i32 = number(HEADER);

#[unsafe(no_mangle)]
pub extern "C" fn lime_core_version() -> i32 {
    VERSION
}

#[test]
fn the_header_has_the_version_of_the_library() {
    let part = |text: &str| text.parse::<i32>().unwrap();
    let release = part(env!("CARGO_PKG_VERSION_MAJOR")) * 10_000_000 + part(env!("CARGO_PKG_VERSION_MINOR")) * 100_000;
    assert!((release + 1..release + 100_000).contains(&lime_core_version()));
    assert_eq!(number(b"// 1\n#define LIME_CORE_VERSION 12034\r\n#define X 5"), 12034);
}
