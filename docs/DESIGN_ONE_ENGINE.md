# One engine for DIME and LIME

This document is the plan for one search and one learning part in lime-core.

- State: 2026-12-25. The branch is `jrywu/one-engine`. The coordinator accepted the plan. Section 5 shows the state of each step.
- The rule of the owner: **one core, one model, one database, and one learned context. All of them are shared.**
- [ARCHITECTURE.md](ARCHITECTURE.md) describes the present code. [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md) describes 智慧選字, and [DESIGN_LD_QP.md](DESIGN_LD_QP.md) describes 連打 and 快拼.

## 1. The answer in short

1. lime-core has two searches. `selection` is for 智慧選字 of DIME, and `continuous` is for 連打 of LIME.
2. Both read the same table `ngram`, use the same score of a word, and join words in the same way. Around this they have separate code.
3. Learning also exists two times: `Model::learn` for DIME, and `learn` for LIME.
4. We make the common parts one by one. A step changes no result, except a difference that this document names.
5. At the end there is one search. In 智慧選字, the user ends each code. In 連打, the ends are open. The text of DIME and the list of LIME are two views of the same search.

## 2. The two searches today

### 2.1 What only one of them does

| Only 智慧選字 (`model`, `selection`, `session`) | Only 連打 (`ld`, `continuous`, `codes`, `quick`, `typing`) |
|---|---|
| Characters that the user selected stay in the text | Each way to divide the keys |
| Up to eight characters before the composition count | Tones, idle keys, and several tones after a syllable |
| Rows with keys (`@keys`), and choices after a word (`@keys:word`) | An unfinished last syllable |
| The share of a reading, and the deduction for a rare reading (both have it now, see section 8.4) | 快拼 |
| 二碼模式 with its own rows (`*`, `+`, `!`) | Phrases from parts as separate results |
| The start and the end of a sentence (`jrywu/sentence-limits`) | The source and the flags of each result |
| The menu for one place in the text | A stop from another thread |
| Moves of the cursor, marks, and phrase boundaries | The picks of one input, and the rest of the keys |

### 2.2 What both do

