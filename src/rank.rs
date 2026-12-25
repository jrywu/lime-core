//! The values of the ranking that 智慧選字 and 連打 share: the score of a word, the score of two words together, and the rest.
use crate::entry::Entry;
use crate::phrases::ADDED;

/// The score of a word that the model and the user do not know
pub const UNKNOWN: f64 = -10.0;

/// The lowest score of a phrase that the user added. It is a strong place, but not always the first one.
/// docs/ONE_LEARNING_RULE.md, section 2, has the measurement.
pub const ADDED_SCORE: f64 = -2.5;

/// The score of a word from the model, the uses, and the mark. A word that only the user knows has at least -6.
pub fn score(entry: Entry) -> f64 {
    let base = if (entry.order != 0 || entry.uses != 0) && entry.base < -10.0 { -6.0 } else { entry.base };
    let score = base + (1.0 + 30.0 * f64::from(entry.uses.max(0))).log10();
    if entry.order == ADDED { score.max(ADDED_SCORE) } else { score }
}

/// The better one of the pair and the word alone. `backoff` is the rest after the word before.
pub fn highest(unigram: f64, bigram: f64, backoff: f64) -> f64 {
    let fallback = unigram + backoff;
    if bigram > fallback { bigram } else { fallback }
}

/// A reading with a smaller share (1/3, as a logarithm) is rare.
pub const RARE_READING: f64 = -0.478;

/// The deduction for the share of a reading. For a rare reading, it counts two times.
pub fn deduction(share: f64) -> f64 {
    if share < RARE_READING { 2.0 * share } else { share }
}

pub fn unknown(entry: Entry) -> bool {
    entry.base <= -100.0 && entry.order == 0 && entry.uses == 0
}

/// The score of a word, also of an unknown one
#[cfg(feature = "continuous")]
pub fn base(entry: Entry) -> f64 {
    if unknown(entry) { UNKNOWN } else { score(entry) }
}

/// The rest after a word, as a logarithm: the part of the texts that has none of these words next. It is the deduction for
/// all other words. `rows` are the words of the model after this word.
pub fn rest(rows: &[(Vec<u16>, Entry)]) -> f64 {
    let mut mass = 0.0;
    for (_, entry) in rows {
        if entry.base > -100.0 {
            mass += 10f64.powf(entry.base);
        }
    }
    (1.0 - mass).max(0.001).log10()
}

#[cfg(all(test, feature = "continuous"))]
mod tests {
    use super::*;

    #[test]
    fn a_word_without_a_value_is_unknown() {
        let entry = |base, uses, order| Entry { base, uses, order };
        assert_eq!(base(Entry::default()), UNKNOWN);
        assert_eq!(base(entry(-12.0, 0, 0)), -12.0);
        for (uses, order) in [(1, 0), (0, 1)] {
            assert_eq!(base(entry(-100.0, uses, order)), score(entry(-6.0, uses, order)));
        }
    }

    #[test]
    fn an_added_phrase_has_a_strong_score() {
        let score = |base, uses| score(Entry { base, uses, order: ADDED });
        assert_eq!(score(-100.0, 0), ADDED_SCORE);
        assert_eq!(score(-4.0, 0), ADDED_SCORE);
        assert_eq!(score(-2.0, 0), -2.0);
        assert_eq!(score(-4.0, 10), -4.0 + 301f64.log10());
    }

    #[test]
    fn the_rest_has_a_lower_limit() {
        let rows = |bases: &[f64]| -> Vec<_> { bases.iter().map(|&base| (vec![0x5929], Entry { base, ..Entry::default() })).collect() };
        assert_eq!(rest(&[]), 0.0);
        assert!((rest(&rows(&[-1.0, -100.0, -1.0])) - 0.8f64.log10()).abs() < 1e-12);
        assert!((rest(&rows(&[0.0])) + 3.0).abs() < 1e-12);
    }
}
