# Issue 21: a joined text with a sign has unchecked steps

- Issue: https://github.com/jrywu/lime-core/issues/21

## Problem

In 行列10, the keys `2026` gave the joined text 乙○風. No result had `LIME_LD_LOOSE`.

## Cause

A text from parts is offered only if the model or the user knows the step at each place ([issue 13](#013_ISSUE.md)).
`loose` in `src/ld.rs` did not check a step if one of its two characters was not Chinese.
The comment gave the purpose: a sign such as a comma can follow each word.
The test of the code was wider than that purpose.
○ (U+25CB) is a symbol, so the steps 乙→○ and ○→風 had no check.
The number 〇 (U+3007) is a Chinese character and always had the check.

## Fix

A step needs no knowledge only if one side is punctuation or a space.
The list of punctuation is the one of the learning of pairs (`next::is_word` in `src/next.rs`).
Each other sign, each letter, each digit, each 注音 sign, and each emoji now needs a known step.

Kept from the old behaviour:

- A step to or from punctuation needs no knowledge, for example 乙，風 or 乙：風.
- A text that the model or the user knows as a whole stays.
- The rows of a table keep their order.

The C interface does not change. The rule is not a word list.

## Tested revision

Commit `8b8674f` with the changes of this issue, not committed.

## Test evidence

- New test `ld_ffi::tests::table::only_punctuation_needs_no_known_step`: passed.
- Existing test `ld_ffi::tests::table::a_phrase_with_an_unknown_step_is_not_made`: passed.
- No other unit test ran.

Real data: release builds before and after, `DIME/installer/lime.db`, table `array10` from LIME, nothing learned, list limit 100.

| Keys `2026` | Before | After |
|---|---|---|
| Results | 6 | 4 |
| Results with ○ | 乙○風, 乙○凡 | none |
| List | 乙○風, 乙：風, 乙；風, 乙, 㕣, 乙○凡 | 乙：風, 乙；風, 乙, 㕣 |

`scripts/bulk_ld_check.py --only array10` (6759 inputs, 69805 searches):

| Rule | Before | After |
|---|---|---|
| 1 | 0 | 0 |
| 2 | 0 | 0 |
| 3 | 132 | 132 |
| 4 | 2 | 2 |
| 6 | 24 | 24 |
| 10 | 6033 | 6033 |
| 12 | 1554 | 1554 |
| Lists without a result for all keys | 808 | 810 |

Target places: 94 better, 0 worse. No joined text of two words fell. The mean search time was 2.10 ms before and 2.15 ms after.

## Limits

- The bulk check ran only for `array10`.
- No check in an app.
- A learned pair whose first text does not end with a Chinese character was not tested.
