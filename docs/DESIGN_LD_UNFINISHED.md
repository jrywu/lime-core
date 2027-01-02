# 連打: prediction with an unfinished last code

This document describes how 連打 uses a last code that the user has only started. Example: with 大易, `f;o` offers 去哪, because 哪 has the codes `obp` and `obfp`. If the model or the user knows 去哪裡, it is offered too, before the user starts 裡. It is the plan 167 (`LD_FINAL_PREFIX`) of LIME, corrected against the code. [DESIGN_LD_QP.md](DESIGN_LD_QP.md) has all other rules of 連打.

## 1. Rules

1. **One engine and one database.** All input methods use the same search, the same rows of `ngram`, and the same learning. Only the question "which characters fit these keys" depends on the active table. Nothing here stores keys or joined codes, and there is no new table, column, or file.
2. **Each valid way to divide the keys stays.** All parts before the last one are complete codes. The last part can be a complete code, the start of a longer code, or both.
3. **The table filters first.** The active table gives all characters whose code starts with the last keys. Only these characters get a score. The limit K cuts the list after that.
4. **A known word can be longer than the keys.** At least its first character is complete. The next character can have the start of its code, and the user does not have to start the others.
5. **A pick takes exactly the typed keys of the result.** 去 takes `f;` and leaves `o`. 去哪 and 去哪裡 take `f;o`.
6. **Learning stores text only**, see [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md). A removed phrase does not come back as a prediction.

## 2. The keys do not show the borders

`f;o` in the three public 大易 tables of LIME 6:

| Division | `dayi` | `dayiuni` and `dayiunip` |
|---|---|---|
| `f;o` | No code | 坮, and 唟 with the longer code `f;oc` |
| `f` + `;o` | 土, 士, 丰 and 10 characters | 土, 士, 丰, 耂, 丯 and 16 characters |
| `f;` + `o` | 去 and 471 characters | 去 and 732 characters |
| `f` + `;` + `o` | The same first part, 虫, and the same last part | 虫, 厶 in the middle |

The numbers contain the complete codes, and each character counts one time. 哪 has two codes. For `obf` only `obfp` fits, so a search that keeps only the shortest code would lose 哪.

With 注音, `s` is the start of ㄋㄚˇ (`s83`), so `fm4s` offers 去哪. A syllable without a tone counts as complete, as before: `vu0` is 先 or 西安. A consonant alone is never a complete syllable.

## 3. The exact search

The old search kept the 30 best texts for each position and one way for each text. A cut text can become the best one after the next key, and a text can need another last word than its best way has. So both limits could remove correct results. No proof is possible, so the new search does not have them.

- **State.** A position keeps one entry for each word that ends there: the word, its first key, and its number of keys. The score of the next word depends only on this entry. 一 and 不 with a possible spoken tone have a second entry, which only a fitting next word can use.
- **Best way.** Each entry has the best score of all ways to it. This is a normal shortest-way calculation over all entries, and also over all characters of a piece. The old limit of 40 characters is gone too.
- **More results.** `src/ways.rs` gives the texts one by one, the best first. An entry finds its next way only when somebody asks for it. So the list for K results needs little work, and a larger K goes on at the same place.
- **Order.** The larger score is first, then the larger score of the first character, then the smaller characters from the front, and for equal characters the one with fewer keys. This order stays the same when both ways get the same next word, so the search needs no other results to be exact. All scores are rounded to 2^-30, so a sum does not depend on the order of its parts.
- **Begun characters.** One key can start more than 1,000 characters, and each of them could follow each word. First, only these ones become entries: all characters that make a known pair with the word before, the best 64 by their own score, and the best 64 that fit after a spoken 一 or 不. All others have the same deduction, so each of them is worse than these 64 after the same word. If the list goes on below the 64th text, `fill` takes four times as many and the calculation goes on. So 64 changes only the work, not the result. The tests use 1 to 3 in its place and get the same lists.
- **Predictions.** The words with a character that is not complete are entries at a place after the last key. The next key removes them, and Backspace calculates them again from the entries that stay.

