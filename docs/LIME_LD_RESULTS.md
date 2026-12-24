# The 連打 search for LIME: differences, time, and limits

[lime_ld.h](../include/lime_ld.h) describes the C functions. This document compares their results with the examples of LIME pull request 276 (76 cases, commit `2ba90a4`). [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) has the rules of the search.

The final commit of the pull request is `427e7ab2`. Between the two commits, no rule for the results or their order changed. On Android, the search now reads the best built phrase in one step, which prevents a rare crash. On iOS, the end of an input now cancels a running search, as `lime_ld_cancel` does. So the comparison is also valid for `427e7ab2`. The other changes are the candidate bar, a wait for a locked database, and tests.

**Method.** One desktop PC, 2026-12-24. The test used the tables of LIME, the current model of DIME (first bytes of its SHA-256: `36a4ebf5`), and a new learning file. `scripts/evaluate_lime_ld.py` runs it. The real files are not in the repository. A later session will learn phrases. Until then, the test does this work: it adds a use after a complete phrase, in the learning file and in the table.

## Result

| Result | Cases |
|---|---:|
| Equal | 46 |
| At least one difference | 27 |
| Not run: Hsu and ETEN26 have no 連打 | 3 |

A case counts as different if one of its inputs is different. Four of the 27 cases differ only because LIME agreed to a new order after it wrote the file: number 1 in the table.

## Each kind of difference

| No. | Difference | Example | Better | Reason |
|---|---|---|---|---|
| 1 | The first character of the table stays before the characters that start the first phrases. | `56j4`: 直, 植, 職, in the file 植, 職, 直 | lime-core | The owner decided on 2026-12-24 that this order stays. The section about these characters has the measurement. |
| 2 | lime-core knows more phrases. | `su3cl3`: 擬好 is third. `a8a87`: 麻麻, 罵罵. `rup wu0`: 金田 | LIME, a little | 你好 and 今天 stay first. The added phrases are rare. |
| 3 | A character with a typed first tone also takes its Space. | `5 5`: 之 takes two keys, in LIME one | lime-core | The Space is the tone of 之. In LIME, the rest starts with a Space without a meaning. |
| 6 | The first tone after 今天 or 你好天 changes the places after the first one. | `rup wu0 `: 金天 replaces 金田 | lime-core | 田 has another tone. The first result is equal. |
| 7 | The transition 妳 to 好好 has a high score. | `suclcl`: 妳好好 is first, 你好好 third | LIME | 你好 is much more frequent. Only the next model can correct this. The model has one good pair 妳 → 好好 (-2.68) and a poor pair 你 → 好好 (-4.34). 呢好好 is also before 你好好, because 呢 has no pairs and gets no deduction. A rule in the search would change the transitions of all words. |
| 8 | The model selects another first phrase. | `eji6cj84` with the standard table: 國畫, in LIME 國華. `wk4fm`: 特區, in LIME 特去 | lime-core for 特區. Open for 國畫 | 特去 is no usual word. LIME also gives 特區 after the Space. 國畫 and 國華 are both real words. |
| 10 | A row of the table with another tone is absent if the tones contradict it. | `56j4` has no 豬 | lime-core | 豬 has the first tone, and the keys have two syllables. |
| 11 | lime-core finds 你好 before the user used it. | `sucl` with the small table | lime-core | The model has the phrase. |
| 12 | A phrase from parts is before the single character. | `clwu0` after the pick of 你: 好天, in LIME 好 | Open | 好天 takes all keys. |
| 13 | The first keys do not find a phrase. | `sc`: no 你好 | Not compared | This comparison is without 快拼. The section about 快拼 has the results with it. |

After `cl6` and then `3`, this search shows the list of `cl3` with 好 first. The last tone counts (rule 41 of the design). The selection engine of DIME also shows 好. The measurements in this document have no input with two tones after one syllable, so they are the same as before.

**Three earlier differences are gone.** The numbers 4, 5, and 9 are free now.

- Number 4: after the first five characters, the list shows five characters of each other complete front syllable that ends with a typed tone. For `5j 56`, 豬 is at place 12 (it was at 388). For `5j;456`, 狀 is at place 9 (it was at 451).
- Number 5: Space has no effect if the last syllable has no character with the first tone. `gjo ` gives the list of `gjo`.
- Number 9: for the phonetic table, lime-core completes the last syllable of a known phrase. `wu3m4cj` gives 體育會, `yk3a86m` gives 怎麼說, and `vul3m,4e` gives 小說家.

**The rules for number 9**

