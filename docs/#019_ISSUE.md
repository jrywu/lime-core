# Issue 19: 快拼 turns the order of the known phrases off

- Issue: https://github.com/jrywu/lime-core/issues/19
- Target branch: `jrywu/lime-core-common`

## Problem

With 快拼 on, typed full codes without tones gave known phrases late. For example, `rug` had 技術 at place 69 instead of first.

## Cause

`src/ld.rs` called `known_first` only if 快拼 had no phrase and no learned phrase for the keys. A toneless input such as `rug` is also a short code. The order of issues 13 and 17 was then off.

## Change

- `known_first` now runs on the 連打 results before 快拼 adds its phrases.
- The predictions of 連打 also move as they do with 快拼 off. Before, they all stayed at the end if 快拼 had a phrase. `docs/DESIGN_LD_UNFINISHED.md` has the new text.
- The order of the 快拼 phrases and the rules of `docs/DESIGN_LD_QP.md`, section 6.2, do not change.
- No word is filtered. The C interface does not change.
- `scripts/bulk_ld_check.py` has a new option `--quick`.

## Bulk result

`scripts/bulk_ld_check.py --only phonetic --layouts standard,eten`, supplied `lime.db` with the index of 快拼, table `phoneticcomplete`, nothing learned. Standard keyboard, codes without tones. 倚天 gives the same numbers, and it has no rules 5 and 11.

| Rule | 快拼 off | 快拼 on before | 快拼 on after |
|---|---|---|---|
| 2 result that leaves keys before a known phrase for all keys | 0 | 2382 | 626 |
| 3 no result takes all keys, the first takes fewer | 67 | 88 | 88 |
| 4 known complete phrase missing or after place 3 | 77 | 67 | 72 |
| 5 other reading before own reading | 8 | 1997 | 1171 |
| 6 target lost or falls after a correct key | 204 | 196 | 175 |
| 10 rule 2 for a longer word | 6231 | 1305 | 1303 |
| 11 rule 5 for a longer word | 1604 | 412 | 360 |
| 12 clearly rarer phrase first | 704 | 1869 | 2051 |

With tones, all counts with 快拼 on are the same before and after.

Target places with 快拼 on, before against after: 1866 better, 382 worse, 42 lost the first place. Places of single characters of the table keep their mutual order (12,435 searches for each of the two keyboards, codes without tones).

## What is left

Rules 2 and 5 are not at the level of 快拼 off. A separate run classified the first fault of each different input without tones (standard keyboard):

| Rule | Inputs | Fault |
|---|---|---|
| 2 | 254 | A 連打 result that takes fewer keys is before a 快拼 phrase |
| 2 | 5 | Two 連打 results, cause not examined |
| 5 | 178 | Two 快拼 phrases |
| 5 | 170 | A 快拼 phrase is before a 連打 result |
| 5 | 4 | Two 連打 results, cause not examined |

Inference from a few examples: most of these follow from the index order and from section 6.2. A change of that order is not part of this issue.

## What gets worse

- Rule 12 rose from 1869 to 2051, and rule 4 from 67 to 72. The causes of the new inputs were not examined.
- 382 target places are later, 42 of them were first. Examples: 岩石 `u0g` 0 to 4; 複製, 廚師 and 地址 0 to 2. Some phrases leave the first 100 at a prefix, for example 執行 `5vu` from place 48. With 快拼 off, 岩石 has the same place 4.

## A variant that was not used

If the predictions stay at the end when 快拼 has a phrase, and only the known phrases move: 62 target places are worse instead of 382, and rule 12 is 1620. But rule 2 is 1667 instead of 626. Rules 5, 6 and 4 are 1168, 194 and 68.

## Tests

- `ld_ffi::tests::known::the_known_phrase_stays_first_if_quick_has_a_phrase_for_the_keys` is new. It fails without the change and passes with it.
- The tests of `ld_ffi::tests::known`, `ld_ffi::tests::unfinished` and the ones with `quick` in the name pass. No other test ran on this PC.
- Nothing was checked in DIME or LIME.
