//! The version of the library for the hosts. `lime_version.h` describes it.

/// The number of one part of the version in Cargo.toml
const fn part(text: &str) -> i32 {
    let (digits, mut value, mut i) = (text.as_bytes(), 0, 0);
    while i < digits.len() {
        value = value * 10 + (digits[i] - b'0') as i32;
        i += 1;
    }
    value
}

const VERSION: i32 =
    part(env!("CARGO_PKG_VERSION_MAJOR")) * 10000 + part(env!("CARGO_PKG_VERSION_MINOR")) * 100 + part(env!("CARGO_PKG_VERSION_PATCH"));

#[unsafe(no_mangle)]
pub extern "C" fn lime_core_version() -> i32 {
    VERSION
}

#[test]
fn the_header_has_the_version_of_the_library() {
    let header = include_str!("../include/lime_version.h");
    let line = header.lines().find_map(|line| line.strip_prefix("#define LIME_CORE_VERSION "));
    assert_eq!(line.unwrap().trim().parse(), Ok(lime_core_version()));
    assert_eq!((part("0"), part("8"), part("120")), (0, 8, 120));
}