- All earlier syllables are complete, and their typed tones are correct. The last syllable has at least one key and no tone. After `su3c4`, the list has none of these phrases.
- The list has five of these phrases at most, in the order of the score. The phrase must be in the model or in the learning file. A phrase that only the table of LIME has is not completed.
- Without a typed tone, they follow the first characters. If a known phrase takes exactly all keys, they follow the phrases.
- With a typed tone, they can be in the first group. `wu3m4c` gives 體育, 體育會, 體. `rup wu` gives 金體, 今天. `su3c` gives 你會, 你好, 妳會, 你 with `phoneticcomplete`, because this table has the phrases. With a table of characters only, it gives 你, and then the phrases. Rule 39 of the plan has the details.
- The search gets the phrases of the table in the same request as the characters. This adds codes to the request, but no rows in this test.
- With this step, the places of the 663 phrases in the next section do not change.

## The phrases that the model does not have

The list has 663 phrases. The keys come from the table of LIME.

| Table | Keys | Place 1 | Places 1 to 5 | Places 1 to 10 | In the list |
|---|---|---:|---:|---:|---:|
| `phoneticcomplete` | No tones | 423 | 599 | 642 | 663 |
| `phoneticcomplete` | All tones | 531 | 643 | 659 | 663 |
| `phonetic`, without phrases | No tones | 119 | 242 | 314 | 440 |
| `phonetic`, without phrases | All tones | 258 | 430 | 485 | 561 |

The large table has all of these phrases as rows, so the search finds each one. With the small table, lime-core builds them from parts. LIME also needs a row or a build there. This test did not run LIME.

## The characters that start the first phrases

With a typed tone, rule 40 puts these characters directly after the first character of the table. `56j4` then gives 植物, 職務, 直, 植, 職. LIME wrote the rule first for all inputs and before the first character. This table compares the versions. It shows the place of a character that the user wants alone.

**Data.** The parts `dev` and `test` of UD Chinese-GSD, 1,000 sentences. They did not train the model, and they have word borders. At each of the 8,336 places, the user types the keys of two characters and wants the first one. Each character has its most frequent reading. The three groups are:

- A word of one character, and the two characters are not the start of a phrase of the model: 5,546 places.
- A word of one character, and the two characters are the start of a phrase: 1,987 places. The first phrases help here.
- The first character of a word that the model does not have: 803 places.

The table is `phoneticcomplete`. The first three numbers are the characters in the first 4, 6, and 8 places. The last one is the average place. A place after 50 counts as 50.

| Version | Group | No tones | All tones |
|---|---|---|---|
| No rule 40 | No phrase | 3,591, 4,417, 4,897, 9.29 | 4,335, 5,101, 5,282, 5.55 |
| | Start of a phrase | 1,289, 1,569, 1,771, 9.10 | 1,486, 1,834, 1,928, 5.23 |
| | Unknown word | 176, 295, 435, 22.26 | 287, 518, 632, 10.62 |
| | **All** | **5,056, 6,281, 7,103, 10.49** | **6,108, 7,453, 7,842, 5.96** |
| First rule of LIME | No phrase | 1,390, 3,673, 4,646, 11.73 | 3,145, 4,939, 5,279, 5.91 |
| | Start of a phrase | 1,365, 1,774, 1,872, 6.88 | 1,726, 1,941, 1,971, 4.39 |
| | Unknown word | 210, 358, 463, 21.11 | 331, 553, 648, 9.97 |
| | **All** | **2,965, 5,805, 6,981, 11.48** | **5,202, 7,433, 7,898, 5.94** |
| Only with a typed tone | **All** | **5,056, 6,281, 7,103, 10.49** | **5,202, 7,433, 7,898, 5.94** |
| **Rule 40**: only with a typed tone, and the first character of the table stays first | **All** | **5,056, 6,281, 7,103, 10.49** | **6,108, 7,541, 7,898, 5.78** |

- The first rule of LIME is worse without tones. With all tones, the average place stays, and fewer characters are in the first four places.
- Rule 40 has no loss in any column of the sum. In the group without a phrase, 55 of 5,546 characters leave the first six places.
- `phonetic` gives the same picture. The places of the 663 phrases above are the same with and without rule 40.

## Time and memory

The times are for a release build on one PC (x64). Each value is the median of three runs. Each key uses the results of the earlier keys.

| Table | Keys | One key: median, 95%, maximum (ms) | Part of the callback | First key (ms) | All keys again: median, 95%, maximum (ms) |
|---|---:|---|---:|---:|---|
| `phoneticcomplete`, no tones | 309 | 2.12, 4.22, 6.24 | 31% | 0.3 | 21.37, 25.77, 27.14 |
| `phoneticcomplete`, all tones | 453 | 1.39, 3.68, 5.60 | 25% | 0.2 | 20.71, 24.33, 25.46 |
| `phonetic`, no tones | 309 | 2.00, 3.78, 5.68 | 29% | 0.2 | 21.43, 25.45, 26.70 |
| `cj` | 471 | 0.38, 0.82, 1.67 | 40% | 0.2 | 6.12, 7.96, 9.82 |

