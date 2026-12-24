# 繁簡 conversion

This document describes how lime-core converts a text between 繁體 and 簡體. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library. [DESIGN_FILTERS.md](DESIGN_FILTERS.md) has the place of the conversion between the pick and the output.

## 1. Purpose and state

The user types with 繁體 candidates and sends 簡體 to the application, or the other way. DIME, LIME for Android, and LIME for the iPhone each had their own table, and the results were different. lime-core has one table for all.

| Part | State |
|---|---|
| The table and `lime_han_convert`, `lime_han_convert_utf16` | Released in `v0.6.0` |
| Scores for an import (`lime_scores_*`) | The same |
| The file with scores for LIME 6 | The same. A script makes it. The library is not necessary. |
| Use in DIME and in LIME 7 | Not built. No host calls these functions yet. |
| Conversion of words: `lime_han_convert_words`, `lime_han_convert_words_utf16` | Released in `v0.7.0`. LIME will use it on both phones, also for 簡 to 繁 on the iPhone. DIME gets it in the version after 2.0. |

## 2. The rule of the original text

**The search, the learning, and the context always use the original text. Only the output is converted.**

```mermaid
flowchart LR
    pick["picked text<br/>頭髮"] --> learn["learning, context,<br/>related words, emoji search"]
    pick --> han["lime_han_convert_words"]
    han --> wide["full-width characters<br/>(host)"]
    wide --> app["application<br/>头发"]
```

Reasons:

- The language model and the tables have 繁體 words. A converted text would teach words that no table has.
- 簡體 has fewer characters. 頭髮 and 發現 both have 发, so the original text cannot be found again.
- The user can switch the setting at any time, and all learned words still work.

