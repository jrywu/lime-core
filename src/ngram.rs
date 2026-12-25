//! The signs of the table `ngram`. The common line of lime-core has these functions in the same module.

/// `ngram` uses these signs at the start of a context or a word for other data.
const SIGNS: [u16; 5] = [b'@' as u16, b'~' as u16, b'*' as u16, b'+' as u16, b'-' as u16];
/// The start `!#e/` of a phrase that the user replaced in the two-key mode. A table can have other text after `!`.
const REPLACED: [u16; 4] = [b'!' as u16, b'#' as u16, b'e' as u16, b'/' as u16];

/// Does this text start with a sign that is for other data?
pub(crate) fn reserved(text: &[u16]) -> bool {
    text.first().is_some_and(|ch| SIGNS.contains(ch)) || text.starts_with(&REPLACED)
}

/// The start and the end of a sentence have such a context, for example `^^`. A user can also type these signs, so they are never
/// the first text of a pair.
pub(crate) fn boundary(context: &[u16]) -> bool {
    context == [b'^' as u16; 2] || context == [b'$' as u16; 2] || context.starts_with(&[b'^' as u16, b'#' as u16])
}
