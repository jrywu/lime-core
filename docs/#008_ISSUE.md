# Issue 8: bring back the supplied word pairs that the user deleted

- Issue: https://github.com/jrywu/lime-core/issues/8
- Target branch: `jrywu/lime-core-common`

## Need

A user can delete a word pair from the next words. LIME 7 needs one function that brings back all deleted pairs that its supplied `lime.db` has.

## Change

- `lime_pair_restore(database, supplied, options, generation)` in `include/lime_pairs.h`.
- `pair_decision.removed` has the new value 2: restored from the supplied model. `lime_pair_list` does not show such a pair, and the next words give it at its former place.
- The restore is later than the deletion, so it wins in a merge and after a restore of an older backup. At equal times, a deletion wins over an added pair, and an added pair wins over a restored one.
- A deleted pair that the supplied model does not have stays deleted. No row in `ngram` or `related` changes.
- The release tags v0.1.0 to v0.7.0 do not read `pair_decision`.

## Tests

Windows x64, all features: 969 passed, 36 ignored, 0 failed. Two tests compare the complete list of next words before the deletion and after the restore, without and with uses of the user.