| Table | Calls of the callback for each key | Codes for each key | Rows for each key | Most codes and rows of one key | Memory after the first key and at the end (MB) |
|---|---:|---:|---:|---|---|
| `phoneticcomplete`, no tones | 1.00 | 11.3 | 573 | 35 and 2,765 | 2.6 and 16.0 |
| `phoneticcomplete`, all tones | 0.68 | 5.3 | 389 | 31 and 2,765 | 3.2 and 14.8 |
| `phonetic`, no tones | 1.00 | 11.3 | 544 | 35 and 2,557 | 1.9 and 13.7 |
| `cj` | 1.00 | 6.5 | 3 | 8 and 10 | 1.9 and 7.9 |

- The completion of the last syllable needs more time and more rows. Without it, on the same day, the times for one key were 1.70, 3.87, 5.51 ms (`phoneticcomplete`, no tones), 1.07, 3.15, 6.57 ms (all tones), and 1.61, 3.24, 5.29 ms (`phonetic`). The callback gave 170, 114, and 156 rows for each key, and 1,207 rows at most.
- The tables show version 0.3.0. The check of the table for rule 39 came later. It increases the codes for each key from 11.3 to 17.7 (no tones) and the largest request from 35 to 62 codes. The number of rows stays. In two runs with other programs on the PC, the median changed by 0.0 to 0.4 ms.
- "All keys again" is a search without the results of the earlier keys. LIME needs it only after a change of the table or a pick.
- The memory has the two SQLite connections, the search, and the rows of the table. `lime_ld_end_input` frees the search.
- The callback of the test uses SQLite on the PC. It has no JNI. A phone is slower.

## 快拼

The sessions used the model `36a4ebf5` with the index of `scripts/build_quick_index.py`. The part `short` of the measurement has the places in the complete list, with all results before the phrase. "Before" is the same version with `quick` 0. It finds only the rows of the table.

**The words of real texts.** They come from the parts dev and test of UD Chinese-GSD. Only words with exactly one reading in the model count. The input is the first key of each character.

| Table | Characters | Words | Version | Place 1 | 1 to 3 | 1 to 5 | 1 to 10 | 1 to 20 | 1 to 100 |
|---|---:|---:|---|---:|---:|---:|---:|---:|---:|
| `phonetic` | 2 | 9,625 | before | 0.5% | 0.8% | 0.8% | 6.2% | 6.9% | 8.8% |
| | | | 快拼 | 17.0% | 32.6% | 39.8% | 52.0% | 64.0% | 90.3% |
| `phoneticcomplete` | 2 | 9,625 | before | 16.9% | 34.4% | 39.1% | 53.6% | 69.5% | 86.8% |
| | | | 快拼 | 19.8% | 38.3% | 45.5% | 59.4% | 70.1% | 90.4% |
| `phonetic` | 3 | 173 | before | 0.6% | 0.6% | 0.6% | 3.5% | 3.5% | 3.5% |
| | | | 快拼 | 66.5% | 82.1% | 86.7% | 89.0% | 95.4% | 97.7% |
| `phoneticcomplete` | 3 | 173 | before | 48.6% | 52.0% | 52.0% | 52.0% | 52.0% | 54.3% |
| | | | 快拼 | 70.5% | 87.3% | 91.9% | 94.2% | 96.5% | 97.7% |
| `phonetic` | 4 | 114 | before | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| | | | 快拼 | 86.8% | 88.6% | 88.6% | 88.6% | 93.0% | 93.0% |

The numbers for three and four characters come from few words.

**The 22,714 rows of `phoneticcomplete` with two keys**, in the complete list

| Table of the session | Version | Place 1 | 1 to 3 | 1 to 5 | 1 to 10 | 1 to 20 | 1 to 50 | 1 to 100 | In the list |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `phonetic` | before | 87 | 173 | 173 | 793 | 912 | 1,151 | 1,193 | 1,218 |
| `phonetic` | 快拼 | 578 | 1,557 | 2,254 | 4,151 | 7,129 | 13,195 | 17,571 | 18,854 |
| `phoneticcomplete` | before | 710 | 1,956 | 2,585 | 4,821 | 9,561 | 17,379 | 21,040 | 22,714 |
| `phoneticcomplete` | 快拼 | 637 | 1,731 | 2,429 | 4,507 | 7,525 | 13,276 | 17,637 | 22,714 |

