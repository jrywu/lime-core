# LIME for macOS: what a desktop program can use

This document lists what lime-core gives a desktop program on macOS, and what it does not give. LIME for macOS is a desktop program, so the rules for a desktop count and not those of the phones. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library.

## 1. The rules for a desktop

- **No candidate moves.** The list of an input table has the order of the table: `basescore`, the largest first, and then `_id`. A selection changes no place, also in 倉頡, and also if the uses came with a backup of a phone. Only the next words (聯想字) are sorted by the uses.
- 智慧選字 always uses the order of the table. Learning can change the selected text, and it moves no entry of the menu ([DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#43-the-menu)).
- There is one `lime.db` with the tables, the model, and the learning. It has the format of all other products, so a backup goes from each product to each other one.
- **The input methods of the Mac stay.** If the user removes 大易, 行列, 行列40, 注音 or 倉頡 on another device, LIME on a Mac keeps its table, as DIME does. The small tables of 行列 and 注音 stay too. Each other input method goes away. Each decision goes on to the next device ([DESIGN_MERGE_SYNC.md](DESIGN_MERGE_SYNC.md), section 7).
- The names of the tables are those of LIME, for example `cj`, `cj5`, and `dayi`. [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md#13-the-tables-of-the-desktop-programs) has the tables of 行列 and the punctuation of 注音.

## 2. What exists

The library for macOS with the features `backup` and `continuous` has these C functions. They use UTF-8. The two functions of `lime_text.h` with the suffix `_utf16` use UTF-16.

| Need | Header |
|---|---|
| 連打 and 快拼 with the tables of `lime.db`. `sort` 0 keeps the order of the table: for an exact code the row number (`_id`), or `position` in a table with places. | [lime_ld.h](../include/lime_ld.h), `lime_ld_open_table` |
| Learning: phrases, pairs, and the reset | [lime_learn.h](../include/lime_learn.h) |
| Next words | [lime_next.h](../include/lime_next.h) |
| Add and remove a phrase, and list the phrases of the user | [lime_phrases.h](../include/lime_phrases.h) |
| Add and remove a pair | [lime_pairs.h](../include/lime_pairs.h) |
| The model in a LIME database, the one form of the file, and a new model | [lime_files.h](../include/lime_files.h): `lime_convert_files`, `lime_model_renew` |
| A backup package, and the merge of a package of DIME | `lime_package_write`, `lime_merge_files` |
| 繁簡 conversion, emoji | [lime_text.h](../include/lime_text.h), [lime_emoji.h](../include/lime_emoji.h) |

Import [lime_smart.h](../include/lime_smart.h) for the model, 智慧選字 and the desktop session. These functions use UTF-16 for text and paths. [The Swift test](../tests/smart.swift) reads a candidate, recalculates the graph and accepts a commit.

`lime_model_tables` lists the input methods with rows, for example for the settings.

Use `lime_model_table_rows` with one source and order 0 for exact codes, patterns and reverse lookup. For 行列30, `lime_model_array_rows` selects the tables for 簡碼, 特別碼, extensions and 行列詞庫. The host maps keys before lookup and converts 繁簡 after selection. Keep all rows in order. For private input, omit the context, use a read-only model and skip all learning.

## 3. What is different on macOS

- `renamex_np` with `RENAME_EXCL` gives the first copy of the database its name. It fails if the name exists. So if two processes start together, one complete file wins.
- The maintenance lock is an advisory lock on an open file. The system releases it when the process ends, and the file stays.
- A reader opens the file for reading and writing, with `query_only`. In the SQLite of Apple, all connections of one process use the lock of the first reader. If this reader opened the file only for reading, a write of another connection would fail at once with the error 10.
- Use only the SQLite of the system in a process. A second copy of SQLite in the same process can break the locks of a file.
- Positions in an application are UTF-16 code units, as on Windows. `wchar_t` has 32 bits on macOS, so the headers of DIME cannot compile there.

## 4. Limits

- `dbserver.h` exists only on Windows. LIME for macOS has the functions for a package and a merge, but no function for a restore with a safety backup.
- No function imports or exports one table.
- The settings of DIME and LIME have no common names. They do not go from one product to the other.
- lime-core supplies no 大易 table. DIME makes it from a file of Windows.
- GitHub has no computer with macOS 13. It builds the library for macOS 13, and the tests run on newer versions, on Apple processors and on Intel.
