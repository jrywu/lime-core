//! Typed keys and standard keys. A map changes each key to exactly one key, so a range of standard
//! keys is also the range of the typed keys. This module has no state.

/// The keyboard of the user. Hsu and ETEN26 are not here, because one key has two meanings there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Keyboard {
    /// The standard phonetic keyboard. Dayi and other tables that use the digit row have the same map.
    #[default]
    Standard,
    /// The ETEN phonetic keyboard with 41 keys.
    Eten,
    /// A table without digits, for example Array. A shifted digit stays the same.
    Symbols,
    /// No key changes, only the letters become small. For the other tables, and for an external keyboard.
    Plain,
}

// The maps are the maps of LIME (LimeDB.java, SHIFTED_* and ETEN_KEY).
const DIGITS: (&str, &str) = ("!@#$%^&*()", "1234567890");
const SYMBOLS: (&str, &str) = ("<>?_:+\"", ",./-;='");
const ETEN: (&str, &str) = (
    "abcdefghijklmnopqrstuvwxyz12347890-=;',./!@#$&*()<>?_+:\"",
    "81v2uzrc9bdxasiqoknwme,j.l7634f0p;/-yh5tg7634f0p;5tg/yh-",
);

fn find(map: (&str, &str), key: char) -> Option<char> {
    let place = map.0.chars().position(|k| k == key)?;
    map.1.chars().nth(place)
}

/// The key of the table for a typed key.
pub fn standard(keyboard: Keyboard, key: char) -> char {
    let mapped = match keyboard {
        Keyboard::Standard => find(DIGITS, key).or_else(|| find(SYMBOLS, key)),
        Keyboard::Eten => find(ETEN, key.to_ascii_lowercase()),
        Keyboard::Symbols => find(SYMBOLS, key),
        Keyboard::Plain => None,
    };
    mapped.unwrap_or(key).to_ascii_lowercase()
}

/// The standard keys for the typed keys, as UTF-16 text.
pub fn remap(keyboard: Keyboard, keys: &str) -> Vec<u16> {
    let mut units = [0; 2];
    keys.chars()
        .flat_map(|key| standard(keyboard, key).encode_utf16(&mut units).to_vec())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_key_gives_one_key() {
        for (from, to) in [DIGITS, SYMBOLS, ETEN] {
            assert_eq!(from.chars().count(), to.chars().count());
        }
        for keyboard in [Keyboard::Standard, Keyboard::Eten, Keyboard::Symbols, Keyboard::Plain] {
            for key in (' '..='~').chain(['字']) {
                assert_eq!(remap(keyboard, &key.to_string()).len(), 1);
            }
        }
    }

    #[test]
    fn shifted_keys_are_the_keys_of_the_table() {
        let text = |keyboard, keys| String::from_utf16(&remap(keyboard, keys)).unwrap();
        assert_eq!(text(Keyboard::Standard, "SU#CL3"), "su3cl3");
        assert_eq!(text(Keyboard::Standard, "<>?_:+\""), ",./-;='");
        assert_eq!(text(Keyboard::Symbols, "A!?"), "a!/");
        assert_eq!(text(Keyboard::Plain, "A!<\""), "a!<\"");
        assert_eq!(text(Keyboard::Eten, "NE#HZ3"), "su3cl3");
        // Space is the first tone. No map changes it.
        assert_eq!(text(Keyboard::Eten, " "), " ");
    }
}
