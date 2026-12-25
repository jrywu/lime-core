//! The learning of the next words. docs/DESIGN_NEXT_WORD.md and docs/ONE_LEARNING_RULE.md of the common line have the rules.
//!
//! - A pick from the list counts in the usual rows: the word for a completion, and the pair for a next word. LIME and 智慧選字 use
//!   these rows too.
//! - A text that the user typed after another one counts in a row with the context `@>` and the first text. Only the next words
//!   read it. 智慧選字 takes each used pair as a strong correction, and typed text is no correction.
use crate::pairs;
use crate::phrases::{blocked, ideograph};
use crate::sqlite::{Connection, Result};

/// The start of the context of a typed pair. No key of an input method starts with it, and `ngram::reserved` refuses it for a
/// pair.
pub const TYPED: [u16; 2] = [b'@' as u16, b'>' as u16];

/// The context of the texts that the user typed after this one
pub fn typed_after(first: &[u16]) -> Vec<u16> {
    [&TYPED, first].concat()
}

/// Add uses to a row. The caller owns the transaction. A row without uses gets one at the first call.
pub fn add(db: &mut Connection, context: &[u16], word: &[u16], uses: i32) -> Result<()> {
    let uses: Vec<_> = uses.to_string().encode_utf16().collect();
    db.query(
        c"INSERT INTO main.ngram(context,word,userscore) VALUES(?,?,min(CAST(? AS INTEGER),1000000))
        ON CONFLICT(context,word) DO UPDATE SET userscore=min(userscore+excluded.userscore,1000000)",
        &[context, word, &uses],
    )?
    .finish()
}

fn chinese(text: &[u16]) -> bool {
    !text.is_empty() && char::decode_utf16(text.iter().copied()).all(|ch| ch.is_ok_and(ideograph))
}

/// A word from a list, for example 3C店 or 卡拉OK. It needs one Chinese character, so a number, a part of a password, and a mark do
/// not count.
fn word_of_list(word: &[u16]) -> bool {
    let Ok(chars) = char::decode_utf16(word.iter().copied()).collect::<std::result::Result<Vec<_>, _>>() else { return false };
    chars.len() <= crate::next::LONGEST && chars.iter().any(|&ch| ideograph(ch)) && !chars.iter().any(|ch| ch.is_control()) && !crate::ngram::reserved(word)
}

/// The typed pairs have a first text of one character and one of two characters. The second one makes the list much better.
const TYPED_ENDS: usize = 2;

/// Count one use of `word` directly after `before`. The host gives the texts of its lists only, and no text
/// that the user typed letter by letter. A pair that the user deleted counts nothing. The caller owns the transaction.
pub fn typed(db: &mut Connection, before: &[u16], word: &[u16]) -> Result<bool> {
    let mut counted = false;
    for characters in 1..=TYPED_ENDS {
        let first = crate::next::end(before, characters);
        if !chinese(first) || !word_of_list(word) || pairs::is_removed(db, first, word)? {
            break;
        }
        add(db, &typed_after(first), word, 1)?;
        counted = true;
    }
    Ok(counted)
}

/// Count the pick of a next word with this kind, see `next::Next`. `first` is the end of the text that the result continues. The
/// caller does not report the first result of a list, because it only confirms the order. The caller owns the transaction.
///
/// A result that is both kinds counts as a next word, because the first text is then a word of its own.
pub fn picked(db: &mut Connection, first: &[u16], word: &[u16], kind: i32) -> Result<bool> {
    if first.is_empty() || word.is_empty() || crate::ngram::reserved(first) || crate::ngram::reserved(word) || pairs::is_removed(db, first, word)? {
        return Ok(false);
    }
    if kind & crate::next::FOLLOWING != 0 {
        add(db, first, word, 1)?;
        return Ok(true);
    }
    let whole = [first, word].concat();
    let allowed = kind & crate::next::COMPLETION != 0 && !blocked(db, &whole)?;
    if allowed {
        add(db, &[], &whole, 1)?;
    }
    Ok(allowed)
}

#[cfg(test)]
mod tests;
