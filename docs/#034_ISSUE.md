# Issue 34: the character of the first syllable falls behind place 35

- Issue: https://github.com/jrywu/lime-core/issues/34

## Problem

In 注音, a complete first syllable must keep its character in the first 35 results, for every start of the next syllable.
15 of 636 inputs of the LIME examples `front-character-stays` and `front-character-stays-every-shape` failed.
The worst place was 47 (只 for `532`).

## Cause

[Issue 13](#013_ISSUE.md). Each known phrase with a started last syllable comes before the characters of the first syllable.
`Search::typed_predictions` adds all these phrases, without a limit.
The #13 merge `02359895` fails the same 15 inputs. Its parent `6ecf8fdd` fails none.

## Fix

`characters_by` in `src/ld.rs`, for the table `phonetic`:
if the first character of the first syllable is after place 21, the first 15 characters move to place 21.
They keep their order. The phrases after place 20 move down by up to 15 places.
No result is removed, and the order of the rows of the table does not change.

The numbers 21 and 15 come from the 636 inputs with the table `phoneticcomplete`.
`植` is up to 14 places behind the first character.

## Tests

`many_started_phrases_do_not_push_the_characters_of_the_first_syllable_away` in `src/ld_ffi/tests/known.rs`.
It fails without the fix.

`cargo test --all-features`: x64 999 passed, x86 998 passed, 37 ignored on each.

The 636 inputs with the supplied `lime.db`, the table `phoneticcomplete`, 智慧組詞 off, nothing learned, list limit 100.
The keys of 倚天, 許氏, and 倚天26 are translations of the standard keys.

| Keyboard | Inputs after place 35, before | After |
|---|---|---|
| Standard | 15 | 0 (worst place 33) |
| Standard, 快拼 on | 15 | 0 (worst place 33) |
| 倚天 | 15 | 0 (worst place 33) |
| 許氏 | 55 | 23 |
| 倚天26 | 49 | 24 |

The first 20 results of each input did not change.
The inputs that remain for 許氏 and 倚天26 also fail with `6ecf8fdd`.
On these keyboards one key has several meanings, and the character is far behind the first character.
This fix does not change them.

## Effect in `scripts/bulk_ld_check.py`

Table `phonetic`, standard, 倚天, 許氏, and 倚天26, list limit 100. Counts of inputs, before and after.

| Rule | 快拼 off | 快拼 on |
|---|---|---|
| 2: a result that leaves keys before a known phrase for all keys | 0 → 34084 | 1252 → 24154 |
| 10: like 2, for a longer word | 49547 → 50495 | 39693 → 40085 |
| 6: the target is lost or falls after a correct key | 1112 → 1146 | 1024 → 1050 |

All other rules have the same counts.

- The rise of rules 2 and 10 is expected: characters leave keys, and they now come before the phrases after place 20.
- No target place got better. 1106 places got worse (938 with 快拼 on), each by 15 places at most.
- No target moved from the first 20 places, and none lost the first place.
- 119 target places (97 with 快拼 on) moved past place 100, the list limit of the script. A list without a limit (the default, see `lime_ld_limit`) keeps them.
- The mean search time did not rise.
