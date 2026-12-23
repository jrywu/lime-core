# The 連打 search for LIME: differences, time, and limits

[lime_ld.h](../include/lime_ld.h) describes the C functions. This document compares their results with the examples of LIME pull request 276 (76 cases, commit `2ba90a4`). [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) has the rules of the search.

The final commit of the pull request is `427e7ab2`. Between the two commits, no rule for the results or their order changed. On Android, the search now reads the best built phrase in one step, which prevents a rare crash. On iOS, the end of an input now cancels a running search, as `lime_ld_cancel` does. So the comparison is also valid for `427e7ab2`. The other changes are the candidate bar, a wait for a locked database, and tests.

**Method.** One desktop PC, 2026-12-24. The test used the tables of LIME, the current model of DIME (first bytes of its SHA-256: `36a4ebf5`), and a new learning file. `scripts/evaluate_lime_ld.py` runs it. The real files are not in the repository. A later session will learn phrases. Until then, the test does this work: it adds a use after a complete phrase, in the learning file and in the table.

## Result

| Result | Cases |
|---|---:|
| Equal | 44 |
| At least one difference | 29 |
| Not run: Hsu and ETEN26 have no 連打 | 3 |

A case counts as different if one of its inputs is different.

## Each kind of difference

| No. | Difference | Example | Better | Reason |
|---|---|---|---|---|
| 1 | LIME puts the first characters of the found phrases before the other characters. lime-core keeps the order of the table. | `56j4`: LIME 植 職 直, lime-core 直 值 執 | Open | The agreed rule is the order of the table. The phrases 植物 and 職務 are before these characters in both lists, so a pick of 植 is seldom necessary. |
| 2 | lime-core knows more phrases. | `su3cl3`: 擬好 is third. `a8a87`: 麻麻, 罵罵. `rup wu0`: 金田 | LIME, a little | 你好 and 今天 stay first. The added phrases are rare. |
| 3 | A character with a typed first tone also takes its Space. | `5 5`: 之 takes two keys, in LIME one | lime-core | The Space is the tone of 之. In LIME, the rest starts with a Space without a meaning. |
| 4 | A division into shorter syllables puts a complete front syllable far down. | `5j 56`: 豬 is at place 388. `5j;456`: 狀 is at place 451. | LIME | The user typed a complete syllable with its tone. It must stay near the start. |
| 5 | A Space that gives no character with the first tone changes the list. | `gjo ` starts with 式微, `gjo` with 說. Also `bj `. | LIME | The syllable has no first tone, so the user wants only a pick. |
| 6 | The first tone after 今天 or 你好天 changes the places after the first one. | `rup wu0 `: 金天 replaces 金田 | lime-core | 田 has another tone. The first result is equal. |
| 7 | The transition 妳 to 好好 has a high score. | `suclcl`: 妳好好 is first, 你好好 third | LIME | 你好 is much more frequent. The cause is one pair of the model. |
| 8 | The model selects another first phrase. | `eji6cj84` with the standard table: 國畫, in LIME 國華. `wk4fm`: 特區, in LIME 特去 | lime-core for 特區. Open for 國畫 | 特去 is no usual word. LIME also gives 特區 after the Space. 國畫 and 國華 are both real words. |
| 9 | lime-core does not complete the last syllable. | `wu3m4cj` has no 體育會, `yk3a86m` no 怎麼說, `vul3m,4e` no 小說家 | LIME | It saves keys. The plan has this step for later. |
| 10 | A row of the table with another tone is absent if the tones contradict it. | `56j4` has no 豬 | lime-core | 豬 has the first tone, and the keys have two syllables. |
| 11 | lime-core finds 你好 before the user used it. | `sucl` with the small table | lime-core | The model has the phrase. |
| 12 | A phrase from parts is before the single character. | `clwu0` after the pick of 你: 好天, in LIME 好 | Open | 好天 takes all keys. |
| 13 | The first keys do not find a phrase. | `sc`: no 你好 | Not compared | This is 快拼, a later step. |

