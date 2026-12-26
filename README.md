# lime-core

lime-core is the shared Rust core for the [DIME](https://github.com/jrywu/DIME) and [LIME](https://github.com/lime-ime/limeime) input methods. It contains the language model store, the smart selection engine, and the desktop composition session. Each host application supplies the key events, the candidates from its dictionaries, the file locations, and the user interface.

DIME for Windows is the first client. DIME 2.0 has a commit of lime-core in the Git submodule `src/rust` and links the static library into `DIME.dll`. DIME 2.0 installers use the Rust session. DIME keeps the C++ project build for comparison. LIME 7 will use the core. The present version of the core is 0.7.0.

LIME macOS is planned. It lives in the limeime repository, and the LIME project is in charge of the app. DIME supports Windows only.

This repository contains no dictionary and no language model. The library contains the 繁簡 table, which is made from the data of OpenCC. The emoji data is a separate file in the repository, made from the data of Unicode and emojibase.

## Contents

| Path | Content |
|---|---|
| [src/lib.rs](src/lib.rs) | The crate root and the text test interface |
| [src/sqlite.rs](src/sqlite.rs) | The SQLite provider for each system |
| [src/model.rs](src/model.rs), [src/model_ffi.rs](src/model_ffi.rs) | The model store and its C interface |
| [src/dayi.rs](src/dayi.rs) | The Dayi table and its generated shortcuts in the LIME `dayi` table |
| [src/cj.rs](src/cj.rs) | The searches in the 倉頡 table `cj`, and the count of a selected row |
| [src/common.rs](src/common.rs), [src/common/schema.sql](src/common/schema.sql) | The common database of DIME and LIME: the tables and the upgrade |
| [scripts/build_common_seed.py](scripts/build_common_seed.py), [tests/test_common_seed.py](tests/test_common_seed.py) | The script that makes the supplied common database, and its tests |
| [scripts/build_artificial_model.py](scripts/build_artificial_model.py), [txt/artificial_model.sqlite](txt/artificial_model.sqlite), [tests/test_artificial_model.py](tests/test_artificial_model.py) | A small model for tests, the script that makes it from invented counts, and the check of the file |
| [scripts/build_quick_index.py](scripts/build_quick_index.py), [txt/artificial_model_quick.sqlite](txt/artificial_model_quick.sqlite) | The script that adds the index of 快拼 to a copy of the supplied `lime.db` or of a model, and the artificial model with this index |
| [src/converter.rs](src/converter.rs), [src/merge.rs](src/merge.rs) | The converter for old LIME learning, and the merge of a backup of the other product (feature `backup`) |
| [src/lime_files.rs](src/lime_files.rs), [src/progress.rs](src/progress.rs) | The C interface with file paths for LIME, and its progress and cancellation (feature `backup`) |
| [src/phrases.rs](src/phrases.rs), [src/phrases_ffi.rs](src/phrases_ffi.rs) | The phrases that the user adds, and their C interface for LIME |
| [src/next.rs](src/next.rs), [src/next/weighed.rs](src/next/weighed.rs), [src/uses.rs](src/uses.rs), [src/pairs.rs](src/pairs.rs) | The next words (聯想字), their order in DIME, their learning, and the pairs that the user deleted or added |
| [src/check.rs](src/check.rs), [src/failure.rs](src/failure.rs) | The checks of a package and the result codes (feature `backup`) |
| [src/maintenance.rs](src/maintenance.rs) | The lock for one backup, restore, or import at a time |
| [src/dbserver.rs](src/dbserver.rs), [src/dbserver_ffi.rs](src/dbserver_ffi.rs) | Backup and restore, and their C interface (feature `backup`) |
| [src/package.rs](src/package.rs) | The `.limedb` ZIP container and its manifest (feature `backup`) |
| [src/keys.rs](src/keys.rs), [src/codes.rs](src/codes.rs), [src/continuous.rs](src/continuous.rs), [src/table.rs](src/table.rs) | The read-only search for 連打 (feature `continuous`) |
| [src/ld.rs](src/ld.rs), [src/ld_ffi.rs](src/ld_ffi.rs), [src/typing.rs](src/typing.rs), [src/quick.rs](src/quick.rs), [include/lime_ld.h](include/lime_ld.h) | The 連打 search and 快拼 for LIME: the model, the learning file, and the table rows of the host, the typing session, and the C interface (features `backup` and `continuous`) |
| [src/learn.rs](src/learn.rs), [src/learn_ffi.rs](src/learn_ffi.rs), [include/lime_learn.h](include/lime_learn.h) | The learning for LIME, the exchange between the two learning files of iOS, and the C interface (features `backup` and `continuous`) |
| [scripts/evaluate_lime_ld.py](scripts/evaluate_lime_ld.py) | The script that runs the examples of LIME and measures the time and the memory with real files. The files are not in the repository. |
| [src/next.rs](src/next.rs), [src/next_ffi.rs](src/next_ffi.rs), [include/lime_next.h](include/lime_next.h) | The texts that can follow a committed text, and the C interface for LIME (features `backup` and `continuous`). DIME uses `lime_model_next` in `model.h`. |
| [src/pairs.rs](src/pairs.rs), [src/pairs_ffi.rs](src/pairs_ffi.rs), [include/lime_pairs.h](include/lime_pairs.h) | The decisions of the user about the pairs of the next words, and the C interface for LIME (features `backup` and `continuous`) |
| [scripts/evaluate_next_words.py](scripts/evaluate_next_words.py) | The script that compares the next words with the table `related` of LIME, and measures the time and the memory. The files are not in the repository. |
| [src/selection.rs](src/selection.rs), [src/selection_ffi.rs](src/selection_ffi.rs) | The selection graph and its C interface |
| [src/han.rs](src/han.rs), [src/han/table.rs](src/han/table.rs), [src/han/words.rs](src/han/words.rs), [include/lime_text.h](include/lime_text.h) | The 繁簡 conversion, its table, its words, and its C interface |
| [src/han/words.bin](src/han/words.bin), [scripts/build_han_words.py](scripts/build_han_words.py), [src/han/words.txt](src/han/words.txt), [tests/test_han_words.py](tests/test_han_words.py), [txt/han_words_examples.txt](txt/han_words_examples.txt) | The words of the 繁簡 conversion, the script that makes them from OpenCC, the rules of lime-core, the check with another converter, and examples with the right result |
| [scripts/build_han_table.py](scripts/build_han_table.py), [src/han/corrections.txt](src/han/corrections.txt), [tests/test_han_table.py](tests/test_han_table.py) | The script that makes the 繁簡 table from OpenCC, the accepted corrections, and the check with another converter |
| [scripts/download_file.py](scripts/download_file.py) | The download for the build scripts of the 繁簡 and emoji data. It repeats a failed download. |
| [scripts/build_hanconvert_text.py](scripts/build_hanconvert_text.py), [scripts/lime_values.py](scripts/lime_values.py), [tests/test_hanconvert_text.py](tests/test_hanconvert_text.py) | The script that makes the 繁簡 file with scores for LIME 6, the rules of the scores, and the tests |
| [src/han/scores.rs](src/han/scores.rs) | The same scores for an import in LIME 7, from the model file (feature `backup`) |
| [src/emoji.rs](src/emoji.rs), [src/emoji/data.rs](src/emoji/data.rs), [include/lime_emoji.h](include/lime_emoji.h) | The search for emoji, the check of the emoji data, and the C interface |
| [src/emoji/emoji.bin](src/emoji/emoji.bin), [scripts/build_emoji_data.py](scripts/build_emoji_data.py), [tests/test_emoji_data.py](tests/test_emoji_data.py), [txt/emoji_rows.txt](txt/emoji_rows.txt) | The emoji data for the hosts, the script that makes it, its test, and the same rows as text for the tests |
| [txt/emoji_flag_cases.txt](txt/emoji_flag_cases.txt) | The test list for the search of flags, and for 臺 and 祕. The tests of a host can use it too. |
| [txt/emoji_country_names.txt](txt/emoji_country_names.txt) | Other usual names in Taiwan for the flags of countries, for example 韓國. The library contains this list, and LIME 6 can read the file. |
| [txt/han_changes_android.txt](txt/han_changes_android.txt) | The characters whose conversion changes in LIME for Android |
| [src/ffi.rs](src/ffi.rs) | The types of the C interface for LIME |
| [src/session.rs](src/session.rs) | The composition edits and their C interface |
| [include/](include/) | The headers for C and C++ callers |
| [src/model/tests.rs](src/model/tests.rs), [src/dayi/tests.rs](src/dayi/tests.rs), [src/cj/tests.rs](src/cj/tests.rs) | The unit tests for the store and for the tables `dayi` and `cj` |
| [src/dbserver/tests.rs](src/dbserver/tests.rs), [src/dbserver/tests/safety.rs](src/dbserver/tests/safety.rs) | The backup tests and the safety test with several processes |
| [tests/binding.cpp](tests/binding.cpp) | A C++ client that loads the DLL and tests the text interface |
| [scripts/test_binding.ps1](scripts/test_binding.ps1) | The script that builds and runs all tests on Windows |
| [docs/LIME_CORE.md](docs/LIME_CORE.md), [docs/LIME_MACOS_PORT.md](docs/LIME_MACOS_PORT.md) | The core plan and the four-platform plan |
| [docs/LIME_CORE_DBSERVER.md](docs/LIME_CORE_DBSERVER.md) | The plan for backup and restore from before the work, with its state and the result of the restore safety test |
| [docs/LIME_CORE_LD_QP.md](docs/LIME_CORE_LD_QP.md) | 連打 (LD) and 快拼 (QP): the plan, the rules, the decisions, and the parts for LIME |
| [docs/LIME_CORE_EMOJI_FILTERS.md](docs/LIME_CORE_EMOJI_FILTERS.md) | The design of the emoji and of the fixed filter steps for LIME and DIME. The 繁簡 conversion, the emoji, and the scores for an import are finished. The key filter has no code yet. |
| [docs/LIME_LD_RESULTS.md](docs/LIME_LD_RESULTS.md) | The results of the search for LIME: differences, time, memory, and SQLite versions |
| [docs/LD_QP.md](docs/LD_QP.md), [txt/ld_qp_cases.json](txt/ld_qp_cases.json) | The LD and QP behavior of LIME today and the reference cases |

## C interface

All exported functions use the C calling convention and the `lime_` prefix. Text is UTF-16, and each length counts UTF-16 code units. The seven headers for LIME use UTF-8 with a length in bytes. `lime_text.h` also has a function for UTF-16, for DIME. The caller owns all input buffers and keeps them valid until the function returns. The functions catch a Rust panic and return an error value.

| Header | Language | Functions | Purpose |
|---|---|---|---|
| [lime_version.h](include/lime_version.h) | C | `lime_core_version` | The version of the library. A host compares it with `LIME_CORE_VERSION` when it starts. Each build has it. |
| [lime_core.h](include/lime_core.h) | C | `lime_text_create`, `lime_text_append`, `lime_text_copy`, `lime_text_release` | A test interface for handles, text buffers, and error codes. It returns the `LIME_` status codes. |
| [model.h](include/model.h) | C++ | `lime_model_open`, `lime_model_upgrade`, `lime_model_close`, `lime_model_valid`, `lime_model_begin`, `lime_model_end`, `lime_model_lookup`, `lime_model_scan`, `lime_model_free_rows`, `lime_model_generation`, `lime_model_add`, `lime_model_learn`, `lime_model_sync`, `lime_model_next`, `lime_model_next_typed`, `lime_model_next_picked`, `lime_model_emoji_open`, `lime_model_emoji_use`, `lime_model_emoji_recent`, `lime_model_scores_open`, `lime_model_dayi_state`, `lime_model_dayi_rule`, `lime_model_dayi_store`, `lime_model_dayi_rows`, `lime_model_dayi2_rows`, `lime_dayi2_table`, `lime_dayi2_table_free`, `lime_dayi2_table_rows`, `lime_dayi2_mark`, `lime_dayi2_key`, `lime_model_cj_ready`, `lime_model_cj_rows`, `lime_model_table_rows`, `lime_model_table_info`, `lime_model_phrase_add`, `lime_model_phrase_remove`, `lime_model_phrase_state`, `lime_model_phrase_list` | The model store. One `Model` owns one SQLite connection. Only one thread at a time can use it, also for `lime_model_close`. |
| [selection.h](include/selection.h) | C++ | `lime_graph_new`, `lime_graph_free`, `lime_graph_highest`, `lime_graph_fallback`, `lime_graph_build`, `lime_graph_extend`, `lime_graph_apply`, `lime_graph_first`, `lime_graph_menu`, `lime_graph_current_menu`, `lime_graph_learning`, `lime_session_recalculate` | The selection graph. It ranks candidates, finds segment boundaries, builds the correction menu, and selects the records to learn. |
| [session.h](include/session.h) | C++ | `lime_session_edit`, `lime_session_slot`, `lime_session_context`, `lime_session_begin`, `lime_session_finish` | The composition edits and the action identifiers. |
| [dbserver.h](include/dbserver.h) | C++ | `lime_backup_create`, `lime_restore_open`, `lime_restore_apply`, `lime_restore_close` | Backup and restore. Only a build with the feature `backup` exports these functions. |
| [lime_files.h](include/lime_files.h) | C | `lime_convert_files`, `lime_learning_settle`, `lime_learning_update`, `lime_merge_files`, `lime_related_update`, `lime_model_renew`, `lime_model_renew_with`, `lime_package_write`, `lime_scores_open`, `lime_scores_get`, `lime_scores_order`, `lime_scores_close` | Conversion, merge, and backup for LIME, and the scores for an import. The text is UTF-8. Needs the feature `backup`. |
| [lime_phrases.h](include/lime_phrases.h) | C | `lime_phrase_add`, `lime_phrase_block`, `lime_phrase_remove`, `lime_phrase_state`, `lime_phrase_list`, `lime_phrase_generation` | The phrases that the user adds or removes, for LIME. The text is UTF-8. Needs the feature `backup`. |
| [lime_ld.h](include/lime_ld.h) | C | `lime_sqlite_version`, `lime_ld_open`, `lime_ld_open_table`, `lime_ld_quick`, `lime_ld_limit`, `lime_ld_rows`, `lime_ld_search`, `lime_ld_key`, `lime_ld_before`, `lime_ld_backspace`, `lime_ld_results`, `lime_ld_pick`, `lime_ld_confirm`, `lime_ld_cancel`, `lime_ld_table_changed`, `lime_ld_end_input`, `lime_ld_close` | The 連打 search and the typing session, for LIME. The text is UTF-8. Needs the features `backup` and `continuous`. |
| [lime_learn.h](include/lime_learn.h) | C | `lime_ld_finish`, `lime_learn_batch`, `lime_learn_phrase`, `lime_learn_apply`, `lime_learn_free`, `lime_learn_transfer`, `lime_learn_take`, `lime_learning_forget_table`, `lime_learning_move`, `lime_learning_reset`, `lime_learning_restored`, `lime_learning_adopt`, `lime_learn_pair`, `lime_learn_place`, `lime_learn_word` | The learning, for LIME. The text is UTF-8. Needs the features `backup` and `continuous`. |
| [lime_next.h](include/lime_next.h) | C | `lime_next_open`, `lime_next_words`, `lime_next_close` | The texts that can follow a committed text, for LIME. The text is UTF-8. Needs the features `backup` and `continuous`. [DESIGN_NEXT_WORD.md](docs/DESIGN_NEXT_WORD.md) describes the order. |
| [lime_pairs.h](include/lime_pairs.h) | C | `lime_pair_remove`, `lime_pair_allow`, `lime_pair_clear`, `lime_pair_list` | The pairs that the user deletes, adds, or used, for LIME. The text is UTF-8. Needs the features `backup` and `continuous`. |
| [lime_text.h](include/lime_text.h) | C | `lime_han_convert`, `lime_han_convert_utf16`, `lime_han_convert_words`, `lime_han_convert_words_utf16` | The 繁簡 conversion of a text for the application, for LIME and DIME: with single characters, or with words. Each build has it. |
| [lime_emoji.h](include/lime_emoji.h) | C | `lime_emoji_open`, `lime_emoji_filter`, `lime_emoji_set_used`, `lime_emoji_search`, `lime_emoji_recent`, `lime_emoji_group`, `lime_emoji_close` | The search for emoji and the lists for a panel, for LIME and DIME. Each build has it. |

The four C++ headers declare their types in the `LimeStore` namespace. They use `wchar_t` for UTF-16 text, which is correct only on Windows.

### 繁簡 conversion

`lime_han_convert` changes a text before it goes to the application. The host gives it only the output. The search, the learning, and the context use the original text. The functions have no state, so each thread can call them. They need no file at run time.

`lime_han_convert_words` also knows words: 头发 becomes 頭髮, and 著作 stays 著作. The number of characters and the vocabulary do not change. [docs/DESIGN_HAN.md](docs/DESIGN_HAN.md#33-words) has the sources, the measurements, and the remaining errors.

The table has 3,078 pairs for 繁 to 簡 and 3,873 pairs for 簡 to 繁. Each pair turns one character into one character. All other characters do not change. No character of the BMP becomes a character outside the BMP, because many systems have no font for such a character. The table needs 55,608 bytes of read-only memory.

[scripts/build_han_table.py](scripts/build_han_table.py) makes the table from three files of OpenCC 1.4.2. Its header has the rules. The same input always gives the same bytes. To change a row, edit [src/han/corrections.txt](src/han/corrections.txt), and then run the commands below. The tests have the numbers of the accepted table, so change them too.

[scripts/build_han_words.py](scripts/build_han_words.py) makes the words from five files of OpenCC 1.4.2 and from the rules in [src/han/words.txt](src/han/words.txt). The words need 246,716 bytes of read-only memory.

[txt/han_check_official.txt](txt/han_check_official.txt) is a record of the check of 繁 to 簡 with the 通用规范汉字表 of China. [txt/han_official_variants.txt](txt/han_official_variants.txt) has the variants of that table that lime-core does not convert, with an opinion for each common one. [txt/han_check_common_words.txt](txt/han_check_common_words.txt) has the 簡 characters that no single 繁 result can make right in all common words.

```powershell
python -I scripts\build_han_table.py
python tests\test_han_table.py
python -I scripts\build_han_words.py
python tests\test_han_words.py
cargo test han::
```

The scripts and the Python tests read the OpenCC files from GitHub and check their SHA-256. To work without a network, give the scripts a folder with the source of OpenCC, and set `LIME_OPENCC` to this folder for the tests.

On one PC, a word of four characters needed less than 0.2 microseconds, 1,000 characters needed 11 microseconds, and 1,000,000 characters needed 12 milliseconds (x64, release build). With words, the numbers were 0.3 to 0.5 microseconds, 42 to 78 microseconds, and 42 to 80 milliseconds. No phone was measured. To measure again:

```powershell
cargo test --release measure_the_conversion -- --ignored --nocapture
```

**LIME 6** does not use the library. [scripts/build_hanconvert_text.py](scripts/build_hanconvert_text.py) makes one text file with the pairs of both directions and a score for each character. LIME 6 builds its database `hanconvertv2.db` from this file. The scores come from the language model of DIME, which is an input of the script. The model and the result are not in the repository. The header of the script has the format and the rules. `lime_values.py` is the same file as on the branch `jrywu/cangjie-tables`, which makes the 倉頡 and 注音 files of LIME.

**LIME 7** gets the same scores from the library. `lime_scores_open` reads the model file of the host one time and calculates them. The library has no scores. With the model of DIME, all 8,720 scores were equal to the file for LIME 6. The open needed 44 milliseconds on x64 and 66 milliseconds on x86. No phone was measured.

### Emoji

The host gives the bytes of [src/emoji/emoji.bin](src/emoji/emoji.bin) to `lime_emoji_open`. The library does not contain this file, and it opens no file. The data has all 1,914 emoji of Unicode Emoji 17.0 without skin tones, with an English and a Chinese name and the search words of both languages. The file has 281,297 bytes.

The host says which emoji the device can show (`lime_emoji_filter`), and it gives the recent emoji from its database (`lime_emoji_set_used`). The library then gives the emoji of a search, of a group, or of the recent page. [lime_emoji.h](include/lime_emoji.h) has the rules for the host.

[scripts/build_emoji_data.py](scripts/build_emoji_data.py) makes the file from one file of Unicode and two files of emojibase-data 17.0.0. It checks the SHA-256 of each file. The same input always gives the same bytes. The SHA-256 of `emoji.bin` is `ca1dcf900525a1b5e6ed4b6df2e23976773c8c935802d914978a281db8ba41bd`. After a change in the script, run these commands:

```powershell
python -I scripts\build_emoji_data.py
python tests\test_emoji_data.py
cargo test --features backup emoji::
```

The script and the Python test read the three files from the network. To work without a network, give the script a folder with these files, and set `LIME_EMOJI` to this folder for the test. The Rust tests compare the search with the search of SQLite in the same data, because LIME used it before (FTS4 on Android, FTS5 on the iPhone).

On one PC, the open needed 0.4 milliseconds, a search less than 8 microseconds on average, and the slowest search about 0.2 milliseconds (x64, release build). The session needs less than 1,000 bytes of memory. No phone was measured. To measure again:

```powershell
cargo test --release measure_the_emoji -- --ignored --nocapture
```

### Dayi table

The host parses its source table, generates the three-code shortcuts, and calls `lime_model_dayi_store` one time for each version of the source. The source rows are first, in source order. The generated shortcuts follow them. The call creates the LIME v105 `dayi` table, the `dayi_idx_code` index, and the `im` table if they are missing. It also creates the `dayi_idx_code3r` index and writes the two-key code to `code3r`. It writes all rows, the metadata, and the version in one transaction. If the stored version is the same, the call keeps the rows. It replaces a table with a `dime-dayi-` or `dime-shortcut-` version, and it keeps the nonzero scores and the rows that a user added. If a `dayi` table contains rows and has another version or no version, the call returns 0 and does not change the table. `lime_model_dayi_state` gives the same decision without a write. `lime_model_dayi_rule` compares only the rule number in `dime-dayi-N-`, so the host does not need its source text. An empty table always needs an import.

`lime_model_dayi_rows` calls a visitor for each match in source order. It searches an exact code, a shortcut, a code pattern with `*` and `?`, or a word. Only the shortcut search returns generated rows. The function returns 0 if the stored version is different or if it cannot read the table. The host must then ignore the visited rows and use its source table.

### 倉頡 table

The installed database supplies the rows of `cj`, and `lime_model_upgrade` copies them into a personal database that does not have this table. `lime_model_cj_ready` returns 1 if the table has rows. If it returns 0, the host can read the installed database.

`lime_model_cj_rows` calls a visitor for each match. `basescore` holds the supplied order. The number of selections by the user comes before `basescore`. It is `userscore` in the row of `ngram` with the context `@#cj/` and the code. The search `Supplied` and the search for a word do not use this number. 智慧選字 uses `Supplied`, so a selection from a list does not change its sentences.

A row with a `basescore` below 0 is an **added row**. The supplied table uses the value -1 for the codes that came later than the other ones. An added row never takes the place of another row:

- In a list for one code or for a pattern, the order of `basescore` puts it last.
- In the list `Codes`, which has the order of the codes, all added rows come after the other rows.
- `Supplied` leaves out an added row if the language model has its word and the code has another row. 智慧選字 could prefer this word.
- `Supplied` also leaves out an added Chinese character if the other rows of the code have none. For example, the code `xi` has 、. A phrase ends at this mark, and 广 in the same list would change this.

If the user selected the row, it has its usual place in the lists. `Supplied` does not look at the selections, so a count from LIME does not change a sentence.

A pair with the context `^#c/` and a code in `lime_model_learn` adds 1 to the number of selections of one row. This is one statement in the transaction of the learning. The host sends such a pair only for a character that the user selects from a list.

DIME 2.0 counted the selections in the column `score` of `cj`. `lime_model_upgrade` copies these numbers into `ngram`. The larger number counts, so a user can go back to DIME 2.0 and come again. This part needs no supplied database.

### Reverse lookup

The search for a word gives the codes that a program can show with the names of the keys. This rule is for every table:

- A code is left out if one of its keys has no name, and if the word has another code.
- A digit does not need a name. It shows itself, for example in the codes `w0` to `w9` of 行列.
- If each code of a word has a key without a name, all its codes stay, and the key shows itself.

The names are `imkeys` and `imkeynames` in the table `im`. The supplied 倉頡 tables do not have these rows, so the library uses the letters a to z for `cj`, `cj4`, `cj5`, `scj`, and `ecj`. If the names of another table are not known, or if the numbers of keys and names are different, all codes stay.

### Generation

The key `generation` in the table `metadata` is an integer. A restore and an import of the Dayi table change it in the same transaction as the data. A database without the key has generation 0.

`lime_model_begin` reads the generation in each read transaction. After a change it clears the cache, and a graph starts again at its next build. The host keeps the generation that `lime_model_generation` returns at the first read of a composition. It gives this value to `lime_model_learn` and `lime_model_add`. These functions compare it in the write transaction and return 0 if it is different. The value -1 accepts each generation.

### Common database

A common database has the tables of LIME version 105 and the model of DIME. Its `user_version` is 105, and `metadata` has `ngram_schema` 3. `ngram_data` is the version of the supplied model rows. The number 105 alone does not show that a database has a model.

`lime_model_upgrade` adds the LIME tables to a personal database of version 1, 2, or 3. It upgrades an old model first. It copies the supplied rows of each new table from the installed database. It keeps each existing table, all learning, and the `dayi` table of the user. Call this function from a worker. After a failure or a stop, the database is usable, and the host tries again later.

- The first transaction upgrades an old model. The second one creates the empty tables that get supplied rows. It writes their names into `unfinished_tables` in `metadata`.
- The rows come in parts of 4,000. Each part and the index of each table have their own short transaction. After each one, the step waits in the same way as the replacement of the model, so other processes can read and learn.
- The last transaction creates the tables without rows, writes the `im` rows, deletes `unfinished_tables`, and sets `user_version` to 105. Before this moment, the number stays 3. So no program uses a part of a table as a complete table.
- After a stop, the next call compares the rows of an unfinished table with the first supplied rows. If they are equal, it continues after them. If not, it fills this table again from the start. It never changes a table that is not in the list.
- A backup removes the unfinished tables from its copy. A restore and a merge complete the tables first.

In a virtual machine with a slow disk, the tables needed about 4 seconds, and the complete step with the replacement of the model needed 9 to 13 seconds. A reader found no lock during the tables in 13 of 18 runs without load. The other 5 runs had a longest lock of 337 to 1,208 ms, probably because one write to the disk was slow. With a busy disk, 8 runs had no lock. An earlier series with a busy disk had locks of 343 to 777 ms.

Then `lime_model_upgrade` compares `ngram_data`. If the installed database has a larger number, it replaces the supplied rows of `ngram` and `related`. A build without the feature `backup` does this too. But it leaves `related` if the user learned or changed a pair, or if a restore merged this table. The next call of a build with the feature replaces these rows. If there is nothing to do, the function only reads. If another process does the work, it returns 0 at once. It attaches the installed database for reads only, and it stops before the first change if SQLite finds damage in this file. SQLite does not find each wrong character or score. The function `lime_model_renew` in `lime_files.h` does the same for LIME.

- A supplied row has a value in `basescore`. The step never changes `userscore` and `customorder`.
- A row that the new model does not have goes away. If the user has data for this row, only the value in `basescore` goes away.
- After each write, the step waits two times as long as the write, but at least 15 ms and at most 1 second. So other processes can use the database most of the time on a slow disk too. All pauses together need less than about two minutes.
- SQLite writes zeros over the deleted rows (`secure_delete`). At the end, the step also overwrites the pages that were free before it. SQLite can leave a copy of a few rows in the unused part of a page. A package does not contain them, because `lime_backup_create` runs `VACUUM` on its copy.
- The step compares 4,000 rows at a time without a write lock, and then writes the differences in one short transaction. A stop leaves a mix of old and new scores. The next call continues, because `ngram_data` changes at the end.
- With 509,252 old and 618,487 new rows and 93,301 pairs, it took 5 to 6 seconds on one PC. The longest write transaction for `ngram` had about 30 ms. The longest wait was 63 ms for a read and 171 ms for learning. A slow disk was not measured.

[scripts/build_common_seed.py](scripts/build_common_seed.py) makes the supplied database. Its header explains the inputs. The table `dayi` is always empty in this file. [scripts/build_scj_scores.py](scripts/build_scj_scores.py) makes `src/merge/scj_scores.bin`.

### Maintenance lock

The file `maintenance.lock` in the folder of the database permits one backup, restore, or import at a time. On Windows, the holder opens it without sharing. Windows deletes it when the process ends. On macOS, the holder has an advisory lock on the open file. The system releases the lock when the process ends, and the file stays. Reads and learning do not use this lock. `lime_model_upgrade` also holds the file `database-update.lock`. A backup or a restore waits 5 seconds for the lock, and 15 seconds more during such an update. Then it returns `Updating`, and the user can try again after one minute. `lime_model_dayi_store` returns 0 if another task holds the lock.

### Backup and restore

The Cargo feature `backup` adds the functions of `dbserver.h`. The host gives the locations of the database, the safety backups, the settings files, and the user tables. It also gives the SHA-256 values of its supplied tables, so that a backup contains only tables of the user.

`lime_backup_create` copies the database with the backup function of SQLite and writes one `.limedb` file. The file is a ZIP file with a manifest, `databases/dime.sqlite`, the settings, and the tables. The file is not encrypted. No entry ends in `.db` or `.limedb`, because the table import of released LIME for iOS takes such an entry. The manifest has format 2. A restore also reads format 1. It takes the path of the database from the manifest, so it also accepts the earlier name `databases/dime.db`.

`lime_restore_open` copies the package to a temporary folder. It checks the ZIP structure, the manifest, the sizes, the hashes, and the database, and it upgrades an older database there. It does not change the profile. If a package for DIME lacks the supplied rows of the model, its copy gets them from the installed `lime.db`. Without this file, the restore refuses the package. `lime_restore_apply` writes a safety backup first. It then copies the checked database into the live `lime.db` through SQLite in one transaction. It does not replace a `lime.db` file that SQLite can read. After that, it replaces the settings and the tables. A callback reports the result of each part.

**A LIME backup is merged.** A restore also accepts the backup of released LIME, which has no manifest, and the LIME formats with the learning in `databases/learning.sqlite` or in `ngram` of `databases/lime.db`. It upgrades the live database first if necessary. The merge is one transaction, and the generation stays the same.

- Learned phrases and pairs of old LIME tables become rows of `ngram`. The largest score of a phrase counts. If the key `lime_learning` in `lime_core` has the same value as in the `metadata` of the learning, LIME converted the tables before. The restore then does not convert them again, because a deleted phrase would come back.
- From `ngram` of LIME, DIME takes the uses, the learned pairs, the added phrases, and the removed phrases. A package can have `ngram` in both files, with or without the supplied rows of a model. The larger number of uses counts, so a use never counts two times. The supplied rows of DIME stay.
- If one side added a phrase and the other side removed it, the newer decision wins. The table `phrase_time` has the times.
- The report names each table with rows that this version does not know, and the number of rows with a value in an unknown column.
- A table that DIME does not use goes into the database with all rows and its `im` rows. DIME also keeps `cj`, `cj5`, and `dayi` of a LIME user, as `lime_cj`, `lime_cj5`, and `lime_dayi`. Each DIME backup contains these tables, and LIME puts them back.
- The tables `cj` and `dayi` of DIME take the scores for the same code and word. `cj` also takes the learned rows of the user.
- A later backup adds its new rows, also rows with the score 0. If its table has another source, DIME takes the new table and keeps the learned rows of the old one.
- If the supplied rows of a table have scores, the lists `lime_score_base` and `lime_score_mark` show which rows changed. The library contains the supplied scores of `scj.limedb`. If the supplied scores are not known, the scores of the target stay.
- A comparison with the supplied rows of `related` finds the pairs of the user and the supplied pairs that the user edited. The library contains a list for each table that LIME supplies without a list: the table of LIME 6.1.38 (217 KB) and the table of `d9466e7` (362 KB). A list has parts of hashes and base scores, and no text. Each later table that we publish must carry its list: run `python -I scripts/build_related_base.py --into <database> <number>` as the last step ([build_related_base.py](scripts/build_related_base.py)). The number shows the age of the table: LIME 6.1.38 has 1, `d9466e7` has 2, and each later table needs a larger number. `lime_related_update` does not replace a table with an older one. `lime_related_update` refuses a supplied file that has no correct list and is not one of these two tables. For a table that was published without a list, make a list file with the same script, and add one line to `KNOWN` in [pairs.rs](src/merge/pairs.rs). An update writes the list of its table into `lime_related_base` of the database. If this list is missing, is damaged, or does not describe the rows, the library compares the rows with the known tables. It also finds a mix of two tables. If it is not certain who made a pair, the pair stays, also after later updates. `lime_related_update` gives new supplied rows to a LIME user and keeps the learned and edited pairs. The table also has marks for the edited and deleted pairs, because an update gives an edited pair a new number, and the number alone does not show the direction of the edit later. A merge of a backup does the same if the two sides have different tables. `lime_related_update` and `lime_model_renew` write the list at their first call. LIME must make this call before the user can edit a pair.
- `<table>_user` has the learning of a table that the user deleted. DIME keeps it.
- Settings of LIME have no effect.
- A second restore of the same package changes nothing.
- Each database of a package is alone in a new folder. If LIME copied its files during a change, the package has a rollback journal. SQLite gets this journal only after a check, and only for the private copy. A journal is refused if its end can have the name of another file, or if its header makes the database too large. The report names the journal.

The report has a line with `Part::Rows` for each table. It says "merged" only if the table took all rows. If not, the status is `Partial`, and the detail has the numbers and the reasons. Other numbers are only information, for example the supplied pairs of LIME, and the status stays `Done`. `dbserver.h` lists both kinds. In a test with a LIME database of 29 MB, the restore took 1.6 to 3.0 seconds with its safety backup. The longest read of another connection was 116 ms.

### Files of LIME

LIME gives the paths of private copies to the functions of [lime_files.h](include/lime_files.h). The functions work in the calling thread and close each file. The databases then have the journal mode DELETE, and no other file is next to them. After an error, LIME deletes the copies. A callback gets the progress and can stop the work, also in a long SQL statement. `merge_into_lime` and `convert` do the work. LIME converts first. `lime_merge_files` also converts first if the learning file is not converted, so the wrong order cannot bring back deleted phrases.

### Phrases of the user

A new phrase has 2 to 8 Chinese characters, each with its key. It is one row of `ngram`. The context is `@` and the keys. The mark is the number -1 in `customorder`. DIME 2.0 trial versions wrote 1 there, and such a row is also an added phrase. The mark -2 is a phrase that the user removed. The import order of Phrase.cin is only in rows with an empty context.

`lime_model_phrase_add` and `lime_phrase_add` write the mark and return the state before. `lime_model_phrase_remove` and `lime_phrase_remove` take it back and keep the scores. These functions accept each phrase of the list, also a phrase of an earlier version with one character or with punctuation. In the two-key mode, one newer correction of the same keys wins against an added phrase. The row then has the mark -3. The list still has the phrase, but the graph does not see it until the user selects or adds it again. A merge keeps a phrase that was added on one side.

`lime_phrase_block` removes a phrase for the user. The mark blocks the text for all keys and all input methods. 連打 and 智慧選字 do not offer it, also if the model or a table has it, and a use does not bring it back. Only an add does. 智慧選字 can still give the same characters one by one, because each of them is a normal choice.

The table `phrase_time` has the time of the last addition or removal of each phrase. LIME, DIME, and a merge write it. If the two sides of a merge have different decisions, the newer one wins. A decision without a time is from an earlier version and counts as older. With equal times, the removal wins. DIME 2.0 does not know the mark -2 and the table. It leaves such a phrase out of a merge ("unknown-mark"). An addition in DIME 2.0 has no time, so a removal in LIME 7 wins against it.

A computer with a wrong clock can write a time in the future. A merge keeps this time as it is. The next decision of the user about this phrase then gets a time one second later, so the same backup cannot win again. `v0.6.0` and `v0.6.1` counted a time in the future as the time of the merge, and the same backup could win again.

`Model::learn` clears the uses of the other words with the same keys. Thus the keys of each table start with their own prefix:

| Table of LIME | Method of DIME | Prefix |
|---|---|---|
| `phonetic` | `Phonetic` | None |
| `dayi` | `Dayi` | `#d/` |
| `dayi_two_key`, the two-key mode of `dayi` | `DayiTwoKey` | `#e/` |
| `array` | `Array` | `#a/` |
| `cj` | `Cangjie` | `#c/` |
| `custom` | `Other`, the own table of the user | `#g/` |
| Each other table, for example `cj5` | None | `#`, the name, and `/`, for example `#cj5/` |

The functions of [lime_phrases.h](include/lime_phrases.h) take the name of the table, and the list gives it back. They accept only the known names. They refuse a key with the prefix of another table. A merge, a backup, and the list keep the rows with an unknown prefix. The list gives an empty name for them. The converter for old LIME learning writes rows without keys, so these rows have no prefix.

### Safety backups

Each safety backup is a new file with the name `BeforeRestore-<date>-<time>.limedb`. A number follows the time if the name exists. A restore without a failed file keeps the newest five files. It deletes the older ones, but never the input of the restore. Another result deletes no file.

SQLite cannot copy a live database with a damaged header (error 11 or 26). In this case, the safety backup contains the bytes of the database file and of its `-wal` and `-journal` files. The restore then moves the damaged files away and gives the checked database the name `lime.db`. The restore stops with `DatabaseBusy` if an application has the damaged file open.

`lime_backup_create` refuses an output in the data folder, the settings folder, or the folder of the safety backups. It compares the identity of the folders, so a junction or a short name gives the same result.

Each task deletes the private files of interrupted tasks while it holds the maintenance lock. It deletes only these names: `staging-<process>-<number>` folders and `<name>.<process>.tmp` files of safety backups, tables, settings, and backups.

`lime_model_scan` returns a batch that owns its rows. Release each batch with `lime_model_free_rows`. Release each model with `lime_model_close` and each graph with `lime_graph_free`. Allocate and release each object in this library.

`lime_model_clear` and `lime_model_number` are for tests only. The library exports them only with the `model-tests` Cargo feature. The header declares them only when `LIME_UNIT_TESTING` is defined.

## Build

Install Rust 1.100.1 with [rustup](https://rustup.rs/) and the necessary Windows MSVC targets. A default build has no dependencies and does not use the network. The feature `backup` uses the crates in [Cargo.lock](Cargo.lock). Cargo downloads them for the first build with this feature.

```powershell
rustup toolchain install 1.100.1 --profile minimal
rustup target add x86_64-pc-windows-msvc i686-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
```

The output directory `target\x86_64-pc-windows-msvc\release` contains `lime_core.dll` and the static library `lime_core.lib`. A program that links the static library must also link `kernel32.lib`, `ntdll.lib`, `userenv.lib`, `ws2_32.lib`, `dbghelp.lib`, and `synchronization.lib`.

A host build system can also compile [src/lib.rs](src/lib.rs) directly with `rustc`. DIME does this from MSBuild. Use `--cfg feature="model-tests"` to include the test functions. The feature `backup` needs Cargo.

```powershell
rustc --edition 2024 --crate-name lime_core --crate-type staticlib --target x86_64-pc-windows-msvc src\lib.rs -o lime_core.lib
```

## Test

Run the Rust unit tests for each target. The second command includes the test functions of the store, backup, and restore.

```powershell
cargo test --target x86_64-pc-windows-msvc
cargo test --all-features --target x86_64-pc-windows-msvc
```

One test does random work with the two learning files of iOS. For a long run, set the number of sequences, and the start value of the first one:

```powershell
$env:LIME_LEARN_SEQUENCES = 4500; $env:LIME_LEARN_START = 1
cargo test --all-features random_work -- --nocapture
```

The safety test with a complete database is not in the default run. Set `LIME_TEST_SEED` to a copy of a `lime.db` file that the test can read. `LIME_TEST_RESTORES` and `LIME_TEST_STOPS` set the number of complete and stopped restores.

```powershell
$env:LIME_TEST_SEED = '<path>'
cargo test --release --features backup safety_with_the_supplied_database -- --ignored --nocapture
```

[txt/artificial_model.sqlite](txt/artificial_model.sqlite) is a supplied model with a few words. All counts in it are invented. LIME can use this file for tests on GitHub. [txt/artificial_model_quick.sqlite](txt/artificial_model_quick.sqlite) has the same rows and the index of 快拼. After a change in the script, make the files again:

```powershell
python scripts\build_artificial_model.py
python scripts\build_artificial_model.py --quick
python tests\test_artificial_model.py
```

The tests create their SQLite databases in the temporary directory and remove them. On Windows they need `winsqlite3.dll`, which is a part of Windows 10 and later. On macOS they use the SQLite library of the system.

[scripts/test_binding.ps1](scripts/test_binding.ps1) builds the library, runs the Rust tests, and runs the C++ client. It needs the MSVC C++ tools. The default run tests x64 and x86 in the debug and release profiles.

```powershell
scripts\test_binding.ps1
scripts\test_binding.ps1 -Architecture arm64,arm64ec
```

The ARM targets compile only. The script does not run their tests.

The tests that compare this core with the C++ implementation of DIME are in the DIME repository, because they include DIME headers and use the DIME language model.

## Supported targets

| Target | Status |
|---|---|
| `x86_64-pc-windows-msvc` | Built and tested |
| `i686-pc-windows-msvc` | Built and tested |
| `aarch64-pc-windows-msvc` | Built. Not run on ARM hardware. |
| `arm64ec-pc-windows-msvc` | Built. Not run on ARM hardware. |
| Android (4 architectures, API 25), iOS (device and simulator) | Compiled and linked in the workflow, with all features. The tests run in an Android 7.1 emulator (x86_64) and in the iOS simulator (arm64). Not run on a device. |
| macOS on arm64 and on Intel, macOS 13 or later | The tests of the same parts run in the workflow, on a newer macOS. The build for macOS 13 has no test on macOS 13. |
| Linux | The tests of the same parts as for Android run in the workflow. |

The minimum Windows version is Windows 10.

## What is Windows-only

The store, the selection engine, and the session compile for each target with SQLite: Windows, Apple systems, and, with the feature `backup`, Android and Linux. Only Windows has their C functions. LIME for macOS gets its own header later. For another target than Windows, the crate contains the text test interface and the functions of `lime_text.h` and `lime_emoji.h`. With the feature `backup`, it also contains the functions of `lime_files.h` and `lime_phrases.h`. With the features `backup` and `continuous`, it also contains the functions of `lime_ld.h` and `lime_learn.h`. The oldest SQLite that works is 3.34, and lime-core checks the version. The parts below are different on Windows or exist only there.

- [src/sqlite.rs](src/sqlite.rs) loads `winsqlite3.dll` from the Windows system directory. On Apple systems it links the system library. On Android and Linux it includes its own copy (`libsqlite3-sys`). The backup function of SQLite is only in the Windows part.
- [src/model.rs](src/model.rs) gives the first copy of a profile its name with `MoveFileW` on Windows, with `renamex_np` on Apple systems, and with a hard link on Linux. All of them fail if the name exists, so they never replace a file. Android does not permit a hard link in an app, so this function always fails there.
- [src/maintenance.rs](src/maintenance.rs) uses the share modes of Windows, and an advisory lock on the other systems.
- [src/dbserver.rs](src/dbserver.rs) and [src/files.rs](src/files.rs) use the share modes and the file attributes of Windows. They compile only there.
- The headers [model.h](include/model.h), [selection.h](include/selection.h), [session.h](include/session.h), and [dbserver.h](include/dbserver.h) are C++ headers. They use `wchar_t`, which has 16 bits only on Windows.
- [tests/binding.cpp](tests/binding.cpp) and [scripts/test_binding.ps1](scripts/test_binding.ps1) use the Windows API, MSVC, and PowerShell.

## Use in another project

Add the repository as a Git submodule and pin it to a tagged commit.

```powershell
git submodule add https://github.com/jrywu/lime-core.git <path>
git -C <path> switch --detach v0.7.0
git add .gitmodules <path>
```

## Documents

- [The architecture of lime-core](docs/ARCHITECTURE.md) describes the present structure, the state of each feature, and all other documents. Start there.
- [lime-core for DIME and LIME](docs/LIME_CORE.md) contains the plan for the Windows replacement, the common database, and the test evidence.
- [A shared Rust input engine for DIME and LIME](docs/LIME_MACOS_PORT.md) contains the plan for LIME macOS, Android, and iOS.

These documents record the completed work and the plan for the remaining work.

## Third-party notices

[src/selection.rs](src/selection.rs) is derived from the Manjusri framework of Yahoo! KeyKey. Yahoo! Inc. holds the copyright of that work and released it under a BSD license. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for the full notice. That file also contains the notice of OpenCC, whose data is in the 繁簡 table of each build, the notice of Unicode and emojibase for the emoji data, and the notices of the crates in a build with the feature `backup`.

A source distribution must keep this notice. A binary distribution that contains this library must also include this notice in its documentation or in other materials.

## License

lime-core uses the BSD 3-Clause License. See [LICENSE](LICENSE).