The candidate list shows the original text, as LIME does today. Showing the converted text there is an [open decision](DESIGN_FILTERS.md#8-open-decisions).

## 3. The table and the words

### 3.1 Source of the table

The table comes from [OpenCC](https://github.com/BYVoid/OpenCC) 1.4.2 (Apache License 2.0) and from 87 corrections. No row comes from an old table of LIME or DIME.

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

### 3.3 Words

One character cannot know its word. 发 is 發 in 发展 and 髮 in 头发. The conversion with words has a list for each direction:

1. At each place, from the left to the right, the longest word of the list wins.
2. A place without a word takes the single character.
3. The result of a word has as many characters as the word.
4. The result of a word is also in the list, and it does not change. So a text that already has the wanted form stays: 公里 stays 公里, and 计划 stays 计划.
5. 簡 to 繁 does not change a character that exists only in 繁: 祕, 樑, 癡, 脣, 裏, 爲, and 26 others. The person already typed 繁 there. 尹衍樑 stays 尹衍樑. These are the characters that both tables change. 麽 is the only exception, because China also has it (幺麽). `lime_han_convert` still changes all of them.

**The vocabulary does not change.** 軟體 becomes 软体, and 软件 becomes 軟件. 矽 stays 矽.

```mermaid
flowchart LR
    st["STPhrases.txt"] --> script["scripts/build_han_words.py"]
    ts["TSPhrases.txt"] --> script
    tw["TWVariants.txt<br/>TWVariantsPhrases.txt<br/>TWVariantsRevPhrases.txt"] --> script
    rules["src/han/words.txt<br/>(rules of lime-core)"] --> script
    table["src/han/table.rs"] --> script
    script --> bin["src/han/words.bin"]
    bin --> lib["lime-core library"]
```

All other files are from OpenCC 1.4.2. The header of [the script](../scripts/build_han_words.py) has the rules and the format of the data.

| Source | Rows | What it gives |
|---|---:|---|
| `STPhrases.txt` | 49,238 | Nearly all words of 簡 to 繁. 7,654 of them have another result than the single characters. In the other direction, the same words stop wrong words that start inside them. |
| `TSPhrases.txt` | 477 | The words of 繁 to 簡, for example 乾坤 and 瞭望 |
| `TWVariants.txt`, `TWVariantsPhrases.txt` | 41, 12 | The forms of Taiwan in the results of 簡 to 繁, and names that keep another form, for example 林杰樑 |
| `TWVariantsRevPhrases.txt` | 1,128 | 著 in 繁 to 簡, for example 著作 and 顯著. The other rows are vocabulary and have no effect here. |
| `TWPhrases.txt` | 818 | **Not used.** It changes the vocabulary, for example U盤 to 隨身碟. The rows with the same characters add nothing. |
| [words.txt](../src/han/words.txt) | 980 entries, 5,249 products | The rules of lime-core. Each group has its reason. |

The project wrote each entry of `words.txt`. The dictionary of the 教育部 (重編國語辭典修訂本), the 第一批异形词整理表 of China (2001), and the 通用规范汉字表 (2013) are the reasons for many of them. The script reads none of them, and no list was copied. The word list of DIME was only a check. No row comes from Apple.

`words.txt` has four kinds of rules:

| Kind | Example | Reason |
|---|---|---|
| Two forms of one character | 台 and 臺, 占 and 佔, 布 and 佈 | OpenCC has another form than the table of lime-core. The words keep the form of the table. |
| A word | 計畫 to 计划, 发霉 to 發霉, 铁卷门 to 鐵捲門 | OpenCC does not have the word, or it has a rare one |
| One character, only for the conversion with words | 藉 to 借, 荧 to 螢, 余 to 余 | The words of the list have the other result, so the character alone is now right in more texts |
| Each entry on the left with each one on the right | 頭, 長, 白 … before 发表 | Two words with a common character. 外头发表 must not become 外頭髮表. A new short word often needs such a rule: 配制 is 配製, but 分配制度 is 分配制度. |

**A short word can break its neighbour.** The conversion reads from the left to the right, so a short word can take the first character of the next word. 手表 is 手錶, and 歌手表演 became 歌手錶演. The normal word 表演 has the same result as its single characters, so the library does not have it, and it cannot stop 手表. Version 0.7.0 has more rules for this:

- A longer word starts at the same place as the short word, for example 手表演 and 染发生. It wins, because the longest word wins. This is the usual rule. The products make these words from the frequent beginnings of the next word: 发生, 发展, 系统, 台湾, 出口.
- A short word that is rare in real text gets the other result: 群后 is 群後, 元后 is 元後, and 上签 is 上簽. The old meaning stays in a longer word: 上上签 is 上上籤.
- A word on the left does not always help. In 这里面包括, the list has 这里, and the next word starts at 面. So 面包括 has its own row.

**Only the necessary words are in the library.** The complete lists have 89,003 words (繁 to 簡) and 96,094 words (簡 to 繁). A word stays out if the shorter words and the single characters give the same result, and if no wrong word can start inside it. The library has 1,973 and 28,752 rows. A test checks that each word of the complete lists has its result.

To change a word: edit `words.txt` with a reason, run the script, change the numbers in the tests, and run the tests. The script refuses an entry that has no effect.

### 3.4 Size and time

| | Single characters | With words |
|---|---:|---:|
| Read-only data | 55,608 bytes | 246,716 bytes more |
| The library for DIME (x64, release) | 692,224 bytes | 991,232 bytes, the complete version 0.7.0 |
| 4 characters | 0.2 µs | 0.3 µs (繁 to 簡), 0.5 µs (簡 to 繁) |
| 1,000 characters | 11 µs | 42 µs, 78 µs |
| 1,000,000 characters | 12 ms | 42 ms, 80 ms |
| The first call, 4 characters | Less than 25 µs | Less than 75 µs |

The times are from one PC (x64, release build), with the 30,725 rows of words. The library of version 0.7.0 also has other new functions, for example the next words. So the words are only a part of the difference in its size. **No phone was measured.** The data is a part of the library, and the library builds no index. So the start does not become longer. A call reserves its memory for the complete text and not for each character. The words, the table, and the emoji data together have 584 KB. LIME permits about 1 MB for them on the iPhone.

### 3.5 Quality

The test compares real text with a known result. An error is a character that has another possible result in the reference. Two free forms of the same word in Taiwan, for example 台 and 臺, or 周 and 週, are not errors. Such a difference also occurs inside one reference.

| Text | Direction | Characters | Errors, single characters | Errors, with words |
|---|---|---:|---:|---:|
| Wikipedia sentences in both scripts (Universal Dependencies, Chinese GSD, development and test parts) | 繁 to 簡 | 32,582 | 19 (0.058%) | 4 (0.012%) |
| The same | 簡 to 繁 | 32,582 | 189 (0.580%) | 40 (0.123%) |
| News of Taiwan (NTREX-128) | 簡 to 繁 | 64,082 | 213 (0.332%) | 37 (0.058%) |
| News and blogs of Taiwan (Global Voices), a sample | 簡 to 繁 | 563,295 | 2,275 (0.404%) | 232 (0.041%) |
| The Bible of 1919 in both scripts | 繁 to 簡 | 916,512 | 1,562 (0.170%) | 85 (0.009%) |
| The same | 簡 to 繁 | 916,328 | 2,714 (0.296%) | 814 (0.089%) |
| **Test only:** talks (TED2020, 繁 of Taiwan), the second half | 簡 to 繁 | 5,044,302 | 21,078 (0.418%) | 3,147 (0.062%) |
| **Test only:** translated news and Wikipedia sentences (PUD) | 簡 to 繁 | 29,776 | 167 (0.561%) | 41 (0.138%) |
| **Test only:** translated Wikipedia texts for Taiwan (FLORES-200) | 簡 to 繁 | 67,734 | 374 (0.552%) | 47 (0.069%) |

- The news texts of Taiwan and the texts with "Test only" have only 繁. The test converts them to 簡 with lime-core and back. So it finds only the errors of 簡 to 繁.
- The rules in `words.txt` were made with other parts of the first texts and with the first half of TED. A few general rules came after a look at the errors in the table, for example 范 and 余 as surnames. So these numbers can be a little too good.
- The texts with "Test only" were not used to find rules. The first measurement showed two new errors, 找个赞助商 and 其一只是. They were corrected, and the table has the numbers after that.
- The second group of rules, after a comparison of LIME with Apple, changed the errors in TED from 3,356 (0.067%) to 3,147. 241 characters became right, and 19 became different from the text. Most of the 19 have two forms in Taiwan, for example 箇中 and 個中, or 壽司卷 and 壽司捲. The corrected words are rare in normal text, so the effect there is small.
- The table has the numbers from before the third group of rules (the neighbours of short words). The next table has the effect of that group.
- A text that already has the wanted form (1,575,249 characters): in 繁, 1,730 characters changed with the single characters and 353 with words. In 簡, 206 and 21. Seven of the 21 are 份 in words such as 成份. China writes 分 there.
- The texts are not in the repository. Some of them have a license with share-alike.

The third group of rules is for the neighbours of short words. A **neighbour error** is a character that is right with the single characters and wrong with the words. The count leaves out words with two accepted forms, for example 答復 and 答覆. All texts have only 繁, and the test converts them to 簡 and back.

| Text, 簡 to 繁 | Characters | Neighbour errors before | After | All errors before | After |
|---|---:|---:|---:|---:|---:|
| Texts for the rules: texts of public offices of Taiwan, the first half of TED, Global Voices | 37,088,238 | 3,318 | 1,467 | 44,084 | 42,059 |
| **Test only:** other texts of the same offices, texts of other offices, the second half of TED | 27,242,753 | 2,108 | 1,083 | 28,291 | 27,207 |

- In the texts with "Test only", 1,105 characters became right, and 21 became different from the text. Ten of the 21 are 游走, which Taiwan also writes 遊走. 151 of the 1,105 are only two terms (依托咪酯 and 金發局).
- "All errors" uses a shorter list of free forms than the table above, so the two tables cannot be compared. The most frequent kinds are names (游, 鍾, 里, 杰, 于, 郁) and words with two forms (答復 and 答覆).
- The first measurement of the texts with "Test only" showed two bad rules. They were removed, and the table has the numbers after that.

The words of LIME that Apple converts in another way (954 words) were a second check. 559 of them now have the result of Apple. In nearly all others, lime-core is right, or both are right. A few have no single answer, because they are a part of a word (去游) or have two meanings (水里, a place, or 水裡). Examples: 俱樂部 to 俱乐部 (Apple: 具乐部), 噁心 to 恶心, 發明了 to 發明了 (Apple: 發明瞭), and 了解, which the dictionary of the 教育部 has beside 瞭解.

### 3.6 Remaining errors

| Kind | Examples of 簡 to 繁 |
|---|---|
| The surname 钟 without a title | 钟 before a given name becomes 鐘. 钟先生, 钟小姐, and 姓钟 are right, and also the names that OpenCC has. 25 of the 27 names of three characters with 鍾 in the word list of DIME are wrong. |
| The surname 于 without a title | 于 before a given name becomes 於, because 於 is much more common. 于先生 and 于右任 are right. |
| The surnames 余 and 范 | These are right, also before a given name: all 52 names of three characters in the same list. The price: 余 stays 余 in a rare word with 餘 that the list does not have. |
| 云, 丰, 涂, 杰, and 后 in names | 云 becomes 雲, 丰 becomes 豐, 涂 becomes 塗, 杰 becomes 傑, and 后 becomes 後. A name with the other character is wrong if the list does not have it. |
| 里 in foreign names and small places | 里 becomes 裡 at the end of an unknown name: 阿里里 |
| 只 after a space or a noun | 15 只 (with a space) stays 只. 15只 becomes 15隻. |
| 杯 in the name of a cup | 莱德杯 stays 杯. Taiwan also writes 盃. |
| 借 and 藉, 制 and 製, 注 and 註, 赞 and 讚 | Some sentences need the meaning: 借宗教之名 |
| 卷 and 捲, 個中 and 箇中, 盡可能 and 儘可能 | Both forms are common in Taiwan. The conversion gives 肉捲, 個中, and 盡可能. |
| Two words with a common character | 某些州里 becomes 某些州里, because 州里 is a word. The rules cover the frequent cases. About 40 characters in one million stay wrong for this reason. |
| 干了 | 干了 becomes 幹了. It is 乾了 after the nouns in `words.txt`, for example 衣服干了 and 油漆干了. After another noun, it can be wrong. |

In 繁 to 簡, few errors remain. A character with two results in China, such as 像 and 象, or 鍊 to 炼 and 链, can be wrong in a rare word.

## 4. C interface

[lime_text.h](../include/lime_text.h) has the exact rules. Each build of the library has the functions.

| Function | Text | For |
|---|---|---|
| `lime_han_convert` | UTF-8 | LIME, single characters |
| `lime_han_convert_utf16` | UTF-16 | DIME, single characters |
| `lime_han_convert_words` | UTF-8 | LIME, with words. From `v0.7.0`. |
| `lime_han_convert_words_utf16` | UTF-16 | DIME, with words. From `v0.7.0`. |

The two pairs have the same parameters, results, and errors. The old functions always give the results of the single characters, so an old host sees no difference.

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
- The example works for `lime_han_convert_words` too. Only the name changes.

**The complete text in one call.** `lime_han_convert_words` knows only the text of its call. If a host sends 头 and 发 in two calls, it gets 頭 and 發, and not 頭髮. This is no error, and nothing else goes wrong. It occurs if a user picks a word character by character. The library cannot correct it later, because the application already has the first character. A host that has the text before the insertion point can give it to the function too and then use only the end of the result. The number of characters shows the place. Do this only if the start of the result is equal to the text that the application already has.

**The number of characters does not change.** So a place in the text stays correct if the host counts characters. The number of bytes or of UTF-16 code units can become smaller, because a rare character above U+FFFF can become a common one.

## 5. Rules for the host

1. Convert after the pick, directly before the output.
2. Convert the picked text, the automatic text of 智慧選字, and the text of the voice input. Do not convert picked English words.
3. After an error, send the original text. The user must never lose a text because of the conversion.
4. Do not calculate typed keys from the converted text. A place in the text stays the same only if the host counts characters.
5. The order is 繁簡, then full-width characters.
6. Give the converted text to nothing else. Give the original text to `lime_emoji_search` too.
7. Give a complete text to `lime_han_convert_words`, for example the complete picked phrase. Do not give it single characters.

**DIME** has one function for its conversion, `GetSCFromTC`. `lime_han_convert_words_utf16` can replace the table behind it, so the callers stay the same.

**The two phones** use `lime_han_convert_words` in both directions. Before this version, 簡 to 繁 on the iPhone kept the conversion of Apple, because it knows words. This reason is gone, and both phones now give the same result.

**LIME 6** has one character for each row of its database. It cannot use words.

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
| Words win over single characters | 0.3% to 0.6% of the characters of a 簡 text were wrong without them | Only single characters. The old functions still do this. |
| No change of the vocabulary | The user picked the word. The result has the same number of characters. | `TWPhrases.txt` of OpenCC, for example 软件 to 軟體. That is another decision about the product. |
| The longest word from the left | One simple rule, and fast. From the right to the left, the number of errors was the same (914 and 906 in one test). | A calculation of the best cut of a sentence. It needs the frequency of each word, so more data. |
| New functions for words | The old functions keep their results | A new meaning of the old functions, or an option for each call |
| A list that stays in the library as sorted numbers | No start and no memory for an index | A tree or a hash table that the library builds at the start |
| The table inside the library | No file, no start, no error at run time | A database, as in LIME today |
| 87 corrections | Without them, results that are correct today would become worse | OpenCC without a change |
| Two calls for the size | The host owns the memory. No free function is necessary. | A text that the library allocates |

## 8. Limits

- **`lime_han_convert` knows no words.** 簡 to 繁 has one result for each character, also if several are correct. 公里 becomes 公裡, and 天后 becomes 天後. In 繁 to 簡, 著名 becomes 着名.
- **`lime_han_convert_words` knows no sentence.** It cannot know the meaning of a word that has two results. [Section 3.6](#36-remaining-errors) has the remaining errors.
- A word of the list has only characters up to U+FFFF.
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
| [tests/test_han_words.py](../tests/test_han_words.py) | A second converter reads `words.bin` and has the same result for all words and for all rows without a space. Each word of the complete lists has its result. Each difference from OpenCC has a reason in `words.txt`. |
| [txt/han_words_examples.txt](../txt/han_words_examples.txt) | Words, surnames, and sentences with the right result. The tests of a host can use it. |
| [tests/test_hanconvert_text.py](../tests/test_hanconvert_text.py) | The file for LIME 6 |
| `src/han/scores/tests.rs` | The scores of the artificial model are equal to the ones of the Python script |

[LIME_CORE_EMOJI_FILTERS.md](LIME_CORE_EMOJI_FILTERS.md#7-steps-and-tests) has the tests that the hosts must do before they use the functions.
