//! Make the bytes of `data.rs` from the rows of the table `emoji_data` in `lime.db`. `scripts/build_emoji_data.py` makes the same
//! bytes from the files of Unicode and emojibase, and it describes the format and the rules for the words.
use super::data::sign;
use super::fold;
use std::collections::{BTreeMap, BTreeSet};

/// The names in `group_name`, in the order of their numbers
const NAMES: [&str; super::GROUPS as usize] = [
    "Smileys & Emotion", "People & Body", "Animals & Nature", "Food & Drink", "Travel & Places", "Activities", "Objects", "Symbols", "Flags",
];

/// One row of the table. English is before Chinese. A `|` divides the tags.
pub(crate) struct Source {
    pub emoji: String,
    pub group: String,
    /// The version of Unicode Emoji * 10
    pub version: u16,
    pub names: [String; 2],
    pub tags: [String; 2],
}

fn words(row: &Source) -> BTreeSet<String> {
    let texts = row.names.iter().chain(&row.tags);
    let mut words: BTreeSet<String> = texts
        .flat_map(|text| text.split(|letter: char| !letter.is_alphanumeric()))
        .map(|word| word.chars().flat_map(fold).collect())
        .collect();
    // Each Chinese character of a tag is also a word of its own.
    words.extend(row.tags[1].chars().filter(|letter| ('\u{3400}'..='\u{9fff}').contains(letter)).map(|letter| fold(letter).collect()));
    words.remove("");
    words
}

/// None: the table has no rows, too many rows, a text that is too long, or an unknown group. `Data::open` checks the rest.
pub(crate) fn bytes(rows: &[Source]) -> Option<Vec<u8>> {
    let number = |value: usize| u32::try_from(value).ok().map(u32::to_le_bytes);
    let (mut text, mut entries, mut index) = (String::new(), Vec::new(), BTreeMap::<String, Vec<u16>>::new());
    for (place, row) in rows.iter().enumerate() {
        let place = u16::try_from(place).ok()?;
        let group = NAMES.iter().position(|name| *name == row.group)?;
        entries.extend(number(text.len())?);
        for part in [&row.emoji, &row.names[0], &row.names[1]] {
            entries.push(u8::try_from(part.len()).ok()?);
            text.push_str(part);
        }
        entries.push(group as u8);
        entries.extend([row.version.to_le_bytes(), [0; 2]].concat());
        for word in words(row) {
            index.entry(word).or_default().push(place);
        }
    }
    let version = rows.iter().map(|row| row.version).max()?;
    let (mut table, mut places) = (Vec::new(), Vec::new());
    for (word, numbers) in &index {
        table.extend([number(text.len())?, number(places.len() / 2)?].concat());
        text.push_str(word);
        places.extend(numbers.iter().flat_map(|place| place.to_le_bytes()));
    }
    table.extend([number(text.len())?, number(places.len() / 2)?].concat());
    let size = 48 + entries.len() + table.len() + places.len() + text.len();
    // The head has no text with the licenses. The product shows them.
    let counts = [1, version.into(), size, rows.len(), index.len(), places.len() / 2, text.len(), 0];
    let mut data = b"LIMEEMOJ".to_vec();
    for count in counts {
        data.extend(number(count)?);
    }
    data.extend([0; 8]);
    data.extend([&entries, &table, &places, text.as_bytes()].concat());
    sign(&mut data);
    Some(data)
}
