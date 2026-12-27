//! The order of the next words with the uses of the user and the language model together. DIME uses it.
//!
//! 1. The model gives each text one value. The longest end of the committed text that the model knows has nearly all of it, and the
//!    shorter ends share the rest.
//! 2. A text of the host, or a pair that the user added, has at least the value of the text at `OWN_PLACE`. So the user finds it, also if
//!    the model does not know it. Between equal values, the order of the host counts.
//! 3. The uses move this value, first after the last character, and then after the longer ends:
//!    (uses - DISCOUNT + rest x value) / (all uses after this end + MODEL), with rest = MODEL + DISCOUNT x number of used texts.
//!    So the model decides while there are few uses, one accident has little weight, and a text moves up step by step.
//!
//! scripts/simulate_next_word_learning.py of DIME has the measurements of the numbers.
use super::*;

/// The weight of the model, as a number of uses
const MODEL: f64 = 50.0;
/// Each used text gives this part of its uses to the model.
const DISCOUNT: f64 = 0.75;
/// The share of the longest end
const LONGEST_END: f64 = 0.97;
/// After a word of two or more characters, the completions and the shorter ends have only this part of their value.
const FINISHED: f64 = 0.02;
/// A text of the user has at least the value of the text at this place.
const OWN_PLACE: usize = 5;

/// All that is known about one text
struct One {
    value: f64,
    /// The largest score in the model, for equal values
    base: f64,
    kind: i32,
    /// The longest end that knows the text
    before: usize,
    /// The place in the list of the host, or in the import, or the last place for an added pair
    own: Option<(u8, i64)>,
}

/// The rows after one end
struct End {
    /// The texts of the model with their values and scores
    model: Vec<(Vec<u16>, f64, f64)>,
    uses: HashMap<Vec<u16>, i32>,
    kinds: HashMap<Vec<u16>, i32>,
    own: HashMap<Vec<u16>, (u8, i64)>,
}

impl End {
    fn add(&mut self, word: &[u16], kind: i32, uses: i32) {
        *self.kinds.entry(word.to_vec()).or_default() |= kind;
        if uses > 0 {
            // One pick can be in two rows, for example after an import. The typed uses are other uses.
            *self.uses.entry(word.to_vec()).or_default() += uses;
        }
    }

    fn own(&mut self, word: &[u16], place: (u8, i64)) {
        let one = self.own.entry(word.to_vec()).or_insert(place);
        *one = place.min(*one);
    }

    fn read(db: &mut impl Dictionary, end: &[u16], before: usize, last: usize, known: bool) -> Result<Self> {
        let mut result = Self { model: Vec::new(), uses: HashMap::new(), kinds: HashMap::new(), own: HashMap::new() };
        // The user finished the word, so its end seldom starts another word.
        let inside = last > 1 && before < last;
        let finished = last > 1 && before <= last;
        let whole = probability(&db.lookup(end)?);
        let words = if known { db.scan(&[], end)? } else { Vec::new() };
        // Add the small numbers first. The sum then does not depend on the order of the rows.
        let mut parts: Vec<f64> = words.iter().map(|(_, entry)| probability(entry)).chain([whole]).collect();
        parts.sort_by(f64::total_cmp);
        let all = parts.iter().sum::<f64>().max(f64::MIN_POSITIVE);
        let mut values: HashMap<Vec<u16>, (f64, f64)> = HashMap::new();
        for (word, entry) in words.iter().filter(|(word, entry)| useful(word, entry)) {
            let word = &word[end.len()..];
            result.add(word, COMPLETION, if inside { 0 } else { entry.uses });
            if entry.order != 0 {
                result.own(word, if entry.order > 0 { (1, entry.order.into()) } else { (2, 0) });
            }
            if entry.base > -100.0 {
                values.insert(word.to_vec(), (probability(entry) / all * if finished { FINISHED } else { 1.0 }, entry.base));
            }
        }
        // The uses after a first text with `@>` in its context are in the rows of the typed pairs, see `find`.
        let rows = if *context_of(end) == *end { db.scan(end, &[])? } else { Vec::new() };
        for (word, entry) in second_texts(&rows) {
            result.add(word, FOLLOWING, entry.uses);
            if entry.base > -100.0 {
                let one = values.entry(word.to_vec()).or_insert((0.0, -100.0));
                *one = (one.0.max(whole / all * probability(entry)), one.1.max(entry.base));
            }
        }
        result.model = values.into_iter().map(|(word, (value, base))| (word, if inside { value * FINISHED } else { value }, base)).collect();
        Ok(result)
    }
}

