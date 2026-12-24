# 繁簡 conversion

This document describes how lime-core converts a text between 繁體 and 簡體. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library. [DESIGN_FILTERS.md](DESIGN_FILTERS.md) has the place of the conversion between the pick and the output.

## 1. Purpose and state

The user types with 繁體 candidates and sends 簡體 to the application, or the other way. DIME, LIME for Android, and LIME for the iPhone each had their own table, and the results were different. lime-core has one table for all.

| Part | State |
|---|---|
| The table and `lime_han_convert`, `lime_han_convert_utf16` | Finished on the branch `jrywu/lime-text`, not in a tag. Under review. It comes after v0.5.0. |
| Scores for an import (`lime_scores_*`) | The same |
| The file with scores for LIME 6 | The same. A script makes it. The library is not necessary. |
| Use in DIME and in LIME 7 | Not built. No host calls these functions yet. |
| Conversion of words | Designed only as a later step. No table and no code. |
| 簡 to 繁 on the iPhone | Open decision of the owner. For now, LIME for the iPhone keeps the conversion of Apple in this direction. |

## 2. The rule of the original text

**The search, the learning, and the context always use the original text. Only the output is converted.**

```mermaid
flowchart LR
    pick["picked text<br/>頭髮"] --> learn["learning, context,<br/>related words, emoji search"]
    pick --> han["lime_han_convert"]
    han --> wide["full-width characters<br/>(host)"]
    wide --> app["application<br/>头发"]
```

Reasons:

- The language model and the tables have 繁體 words. A converted text would teach words that no table has.
- 簡體 has fewer characters. 頭髮 and 發現 both have 发, so the original text cannot be found again.
- The user can switch the setting at any time, and all learned words still work.

