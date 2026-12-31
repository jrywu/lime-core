# Issue 13: the known phrase is late in a list of 連打

- Issue: https://github.com/jrywu/lime-core/issues/13
- Target branch: `jrywu/lime-core-common`

## Problem

In 注音, the keys `5j/c` gave 中華 at place 9. Texts from parts and single characters came before it. A table without tones had the same fault: for `is32`, the made-up text 植牛 came before 植物.

## Cause

- The search put joined texts and characters before a phrase whose last syllable is only started.
- A joined text that leaves a typed key came before a known phrase that takes all keys.
- 注音 did not set `LIME_LD_LOOSE`, so no part of the search knew which joined texts are unknown.
- A table without tones put rows with a shorter code before the known phrase.

## Change

The change is in the list of 連打. The rows of a table keep their order. The code is in `src/ld/known.rs`.

- A known phrase that takes all typed keys comes before the texts from parts and before the results that leave keys. A known phrase can have a started last syllable or code. Two parts that the model or the user knows as a pair are a known phrase too.
- In 注音, except with 許氏 and 倚天26, a phrase that fits only with another reading of a character comes after the phrases with their own reading.
- A text that the user picked before does not move back.
- In a table without tones, if no result takes all keys, the results that take more keys come first.
- A text from parts is offered only if the model or the user knows a pair at each step (owner decision, 1 January). The words of the table, the known phrases and the learned texts always stay. So no result has `LIME_LD_LOOSE`. The C interface did not change.
- Before the model is loaded, no text from parts has a known pair, so the list has no joined text.

The order of 快拼, the lookup of a complete code and the desktop input tables do not change.

## Long input with an unknown step

The list shows the known phrases, rows and characters that take the most keys. The user picks one, the other keys stay, and the user continues.

## Not changed

- A word with more characters than the started ones stays near the end of the list.

## Tests

- `ld_ffi::tests::known` has the fixed cases, for example `5j/c`, `5j/cj` and `is32`.
- `scripts/bulk_ld_check.py` types the most frequent phrases and characters into each table of a `lime.db`. It counts the faults of the order and compares two versions of the library.

## Open decisions

- In a table without tones, "more keys first" moves `木` (row `bb`) before `日` (row `b`) for the keys `bbz` in 倉頡. The test `the_phones_keep_the_order_of_lime6` expects the order of LIME 6 and fails.
- For `gru01`, `時間表` takes all keys and now comes before `時間`. The test `an_unfinished_phrase_is_not_before_the_typed_one` expects the old order and fails.
- Other tests of 連打 still expect texts with an unknown step. They were not updated yet.

## VM check

Type `5j/c` in DIME and in LIME, and check that 中華 is the first candidate. The order was not checked in an app.
