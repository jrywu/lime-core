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
- In 注音, except with 許氏 and 倚天26, a phrase that fits only with another reading of a character comes after the phrases with their own reading. A last syllable without a tone or Space is open, so it can be the start of the reading in the model. A table can have such a start as a code of its own, for example `b` for 入. Without this rule, `vu0b` put 陷入 behind 24 other phrases.
- A text that the user picked before does not move back.
- In a table without tones, if no result takes all keys, the results that take more keys come first. A phone (sorted list) does this only in 大易 and keeps the order of LIME 6 in the other tables. 注音 does not have this rule.
- A text from parts is offered only if the model or the user knows a pair at each step (owner decision, 1 January). The words of the table, the known phrases and the learned texts always stay. So no result has `LIME_LD_LOOSE`. LIME does not read this flag. The number stays in the C interface.
- Before the model is loaded, no text from parts has a known pair, so the list has no joined text.

A list in which 快拼 has a phrase does not change. Without such a phrase, the list is the list of 連打, so `時間表` (all keys of `gru01`) is before `時間`. The lookup of a complete code and the rows of the tables do not change.

## Long input with an unknown step

The list shows the known phrases, rows and characters that take the most keys. The user picks one, the other keys stay, and the user continues.

## Not changed

- A word with more characters than the started ones stays near the end of the list.

## Tests

- `ld_ffi::tests::known` has the fixed cases, for example `5j/c`, `5j/cj`, `is32` and the phone order of `bbz`.
- Older tests that expected a text with an unknown step now have the word pair in their data, or expect no such text.
- `scripts/bulk_ld_check.py` types the most frequent phrases and characters into each table of a `lime.db`. It counts the faults of the order and compares two versions of the library.

## Measurement

Build 1, all tables, sorted list, list limit 100. Before is `6ecf8fd`. The numbers are inputs with a fault.

| Rule | Fault | Before | After |
|---|---|---|---|
| 1 | Loose text before a known phrase for all keys | 67848 | 0 |
| 2 | Result that leaves keys before a known phrase for all keys | 131418 | 0 |
| 3 | No result takes all keys, and the first one takes fewer keys than another one | 1444 | 1669 |
| 4 | Known phrase with complete codes is missing or after place 3 | 671 | 490 |
| 5 | Phrase with another reading before a phrase with its own reading | 9951 | 18 |
| 6 | Target lost, or falls after a correct key | 9685 | 5500 |
| 9 | Like 1, for a longer known word | 60760 | 0 |
| 10 | Like 2, for a longer known word | 114355 | 110680 |
| 11 | Like 5, for a longer known word | 6662 | 3491 |

- Rules 5 and 11 count a last syllable without a tone or Space as the start of a reading. The old definition wants the full reading there. With it, rule 5 is 10065 before and 414 after, and rule 11 is 6730 before and 3530 after. The 18 faults that stay in rule 5 are phrases of a table that have no score in the model, for example `深識` for `gp5`. lime-core does not check their reading.
- Rule 3 rises because phones keep the order of LIME 6 outside 大易, and 注音 has no such rule. `before` counts no loose text in 注音, because `6ecf8fd` marks none.
- Rule 6 rises in 無蝦米 (2023 to 2347), 速成 `ecj` (4 to 32) and 輕鬆 `ez` (0 to 25).
- Target places: 97450 better, 3535 worse. Most of the lost first places are two-word texts that have no known pair. 412 worse places are for other targets, 16 of them from the first place. An example is `深入` for `gp b4`: the typed tone closes the syllable, and the model knows 入 only as ㄖㄨˋ.
- Texts that only an unknown step gave: 151 texts in 2781 inputs, for example `時候這樣`, `然後其實`, `生活希望`. The user now picks them part by part.
- Known phrases that left a list of 100: 88 texts in 153 inputs. With no limit, each one is still in the list, after place 100. 72 of these inputs use another reading.
- The phone rule changes 1105 of 86974 inputs (4717 searches) in the tables without tones other than 大易, compared with the rule in all tables.
- The mean search time does not rise by 1 ms or more in any table.

## VM check

Type `5j/c` in DIME and in LIME, and check that 中華 is the first candidate. Type 大易 `is32`, and check that 植物 is first and that 植牛 is not there. Type a long input with an unknown step, and pick it part by part. The order was not checked in an app.