A prediction has the score of the word in the model and the deductions for the readings of the complete characters, as each other word. The pair 去, 哪 of the model and the pairs of the user count in the same way.

## 4. The place in the list

**The rows of the table, the known phrases and the characters keep their order**, on phones and on desktops. New results come between them. Among the texts from parts, a few change their order, because the old search had lost better ways or better texts. With 600 to 740 inputs for each of four real tables, no first result changed, and the order of texts from parts changed for 7 inputs of 大易, 7 of 注音, 8 of 倉頡 and 26 of 行列.

**Issue 13: a text from parts needs a supplied or learned pair at each step.** Other texts from parts are not in the list. The counts in this section are from before this rule.

**Issue 13 changed the order of the known phrases.** The table below shows where the search puts the results. After that, lime-core moves the known phrases that take all typed keys before the texts from parts, see [#013_ISSUE.md](%23013_ISSUE.md). Among the known phrases, the score decides between complete and started last codes, see [#017_ISSUE.md](%23017_ISSUE.md). A text from parts with all steps known and a higher score also passes a started phrase at the first place, see [#023_ISSUE.md](%23023_ISSUE.md).

| Place | Content |
|---|---|
| As before | Rows of the table, known phrases, first characters, at most ten phrases from parts, and in 注音 five known phrases whose last syllable is started |
| Directly after these unfinished phrases (注音), or at the same place of the list that follows the rows of the table (other tables) | The five best predictions |
| The end of the list | All other predictions and all other texts from parts, the best score first |

- In a table without tones, the rows of the full keys come first, then a known phrase, then the first 210 rows of longer and shorter codes. The results of 連打 with the five best predictions follow, and then the other rows. No row of a table moves because of a prediction: these results had the same place before.
- A text from parts has an early place only if it is one of the 30 best texts. The old search had the same rule, because it lost all others. They are at the end of the list now. Without this rule, 及𡅅 comes before 節 for `ru,6a`.
- In 注音, the first five characters stay before the predictions. The other characters follow them, in their order.
- If all keys are one complete syllable, the predictions come after all characters.
- The numbers 5, 10, 30 and 210 only decide the place. No result is lost because of them.
- With 快拼, the 連打 results have the order of 連打. Then the phrases of 快拼 take their places (DESIGN_LD_QP.md, section 6.2).
- With `build` 0, only known words are predictions.
- A prediction whose characters are all started counts as a phrase for all keys. It comes before the texts from parts. It does not stay in the five early places only.
- A word with more characters than the started ones stays at its place. Its place is at the end of the list after the five best predictions.

## 5. The data of a result

- `keys` is the number of typed keys that a pick takes. The other keys stay.
- `cuts` has one number for each character with a typed key. A character that is not started has none, so `cuts` can be shorter than the text.
- The flag `LIME_LD_UNFINISHED` is set.
- `code` has the typed keys of the complete characters and then one full code of the started character. So the part of `code` after the first `keys` keys is what the user can still type for this character. If a character has several codes that fit, it is the shortest one.
- `source` is `LIME_LD_BUILT` for a text that no source knows. A pick teaches it as each other new phrase.

## 6. Learning

- A pick gives one use to the text in `ngram.userscore`. The next search of each input method sees it.
- An unfinished result that is not the first result of the list never loses uses because the user picked another one. The user did not reject it, because its keys were not complete.
- An app calls `lime_learn_place` only for a result with a row in the table. The `code` of a prediction is no code of a row, so an app must not use it there. `lime_learn_word` is safe: it counts only rows that exist.

## 7. When there is no prediction

- The first character is not complete, for example `o` in 大易. The rows of the table with longer codes show the single characters there.
- After a typed tone, no new character is started. Only known words with more characters are predictions.
- A word of the model has eight characters at most (`LONGEST_PHRASE`), so a longer text is only a text from parts.
- Only the first 200 keys count (`LONGEST_INPUT`), as before. Longer inputs have no prediction.
- The same text is in the list already, with fewer keys. For `rx;gf` in 行列, 去哪 with the complete code `;g` stays, and there is no second 去哪 for all keys.
- With `build` 0, or with a model that is not complete, no text from parts is a prediction.
- A list without a limit has 1,000 texts from parts at most at its end (`FROM_PARTS`). With `lime_ld_limit`, each larger limit gives more of them.
- An app with an own callback gets predictions with a started character in a table without tones only with `near_codes` 2, because only then lime-core may ask for these characters. A session of `lime_ld_open_table` needs nothing.
- The keyboards 許氏 and 倚天26 predict too. A row of the table with a phrase counts there for 16 keys and 64 codes at most, as before. The search still makes the phrase from its characters.

## 8. Where the desktops show it

DIME and LIME for macOS use a fixed order. A prediction is never before a row of the full keys. A known phrase for all typed keys can come before the near rows with a shorter code (issue 13). In a table without tones, a prediction is still often on a later page: 去哪 is number 7 for `f;o` in 大易, 23 for `rx;` in 行列 and 29 for `gir` in 倉頡. In 注音, it is number 2 for `fm4s`.

## 9. Speed and memory

`src/continuous.rs` keeps the begun characters of the last inputs, 40,000 at most (`KEPT`). More of them only means that the search reads them again. Characters and pairs are read together, many in one request.

Measured on 2026-12-28 on an Apple silicon Mac with macOS 27.0.1: the code of db1ec03 against 393f5ce, both as optimized builds, with the real model and tables, limit 50, three rounds. Each cell has the median / 95th percentile / highest time in ms for one key.

| Table | Build | Phrases | Long inputs | Short wide prefixes | Highest memory (MB) | At the start | After 400 phrases | After the long inputs |
|---|---|---|---|---|---|---|---|---|
| 大易 | 393f5ce | 0.45 / 1.09 / 2.29 | 0.54 / 0.99 / 2.71 | 0.34 / 1.20 / 1.38 | 23.7 | 20.0 | 19.8 | 21.4 |
| 大易 | New | 1.17 / 2.12 / 2.92 | 1.76 / 2.96 / 4.68 | 1.37 / 1.98 / 2.22 | 24.5 | 20.0 | 20.5 | 22.1 |
| 注音 | 393f5ce | 1.79 / 7.61 / 12.34 | 1.44 / 6.20 / 35.17 | 1.36 / 10.92 / 11.77 | 35.9 | 29.2 | 34.7 | 34.8 |
| 注音 | New | 2.85 / 11.92 / 19.60 | 2.95 / 10.82 / 17.15 | 2.13 / 18.07 / 19.07 | 48.0 | 36.2 | 39.8 | 41.9 |
| 倉頡 | 393f5ce | 0.50 / 2.45 / 7.67 | 0.56 / 0.99 / 8.99 | 0.61 / 4.70 / 5.17 | 27.0 | 21.4 | 21.3 | 22.6 |
| 倉頡 | New | 2.60 / 6.64 / 13.31 | 2.13 / 5.45 / 10.78 | 3.24 / 5.17 / 5.35 | 34.1 | 26.7 | 29.0 | 30.3 |
| 行列 | 393f5ce | 0.52 / 1.40 / 2.28 | 0.56 / 1.16 / 3.91 | 0.50 / 1.32 / 1.67 | 25.9 | 21.3 | 20.1 | 22.0 |
| 行列 | New | 1.35 / 2.77 / 4.41 | 1.91 / 3.95 / 6.19 | 1.71 / 3.74 / 4.03 | 28.3 | 22.2 | 23.6 | 24.4 |

The Mac was not fully quiet: remote desktop and the window server ran, with a load of 3.4 at the start and 2.8 at the end. An earlier run with a load of 14 to 4 gave nearly the same medians. The highest times are the least reliable numbers.

- A key takes about 1.6 to 5.3 times as long (medians) as before. The reason is the exact search over all started characters. The slowest usual case is 注音, with 11.9 ms at the 95th percentile for phrases and 18.1 ms for short wide prefixes. Phones are slower than this Mac and are not measured yet.
- The highest memory is 1 to 12 MB more. It grows by 0.5 to 3.6 MB over 400 phrases (before: -1.2 to 5.5 MB).

To repeat it, use `scripts/measure_ld_unfinished.py`. The top of the script has the command. Build both versions with `CARGO_PROFILE_RELEASE_STRIP=none`, because macOS 27 does not load the stripped library of either version. The time of each single key is in `measurements/ld_unfinished_393f5ce_db1ec03.json.gz`.

## 10. Rows only

`lime_ld_rows_only` with 1 is for a user who switched phrase building (智慧組詞) off.
The session then does no 連打 search, and `src/ld/rows_only.rs` makes the list from table lookups only.
The list takes nothing from the model, the learning, or 快拼.
The option applies at run time to the list. It does not check or remove any word.

The order of the list:

1. The rows of the typed code, in the order of the table.
2. With `near_codes`: the rows of longer codes, and in a table without tones also of shorter codes, in the order of the host. Only the first 210 are here.
3. The rows whose code is a start of the keys, the longest start first. The other keys stay typed. `near_codes` has no effect on these rows.
4. The other rows of step 2.
5. In 注音, the rows of the keys without tones, as in LIME 6. `56j4` gives the rows of `5j` here.

Step 5 applies if a tone comes after the first key, and either it is not the last key or there are more than 4 keys.
The code without tones and Space is compared with the column `code`.
The order is: the rows of this code, then with `near_codes` the rows whose code begins with it, and then the rows of its starts of at most 5 keys, the longest first.
A pick of these rows takes all keys.
With 許氏 and 倚天26, the rule applies to each code that the meanings of the keys give and that the table has, up to 256 codes.
A start of such a code counts if the table has the start, also if the table has no code for all of the keys.

If only the last key is a tone and there are at most 4 keys, the rows of the keys before the tone come after step 2.
`5j4` gives the rows of `5j` there, and a pick of them takes all keys.

With `near_codes`, except with 許氏 and 倚天26, and with two or more syllables, the finished list changes its order as LIME 6 does.
With a tone, the phrases that have every typed tone come first: up to 3 of them, then up to 5 characters of the first syllable,
then the other phrases and characters, then the other rows. A neutral tone after the first syllable fits each tone.
This needs a session of `lime_ld_open_table`, because only lime-core can search the start of `code3r`.
Without such phrases, up to 5 characters of the first syllable come after the third row if they are lower.
With `sort` 0, the characters stay in the order of the table.
With `sort` 1, the characters that start the first phrases go first, as `likelyFirst` of LIME 6 does.
With a tone, these are the leading phrases, up to 3. Without a tone, these are the phrases in the first 3 rows.

With `sort` 1, the rows of a code without a tone also have the characters that the user uses first.

Each text is in the list one time.
A phrase that the user removed (`customorder` -2) is in no step. It does not count for the 210 rows or for `lime_ld_limit`.
As in the 連打 list, a single character stays.

For step 2 in 注音, keys with a tone after the first key are compared with the start of `code`, without Space.
Other keys are compared with the start of `code3r`. LIME 6 has the same rule.
For 許氏 and 倚天26, each meaning of each key counts.
In 注音, a row is a row of the typed code under these conditions:

- The keys have no tone, and `code3r` of the row is the keys.
- The keys end with one tone, and the search reads the character with exactly this tone.
- `code` of the row is the typed keys without Space. This rule gives a phrase that has tones in its code, and a symbol whose code is a tone only.

The tone that a later tone replaces does not count, as in the search.
With `sort` 0, a pick moves no row. With `sort` 1, the picks that the host saves move a row, as in each lookup of the table.
The session writes nothing.
