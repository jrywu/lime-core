//! Typed keys and standard keys. A map changes each key to exactly one key, so a range of standard
//! keys is also the range of the typed keys. This module has no state.

/// The keyboard of the user.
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
    /// 許氏. One key has up to three meanings, see `meanings`.
    Hsu,
    /// The ETEN phonetic keyboard with 26 keys. One key has up to two meanings.
    Eten26,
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

// The typed key, and its meanings as standard keys. The first one is the meaning of a single key.
const HSU: &str = "aho b1 cvg d26 eu, fz3 gek hci i9 j54r kd; lx/- ma0 nsp o. pq rb8 sn7 tw um vft wl xj y8 zy q` ,< .>";
const ETEN26: &str = "a8 b1 cvg d27 eu fz6 gr5 hc- i9 jb3 kd4 lx/ ma0 nsp oi pq. qyo rk sn tw; um vef wh, xj yt zl ,< .>";

impl Keyboard {
    /// A key has more than one meaning, so only the whole syllable tells which one the user wants.
    pub fn dual(self) -> bool {
        matches!(self, Self::Hsu | Self::Eten26)
    }

    /// The standard keys that a small typed key can be
    pub fn meanings(self, key: u16) -> Vec<u16> {
        let map = if self == Self::Hsu { HSU } else { ETEN26 };
        let found = map.split(' ').map(str::as_bytes).find(|entry| u16::from(entry[0]) == key);
        found.map_or_else(|| vec![key], |entry| entry[1..].iter().copied().map(u16::from).collect())
    }
}

/// The key of the table for a typed key. With two meanings, it is the typed key.
pub fn standard(keyboard: Keyboard, key: char) -> char {
    let mapped = match keyboard {
        Keyboard::Standard => find(DIGITS, key).or_else(|| find(SYMBOLS, key)),
        Keyboard::Eten => find(ETEN, key.to_ascii_lowercase()),
        Keyboard::Symbols => find(SYMBOLS, key),
        Keyboard::Plain | Keyboard::Hsu | Keyboard::Eten26 => None,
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
        for keyboard in [Keyboard::Standard, Keyboard::Eten, Keyboard::Symbols, Keyboard::Plain, Keyboard::Hsu, Keyboard::Eten26] {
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

    #[test]
    fn a_key_with_two_meanings() {
        let text = |keyboard: Keyboard, key: char| String::from_utf16(&keyboard.meanings(key as u16)).unwrap();
        assert_eq!([text(Keyboard::Hsu, 'j'), text(Keyboard::Eten26, 'j'), text(Keyboard::Hsu, ' ')], ["54r", "b3", " "]);
        // Each standard key has a typed key. In 許氏, `y` and the second meaning of `r` are both ㄚ, as in LIME 6.
        for keyboard in [Keyboard::Hsu, Keyboard::Eten26] {
            let mut all: Vec<_> = ('a'..='z').filter(|&key| (keyboard, key) != (Keyboard::Hsu, 'q')).flat_map(|key| keyboard.meanings(key as u16)).collect();
            all.sort_unstable();
            all.dedup();
            let mut keys: Vec<_> = "1qaz2wsxedcrfv5tgbyhnujm8ik,9ol.0p;/-3467".encode_utf16().collect();
            keys.sort_unstable();
            assert_eq!(all, keys, "{keyboard:?}");
        }
    }
}
