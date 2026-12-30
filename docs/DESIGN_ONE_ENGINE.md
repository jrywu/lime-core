# One engine: the search, the ranking, and the tables

This document describes the parts of lime-core that 智慧選字 and 連打 share: the search, the scores, and the reader for the input tables. [ARCHITECTURE.md](ARCHITECTURE.md#1-the-rules-of-the-owner) has the rules of the owner. [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md) describes 智慧選字, and [DESIGN_LD_QP.md](DESIGN_LD_QP.md) describes 連打 and 快拼.

## 1. In short

1. One search finds the best ways through a text. In 智慧選字, the user ends each code. In 連打, lime-core finds the ends.
2. The text of DIME and the list of LIME are two views of this search.
3. One module has the scores, one has the statements for the words, one reads the input tables, and one decides what counts as a use.

| Work | Module | Used by |
|---|---|---|
| Pieces, phrases in work, ways, joined words | [search.rs](../src/search.rs) | 智慧選字, 連打 |
| Score of a word, of a pair, and of an unknown word | [rank.rs](../src/rank.rs) | 智慧選字, 連打, 快拼 |
| Spoken tones of 一 and 不 | [spoken.rs](../src/spoken.rs) | 智慧選字, 連打 |
| Statements for the words, and the marks | [ngram.rs](../src/ngram.rs) | All searches |
| Rows of the input tables | [reader.rs](../src/reader.rs) | DIME, 連打 |
| What counts as a use | [uses.rs](../src/uses.rs) | DIME, LIME, the exchange on the iPhone |

## 2. The search

The input is a row of positions. Between two positions there are pieces, and each piece has characters with a grade. A word covers one or more pieces.

- 智慧選字: each unit is one piece, and its ends are fixed. A selected character is a piece with one choice.
- 二碼模式: the same, with more choices and with the order of the scores.
- 連打: a piece starts and ends at each key where a code is possible.
- The text before the input is a row of fixed pieces in 智慧選字. In 連打, its last words are the ways at the first position.

| Part | Content |
|---|---|
| `Piece` | The characters between two positions, with the grade, the place in the table, and the share of the reading |
| `Partial` | A phrase whose first characters fit the pieces |
| `Next` | The words after a way with the score of each pair, and the rest for all other words |
| `Way` | The last word, its start, the way before it, and the score |
| `Position` | The ways, the unfinished phrases, and the pieces of one position |
| `Positions` | All positions, a new start, the part that stays for the next key, and the walk back to the start |

`extend` finds all words for a new position from the pieces that end there: first the characters of a piece, then the phrases that the piece completes or continues. Each side gives it the functions of the trait `Rules`: `UnitWords` in `selection.rs` for 智慧選字, and `KeyWords` in `continuous.rs` for 連打. `join` gives the score of a word after a way.

### 2.1 What each side decides

| | 智慧選字 | 連打 |
|---|---|---|
| Ways that stay at a position | The best way to each last word, from each start. This gives the exact best text, and the menu needs each word. | The 30 best different texts, because the list shows several results |
| Storage of the pairs in `Next` | A hash table for all ways of a position | A sorted list for each way. The pairs come from the database nearly in their order. |
| Rows with keys (`@keys`) | Yes | No. A trial gave the same number of right first results (1,284 of 1,600). |
| Start and end of a sentence | Yes, if the model has rows for them | No |
| A phrase over the border of the text before the input | Possible | Not possible |
| A pair that the user taught | -0.1 divided by the uses, nearly the best possible score | The score of the pair plus the bonus for the uses. With the strength of 智慧選字, another word with the same sound after the same first word gets hard to reach: in 125 texts, it was in the first five results 61 times in place of 115. |
| Equal scores | The first path stays, so the order of the table | The front character, then the text |
| After an error | The complete positions stay | Everything goes, and the next search starts again |

A list of 300 texts in place of 30 changed the first result in 7 of 3,921 lists, and in no list of a complete input. The slowest key with 300 texts needed 16.1 ms in place of 9.6 ms.

## 3. The ranking

[DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#42-score) has the table of all scores. The scores are logarithms with the base 10, so a sum is a product of probabilities. This section has the rules for a reading, which both searches use.

### 3.1 The share of a reading

A character can have several readings, and one of them is usual. The share of a reading says which part of the uses of the character it has. It is a deduction for the character, and for each phrase or pair with this reading.

- The deduction for a share below 1/3 counts two times (`deduction` in `rank.rs`).
- A character, a phrase, or a pair that the user selected has no deduction.
- Without tones, a character has the sum of all readings with these keys.
- A share only changes the order of the rows, the characters, and the known phrases. All of them stay in the list. A phrase that lime-core joined from words can leave the list, because the list has at most ten of them.

**Where the shares come from.** DIME gives them for its table. For LIME, [ld/shares.rs](../src/ld/shares.rs) calculates them from the order of the table `phonetic`: 1 / place in the list of the reading, divided by the sum for all readings of the character. The order is the one of `_id`.

**The content of the table decides if it gives shares.** `FACTS` in `shares.rs` has 17 pairs, for example 地 before 的 in ㄉㄧˋ. In all texts, the second character of each pair is the more frequent one, but this reading of it is rare. The table must have 9 or more pairs in this order, and at most one of eight pairs can be in the other order. So one edit of the user does not stop the shares. If the order is not right, 連打 works without shares. This rule is necessary: with shares from a table in the order of Unicode, 266 inputs get better and 224 get worse. The table of LIME 6 has the wrong order too, so its lists do not change.

An open session sees each change of the table. It compares the number of the characters and a hash of the content, and it calculates the shares again only if the content is new.

**Measured** with 1,800 inputs in 注音 for each line. The texts are news and stories. No decision used the final texts before.

| Texts | Keys | Right first result, without and with shares | Better / worse | In the first five, without and with |
|---|---|---|---|---|
| Final | With tones | 1,406 and 1,465 | 73 / 14 | 1,637 and 1,671 |
| Final | Without tones | 1,081 and 1,150 | 74 / 5 | 1,393 and 1,439 |
| Development | With tones | 1,528 and 1,569 | 56 / 15 | 1,699 and 1,720 |
| Development | Without tones | 1,295 and 1,345 | 68 / 18 | 1,531 and 1,575 |

- Better, for example: 請務必於 (before: 請務必與), 之後又來到 (之後有來到), and without tones 施工團隊 (提供團隊).
- Worse, for example: 觀光客變得 (now 觀光客變的), and without tones 就和小朋友去玩 (就喝小朋友去玩). The reason is the simple share: the place of 和, 為, 重, or 玩 in one list is late, although the reading is usual.
- A share from the words of the model was not better: 1,445 with tones and 1,142 without, where the simple share had 1,448 and 1,137.
- The time for one key is the same. The first session of a process needs 20 ms more to read the table, and the shares need about 1 MB.

### 3.2 The spoken tones of 一 and 不

In front of another character, 一 is ㄧˊ before the fourth tone and ㄧˋ before the other tones. 不 is ㄅㄨˊ before the fourth tone. Many users type these tones. The table has them late in their lists, for example 一 at place 21 of ㄧˋ, so the share is small.

- With the correct spoken tone, 一 and 不 have no deduction. The tone of the next character decides. A neutral tone after 一 permits both tones, for example in 一個.
- The rule works inside a phrase, and also at the end of a word in front of the next word. The second part is necessary: in 經過一年的努力, the best way has 一 and 年 as two words. With only the first part, 59 of 633 places stay wrong in 智慧選字.
- 一 has no spoken tone after 第, after a digit, or before a digit, for example in 第一名, 十一月, and 一二月. It has one before 百, 千, 萬, and 億. At the end of a phrase it has none if no word follows, for example in 統一.
- Another reading, for example 其 as ㄐㄧ, keeps its deduction.

**Measured:** the same texts with the usual reading and with the spoken tones.

| Search and texts | Right with the usual reading | Right with the spoken tones, without and with the rule |
|---|---|---|
| 智慧選字: 633 places of 一 and 不 in parts of real sentences | 622 | 571 and 617 |
| 智慧選字: 2,862 phrases of the model with 一 or 不 | 2,514 | 2,394 and 2,559 |
| 連打: 426 parts of real sentences, first result | 329 | 274 and 331 |
| 連打: the same 2,862 phrases, first result | 2,608 | 2,503 and 2,605 |

**The price:** some words with 意, 議, 易, or 移 have the same sounds as a more frequent word with 一. In 連打, 27 of 614 such words lose the first place, for example 議程 (一成) and 移位 (一位). 24 of them are at place 2 then.

### 3.3 A consonant alone

The table `phonetic` of DIME has 17 rows with a rare character for a consonant alone, for example 㧍 for ㄅ. 連打 uses such a row only if this one key, with or without a tone, is the complete input. Otherwise `1g` would give 㧍是, and the phrases of 快拼 would come after it. With the initials of 900 phrases from real texts, the wanted phrase is in the first ten results 510 times with this rule, and 451 times without it.

### 3.4 The text before the input in 連打

`lime_ld_before` gives the text before the input to the session. The first result then fits this text.

- The search divides the last eight Chinese characters before the input into words in each way. The last word of each way is the word before the first word of the input.
- One syllable keeps the order of the table.
- With an empty text, each list is the one without a text. The text can be missing or late at any time. A password field, a private field, and an app without text give an empty text.
- The library never stores the text and never learns from it. `lime_ld_confirm` and `lime_ld_end_input` remove it.
- If the text brought another result to the first place, a pick of it teaches nothing. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md#5-how-the-ranking-uses-the-count) has the three cases.

**Measured** with 6,000 inputs from real texts, with the original text before them: 122 first results get better, and 21 get worse. Better: 店還在 after 只要我的 (without the text: 電還在). Worse: 了解 after 讓大家更 becomes 瞭解. With 倉頡, 1 of 2,000 gets better and none gets worse. The first key of an input needs 0.8 ms at the median and at most 9.3 ms, because it also reads the words before the input.

## 4. The reader for the input tables

[reader.rs](../src/reader.rs) reads the rows of each input table. The input is a list of tables in their order, the type of the search, the order, and the text. The names of the tables come from a fixed list, and an unknown name is an error.

| Type | Result |
|---|---|
| Exact | The rows of a code |
| Toneless | The rows of `code3r`, for 注音 |
| Beginning | The rows of longer codes that start with the text |
| Codes | A pattern with `*` and `?`, in the order of the codes |
| Pattern | The same pattern, in the order of the table |
| Word | The codes of a word. A code with a key without a name is left out if the word has another code. |

- Each result has the code, the word, the place, and the number of its table. An empty place of 簡碼 is a result. A row without a word has no effect.
- The order of a table is `basescore`, the largest first, and then `_id`. A table with `position` uses it. This is the order `Table`. The order `Entered` uses only `_id` for a table without `position` ([model.h](../include/model.h)). For a phone, the uses in the rows `@#table/code` come first. [ARCHITECTURE.md](ARCHITECTURE.md#13-the-order-of-the-candidates) has the rule for each product.
- 智慧選字 always gets the order of the table.
- A row of `cj` with a `basescore` below 0 is an added row. In the order `Table` it comes after the other rows. The order `Entered` does not move it. The [README](../README.md#倉頡-table) has the rule.
- The result has three states: complete, table missing or not finished, and failed.
- Only 行列 uses `array_phrase`. Its rows never go into `ngram`, `related`, the next words, or another input method.
- A `.cin` file of the user stays outside the database. DIME searches it.
- An empty word is found in Rust. The same check in SQL made each row slower.

The time for one call is the median, in microseconds:

| Search | Time |
|---|---:|
| `cj`, one code | 25 to 27 |
| `cj`, pattern | 280 to 670 |
| `cj`, codes of a word | 4,250 to 4,690 |
| `dayi`, one code, or a shortcut | 30 to 50 |
| `dayi`, pattern | 140 to 220 |
| `dayi`, codes of a word | 1,420 to 1,610 |

## 5. Limits

- 連打 does not use the start and the end of a sentence. In a trial with 6,000 inputs after a mark, 108 first results got better and 75 worse, and the errors were easy to see.
- 快拼 has only phrases that the model has as one word. A text of two words, for example 有很多 or 真的嗎, has no initials. A trial found 57 of 900 such texts in the first ten results with a list of 5,018 texts ([quick_index_two_words.txt](../txt/quick_index_two_words.txt)). But many of them are parts of sentences, for example 是一 and 上的, and some phrases of the model lose their place.
- DIME and LIME have separate C interfaces. DIME has UTF-16 and C++ headers, and LIME has UTF-8 and C headers. Both call the same modules.
- DIME keeps the units, the cursor, and the menu of a composition in its own C++ code (`SmartBuffer.h`). lime-core gives it the edits, the text, and the rows of the menu.
- DIME has no 連打 and no 快拼.

## 6. How to check a change

A small change of the search can move a candidate that no test has. So compare the libraries before and after the change, with a real model.

| What | Tool | Passed if |
|---|---|---|
| 智慧選字: the text after each unit, and the menus, for 注音, 二碼, 行列, and 倉頡, without and with data of a user | [compare_selection.py](../scripts/compare_selection.py) | No difference, or only the wanted one |
| 連打, 快拼, and the next words: complete lists with and without tones, and `cj` | [compare_searches.py](../scripts/compare_searches.py) | The same |
| The lists of `cj` and `dayi` | [compare_tables.py](../scripts/compare_tables.py) | The same |
| Time for one key and memory, also for 200 keys | [measure_search.py](../scripts/measure_search.py) | At most 10 % slower at the median, and at most 10 % more memory |
| The quality of a wanted difference | [evaluate_ld_core.py](../scripts/evaluate_ld_core.py), and the tests in [selection/user.rs](../src/selection/user.rs) and [ld/user.rs](../src/ld/user.rs) | More right first results, with texts that no decision used before |

**The order of a sum counts.** The two searches add the same numbers in another order. Two texts whose scores differ only in the last digit can change their places, for example in 倉頡 with random keys (20 of about 3,700 lists). `join` keeps both orders.

## 7. Tests

| File | Content |
|---|---|
| [src/ngram/tests.rs](../src/ngram/tests.rs) | The marks, and the equal results of all readers |
| [src/rank.rs](../src/rank.rs) | Unknown words, added phrases, and the rest after a word |
| [src/reader/tests.rs](../src/reader/tests.rs) | The types of the search, the orders, and the states |
| [src/selection/tests.rs](../src/selection/tests.rs), [src/continuous/tests.rs](../src/continuous/tests.rs) | The two sides of the search |