/// Find at most `limit` texts after `text`. `last` is the number of characters in the last commit, or 0.
pub fn find(db: &mut impl Dictionary, text: &[u16], last: usize, pairs: &[Pair], limit: usize) -> Result<Vec<Next>> {
    let mut texts = ends(text);
    // Without a Chinese character at the end, exactly the last commit counts, and only for the pairs of the user.
    let pairs_only = texts.is_empty();
    if pairs_only {
        texts.extend(commit(text, last));
    }
    let mut found: HashMap<Vec<u16>, One> = HashMap::new();
    let mut ends = Vec::new();
    let decisions = texts.iter().map(|end| db.decisions(end)).collect::<Result<Vec<_>>>()?;
    let removed = |list: &[Vec<(Vec<u16>, bool)>]| -> HashSet<Vec<u16>> {
        list.iter().flatten().filter(|(_, removed)| *removed).map(|(word, _)| word.clone()).collect()
    };
    // A typed text is no reason to show a pair again that the user deleted after a longer or a shorter end.
    let never = removed(&decisions);
    let mut rest = 1.0;
    for (i, end) in texts.iter().enumerate() {
        let before = if pairs_only { last } else { texts.len() - i };
        let mut one = End::read(db, end, before, last, !pairs_only)?;
        for (word, entry) in second_texts(&db.scan(&crate::uses::typed_after(end), &[])?) {
            if entry.uses > 0 && !never.contains(word) {
                one.add(word, FOLLOWING, entry.uses);
            }
        }
        for (word, _) in decisions[i].iter().filter(|(_, removed)| !removed) {
            one.add(word, FOLLOWING, 0);
            one.own(word, (2, 0));
        }
        // A deleted pair counts for its end of the text and for the shorter ends. A longer end can still give the text.
        let deleted = removed(&decisions[..=i]);
        for (place, pair) in pairs.iter().enumerate().filter(|(_, pair)| pair.before == before) {
            one.add(&pair.word, FOLLOWING, pair.uses);
            one.own(&pair.word, (0, place as i64));
        }
        one.model.retain(|(word, ..)| !deleted.contains(word));
        for list in [&mut one.uses, &mut one.kinds] {
            list.retain(|word, _| !deleted.contains(word));
        }
        one.own.retain(|word, _| !deleted.contains(word));
        let share = if before == 1 { rest } else { rest * LONGEST_END };
        for (word, kind) in &one.kinds {
            let known = found.entry(word.clone()).or_insert(One { value: 0.0, base: -100.0, kind: *kind, before, own: None });
            if one.uses.contains_key(word) {
                known.kind |= LEARNED;
            }
        }
        for (word, value, base) in &one.model {
            let known = found.get_mut(word).expect("each text of the model has a kind");
            known.value += share * value;
            known.base = known.base.max(*base);
        }
        if !one.model.is_empty() {
            rest -= share;
        }
        ends.push(one);
    }
    // The texts of the user
    let mut values: Vec<f64> = found.values().map(|one| one.value).filter(|&value| value > 0.0).collect();
    values.sort_by(|a, b| b.total_cmp(a));
    let least = values.get(OWN_PLACE - 1).or(values.last()).copied().unwrap_or(1.0);
    for (word, place) in ends.iter().flat_map(|end| &end.own) {
        let one = found.get_mut(word).expect("each text of the user has a kind");
        one.own = Some(one.own.map_or(*place, |other| other.min(*place)));
        one.value = one.value.max(least);
        one.kind |= if one.kind & LEARNED == 0 { OWN } else { 0 };
    }
    // The uses, from the shortest end to the longest one
    for end in ends.iter().rev().filter(|end| !end.uses.is_empty()) {
        let all: f64 = end.uses.values().map(|&uses| f64::from(uses)).sum();
        let rest = MODEL + DISCOUNT * end.uses.len() as f64;
        for (word, one) in &mut found {
            let uses = end.uses.get(word).map_or(0.0, |&uses| f64::from(uses) - DISCOUNT);
            one.value = (uses + rest * one.value) / (all + MODEL);
        }
    }
    let mut list: Vec<_> = found.into_iter().collect();
    list.sort_by(|(a_word, a), (b_word, b)| {
        let place = |one: &One| one.own.map_or((1, (0, 0)), |place| (0, place));
        (b.value.total_cmp(&a.value)).then(place(a).cmp(&place(b))).then(b.base.total_cmp(&a.base)).then_with(|| a_word.cmp(b_word))
    });
    let blocked = |word: &Vec<u16>| db.blocked(word) || texts.iter().any(|end| db.blocked(&[end, word.as_slice()].concat()));
    list.retain(|(word, _)| !blocked(word));
    list.truncate(limit);
    Ok(list.into_iter().map(|(text, one)| Next { text, before: one.before, kind: one.kind }).collect())
}

#[cfg(test)]
mod tests;
