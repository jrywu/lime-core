# Issue 41: a character pair does not join two words

- Issue: https://github.com/jrywu/lime-core/issues/41

## Problem

In 注音 with 智慧組詞, the keys `56j4w` offered 植物大. This text is nonsense.

## Cause

`Session::loose` in `src/ld.rs` accepted a step if one of four items was known: the word pair, the character pair at the
boundary, the `~` character pair, or the two-character word at the boundary. The model knows the `~` pair 物 → 大.

## Rule

Two forms were built and measured. The owner chose the first form, the strict form. The source has this form.

- Strict form (first form, commit `6ba3f5a`): lime-core offers joined words only if the model or the learned data knows that
  the two words follow each other.
- Narrow form (second form, not kept): the strict rule applies only while the last code is unfinished, for example `56j4w`.
  When each code is complete, lime-core accepts the same four things as before issue 41.

Reason for the choice: with the narrow form, 植物大 comes back when the codes are complete.

For two words of one character, their character pair is their word pair. In both forms:

- Rows of the table, phrases, and learned texts always stay.
- A step to or from punctuation or a space needs no knowledge.
- This rule is about the joins that lime-core makes up. No word is screened or filtered at user runtime.
- The order of the table rows does not change. There is no special case for 植物大.

## Tests

- New: `ld_ffi::tests::a_character_pair_does_not_join_two_words`.
- Changed: `ld_ffi::tests::table::a_phrase_with_an_unknown_step_is_not_made`. It stated that a character pair, a `~` pair, or
  a word at the boundary is a known step. It now states that only the word pair is.
- Changed: `ld_ffi::tests::the_last_tone_of_many_syllables_needs_no_request`. The search splits 你好 into 你 and 好 in this
  text. The test data has the word pair 你, 好.
- Strict form: `cargo test --all-features`, x64: 1001 passed, 0 failed, 37 ignored. x86 was not run.
- Narrow form: only the three tests above ran, with its own versions of them, and they passed.

## 植物大 with complete codes

The narrow (second) form removes 植物大 for `56j4w`. The same text comes back as soon as the third syllable is complete, with or
without a tone. The cause is the `~` pair 物 → 大.

| Keys (注音, table of `phonetic.zip`) | Before | First form | Second form |
|---|---|---|---|
| `56j4w` | second | not offered | not offered |
| `56j4w9`, `56j4w94`, `56j428`, `56j4284` | first | not offered | first |
| `5j4w94` | second | not offered | second |

So the second form stops this kind of nonsense only during an unfinished code. Each other nonsense text of this kind also
stays with complete codes.

## Results with the supplied database (nothing learned)

The inputs, samples, and targets are the same for the two forms. Each form is compared with commit `14c1f26`.

Joined texts: first 100 results, each prefix of each input, `--sample 10`, tables `cj`, `dayi`, `array`, `phonetic`.

| Count | First form | Second form |
|---|---|---|
| Different joined texts that left a list at some prefix | 198,007 | 191,472 |
| Texts that entered a list | 5,157 | 2,147 |
| Texts that were first and left | 154 | 62 |
| Typed targets that left a list at some prefix | 44 | 44 |
| Typed targets that are missing with all keys | 44 | 0 |

`scripts/bulk_ld_check.py`, the same tables, standard keys, `--sample 10`:

| Count | Before | First form | Second form |
|---|---|---|---|
| Rule 3: no result takes all keys, and the first one takes fewer keys than another one | 49 | 116 | 78 |
| Rule 11 | 416 | 412 | 416 |
| Rules 1, 2, 4, 5, 6, 9, 10, 12 | | the same | the same |
| Lists without a result for all keys: `array` | 62 | 142 | 90 |
| Lists without a result for all keys: `cj` | 50 | 147 | 104 |
| Lists without a result for all keys: `dayi` | 69 | 146 | 104 |
| Lists without a result for all keys: 注音 toned, toneless | 50, 18 | 130, 78 | 67, 36 |
| Target places better / worse | | 190 / 69 | 95 / 0 |
| Targets that lost the first place | | 66 | 0 |
| Joined texts of two words that fell | | 69 | 0 |

Examples:

- Gained by the second form against the first, with all keys: 現在可能, 別人電影, 傳統社區, 高中英文, 學習或者.
- Nonsense that the second form keeps and the first form removed: 詐騙集的不, 人心一身, 生火大二, 植物大 (`56j4w94`).
- Still not there while the last code is unfinished: the same five good texts. They come back with the complete code.
- Removed by both forms at some prefix: 不要民西元, 科學解釋回, 縮短短幾行.

In both forms, these do not change: 是人 is first for 倉頡 `amyoo`, 中華 is first for 注音 `5j/cj` and `5j/c`, and 什麼 27,
時間 1, 選擇 21.

## Open point

A word of the model can be two single characters in a joined text, as 你好 in the test above. Then lime-core needs the pair of these two characters. The word alone is not enough.

## What the hosts must do

Build with this lime-core. The C interface and the database do not change.

## Check in the apps

1. 注音, 智慧組詞 on: type `56j4w`. 植物大 is not in the list. Type `56j4w94`. 植物大 is not there.
2. 倉頡: type `amyoo` and Space. The text is 是人.

The apps were not checked.

Landed: merged into jrywu/lime-core-common as c0b5146c39b8ae31dac1848efdea068a89c7c8a8 (PR 42). DIME 2 pins it since the nightly of 3 January 2027.
