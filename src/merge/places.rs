//! New numbers for the edited pairs of `related`.
//!
//! LIME shows the pairs of one first word in the order of `basescore`. A new supplied table has a different scale, so
//! the old number of an edit has no meaning in it. The edited pair keeps its place in the order instead.

/// A pair of the old table that keeps a number of the user
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// The number in the old table. It is above 0.
    pub old: i64,
    /// The user made the number lower than the old supplied number.
    pub lowered: bool,
    /// The number of the pair in the new supplied table
    pub supplied: Option<i64>,
}

/// Give each edit of one first word its new number. `old` has the numbers of all old pairs with this first word, also
/// of the edits. `new` has the numbers of the other pairs in the new supplied table.
pub fn place(edits: &[Edit], old: &[i64], new: &[i64]) -> Vec<i64> {
    let lowest = |edit: &Edit, value: i64| if edit.lowered { edit.supplied.map_or(value, |s| value.min(s)) } else { value };
    if new.is_empty() {
        return edits.iter().map(|edit| lowest(edit, edit.old)).collect();
    }
    let mut result = vec![0; edits.len()];
    // From the largest number to the smallest
    let mut order: Vec<_> = (0..edits.len()).collect();
    order.sort_by_key(|&i| -edits[i].old);
    let mut group = new.to_vec();
    group.sort_unstable_by(|a, b| b.cmp(a));
    // One first word of a package can have very many pairs.
    let sorted = |mut numbers: Vec<i64>| {
        numbers.sort_unstable();
        numbers
    };
    let (old, all) = (sorted(old.to_vec()), sorted(edits.iter().map(|edit| edit.old).collect()));
    let below = |numbers: &[i64], limit: i64| numbers.partition_point(|number| *number < limit);
    let mut last: Option<(i64, i64)> = None;
    for (done, &i) in order.iter().enumerate() {
        // The next edits can go directly behind this one, so leave space for them.
        let space = (edits.len() - done) as i64;
        let edit = &edits[i];
        let above = if edit.lowered {
            // The edits with a smaller number come later, and they go behind this pair.
            let later = below(&all, edit.old);
            let behind = below(&old, edit.old).saturating_sub(later);
            group.len().saturating_sub(behind)
        } else {
            old.len() - below(&old, edit.old + 1)
        };
        let mut value = match (above.checked_sub(1).map(|i| group.get(i)), group.get(above)) {
            // Before the first pair
            (None, first) => first.map_or(0, |first| first + space),
            // Behind the last pair
            (Some(_), None) => group[group.len() - 1] - 1,
            // Between two pairs. Two equal numbers or two following numbers have no space between them.
            (Some(before), Some(after)) => {
                let free = before.map_or(0, |before| before - after - 1);
                after + space.min(free).max(0)
            }
        };
        value = lowest(edit, value);
        if let Some((number, given)) = last {
            value = value.min(if number == edit.old { given } else { given - 1 });
        }
        value = value.max(0);
        last = Some((edit.old, value));
        result[i] = value;
        let position = group.partition_point(|number| *number > value);
        group.insert(position, value);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raised(old: i64) -> Edit {
        Edit { old, lowered: false, supplied: None }
    }

    fn lowered(old: i64, supplied: i64) -> Edit {
        Edit { old, lowered: true, supplied: Some(supplied) }
    }

    #[test]
    fn a_raised_pair_keeps_its_place_from_the_top() {
        let new = [9000, 7000, 5000, 3000];
        for (edit, wanted) in [(50, 9001), (35, 7001), (25, 5001), (15, 3001)] {
            assert_eq!(place(&[raised(edit)], &[40, 30, 20, edit], &new), [wanted], "{edit}");
        }
        // No space between two numbers, and equal numbers
        assert_eq!(place(&[raised(35)], &[40, 35, 30], &[8, 7, 6]), [7]);
        assert_eq!(place(&[raised(35)], &[40, 35, 30], &[8, 8, 6]), [8]);
    }

    #[test]
    fn a_lowered_pair_keeps_the_number_of_pairs_behind_it() {
        let new = [9000, 7000, 5000, 3000, 1000];
        assert_eq!(place(&[lowered(15, 8000)], &[40, 30, 15, 10], &new), [1001]);
        assert_eq!(place(&[lowered(25, 8000)], &[40, 25, 20, 10], &new), [3001]);
        assert_eq!(place(&[lowered(5, 8000)], &[40, 30, 20, 5], &new), [999]);
        // It never goes above its new supplied number.
        assert_eq!(place(&[lowered(25, 2000)], &[40, 25, 20, 10], &new), [2000]);
        assert_eq!(place(&[lowered(99, 2000)], &[99, 40, 30, 20, 10, 9, 8], &new), [2000]);
    }

    #[test]
    fn a_first_word_without_new_pairs_keeps_the_numbers() {
        assert_eq!(place(&[raised(9), raised(500)], &[9, 500, 30], &[]), [9, 500]);
        assert_eq!(place(&[lowered(9, 4)], &[9, 30], &[]), [4]);
    }

    #[test]
    fn a_place_after_the_last_pair() {
        assert_eq!(place(&[raised(5)], &[40, 30, 20, 5], &[900, 800]), [799]);
        assert_eq!(place(&[raised(5)], &[40, 30, 20, 5], &[900, 0]), [0]);
        assert_eq!(place(&[raised(5)], &[40, 5], &[1]), [0]);
    }

    #[test]
    fn several_edits_keep_their_order() {
        let new = [9000, 7000, 5000];
        assert_eq!(place(&[raised(35), raised(99), raised(98)], &[35, 99, 98, 40, 30], &new), [7001, 9003, 9002]);
        // A lowered pair with a small supplied number comes before a smaller edit.
        assert_eq!(place(&[raised(20), lowered(60, 100)], &[20, 60, 70, 10], &new), [99, 100]);
        // The pairs behind a lowered pair can be edits too. They go behind it later.
        assert_eq!(place(&[lowered(25, 8000), raised(15)], &[40, 25, 20, 15, 10], &[9000, 7000, 5000, 3000]), [5002, 5001]);
        // Equal numbers stay equal.
        assert_eq!(place(&[raised(35), raised(35)], &[35, 35, 40, 30], &new), [7002, 7002]);
        // The order of all edits, for many small tables
        let mut seed = 7u64;
        let mut next = |limit: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % limit) as i64
        };
        for _ in 0..3000 {
            let edits: Vec<_> = (0..1 + next(5))
                .map(|_| {
                    let lowered = next(2) == 0;
                    Edit { old: 1 + next(30), lowered, supplied: (next(3) > 0).then(|| next(3000)) }
                })
                .collect();
            let old: Vec<_> = edits.iter().map(|e| e.old).chain((0..next(8)).map(|_| next(30))).collect();
            let new: Vec<_> = (0..1 + next(8)).map(|_| 100 + next(3000)).collect();
            let result = place(&edits, &old, &new);
            for (a, x) in edits.iter().zip(&result) {
                assert!(*x >= 0 && (!a.lowered || a.supplied.is_none_or(|s| *x <= s)), "{edits:?} {old:?} {new:?} {result:?}");
                for (b, y) in edits.iter().zip(&result) {
                    assert!(a.old <= b.old || x > y || *y == 0, "{edits:?} {old:?} {new:?} {result:?}");
                }
            }
        }
    }
}
