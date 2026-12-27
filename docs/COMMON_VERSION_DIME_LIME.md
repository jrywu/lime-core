# The common version for DIME 2.0 and LIME 7

DIME 2.0 and LIME 7 use one version of lime-core. This document compares that version with the commit `0a10897`, which DIME 2.0 used before. It also lists what DIME must change.

## 1. The five changes of the DIME line

| Change | State | Tests |
|---|---|---|
| `156503a`: each picked text counts for 聯想字 | It was already in the common version. | `uses::next_tests::each_picked_text_counts_after_the_last_commit`, `uses::next_tests::a_text_without_a_word_counts_nothing`, `next::tests::a_used_text_can_have_each_character` |
| `53f9eac`: a picked sign counts, and learned texts are in the list | It was already in the common version. | `uses::next_tests::a_picked_sign_counts_and_punctuation_does_not` |
| `332bd13`: the counts of `cj` | It was already in the common version. | `cj::tests::an_added_row_never_takes_the_place_of_another_row` |
| `d71854c`: a locked database gives an answer soon | It was already in the common version. | `model::tests::a_locked_database_gives_an_answer_soon` |
| `0a10897`: a safety copy at a restore, and a cleanup that deletes only own files | It was not in the common version. This branch contains it with its tests. | `dbserver::tests::a_restore_stops_if_the_newest_state_is_not_safe`, `dbserver::tests::the_newest_state_is_safe_before_the_replacement`, `dbserver::tests::a_backup_deletes_no_file_of_the_user`, `dbserver::tests::regression::private_files_do_not_stay_after_a_power_loss`, `dbserver::tests::regression::private_files_in_use_stay` |

The change `9d01598` has an identical patch in the common version.

## 2. The functions that DIME calls

The C signature of each function that DIME calls is the same in both versions. DIME.dll for x64 and DIMESettings for Win32 compile and link with this version, and no source file of DIME changes for that. The next table lists the functions with a different result.

