# Issue 41: a character pair does not join two words

- Issue: https://github.com/jrywu/lime-core/issues/41

## Problem

In 注音 with 智慧組詞, the keys `56j4w` offered 植物大. This text is nonsense.

## Cause

`Session::loose` in `src/ld.rs` accepted a step if one of four items was known: the word pair, the character pair at the
boundary, the `~` character pair, or the two-character word at the boundary. The model knows the `~` pair 物 → 大.

## Rule

lime-core offers joined words only if the model or the learned data knows that the two words follow each other. If both words
are single characters, their character pair is their word pair.

- Rows of the table, phrases, and learned texts always stay.
- A text of two characters that is a word as a whole stays.
- A step to or from punctuation or a space needs no knowledge.
- This rule is about the joins that lime-core makes up. No word is screened or filtered at user runtime.
- The order of the table rows does not change. There is no special case for 植物大.

## Tests

- New: `ld_ffi::tests::a_character_pair_does_not_join_two_words`.
- Changed: `ld_ffi::tests::table::a_phrase_with_an_unknown_step_is_not_made`. It stated that a character pair, a `~` pair, or
  a word at the boundary is a known step. It now states that only the word pair is.
- Changed: `ld_ffi::tests::the_last_tone_of_many_syllables_needs_no_request`. The search splits 你好 into 你 and 好 in this
  text. The test data now has the word pair 你, 好.
- `cargo test --all-features`, x64: 1001 passed, 0 failed, 37 ignored. x86 was not run.

## Results with the supplied database (nothing learned)

Examples:

| Table, keys | Before | After |
|---|---|---|
| 注音 `56j4w`, table of `phonetic.zip` | 植物大 second | not offered |
| 倉頡 `amyoo` | 是人 first | the same |
| 注音 `5j/cj`, `5j/c` | 中華 first | the same |
| 注音 `g6a`, `gr`, `vm05` | 什麼 27, 時間 1, 選擇 21 | the same |

Joined texts that left the lists (first 100 results, each prefix of each input, `--sample 10`, tables `cj`, `dayi`, `array`,
`phonetic`): 198,007 different texts. Most of them are far down in a list.

- Correct removals, for example: 公開墾, 超市值, 詐騙集權, 大白心平氣和, 不要民黑豆.
- Wrong removals: 44 texts were the typed target, two frequent words that the model does not know as a pair. Examples: 現在可能,
  別人電影, 傳統社區, 高中英文, 學習或者, 只要進行, 由於出來. The user now picks these part by part, until lime-core learns them.

`scripts/bulk_ld_check.py`, the same tables, standard keys, `--sample 10`:

| Count | Before | After |
|---|---|---|
| Rule 3: no result takes all keys, and the first one takes fewer keys than another one | 49 | 116 |
| Rule 10 | 3518 | 3518 |
| Rule 11 | 416 | 412 |
| Rules 1, 2, 4, 5, 6, 9, 12 | | the same |
| Lists without a result for all keys: `array`, `cj`, `dayi` | 62, 50, 69 | 142, 147, 146 |
| Lists without a result for all keys: 注音 toned, toneless | 50, 18 | 130, 78 |
| Target places better / worse | | 190 / 69 |
| Targets that lost the first place | | 66 |
| Joined texts of two words that fell | | 69 |

## Open point

A word of the model can be two single characters in a joined text, as 你好 in the test above. Then lime-core needs the pair of
these two characters. The word alone is not enough.

## What the hosts must do

Build with this lime-core. The C interface and the database do not change.

## Check in the apps

1. 注音, 智慧組詞 on: type `56j4w`. 植物大 is not in the list.
2. 倉頡: type `amyoo` and Space. The text is 是人.

The apps were not checked.
