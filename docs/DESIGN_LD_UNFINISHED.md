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
- **Predictions.** The words with a character that is not complete are entries at a place after the last key. The next key removes them, and Backspace calculates them again from the entries that stay.

A prediction has the score of the word in the model and the deductions for the readings of the complete characters, as each other word. The pair 去, 哪 of the model and the pairs of the user count in the same way.

## 4. The place in the list

**The order of all results that existed before does not change among themselves**, on phones and on desktops. New results come between them:

| Place | Content |
|---|---|
| As before | Rows of the table, known phrases, first characters, at most ten phrases from parts, and in 注音 five known phrases whose last syllable is started |
| Directly after these unfinished phrases (注音), or at the same place of the list that follows the rows of the table (other tables) | The five best predictions |
| The end of the list | All other predictions and all other texts from parts, the best score first |

- In a table without tones, the rows of the full keys and the rows of longer and shorter codes come before the predictions. No row of a table moves because of a prediction there.
- In 注音, the first five characters stay before the predictions. The other characters follow them, in their order.
- If all keys are one complete syllable, the predictions come after all characters.
- With 快拼, all predictions are at the end, so its list does not change.
- With `build` 0, only known words are predictions.

## 5. The data of a result

- `keys` is the number of typed keys that a pick takes. The other keys stay.
- `cuts` has one number for each character with a typed key. A character that is not started has none, so `cuts` can be shorter than the text.
- The flag `LIME_LD_UNFINISHED` is set.
- `code` has the typed keys of the complete characters and then one full code of the started character. So the part of `code` after the first `keys` keys is what the user can still type for this character. If a character has several codes that fit, it is the shortest one.
- `source` is `LIME_LD_BUILT` for a text that no source knows. A pick teaches it as each other new phrase.

## 6. Learning

- A pick gives one use to the text in `ngram.userscore`. The next search of each input method sees it.
- An unfinished result that is not the first result of the list never loses uses because the user picked another one. The user did not reject it, because its keys were not complete.
