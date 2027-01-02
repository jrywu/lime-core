# Issue 23: a half typed phrase passes a known pair with all codes complete

- Issue: https://github.com/jrywu/lime-core/issues/23

## Problem

In 倉頡, `amyoo` + Space wrote 是個. 是人 is wanted: `o` is the whole code of 人 and only the first key of 個.

## Cause

`src/ld/known.rs` put each known phrase with a started last code (是個) before each text from parts (是人). The text from
parts had no rank, although the model knows its step from 是 to 人.

## Rule

The best text from parts for all keys, with all codes complete and all steps known, is first if both of these are true:

- The first result is a phrase with a started last code and with its own reading.
- The text from parts has the higher score.

No other result changes its order. A phrase that the user picked does not get a later place. The rows of the table keep their
order. No word is removed. The rule is the same for all tables.

The score decides, as in [issue 17](%23017_ISSUE.md). So a phrase that is more frequent than the pair stays first, and
`5j/cj` in 注音 still gives 中華 first.

## Tests

- `ld_ffi::tests::known::a_complete_text_from_parts_passes_a_started_phrase_with_a_lower_score` is new.
- `cargo test --all-features`, x64: 999 passed, 37 ignored. x86 was not run.

## Results with the supplied lime.db (nothing learned)

| Table, keys | Before | After |
|---|---|---|
| 倉頡 `amyoo` | 是個 first | 是人 first, 是個 second |
| 注音 `5j/cj`, `5j/c`, `g6a`, `gr`, `vm05` | | The first eight results are the same. 什麼 27, 時間 1, 選擇 21 do not change. |

`scripts/bulk_ld_check.py`, tables `cj`, `dayi`, `array`, and `phonetic` (standard keys), `--sample 10`. The database of the
run has no 大易 inputs.

| Count | Before | After |
|---|---|---|
| Each fault rule, total | | The same |
| Target places better / worse | | 3 / 18 |
| Targets that lost the first place | | 11 |
| Joined texts of two words that fell | | 0 |

Each target that lost the first place is now second. These are half typed inputs, for example 我也 for `ji3u`, 持有 for `tu`, and
與否 for `hxycm`. A text from parts with a higher score is now first.

A wider rule was measured and rejected. It moved each such text before the half typed phrases with lower scores, and some
words lost up to 9 places (與會 for `mej`).

## What the hosts must do

Build with this lime-core. The C interface and the database do not change.

## Check in the apps

1. 倉頡, 連打, nothing learned: type `amyoo` and Space. The text is 是人.
2. 注音: type `5j/cj`. 中華 is first.