| Function | Difference | Change in DIME |
|---|---|---|
| `lime_restore_open`, `lime_restore_apply` | An unknown table of a LIME backup no longer has its own report line. One line with the name `other-tables`, the status `Ignored` and `tables=<number>` counts all of them. | Give `other-tables` a label in `DIMESettings/Backup.cpp`, and show the number of tables. |
| `lime_restore_open`, `lime_restore_apply` | The report has the new count words `own-pairs` and `deleted-pairs`. | Add a text for each word if the report must show them. |
| `lime_backup_create_with` | New. The option `SharedFile` (1) writes a package without the supplied rows of the language model, and `WithoutSettings` (2) leaves the settings out. `lime_backup_create` is unchanged. | None. The daily sync uses the functions `lime_bridge_*`. |
| `lime_restore_merge` | New. It merges a DIME backup, or a LIME backup, into the live database. `lime_restore_apply` still replaces the database for a DIME backup. | Call it for 合併 after `lime_restore_open`. Give the detail `not-merged` a text: the file of the backup is different, and the present file stays. The 自建詞庫 files get the missing lines at their end, with the detail `added <number>`. |
| `lime_restore_merge`, `lime_restore_apply` | New word `removed` in the detail, and new lines for `table_decision`: the user removed an input method in LIME. 大易, 行列, 行列40, 注音 and 倉頡 stay in DIME. | Give the word a text. |
| `lime_bridge_check`, `lime_bridge_merge`, `lime_bridge_write`, `lime_bridge_done` in `lime_files.h` | New. The daily sync of the learned data with one common file. The texts are UTF-8, and the path of the database is `Profile::database`. The file also has `table_decision`: an input method that the user removed on one device goes away in DIME too. 大易, 行列, 行列40, 注音 and 倉頡 stay. | Call them for the daily sync, in the order that `lime_files.h` gives. Make a safety backup before `lime_bridge_merge`. After a line with `removed`, read the list of input methods again. |
| `lime_phrase_block` in `lime_phrases.h` | It exists since 0.4.0. It removes a phrase for each later merge and for the sync. `lime_model_phrase_remove` is only the undo of an add. | If DIME gets a list of the added phrases, call it for the removal. |
| `lime_backup_create`, `lime_restore_open` | `Code::Argument` (18) is new. It reports a null pointer or an impossible length. | Optional: add a message. The default message is correct. |
| `lime_model_open`, `lime_model_upgrade` | A path with invalid UTF-16 fails. Before, the invalid unit was replaced. | None |
| `lime_model_upgrade` | It also sets `common_schema` to 3, adds the missing tables, and copies the old selections of `cj` to `ngram`. | None |
| `lime_model_table_rows` | The order `Table` and the order `Entered` are the same. `Selected` (1) and `Lime` (2) are refused. The value `score` comes from `ngram`. | None. DIME uses only `Table` and `Entered`. |
| `lime_session_edit`, operation `Release` | It returns `(size_t)-1` if the insertion point is in the first phrase. Before, the insertion point moved. | None. `_ShiftSmart` handles this result. |
| `lime_model_tables` | New. It lists each input method with rows in `lime.db`: the table, the code, the name, the keys, the number of rows, and the longest code. The list of a release takes 10 ms. | Call it for the choice of the table of 自建. Remove the input methods that have an own place. Use `table` for the searches and `code` for the learning. |
| `lime_model_table_rows`, `lime_model_table_info` | They also take the tables of a LIME user that DIME keeps: `lime_cj5`, `lime_cj`, `lime_dayi`, `lime_array`, and `lime_phonetic`. A merge puts 倉頡五代 of LIME into `lime_cj5`. | None. `lime_model_tables` gives the names. |
| `lime_model_learn` | A selection from a list can have the context `^#`, the code, `/`, and the keys, for example `^#ez/ab`. Before, only `^#c/` existed. | Use it if 自建 has another table. The selections move no row. |
| `lime_model_next` | The limit 0 is new. It gives the complete list in the same order, without the texts that the user deleted. 的 has 5,023 texts, and the list takes 4 ms. | Call it with 0, and remove `nextAll` from `RustModel.h`. |
| `lime_model_next` | It also lists a text of the user that starts with `@`, `~`, `*`, `+`, `-`, or `!#e/`, for example @home, a text with a line break or another control character, and a text of each length. An own pair and the last commit can have more than 64 characters. | Show a line break in the list as a visible sign, for example ⏎. Send the text as it is. Give the complete last commit in `text`. |
| `lime_model_next_picked`, `lime_model_next_typed` | They count these texts too, as the text before and as the picked text. The file has them in the form of [DESIGN_NEXT_WORD_ANY_TEXT.md](DESIGN_NEXT_WORD_ANY_TEXT.md). The result is 0 for a text that the file cannot keep, for example one with a NUL. Before, such a call had the result 1 and counted nothing. | Do not cut a text before the call. Do not read or write these rows with own SQL. |
| `lime_model_dayi2_rows`, `lime_dayi2_table_rows` | The visitor gets the rows after the search is complete. The rows and their order are the same. | None |
| `lime_graph_build`, `lime_graph_extend`, `lime_graph_apply` and the menus of the graph | An added phrase has at least the score -2.5. Before, it had -1.5. One corrected character in 注音 or 二碼 has a small effect. 一 and 不 can have their spoken tones. The bit 2 of `Buffer.phonetic` can mark the start of a sentence. | Run the accuracy tests and the parity tests of 智慧選字 again. |

`tests/CangjieTableTest.cpp` and `tests/DayiTwoCodeTest.cpp` of DIME read or write `cj.score`. The selections are in `ngram` now, in the rows `@#cj/code`. Compare the expected values of these tests with that place.

## 3. The build of DIME

`DIME.dll` compiles `src/lib.rs` with rustc and without Cargo. The library reads its version number from `include/lime_version.h`, so this build needs no value of Cargo. Add `include\lime_version.h` to `RustStoreInputs` in `RustStore.props`. Then a new version number starts a new build.

`LIME_OK` of `lime_core.h` has the name `LIME_TEXT_OK` now. DIME does not use it.

## 4. Functions that changed and that DIME does not call

`lime_convert_files`, `lime_merge_files` and `lime_package_write` have other parameters. The functions for the Array tables, for LIME 連打 and for the pairs of words are new. `lime_model_cj_rows` no longer moves a selected row. `lime_model_phrase_add` accepts a phrase of 2 to 8 characters with at least one Chinese character.