After `cl6` and then `3`, this search shows the characters of `cl6`: 號 and 豪. The second tone key has no effect. LIME shows 蒿, and the selection engine of DIME shows 好. The owner decides this case later.

**Proposals for 4 and 5. They change the shared rules, so they need a decision:**

- For 4: after the first five characters, show five characters of each other complete front syllable that ends with a typed tone.
- For 5: Space has no effect if the last syllable has no character with the first tone.

## The phrases that the model does not have

The list has 663 phrases. The keys come from the table of LIME.

| Table | Keys | Place 1 | Places 1 to 5 | Places 1 to 10 | In the list |
|---|---|---:|---:|---:|---:|
| `phoneticcomplete` | No tones | 423 | 599 | 642 | 663 |
| `phoneticcomplete` | All tones | 531 | 643 | 659 | 663 |
| `phonetic`, without phrases | No tones | 119 | 242 | 314 | 440 |
| `phonetic`, without phrases | All tones | 258 | 430 | 485 | 561 |

The large table has all of these phrases as rows, so the search finds each one. With the small table, lime-core builds them from parts. LIME also needs a row or a build there. This test did not run LIME.

## Time and memory

The times are for a release build on one PC (x64). Other programs ran at the same time. Each key uses the results of the earlier keys.

| Table | Keys | One key: median, 95%, maximum (ms) | Part of the callback | First key (ms) | All keys again: median, 95%, maximum (ms) |
|---|---:|---|---:|---:|---|
| `phoneticcomplete`, no tones | 309 | 2.75, 6.82, 11.04 | 18% | 0.8 | 34.54, 47.37, 52.22 |
| `phoneticcomplete`, all tones | 453 | 1.47, 4.38, 6.82 | 12% | 0.2 | 25.14, 31.16, 33.00 |
| `phonetic`, no tones | 309 | 1.83, 4.33, 6.16 | 16% | 0.2 | 26.11, 33.83, 39.07 |
| `cj` | 471 | 0.46, 1.00, 2.12 | 41% | 0.2 | 7.17, 10.52, 11.67 |

| Table | Calls of the callback for each key | Codes for each key | Rows for each key | Most codes and rows of one key | Memory after the first key and at the end (MB) |
|---|---:|---:|---:|---|---|
| `phoneticcomplete`, no tones | 1.00 | 6.5 | 170 | 8 and 1,207 | 2.6 and 13.5 |
| `phoneticcomplete`, all tones | 0.68 | 2.0 | 114 | 8 and 1,207 | 2.7 and 12.1 |
| `phonetic`, no tones | 1.00 | 6.5 | 156 | 8 and 1,099 | 1.7 and 10.1 |
| `cj` | 1.00 | 6.5 | 3 | 8 and 10 | 1.3 and 8.4 |

- "All keys again" is a search without the results of the earlier keys. LIME needs it only after a change of the table or a pick.
- The memory has the two SQLite connections, the search, and the rows of the table. `lime_ld_end_input` frees the search.
- The callback of the test uses SQLite on the PC. It has no JNI. A phone is slower.

## SQLite versions

The oldest version that works is 3.34. `lime_sqlite_version` and `lime_ld_open` check the version. Android has the copy of lime-core. iOS 16 has 3.39.

| Version | Result of the tests on Linux |
|---|---|
| 3.35.5 and 3.34.1 | All tests pass, with one limit. `lime_model_renew` does not find a wrong key order in a damaged supplied file before the first write. It fails later with an error. |
| 3.33.0, 3.32.3, 3.31.1, 3.28.0, and 3.25.0 | The search works. `lime_related_update` and `lime_model_renew` fail with error 8, because `BEGIN IMMEDIATE` fails if an attached file is read-only. |
| 3.24.0 | The version check refused it. |

## Not tested

- No phone, no JNI, no Swift, and no real LIME application ran.
- The examples did not run in LIME itself. The expected values are the rules in its file.
- The memory of a keyboard extension of iOS
- The search during a real write of another process. The tests write from another connection of the same process.
- Hsu, ETEN26, 快拼, learning, and the typing session