With `phoneticcomplete`, a row of this table is later than before, because other phrases of the model are between the rows. Each row counts one time here, also a rare one. The words of real texts are earlier.

**The first results** with `phoneticcomplete`

| Keys | Before | 快拼 |
|---|---|---|
| `wf` | 特區 天氣 同期 提前 團契 | 天氣 提前 提起 同情 抬起 |
| `5j` | 主 著 着 竹 住 中文 至於 屬於 | 主 著 着 竹 住 之外 至於 植物 |
| `rw` | 其他 今天 家庭 其它 交通 | 今天 家庭 其他 交通 集團 |
| `sc` | 女孩 南韓 你會 農會 你好 | 女孩 南韓 農會 男孩 南海 |
| `ji` | 我 喔 握 臥 卧 喔喔 | 我 喔 握 臥 卧 喔喔 |

One use of 你好 makes it the first result for `sc`.

**連打 does not become worse.** The table has the front characters of the section above, typed without tones, with `phonetic` and 8,336 inputs.

| Order | 1 to 4 | 1 to 6 | 1 to 8 | Average place |
|---|---:|---:|---:|---:|
| Without 快拼 | 5,056 | 6,281 | 7,103 | 9.31 |
| All 快拼 phrases before each result with fewer keys | 0 | 0 | 0 | 20.23 |
| The first ten results stay | 5,056 | 6,281 | 7,103 | 9.33 |

- With `phoneticcomplete`, 1 to 6 and 1 to 8 are equal too. 1 to 4 has 4 inputs more.
- With all tones, all numbers are equal.
- The first ten places of 連打 cost 快拼 little: with `phonetic`, the words with two characters have 39.8% instead of 41.1% in the first five places, and 52.0% instead of 52.5% in the first ten.
- The examples of LIME give the same results with one more difference: `15` and Space start with 幫助, in the file 標準. This is the order of the model. `sc` now finds 你好 after its use.
- The missing phrases are at the same places or earlier.

**The last syllable is not complete.** The inputs above end with a complete syllable. An independent review typed two frequent phrases key by key, without tones. The table has the share of the inputs with the wanted first character in the first eight places, with `phonetic`.

| Moment | Without 快拼 | 快拼 |
|---|---:|---:|
| All syllables complete | 78.3% | 78.3% |
| Last syllable open, first syllable with two or more keys | 68.3% | 68.3% |
| Last syllable open, first syllable with one key | 64.4% | 47.7% |

- The last line is a result of the agreed rule: only one character stays, and it follows three phrases. The next key brings the other characters back.
- The review found a fault: a longer, unfinished phrase became the first result, for example 時間表 for `gru01`. This occurred in 18 of 688 inputs with `phonetic` and in 17 of 641 with `phoneticcomplete`. After the correction, it occurs in 0 of 687 and 0 of 641 inputs.
- With 10,000 learned phrases, up to three of them follow the first result. After one complete syllable, the wanted character is then in the first three places in 62.4% of the inputs. Without 快拼, it is 66.9%.

**Time and memory.** For 1,002 short codes, one search needs 0.64, 4.43, 9.69 ms (median, 95%, maximum) with `phonetic`, and 0.72, 4.66, 10.00 ms with `phoneticcomplete`. Without 快拼, the values are 0.53, 4.23, 10.69 ms and 0.69, 4.52, 9.85 ms. With 10,000 learned phrases, they are 0.86, 5.67, 11.60 ms and 0.96, 5.51, 10.77 ms, and the first search needs 6 to 11 ms. For the sentences of the section above, the difference is smaller than the difference between two runs. The memory at the end is 10 to 13 MB with and without 快拼.

## SQLite versions

The oldest version that works is 3.34. `lime_sqlite_version` and `lime_ld_open` check the version. Android has the copy of lime-core. iOS 16 has 3.39.

| Version | Result of the tests on Linux |
|---|---|
| 3.39.4, 3.35.5, and 3.34.1 | All tests pass. The integrity check of these versions does not find a wrong key order in a damaged supplied file. So `lime_model_renew` makes its own check before the first write. It needs 0.7 s for the 603,371 rows of the model on the PC. |
| 3.33.0, 3.32.3, 3.31.1, 3.28.0, and 3.25.0 | The search works. `lime_related_update` and `lime_model_renew` fail with error 8, because `BEGIN IMMEDIATE` fails if an attached file is read-only. |
| 3.24.0 | The version check refused it. |

## Not tested

- No phone, no JNI, no Swift, and no real LIME application ran.
- The examples did not run in LIME itself. The expected values are the rules in its file.
- The memory of a keyboard extension of iOS
- The search during a real write of another process. The tests write from another connection of the same process.
- Hsu and ETEN26