The candidate list shows the original text, as LIME does today. Showing the converted text there is an [open decision](DESIGN_FILTERS.md#8-open-decisions).

## 3. The table

### 3.1 Source

The table comes from [OpenCC](https://github.com/BYVoid/OpenCC) 1.4.2 (Apache License 2.0) and from 41 corrections. No row comes from an old table of LIME or DIME.

```mermaid
flowchart LR
    ts["TSCharacters.txt"] --> script["scripts/build_han_table.py"]
    st["STCharacters.txt"] --> script
    tw["TWVariants.txt"] --> script
    corr["src/han/corrections.txt"] --> script
    script --> table["src/han/table.rs"]
    table --> lib["lime-core library"]
    table --> h6["scripts/build_hanconvert_text.py"]
    model["language model<br/>(not in the repository)"] --> h6
    h6 --> lime6["hanconvert.txt<br/>for LIME 6"]
```

The rules of [the script](../scripts/build_han_table.py):

1. 繁 to 簡 is the first choice of `TSCharacters.txt`.
2. 簡 to 繁 is the first choice of `STCharacters.txt`, and then the form of Taiwan in `TWVariants.txt`.
3. A row that turns a character up to U+FFFF into one above U+FFFF stays out. Many systems have no font for the result, and the user would see an empty box.
4. [corrections.txt](../src/han/corrections.txt) replaces, adds, or removes a row.

The script checks the SHA-256 of each source file. The same input always gives the same bytes. The [README](../README.md#繁簡-conversion) has the number of the pairs, the size, and the commands.

### 3.2 Corrections

Each group in the file has its reason. There are three kinds:

| Kind | Examples | Reason |
|---|---|---|
| 繁 to 簡, a pair that OpenCC does not have in this direction | 著 to 着, 簷 to 檐, 砲 to 炮, 搾 to 榨 | Without the row, the character stays 繁. LIME converts it today. |
| 簡 to 繁, another first choice | 干 to 乾, 钟 to 鐘, 湿 to 濕 | The words in the tables of LIME have this choice |
| 簡 to 繁, no change | 台, 岩, 污 | The character is also normal 繁體. A text that is already 繁體 must not change. |

To change a row: edit `corrections.txt` with a reason, run the script, change the numbers in the tests, and run the tests. Never edit `table.rs`. A script refuses a correction that has no effect.

## 4. C interface

[lime_text.h](../include/lime_text.h) has the exact rules. Each build of the library has the functions.

| Function | Text | For |
|---|---|---|
| `lime_han_convert` | UTF-8 | LIME |
| `lime_han_convert_utf16` | UTF-16 | DIME |

The directions are `LIME_HAN_OFF` 0, `LIME_HAN_TO_SIMPLIFIED` 1, and `LIME_HAN_TO_TRADITIONAL` 2. LIME has the same numbers in its setting.

```c
#include "lime_text.h"
#include <stdlib.h>
#include <string.h>

/* The text for the application. The caller frees it. NULL: use the original text. */
char *for_output(int32_t direction, LimeUtf8 text, size_t *size)
{
    size_t needed = 0;
    lime_han_convert(direction, text, NULL, 0, &needed);   /* only the size */
    if (needed == 0) return NULL;                          /* an empty or a wrong text */

    char *buffer = malloc(needed);
    if (!buffer) return NULL;
    if (lime_han_convert(direction, text, buffer, needed, size).code != LIME_OK) {
        free(buffer);
        return NULL;
    }
    return buffer;
}
```

- The first call returns `LIME_ARGUMENT`, because the buffer is too small, and `needed` has the size. This is the normal way to ask for the size.
- `LIME_ARGUMENT` with `needed` 0 is a real error: a wrong direction, or a text that is not correct UTF-8.
- An error never writes a part of the text.
- The functions have no state, no file, and no lock. The thread of the user interface can call them.

## 5. Rules for the host

1. Convert after the pick, directly before the output.
2. Convert the picked text, the automatic text of 智慧選字, and the text of the voice input. Do not convert picked English words.
3. After an error, send the original text. The user must never lose a text because of the conversion.
4. Do not calculate typed keys or cursor places from the converted text. A later version can give another length.
5. The order is 繁簡, then full-width characters.
6. Give the converted text to nothing else. Give the original text to `lime_emoji_search` too.

**DIME** has one function for its conversion, `GetSCFromTC`. `lime_han_convert_utf16` can replace the table behind it, so the callers stay the same.

**The iPhone:** 繁 to 簡 uses lime-core. 簡 to 繁 keeps the conversion of Apple, because it knows words. With the shared table, 公里 would become 公裡, and 批准 would become 批準. The price is a different result on the iPhone in this direction.

## 6. Scores for an import

LIME gives a score to each row of an imported table that has none. The old numbers were in the same file as the old 繁簡 table. lime-core calculates new ones from the language model, so no file with scores is necessary.

| Function ([lime_files.h](../include/lime_files.h), feature `backup`) | Effect |
|---|---|
| `lime_scores_open` | Reads all words of the model one time. It then closes the model. |
| `lime_scores_get` | The score of one character. 0: unknown. |
| `lime_scores_close` | Frees the scores |

The rules, in [src/han/scores.rs](../src/han/scores.rs) and in [scripts/build_hanconvert_text.py](../scripts/build_hanconvert_text.py):

- **R1:** The amount of a character is the sum of the probabilities of all words that contain it.
- **R2:** The score is this amount on a fixed scale. The scale is set by 的, the most common character.
- **R3:** A character that the model does not have gets a small score from its 繁 or 簡 partner. It is always below each character of the model.

```c
#include "lime_files.h"

/* In a worker, one time for each import. */
int32_t score_of(LimeUtf8 model_path, LimeUtf8 character)
{
    LimeScores *scores;
    int32_t score = 0;
    if (lime_scores_open(model_path, &scores).code != LIME_OK) return 0;
    lime_scores_get(scores, character, &score);  /* call it for each row of the import */
    lime_scores_close(scores);
    return score;
}
```

- A text with several characters gives `LIME_ARGUMENT`. LIME gives a phrase the score 1 itself.
- Without a usable model, LIME imports the table with the score 0.
- **LIME 6** has no lime-core. The script writes the same pairs and scores into one text file, and LIME 6 builds its database from it. Change the rules in both places together.

These functions are in `lime_files.h` and not in `lime_text.h`, because `lime_text.h` promises that no function needs a file.

## 7. Reasons

| Choice | Reason | Rejected |
|---|---|---|
| OpenCC | Its source and its license are clear, and other people maintain it | The old tables of LIME and DIME. They gave some wrong first choices. For example, 发 became 髮 and 个 became 箇 in LIME for Android ([all changes](../txt/han_changes_android.txt)). |
| One character to one character | Small, fast, no surprise. No change in the vocabulary. | The word lists of OpenCC: some change the words themselves, for example 软件 to 軟體. That is another decision about the product. |
| The table inside the library | No file, no start, no error at run time | A database, as in LIME today |
| 41 corrections | Without them, results that are correct today would become worse | OpenCC without a change |
| Two calls for the size | The host owns the memory. No free function is necessary. | A text that the library allocates |

## 8. Limits

- **The conversion knows no words.** 簡 to 繁 has one result for each character, also if several are correct. 公里 becomes 公裡, and 天后 becomes 天後. In 繁 to 簡, 著名 becomes 着名.
- A character without a row does not change. A few rare 繁體 characters stay 繁體 because of rule 3 in 3.1.
- 繁 to 簡 and back does not always give the same text.
- The result has the forms of Taiwan, and not those of Hong Kong.
- No phone was measured.

## 9. Tests

| File | Content |
|---|---|
| [src/han/tests.rs](../src/han/tests.rs) | The number of rows, each character of Unicode, words, errors, small buffers, threads |
| [tests/test_han_table.py](../tests/test_han_table.py) | A second converter with the source files, written separately, has the same result for all characters |
| [txt/han_changes_android.txt](../txt/han_changes_android.txt) | Each character that changes for users of LIME for Android. A test compares it with the table. |
| [tests/test_hanconvert_text.py](../tests/test_hanconvert_text.py) | The file for LIME 6 |
| `src/han/scores/tests.rs` | The scores of the artificial model are equal to the ones of the Python script |

[LIME_CORE_EMOJI_FILTERS.md](LIME_CORE_EMOJI_FILTERS.md#7-steps-and-tests) has the tests that the hosts must do before they use the functions.