| Work | DIME | LIME | The same? |
|---|---|---|---|
| Read `ngram` | `model.rs`, and one more statement in `table.rs` | `ld.rs` | Yes. Some rows without information are only in the results of `ld.rs`. No search uses them. |
| Added phrases | `model.rs`, for the next words | `ld.rs`, for each search | No: differences B and C |
| Removed phrases | `model.rs` | `ld.rs` | Yes |
| Score of a word | `score` in `selection.rs` | The same function | Yes |
| Score of an unknown word | `Graph::add` | `base` in `continuous.rs` | Yes: -10 |
| Join two words | `highest` in `selection.rs` | The same function | Yes |
| The rest after a word, for words without a pair | `Layer::prepare` | `Search::follow` | Yes |
| The score of a pair that the user taught | -0.1 divided by the uses | The usual score with the uses | No: difference A |
| Order at equal scores | The first path stays | The front character, then the text | No: difference D |
| Pairs of characters (`~`) | Characters with one UTF-16 unit | All characters | No: difference E |
| Next words | `next.rs` | The same function | Yes. Only the reading of `ngram` was different. |
| Learning | `Model::learn` | `learn.rs` | No. [The rule for learning](#4-the-learning) decides. |

## 3. The differences

Each difference needs a measurement before a change. Until then, DIME and LIME keep their present results.

| | Subject | DIME | LIME | Target |
|---|---|---|---|---|
| A | A pair that the user taught | -0.1 for one use, nearly the best possible score | The usual score of the pair plus the bonus for the uses | The rule for learning decides. Its worker measures it. |
| B | An added phrase | -1.5 for its keys | The score of the model, and at least -6, for each input method | Measure both values. The phrase must not get weaker for a user of DIME. The owner wants a strong place, but not always the first one. Section 3.1 has the measurement: the score of the model, and at least -2.5, for both. |
| C | A positive mark, from a trial version of DIME | An added phrase | No mark in the rows with keys | The reading of DIME is correct. LIME takes it in its own commit. |
| D | Order at equal scores | The first path, so the order of the table | The front character, then the text | Measure how often it occurs. |
| E | Pairs of characters outside the basic plane | Not read | Read | The reading of LIME. The present model has 111,226 pairs of characters, and none of them is outside the basic plane. So the change has no effect today. |

**One change that is already in the branch.** `codes.rs` takes the place of a character only from the rows with the typed tone (`6689ece`). So 連打 with the table `phonetic` gives another order for characters with equal scores: `rm4` gives 據 before 据. We compared 586 lists of 50 random texts before and after the commits up to `da72b34`:

- 134 of the 345 lists with tones have another order. Each of them has the same results as before. The first change is at place 10 or later in 113 lists, and at the first place in 1 list.
- The 241 lists without tones are the same.
- 快拼, `cj`, the next words, and 智慧選字 did not change in the other comparison.

**Step 5, 2026-12-25.** The learning function of [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md) and the rows `@#table/code` change these results. The comparison had the library before the step (331cf1f) and after it:

| Data of the user | 智慧選字 of DIME | 連打 and 快拼 of LIME |
|---|---|---|
| None | The same: 120 sentences in 注音, 二碼, and 行列 | Not compared alone |
| Used phrases and pairs | The same: 120 sentences | The same: 649 lists |
| 150 added phrases for each method | 27 of 120 sentences have another score or another result. The score is at least -2.5. Before, it was -1.5 | An added phrase gets a higher place. Without the added phrases, all lists are the same |
| 150 corrected characters for each method | 注音 23 and 二碼 29 of 40 sentences: one correction has a smaller effect. 行列: the same | Not used |
| Selections in the lists of `cj` | The same after the upgrade: 5,000 selections | Not compared here. A test of the conversion checks that the order stays |

The test data has much more learning than a usual user, so the numbers show where a difference is possible. They do not show how often a user sees one.

### 3.1 The score of an added phrase (difference B)

The measurement used 智慧選字 with new texts that are not in the model. For each error in the first half of the texts, the user added one phrase with two to four characters. The model knew some of these phrases, but it preferred another one. Then all texts ran again. "Other places" are all characters outside the added phrases.

| Score of the added phrase | 注音: right in its sentence, new phrase | 注音: right in its sentence, known phrase | 注音: first when typed alone | 注音: other places, worse / better | 二碼: right in its sentence, new / known | 二碼: other places, worse / better |
|---|---:|---:|---:|---:|---:|---:|
| -1.5, DIME today | 115 of 125 | 64 of 73 | 178 of 180 | 51 / 25 | 54 of 57 / 45 of 47 | 50 / 6 |
| **-2.5** | 102 of 125 | 63 of 73 | 177 of 180 | 30 / 23 | 53 of 57 / 42 of 47 | 36 / 6 |
| -3.5 | 89 of 125 | 44 of 73 | 163 of 180 | 15 / 9 | 47 of 57 / 38 of 47 | 9 / 6 |
| The model, at least -6, and three uses | 80 of 125 | 59 of 73 | 167 of 180 | 27 / 15 | 44 of 57 / 39 of 47 | 15 / 6 |
| The model, at least -6, and one use | 66 of 125 | 43 of 73 | 153 of 180 | 16 / 11 | 39 of 57 / 36 of 47 | 10 / 5 |
| The model, at least -6, LIME today | 34 of 125 | 0 of 73 | 91 of 180 | 2 / 0 | 27 of 57 / 0 of 47 | 3 / 3 |

The size: 1,300 parts of sentences with 11,500 characters for 注音, and 900 parts with 7,987 characters for 二碼. A second test added 663 real words that the model does not have. Typed alone, 645 were first with -1.5, 644 with -2.5, and 474 with the value of LIME. 行列 had only 10 errors, so it shows no difference that counts.

**What this means**

- The value of LIME has no effect for a phrase that the model knows: 0 of 73. A user who adds a phrase because another one is always first sees no change.
- -2.5 keeps nearly all of the strength of DIME. The phrase is first when the user types it alone. It is right in its sentence nearly as often, but new phrases lose 13 of 125 places. Errors in other places decrease from 51 to 30 in 注音, and from 50 to 36 in 二碼.
- The new phrases of the first test are often parts of a sentence and no real words. So the numbers for other places are too high for a real user. The order of the values does not depend on this.

**連打.** The same method with the table `phonetic`: 500 parts of sentences with all tones, and 400 parts without tones. The row of the text got the score, because LIME applies the mark in each input method. A phrase with a better score in the model kept it.

| Score of the added phrase | With tones: right in its sentence, new / known | With tones: other places, worse / better | Without tones: right in its sentence, new / known | Without tones: other places, worse / better |
|---|---:|---:|---:|---:|
| -1.5 | 43 of 46 / 29 of 39 | 14 / 15 | 45 of 47 / 48 of 49 | 38 / 18 |
| **-2.5** | 43 of 46 / 29 of 39 | 12 / 15 | 44 of 47 / 47 of 49 | 26 / 13 |
| -3.5 | 40 of 46 / 25 of 39 | 6 / 9 | 39 of 47 / 42 of 49 | 16 / 10 |
| The model, at least -6, and one use | 31 of 46 / 24 of 39 | 9 / 15 | 32 of 47 / 36 of 49 | 18 / 9 |
| The model, at least -6, LIME today | 19 of 46 / 0 of 39 | 0 / 7 | 20 of 47 / 0 of 49 | 3 / 0 |

-2.5 is as strong as -1.5 here, and it makes fewer errors in other places. So the rule can be the same in both programs: the score of the model, and at least -2.5.

The coordinator accepted -2.5 for the rule on 2026-12-25. The programs keep their present values until step 5.

## 4. The learning

The document `ONE_LEARNING_RULE.md` on the branch `jrywu/learn-corrections` has the rule. This plan only gives it one place in the code.

- One function writes a use, a pair, a mark, and the time of a decision. DIME, LIME, and the exchange on the iPhone call it.
- The switches of the user are parameters of the call.
- `Model::learn` and `learn::apply` become two callers of this function. Then they go away, one after the other.
- The code starts after the points with **M** in the rule have a measurement, and after `jrywu/one-database` is complete.

## 5. The steps

| Step | Work | Changes a result? | Needs | State |
|---:|---|---|---|---|
| 1 | The parts of DIME compile and pass their tests on each system | No | Nothing | Done, see section 6.1 |
| 2 | One reader for `ngram`: the statements, the marks, and the added and removed phrases | No | 1 | Done, see section 6.2 |
| 3 | One place for the ranking: unknown words, the rest after a word, and the pairs of a word | No | 2 | Done, see section 6.3 |
| 4 | One object for the open database. LIME uses the same one as DIME | No | `jrywu/one-database` | Done, see section 6.4 |
| 5 | One learning function | Yes, as the rule says, see section 3 | 4, and the measurements of the rule | Done in lime-core. The programs of LIME must send each selection to `lime_learn.h` and no longer write the column `score` |
| 6 | One reader for all input tables, see section 7 | Yes for LIME, as M1 to M7 say | 4 | DIME: done for `cj` and `dayi`, see section 7. LIME: open |
| 7 | One search, see section 8 | Only the named differences of section 8.4 | 5 and 6 | Design done. The code is on `jrywu/one-search` |
| 8 | One interface in plain C with UTF-8. DIME gets a thin layer for UTF-16 | No | 7 | Open |
| 9 | One session on the desktop for DIME and LIME macOS. [DESIGN_MACOS_DESKTOP.md](DESIGN_MACOS_DESKTOP.md), section 4, has its form | No, after a comparison | 8 | Open |
| 10 | The C++ engine of DIME (`SmartSelection.h`, `SmartBuffer.h`) goes away | No | Rust is the only build of DIME | Open. The owner decides the release. |

**The next words.** DIME and LIME call `next.rs`. After step 5, the pairs of LIME are in `ngram`, and LIME gives no pairs in the call.

**The keyboards of 注音.** One key map in lime-core serves both products. 許氏 and 倚天 26 come with M3 in step 6.

**How a step is checked**

1. The tests of all parts pass on Windows, macOS, Linux, Android, and iOS.
2. A comparison sends the same calls to the library before and after the step, with the real model. DIME: text after each unit, and menus. LIME: complete lists, with `scripts/compare_searches.py`. `scripts/compare_selection.py` compares 智慧選字, also with learned data, and `scripts/compare_tables.py` compares the lists of `cj` and `dayi`. Each difference must be in section 3.
3. If a step changes a result, the measurements of the [連打 results](LIME_LD_RESULTS.md) and of the simulated user show which result is better.

## 6. The first steps

### 6.1 Step 1: each system

- `model`, `selection`, `session`, `cj`, `dayi`, `dayi2`, `table`, and `next` compile where lime-core has SQLite. Windows and Apple systems have it. The feature `backup` adds it on Android and Linux.
- The first copy of a database gets its name with a call that never replaces a file. Linux uses a hard link. Android does not permit a hard link in an app. So this function always fails there. LIME makes its database itself and does not call it.
- The lock for maintenance is an advisory lock on all systems except Windows. The end of the holder releases it with an explicit call, because a new process can have a copy of the file.
- Only Windows has the C functions of `model.h`, `selection.h`, and `session.h`. Step 8 changes this.
- Only Windows has the backup of DIME (`dbserver`, `files`).
- GitHub runs all tests on Windows, macOS (arm64 and Intel), and Linux, in an Android 7.1 emulator, and in the iOS simulator.

### 6.2 Step 2: one reader

Done on 2026-12-25.

- `ngram.rs` has all statements that a search uses to read a word, a list of words, and the marks. `model.rs`, `table.rs`, and `ld.rs` call it.
- Difference C stays. It is now one parameter: `placed` of `ngram::added`.
- A list of `ld.rs` had rows with the mark -3 and without a score. These rows have no information, and the shared reader leaves them out. No result changes.

`scripts/compare_searches.py` compared the library before and after steps 2 and 3. It used the real model, the tables of LIME, and random data of three users: uses, pairs, and each kind of mark.

| Program | Kind | Lists | Different |
|---|---|---:|---:|
| LIME | 連打 with the table `phonetic` | 4,238 | 0 |
| LIME | 連打 with the table `cj` | 5,547 | 0 |
| LIME | 快拼 | 1,580 | 0 |
| LIME | Next words | 360 | 0 |
| DIME | 智慧選字 for 注音, 大易 二碼, and 行列: 100 sentences each, without and with data of a user | 14,308 results and menus | 0 |

### 6.3 Step 3: one ranking

Done on 2026-12-25, together with the merge of `jrywu/sentence-limits`.

- `rank.rs` has the score of a word, the score of an unknown word, the choice between a pair and the word alone, and the rest after a word. Both searches use it.
- `jrywu/learn-corrections` changes `score`. That change now belongs in `rank.rs`.
- The rules for the start and the end of a sentence are only in 智慧選字. They have no effect with a model that has no rows for them. Step 7 decides about 連打.
- The comparison with the state before step 2 used a model without these rows: 5,848 lists of LIME, and 8,039 results and menus of DIME. None was different.

### 6.4 Step 4: one model object

Done on 2026-12-25, on `jrywu/one-database`.

- `Model` reads the database for both programs. `Files` in `ld.rs` has a `Model`, a stop, and the index of 快拼.
- The dictionary `Phrases` in `model.rs` puts the mark of an added phrase on its text. The next words of DIME, the next words of LIME, and 連打 use it. 智慧選字 reads the rows with keys.
- Two values of `Model` are different. `placed` is difference C. `keep` is the cache of the rows between two searches: DIME has it. 連打 does not use it, because it keeps the rows of its input itself. With the cache, LIME needed about 2 MB more memory and was not faster.
- A comparison as in section 6.2 found no different list: 9,573 lists of LIME, and 200 sentences of DIME. The time for one key and the memory of LIME stay the same.

## 7. One reader for all input tables

This step brings three requests together: the list M1 to M7 of LIME, the needs of DIME for ten tables that are files today, and the present functions of `cj.rs`, `dayi.rs`, and `table.rs`.

**The input:** a list of tables in their order, the type of the search, a filter for the characters, the switch for the order of the user, and the text. The names of the tables come from a fixed list. An unknown name is an error.

| Type | Result | For |
|---|---|---|
| Exact | The rows of a code | All |
| Exact without a tone | The rows of `code3r` | 注音 |
| Beginning | The rows of longer codes that start with the text, up to a limit | LIME, M1 |
| Codes | A pattern with `*` and `?`, in the order of the codes | DIME |
| Pattern | The same pattern, the most common characters first | DIME |
| Word | The codes of a word. A code with a key without a name is left out if the word has another code. | DIME, and the reverse search of LIME |

**The state on 2026-12-25.** `cj.rs` and `dayi.rs` have no search of their own now. Their C functions did not change.

- `cj.rs` gives the order: the supplied order for 智慧選字 and for the codes of a word, and the selections first for the other lists.
- `dayi.rs` reads its version and its two limits in the same read transaction. It takes only the rows between the limits. 二碼 and the import of the table on the PC of the user are as before.
- These two functions do not look at the state of the table for each key. The host asks one time for `cj`, and the version is the check for `dayi`.
- The reader looks for an empty word in Rust. The same check in SQL made each row slower.

`scripts/compare_tables.py` compared 1,000 lists for each of two groups of random texts, with selections and rows of a user. No list was different. The time for one call is the median of the best of five calls, in microseconds:

| Search | Before | After |
|---|---:|---:|
| `cj`, one code, supplied order | 26.3 and 24.8 | 26.6 and 25.4 |
| `cj`, one code, selections first | 26.4 and 24.4 | 26.7 and 24.8 |
| `cj`, pattern in the order of the codes | 648 and 418 | 671 and 392 |
| `cj`, pattern, most common first | 304 and 431 | 283 and 458 |
| `cj`, codes of a word | 4,833 and 4,248 | 4,687 and 4,255 |
| `dayi`, one code | 30.5 and 29.2 | 31.9 and 30.4 |
| `dayi`, shortcut | 48.0 and 38.6 | 49.7 and 33.0 |
| `dayi`, pattern | 152 and 204 | 141 and 217 |
| `dayi`, codes of a word | 1,883 and 1,600 | 1,613 and 1,422 |

**Rules**

- The module is `reader.rs`. The one engine, DIME, and LIME take the same file.
- Each result has the code, the word, the place, and the number of its table. An empty place of 簡碼 is a result.
- A row without a word has no effect (M5).
- The order of a table is `basescore`, the largest first, and then `_id`. A table with `position` uses it. With the order of the user, `score` comes first. Without it, `score` has no effect (M7).
- 智慧選字 always gets the order of the table.
- A row of `cj` with a `basescore` below 0 is an added row. It comes after all other rows, also in the search "Codes". [README.md](../README.md#倉頡-table) has the rule.
- The result has three states: complete, table missing or not finished, and database busy.
- The reader works with a read-only connection.
- `array_phrase` has its own type of search. Its rows never go into `ngram`, `related`, the next words, or another input method, because its license does not permit it.
- A `.cin` file of the user stays outside the database. DIME searches it.
- The order for "Pattern" uses the sums of `10^basescore` of all words that contain the character. lime-core calculates them one time for each process. This work must not delay a key.

**The list for a table without tones (M2)** is a view of the search and no matter of the reader. All rows of the exact code come first, in the order of the table. The best phrase for all keys is second. The rows of longer codes follow, and then the rows of shorter codes.

**Points to decide with the workers of DIME and LIME**

- `score` first: DIME wants it only for `cj` and `cj5`, and only for a list. LIME wants it for each table, with a switch. The counts are in the rows `@#table/code` of `ngram`, and the reader takes them from there for each table. Only a file of LIME 6 without the table `ngram` still uses the column `score`. DIME copies its old numbers of `cj` in each upgrade (`cj::take_places`), and LIME copies them in its conversion.
- `table.rs` puts characters before phrases for one code. M2 says that this is wrong, because the author of a table gives the order.

## 8. One search

**In short.** The two searches get one code for the ways through the text, for the words after a word, and for the pieces of the input. Two things stay a choice of the caller: which ways the search keeps, and which rules it uses. The steps 7a to 7d change no result. Each later step has one named difference, one switch, and one measurement.

### 8.1 The common form

The input is a row of positions. Between two positions there are pieces, and each piece has characters with a grade. A word covers one or more pieces.

- 智慧選字: each unit is one piece, and its ends are fixed. A selected character is a piece with one choice.
- 二碼模式: the same, with more choices and with the order of the scores.
- 連打: a piece starts and ends at each key where a code is possible.
- The text before the input is a row of fixed pieces.

| Part | Content | Today |
|---|---|---|
| Piece | The characters between two positions, with the grade, the place in the table, and the share of the reading | `Unit` and `Layer::choices`; `Piece` |
| Phrase in work | A phrase whose first characters fit the pieces | `selection::Partial`; `continuous::Partial` |
| Following | The words after one word with their score, and the rest | `Layer::prepare`; `Search::follow` |
| Way | The last word, its start, the way before it, and the score | `selection::Path`; `continuous::Path` |

**What the search keeps for each position**

- 智慧選字 keeps each last word, from each start, with the best way to it. This gives the exact best text, and the menu needs each word.
- 連打 keeps the 30 best different texts, because the list shows several results.

Both are one rule with two numbers: how many ways for each last word and start, and how many ways together. Each search still has its own code for this rule, see section 8.3.

**The views**

| View | Content |
|---|---|
| Text | The best way through all positions, for 智慧選字 |
| Menu | The words that contain one place, and the choices of this place |
| List | The results from the front, for 連打, with the rules of [DESIGN_LD_QP.md](DESIGN_LD_QP.md#33-the-order-of-the-list) and of M2 |

### 8.2 The measurement before the work

We typed 118 inputs key by key into 連打, with the present limit of 30 texts and with 300 texts. The real model and the tables `phonetic` and `cj` gave 3,921 lists.

| Question | Result |
|---|---|
| Another first result with 300 texts | 7 of 3,921 lists. None of them is the list of a complete input |
| Another list | 76 of 3,921 lists |
| Time for one key, `phonetic` without tones, median and slowest | 2.4 ms and 10.2 ms |
| The same for inputs of up to 137 keys | 2.8 ms and 9.6 ms |
| The same with 300 texts, up to 137 keys | 3.1 ms and 16.1 ms |

So the limit of 30 stays. The computer had other work at the same time, so the slowest times are not exact. An old phone needs its own measurement.

### 8.3 The steps

| Step | Work | Changes a result? |
|---|---|---|
| 7a | One `Following`: the rows after a word, their score, and the rest. Both searches read it from the same code | No. Difference E goes away, and it has no effect with the present model |
| 7b | One type for a way, and one walk back to its start | No |
| 7c | One type for a piece. The units of 智慧選字 and the codes of 連打 both give it. One code finds the phrases that fit the pieces | No |
| 7d | One loop that finds the words of a position. The two old loops go away | No |
| 7e | The differences of section 8.4, each one behind a switch in the tests | Only after a decision, one commit for each |

**State, 2026-12-25.** The steps 7a to 7d are done on `jrywu/one-search`. `src/search.rs` has the common parts: `Piece`, `Partial`, `Following`, `Way`, `back`, and the loop `extend`. Against the version before step 7:

- 智慧選字 with 注音, `cj`, and 二碼 with `cj`, with each kind of data of a user: 0 differences. Each step had 40 texts for each kind and its own seed. 行列 has 0 differences after 7c with two seeds, and after 7d with one seed.
- 連打, 快拼, and the next words: 0 differences in about 2,600 lists for each step.
- Time for one key at the median after 7d: 1.42 ms and 1.40 ms in 連打, and 0.53 ms and 0.52 ms in 智慧選字 (new and old). This is the same within the error of the measurement.
- The complete tests pass on all systems for commit 3d914ad, which also has step 7e. Section 8.7 has the later steps and their state.

**The loop of step 7d.** `search::extend` finds all words for a new position from the pieces that end there: first the characters of a piece, then the phrases that the piece completes or continues. Each search gives it the four functions of the trait `Rules`. `UnitWords` in `selection.rs` is for 智慧選字, and `KeyWords` in `continuous.rs` is for 連打.

These parts still have their own code in each search, because the rules are different: the join of a word with the ways before it, and the choice of the ways that stay. 智慧選字 looks for the best pair of all ways at the same time, also for the rows with keys. 連打 joins each way alone. The first plan had one function for both parts. It is open until the decisions of step 7e, because numbers 1, 2, 3, and 5 of section 8.4 change these rules in 連打.

Each of the steps 7a to 7d can go into a release alone. If a step makes a search slower by more than 10 % at the median, we first find the reason.

### 8.4 The named differences for the user

DIME keeps its texts and its menus in all steps, except for number 6 if the owner wants it.

| | Difference | Who sees it | What the user sees | Decision |
|---:|---|---|---|---|
| 1 | 連打 reads the rows with keys (`@keys`) | LIME, 注音 with complete syllables | A word with the typed reading can come before another word with the same characters in another reading. The present model has 147,270 of these rows | No: it has no gain |
| 2 | 連打 uses the share of a reading | LIME, 注音 | A character with a rare reading comes later, and a phrase with it too | Yes, done |
| 3 | The start and the end of a sentence count in 連打 | LIME | Another first result at the start of a sentence or before a mark. No effect with the present model, because it has no rows for this | Measurement with a model that has these rows |
| 4 | The text before the input counts in 連打 | LIME | The first result fits the text before it. The program must give the text to the library, so the interface gets a new call | Measurement, then LIME |
| 5 | A pair that the user taught has the same strength in both searches (difference A) | LIME | After one selection, the pair is nearly always the first result. Today, it is only stronger than before | The rule for learning, then the owner |
| 6 | The order at equal scores (difference D) | DIME or LIME | Two results with equal scores change their places | We count the cases first. Without a clear gain, both keep their order |
| 7 | A consonant alone is no syllable | LIME, 注音 with the table of DIME | The initials `gf` give 事情 first. Before, 是啐 was first | Yes, done |
| 8 | The index of 快拼 uses the better score of one word and of joined words | LIME, 快拼 | 不是 is first for `1g`, and 很好 is first for `cc`. Before, the list did not have them | Yes, done. See section 15.5 of [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) |
| 9 | The index of 快拼 has texts of two words | LIME, 快拼 | 有很多 and 真的嗎 have initials. Parts of sentences come too | Later. Not in the first LIME 7, see section 8.6 |
| 10 | The list of 快拼 has all phrases of the model with the initials | LIME, 快拼 | 定要 and 經建 are in the list. Before, the list had only the first 100 phrases | Yes, done. The program sets the length with `lime_ld_limit`. See section 15.5 of [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) |

DIME can offer 連打 and 快拼 as a mode after step 7d. The owner decides if DIME shows it.

**A first trial, 2026-12-25.** The trial is on a local branch and is not in the code. It used 注音, mostly texts of random words, and only 12 real sentences. So the numbers show a direction only.

| | Texts | Right first result, before and after | Better / worse |
|---|---|---|---|
| Number 1: a phrase loses its bonus of 0.75 if the model does not list the typed tones | 500 texts of words with a listed reading | 403 and 424 | 21 / 0 |
| | 400 texts, each with a word without a listed reading | 321 and 316 | 8 / 13 |
| Number 5: after one selection of a pair | 125 texts with the taught pair and with tones | 111 and 121 | 10 / 0 |
| | The same without tones | 102 and 114 | 12 / 0 |

- Number 1: 10,860 of the 60,000 most frequent words with 2 to 4 characters have no listed reading, for example 文創. The rule must not make them weaker.
- Number 5: another word with the same sound after the same first word gets hard to reach. With tones, it is in the first five results in 115 of 125 texts before and in 61 after. Without tones, it is 80 before and 15 after.

**The decisions of the coordinator, 2026-12-25**

1. Number 2: yes, with the rule and the shares of 智慧選字. The shares come from the table `phonetic`. Number 1: no.
2. Number 3 waits until the next model is final. The measurement is below.
3. Number 4: yes. One syllable keeps the order of the table, because the owner decided that nothing changes this order. LIME can give the text before the input on Android and iPhone, and probably on the Mac. LIME did not try the Mac yet. The rules of the call are below.
4. Number 5: LIME keeps its present strength.
5. Number 6: both products keep their order.

**Number 2: the share of a reading.** It is in the code of `jrywu/one-search`.

- The rule is the one of 智慧選字, and both searches use the same function `deduction`. The share is a part of the score of a character. A phrase and a pair get the sum of the deductions of their characters. The deduction for a share below 1/3 counts two times.
- A character, a phrase, or a pair that the user selected has no deduction. So the learning of LIME has the same strength as before.
- Without tones, a character has the sum of all readings with these keys.
- `src/ld/shares.rs` calculates the shares from the order of the table `phonetic`: 1 / place in the list of the reading, divided by the sum for all readings of the character. The order is the one of `_id`. The scores in `basescore` have no effect.
- The session reads the table itself from the database, also if the host gives the rows. So the interface has no new call. The shares stay in memory for the next session of the process.
- **The content of the table decides if it gives shares.** `FACTS` in `src/ld/shares.rs` has 17 pairs, for example 地 before 的 in ㄉㄧˋ. In all texts, the second character of each pair is the more frequent one, but this reading of it is rare. The table must have 9 or more pairs in this order, and at most one of eight pairs can be in the other order. So one edit of the user does not stop the shares. A table in the order of Unicode has 10 wrong pairs. If the order is not right, 連打 works as before.
- The row `version` in `im` has no effect. A user can change it, and an imported table can bring any text.
- An open session sees each change of the table. After a change of the file, it compares the number of the characters and a hash of the characters, the codes, and their order. It calculates the shares again only if the content is new.
- An equal row, for example after an import, counts one time.
- For the rows of the table, the characters, and the known phrases, a share only changes the order. All of them stay in the list. A phrase that lime-core joins from words can leave the list, because the list has at most ten of them. For example, 著急地 can leave. The user can still select 著急 and then 地.
- If the table is damaged, the search works without shares.

The measurement used 1,800 inputs in 注音 for each line: words, parts of two and three words, and complete parts between two marks. The final texts are news and stories of citizens, and no decision used them before. The table is the new one with 97,925 rows. The model is the present one.

| Texts | Keys | Right first result, before and after | Better / worse | Right text in the first five, before and after |
|---|---|---|---|---|
| Final | With tones | 1406 and 1465 | 73 / 14 | 1637 and 1671 |
| Final | Without tones | 1081 and 1150 | 74 / 5 | 1393 and 1439 |
| Development | With tones | 1528 and 1569 | 56 / 15 | 1699 and 1720 |
| Development | Without tones | 1295 and 1345 | 68 / 18 | 1531 and 1575 |

Candidate 4 with the table of LIME 6 and the shares of DIME gives the same direction: 1396 and 1452 with tones, and 1105 and 1163 without tones.

Examples that get better: 請務必於 (before: 請務必與), 之後又來到 (之後有來到), 跌到谷底 (跌倒谷底), 狐蝠相關 (和服相關), 黑手賽車常勝軍 (黑手塞車常勝軍). Without tones: 防疫處 (放射出), 施工團隊 (提供團隊), 企業進駐 (企業金屬), 記起來 (吃起來).

Examples that get worse in the final texts:

| Keys | Wanted text, and the first result now |
|---|---|
| With tones | 身分: 身份. 一遍: 一變. 他找到: 她找到. 觀光客變得: 觀光客變的. 世界變得不一樣: 世界變的不一樣. 文化不只是在: 文化部只是在. 大家相當倚重: 大家相當以中. 同學玩而已: 同學萬而已. 為孩子的…: 位孩子的…. 個單位共同參與: 各單位共同參與 |
| Without tones | 音樂饗宴: 隱約饗宴. 重點是要…: 終點是要…. 就和小朋友去玩: 就喝小朋友去玩. 認識外在世界: 人士外在世界. 不同角度認識地方: 不同角度人士地方 |

The reason is the simple share: the place of 和, 為, 重, or 玩 in one list is late, although the reading is usual. A share from the words of the model was not better on the final texts (1445 with tones and 1142 without, where the simple share had 1448 and 1137).

The two special cases:

- **An updated user of LIME 6 whose file still has the old rows.** The order of the old table says little about a reading. Its pairs have the wrong order, so the lists stay as they were: 0 differences in the comparison of section 8.5. When LIME 7 replaces the table, an open session sees the new rows at the next key.
- **A user with an own 注音 table.** An order with another meaning does not have the pairs, so the lists stay as they were. This rule is necessary: with a table in the order of Unicode, 266 inputs get better and 224 get worse.

The tests with other tables used the final texts, 1,000 inputs for each line, and complete lists:

| Table | Right first result with tones, before and after | Without tones, before and after | Lost results |
|---|---|---|---|
| The last update of LIME 6: the rows of DIME, scores of the model, and the version `lime-core-phonetic-3-...-lime` | 788 and 812 | 634 and 676 | 0 |
| The rows of DIME with an empty `basescore` | 788 and 812 | 634 and 676 | 0 |
| A table in the order of Unicode with the version of the supplier | The lists are equal | The lists are equal | 0 |
| The old table of LIME 6 with the version of the supplier | The lists are equal | The lists are equal | 0 |

The cost: the time for one key is the same (median 2.58 ms, before 2.61 ms). The first session of a process needs 20 ms more on this PC to check and read the table. Each later one, and the first key after a write to the file, needs about 10 ms for the check of the content. The shares need about 1 MB. The memory for an input of 200 keys goes from 48.0 MB to 44.5 MB, because the characters in the lists have no memory of their own now. 智慧選字 is as fast as before (0.64 ms and 0.68 ms).

**A fault that this step found.** A mark with two characters, such as …… or ——, stopped the calculation of 智慧選字 with an internal error. The text then had no choices. The fault is older than step 7. No table of DIME has such a mark, but a table of the user can have one. The new type for a character corrects it, and a test covers it. A mark is one choice, and it starts no phrase. A mark without a text is also possible.

**Number 1: the rows with keys.** With number 2 in place, number 1 gives 1284 and 1284 right first results of 1,600 in the final texts, and 16 inputs are worse where number 2 alone has 9. Without tones, it has no effect.

**Number 3: the start of a sentence.** It is not in the code. The trial used candidate 4, because the present model does not have the rows. After a mark, 6,000 inputs from real texts gave 108 better and 75 worse first results. Better: 為孩子的 (before: 位孩子的), 若是直視會 (弱勢直視會). Worse: 都是便利的 becomes 都市便利的, and 一開始周遭 becomes 亦開始周遭. The gain is small, and the errors are easy to see. So the measurement comes again with the final model. Number 3 also needs the call of number 4, because only the text before the input shows the mark.

**Number 4: the text before the input.** It is in the code of `jrywu/one-search`, with the function `lime_ld_before`.

- The search divides the last eight Chinese characters before the input into words in each way. The last word of each way is then the word before the first word of the input. The scores and the pairs are the same as between two words of the input.
- The typing session keeps the text, under the same lock as the keys. Another text gives a new revision, so a pick never belongs to a list that the user does not see.
- `lime_ld_confirm` and `lime_ld_end_input` remove the text. If LIME forgets a call, the list is the one without a text.

The measurement used 6,000 inputs from real texts for each model, with the original text before them. The inputs are parts of one, two, and three words that do not follow a mark, with and without tones. Some inputs overlap. No result was lost.

| Model | Better | Worse |
|---|---|---|
| The present one | 122 | 21 |
| Candidate 4 | 82 | 13 |

Better, with the present model: 店還在 after 只要我的 (before: 電還在), 哪種洗髮水 after 你用 (那種洗髮水), 深厚淵源 after 與臺北赤蛙保育有 (身後淵源). Without tones: 任公路局 after 父親曾 (人公路局).

Worse, with the present model: 像過去 after 也不能再 becomes 向過去. 是有一次在 after 他印象深刻的 becomes 事有一次在. 受到一位老師 after 直到有一天 becomes 收到一位老師. 了解 after 讓大家更 becomes 瞭解.

With 倉頡, 2,000 inputs gave 1 better and 0 worse first results. The time for one key stays the same: the median is 3.06 ms with a text and 3.03 ms without it. The first key of an input needs 0.8 ms at the median and at most 9.3 ms, because it also reads the words before the input.

One effect on the learning: the learning never gets the text, but the text can bring another result to the first place. A pick of the first result only confirms the order, so it teaches nothing. This is the rule for each list. If the user selects another result, the result that the text brought to the first place keeps its count. Only the first result without the text can lose uses. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md), section 5, has the three cases. `lime_ld_results` calculates the first result without the text after the list, so the list does not come later. The complete call needs 1.09 ms at the median with a text, and 0.65 ms without this calculation.

**Number 8: the spoken tones of 一 and 不.** It is in the code of `jrywu/one-search`, in `src/spoken.rs`.

In front of another character, 一 is ㄧˊ before the fourth tone and ㄧˋ before the other tones. 不 is ㄅㄨˊ before the fourth tone. Many users type these tones. The table has them late in their lists, for example 一 at place 21 of ㄧˋ. So the shares of number 2 put 一生 with ㄧˋ from place 1 to place 20.

- With the correct spoken tone, 一 and 不 have no deduction. The tone of the next character decides. A neutral tone after 一 permits both tones, for example in 一個.
- The rule works inside a phrase, and also at the end of a word in front of the next word. The second part is necessary: in 經過一年的努力 the best way has 一 and 年 as two words. With only the first part, 59 of 633 places stay wrong in 智慧選字.
- 一 has no spoken tone after 第, after a digit, or before a digit, for example in 第一名, 十一月, and 一二月. It has one before 百, 千, 萬, and 億. At the end of a phrase it has none if no word follows, for example in 第一 and 統一.
- 看一看 has the same rule. The table has no 一 with a neutral tone.
- Another reading, for example 其 as ㄐㄧ, keeps its deduction.
- The rule is only in lime-core. 智慧選字 and 連打 use the same code. DIME gives the shares as before and needs no rule.

The shared data has a part of these readings. Of the 4,321 rows `@keys` of the model with 一, 1,906 have a spoken tone. Only 智慧選字 reads these rows. The rule needs no list.

The measurement typed the same texts with the usual reading and with the spoken tones. The other characters have their usual reading.

| Search and texts | Right with the usual reading | Right with the spoken tones, before and after |
|---|---|---|
| 智慧選字: 633 places of 一 and 不 in 602 parts of real sentences | 622 | 571 and 617 |
| 智慧選字: 2,862 phrases of the model with 一 or 不 | 2514 | 2394 and 2559 |
| 連打: 426 parts of real sentences with 一 or 不, first result | 329 | 274 and 331 |
| 連打: the same 2,862 phrases, first result | 2608 | 2503 and 2605 |

The results with the usual reading of 一 do not change. The time for one key stays the same, and an input of 200 keys needs 38.9 MB in place of 38.2 MB.

The price: some words with 意, 議, 易, or 移 have the same sounds as a word with 一, and the word with 一 is more frequent. In 連打, 27 of 614 such words lose the first place, for example 議程 (一成), 移位 (一位), and 儀隊 (一對). 24 of them are at place 2 then. In 325 parts of real sentences, 4 are worse. 智慧選字 loses 7 of the 614 words and 1 of the 325 parts, for example 議場 (一場).

Alone, 一人 and 一棟 with the spoken tone come after 藝人 and 移動, because the model has a higher score for these words. In 連打, 一年 comes after 翌年, and 一夜 after 一頁. In a sentence, the words around them decide: 只有一人, 看到一棟白色的房子.

**Number 7: a consonant alone.** It is in the code of `jrywu/one-search`.

- The table of DIME has 17 rows with a rare character for a consonant alone, for example 㧍 for ㄅ. The search used them as syllables. So `1g` gave 㧍是, 㧍時, and 㧍事, and the phrases of 快拼 came later.
- The search now uses such a row only if this one key, with or without a tone, is the complete input. The rows stay in the table, and the list of the one key is the same as before.
- With 593 inputs of several keys, the lists are equal to the lists with a table that does not have the 17 rows. 334 of them change. 140 inputs of one consonant with tones and Spaces do not change.
- With the initials of 900 phrases of the model from real texts, the wanted phrase is in the first ten results 510 times (before: 451), and first 218 times (before: 186). None of them leaves the first ten.

**The call for the text before the input (number 4), with the conditions of LIME**

- One call sets the text for the input. It is no parameter of each search. LIME calls it again when the cursor moves or the field changes. An empty text clears it.
- The text can be missing, short, or late at any time. A password field, a private field, and an app without text give an empty text. iPhone and Mac cannot always tell that a field is private.
- With an empty text, each list is the same as today. A test keeps the first candidates that the owner confirmed: `56j4` gives 植物, 職務, 直, 植, 職. This is the list without 智慧組詞 (`build` = 0). With it, the joined result 直物 is in the third place, also today.
- Only the search uses the text. The library never stores it in a file and never learns from it, also not in a batch that waits. The text goes away with the session.
- A text that arrives late changes the ways, so the search must join its words again. The pieces and the phrases of the input stay.

### 8.5 The comparison

Each step compares the libraries before and after it, with the real model:

| What | Tool | Passed if |
|---|---|---|
| 智慧選字: text after each unit, and menus, for 注音, 二碼, 行列, and 倉頡. No data, used phrases, added phrases, and corrected characters. Two seeds | `scripts/compare_selection.py` | 0 differences in 7a to 7d |
| 連打 and 快拼: complete lists with and without tones, and `cj`. Two seeds | `scripts/compare_searches.py` | 0 differences in 7a to 7d |
| The lists of one code | `scripts/compare_tables.py` | 0 differences |
| Time for one key: median, 95 %, and slowest. Also for an input of up to 200 keys | `scripts/measure_search.py` | At most 10 % slower at the median |
| Memory for an input of 200 keys | The same script | At most 10 % more |
| All tests, with all features and without features, on each system | `cargo test` and GitHub | All pass |

A difference of section 8.4 also needs a measurement of the quality: `scripts/evaluate_ld_core.py` with texts that were not used for the model, first result and first five results, before and after the switch. A switch with a loss in one kind of input does not go in without a decision of LIME.

### 8.6 Later: texts of two words in the index of 快拼 (number 9)

LIME decided on 2026-12-25 that this step is not in the first LIME 7.

**The reason for it.** The model has some usual texts only as two words, for example 有很多, 真的嗎, 過程中, 是什麼, and 孩子們. The index has only the phrases of the model, so these texts never come with their initials.

**The rule**

- The script of the index adds each text with 2 to 4 characters that the model has only as two words. Its score is the score of the first word plus the score of the pair.
- The limit is -5. A text with a lower score does not go in.
- The score of such a text gets a deduction of 1, so the phrases of the model stay before it in most cases.

**What the limit lets in.** [quick_index_two_words.txt](../txt/quick_index_two_words.txt) has all 5,018 texts of the model `36a4ebf5`. The list also shows the problem: many of the texts with the highest scores are parts of sentences, for example 是一, 了一, 的人, and 上的. Another model needs a new list.

**The measurement.** It used the initials of real texts with numbers 7 and 8 in place, 900 inputs for each line, and complete lists.

| Wanted text | Limit | In the first ten | First | More data |
|---|---|---:|---:|---:|
| Phrases of the model | Without this step | 517 | 248 | |
| | -5 | 516 | 245 | 0.09 MB |
| | -6 | 515 | 244 | 0.78 MB |
| Two words that are no phrase of the model | Without this step | 2 | 0 | |
| | -5 | 57 | 28 | 0.09 MB |
| | -6 | 125 | 59 | 0.78 MB |

- The time for one key does not change.
- Some phrases of the model lose a place: 日本國 and 受害者 go from 1 to 2, 多年來 from 1 to 3, and 農耕機 from 1 to 4.

**Before the work starts**

1. Measure the final model again, and make a new list.
2. LIME reads the list and decides about the parts of sentences. A rule for them is necessary, for example no text that starts or ends with 的 or 了. No measurement of such a rule exists.
3. The learning needs a rule for a pick of such a text. The pick must count as a joined phrase, because the model does not have the text as one word. See [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md).

### 8.7 The last part of step 7: one search in place of two

**The goal.** One search owns the positions, the ways, and the join. 智慧選字 and 連打 are then only an input, some rules, and a view of it. `Graph` and the `Search` of `continuous.rs` have no search code of their own after the last step.

| Part | One code for both | What each side gives |
|---|---|---|
| Input | The pieces between two positions | 智慧選字: one piece for each unit. 連打: a piece for each possible code of the keys |
| Words | The loop `search::extend` and `Partial`, as today | The scores and the uses of the user (`Rules`). Decision 4 of section 8.4 keeps the strength of LIME |
| Join | One table for the words after a way, and one function for the score of a word after it | 智慧選字 also has the rows with keys, and the start and the end of a sentence |
| Keep | One rule for the ways that stay at a position | 智慧選字: the best way to each word. 連打: the 30 best different texts |
| Text before the input | Fixed positions in front of the input | 智慧選字 permits a phrase over the border, 連打 does not |
| View | One walk back through the best way | The text and the menu, or the list of LIME |

**The steps.** Each one is a commit of its own, and each one gives 0 differences.

| Step | Work | What goes away |
|---|---|---|
| 7f | One type for the words after a way: the score of each pair, if the user taught it, and the rest. One function `join`. 智慧選字 makes one table for all ways of a position, and 連打 makes one table for each way | `Layer::prepare` and `Transitions`, and three places that calculate the score of a pair |
| 7g | One type for a position, and one rule for the ways that stay | `Layer`, `Position`, and the two parts that sort and select ways |
| 7h | The text before the input is a row of fixed positions in both searches | `origins` in `continuous.rs` |
| 7i | One search that owns the positions: a new position, the work for the earlier keys that stays, a new start after a change of the data, and the state after an error | The loops of `Graph::build` and `Search::update` |
| 7j | The files get their final form: `search.rs` has the search, `selection.rs` has the rules and the views of 智慧選字, and `continuous.rs` has the ones of 連打 | The rest of the double code |

**The state.** Step 7f is ready: `Next` in `src/search.rs`. It has two forms of storage, because the measurements are different. The pairs of one way come from the database nearly in their order, so 連打 uses a sorted list. A hash table made the first key after a text 20 % slower. 智慧選字 puts the pairs of all ways together, so it uses a hash table. A sorted list made it 19 % slower there.

Step 7g is ready: `Position` in `src/search.rs` has the ways, the unfinished phrases, and the pieces. Each search adds its own values in `more`. There is no common code to select the ways. 智慧選字 keeps the best way to each word and has nothing to sort, because its units already limit the words. Only 連打 sorts the ways and keeps the 30 best texts.

Step 7h is ready: the last words of the text before the input are ways at the first position of 連打, so the first word of the input joins like each other word. The type and the function for their scores went away. A word that ends in 一 or 不 can still take its second score from each of these ways, because all of them have the same text. So no list changes.

Step 7i is ready: `Positions` in `src/search.rs` owns the positions of both searches. It has the new start, the part that stays, and the way back. The first position is before the text, also in 智慧選字. So a sentence that starts there is a mark at this position. Two loops stay, one in `Graph::build` and one in `Search::update`. Each has a few lines, because a unit and a key need different work: 智慧選字 skips a unit without a choice, and 連打 compares the keys with the last ones. The two sides also keep their own answer to an error. After one, 連打 removes everything. 智慧選字 keeps the complete positions, and the host stops the use of the model.

Step 7j is ready: `src/ways.rs` has the name `src/search.rs` now. `src/selection.rs` has the input, the rules, and the views of 智慧選字, and `src/continuous.rs` has the ones of 連打. `Graph` and `Search` keep their names, because the interface of DIME and the session of LIME use them. The type `Dictionary` stays in `src/selection.rs`, because other branches use it there.

**The choice of the order in the list ↓.** DIME 2.0 has a list that never moves an entry through learning: the value 4 of `phonetic` in `LimeStore::Buffer`, commit 2c39601 on `jrywu/fixed-menu-order`. The common line needs the same choice before DIME moves to it. The value 2 is not free, because this line uses it for the start of a sentence.

**The order of the sums.** The two searches add the same numbers in another order today. A trial gave 連打 the order of 智慧選字: 注音 and 快拼 had 0 different lists. In 倉頡 with random keys, 20 of about 3,700 lists changed the place of two texts, because their scores differ only in the last digit. The function `join` can keep both orders: it gets the score of the way as a value of its own, and 智慧選字 gives 0 there. So this difference is not necessary. This is an open point: one order for both would be simpler, and we can decide it later with examples.

**A place that needs attention.** In step 7h, a word that ends in 一 or 不 takes its second score from the best way before it. Today it takes the best one of all ways. If a list changes, we show the examples before the step goes on.

**The checks of each step**

- `scripts/compare_selection.py`: 注音, `cj`, 二碼, and 行列, with each kind of data of a user, with new seeds.
- `scripts/compare_searches.py`: complete lists with and without tones, `cj`, and 快拼. The script also has lists after a text in the application and texts with the spoken tones of 一 and 不. With `lime.db` of DIME as the file for `phonetic`, the shares of the readings count.
- `scripts/measure_search.py`: the median time for one key and the memory stay within 10 %.
- The tests of the searches after each step. The complete suites and GitHub come after 7f, 7h, and 7j.

The interface, the data, and the files do not change. DIME and LIME change nothing.

## 9. Risks

| Risk | What we do |
|---|---|
| Several branches change `selection.rs` and `ld.rs` now | Steps 2 and 3 put new code into new files. The old files get only small changes. |
| A small change of the order that nobody sees in a test | The comparison before and after each step uses the real model and complete lists |
| The time for one key on an old phone | Step 7 starts with a measurement, also for a long input |
| One database gives a write and a read at the same time | The reader keeps the present rules: one read transaction for each search, a stop, and a short wait |

## 10. Tests

| File | Content |
|---|---|
| `src/ngram/tests.rs` | The marks, the versions of a mark, and the equal results of all readers |
| `src/rank.rs` | Unknown words and the rest after a word |
| `.github/workflows/test.yml` | All tests on Windows, macOS, and Linux, in an Android emulator, and in the iOS simulator |
