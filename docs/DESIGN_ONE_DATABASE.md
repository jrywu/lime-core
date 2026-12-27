# One database: lime.db

This document describes `lime.db`, the one file of DIME and LIME: its format, the rules for its connections, the model in it, the package for a backup, and the merge. [ARCHITECTURE.md](ARCHITECTURE.md#11-one-core-one-model-one-database-one-learned-context) has the rule behind it. The [README](../README.md#common-database) has the upgrade in DIME.

## 1. The file

| Content | Place | Owner of the data |
|---|---|---|
| Tables of the input methods, `related`, `im`, `keyboard` | As in LIME version 105 | The supplier gives `basescore`. `score` has the uses of LIME 6 and of older versions. |
| Tables of the desktop programs: `array40`, `array_ext_b`, `array_ext_cd`, `array_ext_ej`, `array_shortcode`, `array_special`, `array_phrase`, `phonetic_symbol` | Each database has them. On a phone they have no rows. | Supplier |
| Model | `ngram`, column `basescore` | Supplier |
| Learning | `ngram`, columns `userscore` and `customorder` | User |
| Times of the added and removed phrases | `phrase_time` | User |
| Deleted and added pairs with their times | `pair_decision` ([design](DESIGN_NEXT_WORD.md#10-the-deleted-and-the-added-pairs)) | User |
| Index of 快拼 | `quick`, `quick_keys` | Supplier. It belongs to one version of the model. |
| Version numbers | `user_version` 105, `ngram_schema` 3, `ngram_data` in `metadata`. Section 1.1 has the fixed limits. | |

All products have this format. DIME does not use the index of 快拼, and it ignores the two tables. A row of `ngram` can have data of the supplier and of the user at the same time. So each function that deletes or copies learning must look at the columns.

### 1.1 The version numbers: a fixed limit

**`ngram_schema` always stays 3.** `user_version` stays 105 too.

The reason is DIME 2.0. It refuses a package if `ngram_schema` is above 3 in the manifest or in the database, or if the number of the tables is above 105. Then it asks the user to update DIME. So a larger number would stop each restore from LIME 7 into DIME 2.0.

**The number of the common schema.** Each database has the key `common_schema` in `metadata`. The value 1 says that the file has the tables of the desktop programs ([desktop.sql](../src/common/desktop.sql)). The value 2 says that the file has the one form of section 1.2. The value 3 says that the file also has the table `table_decision`.

- It tells which tables and which kinds of rows the file can have. `user_version` and `ngram_schema` do not tell this.
- A file without the key can lack these tables.
- A program that finds a larger number than its own must not refuse the file for this reason alone.

**How a new meaning gets into the file.** The table shows the effects of new content in a LIME package on a restore into DIME 2.0:

| New content | What DIME 2.0 does | Permitted? |
|---|---|---|
| A new table | It leaves the table out. If the table has rows, the report has its name. | Yes. This is the best way for data of the user. |
| A new column in a known table | It leaves the values out and reports the number of the rows. | Only if the row has the same meaning without the column |
| A row of `ngram` with a context that starts with `@` and with an unknown negative `customorder`, for example -4, and without `userscore` | It leaves the row out and reports it as `unknown-mark`. | Yes |
| A row of `ngram` with only `basescore` | It leaves the row out without a report, because these rows belong to the supplier. | Yes, for the model |
| A row of `ngram` with `userscore` above 0 | **It takes the row as a use, for each context, without a report.** | Only if the row counts uses, and DIME 2.0 can keep it without harm |
| A row of `ngram` with `customorder` above 0 | **It takes the row as an order or an added phrase, without a report.** | Only with the present meaning |
| A new key in `metadata` | It does not read the key and does not report it. | Yes, but not for data of the user |
| A view, a trigger, or a new virtual table | **It refuses the package.** | No |

So a new kind of row in `ngram` is not always left out. A new meaning of `userscore` or of a positive `customorder` needs a new table.

### 1.2 One form for each file

A new file and an updated file have the same tables, indexes, and names. The form is in [schema.sql](../src/common/schema.sql) and [desktop.sql](../src/common/desktop.sql), with `ngram`, its index `imported`, and `metadata`. `common_schema` 2 shows it.

**Who gives the form.** These functions give it to the file, each in one transaction. After a stop, the file has its old form, and the next call does the work.

| Program | Function |
|---|---|
| LIME | `lime_convert_files`, also for a file that was converted before. `lime_learning_update`, `lime_merge_files`, and `lime_model_renew` do it too. |
| DIME | `lime_model_upgrade` |

LIME calls `lime_convert_files` one time after each update of LIME and after each restore. If the file has the form, the function only reads.

**What changes in the file:**

- Each missing table comes without rows. Examples are `pair_decision`, `phrase_time`, and `lime_core`.
- Each missing index comes. If an old table has two rows with one code, a unique index is not possible, and the file stays without it.
- `related` has one index for each searched column: `related_idx_pword` for `pword`, and `related_idx_cword` for `cword`. LIME 6 looks for these two names and makes the index if a name is missing. Another index goes away only if it has the same one column, the same sort order, and no condition. Each other index stays.
- The tables `sqlite_stat1` to `sqlite_stat4` go away. They have the statistics of an old `ANALYZE`.
- No row of the user changes, and no table is written again.

**Two permitted differences.** Only a new copy of all rows could remove them, and they have no effect:

- The size of a page.
- The declared type of `basescore`. A new file has `integer`. An old table has `type integer`, or only `type` in `ecj` and `wb`. SQLite gives the first two the affinity INTEGER and the last one the affinity NUMERIC. Both store an integer as an integer, and sort and compare it in the same way. A test shows this.

**The key `related_rows` in `metadata` can be missing.** It is the number of the first rows of `related` that a supplier wrote. The builder of a supplied file writes it, because only the builder knows the number. If lime-core copies the supplied table `related` into a file, it also writes the key.

| Value | Meaning |
|---|---|
| 0 | The supplier wrote no pair. Each pair belongs to the user. This is correct for a new file of LIME 7. |
| A larger number | The first rows of the table, up to this number, are from the supplier. |
| No key | Not known. This is correct for a file from LIME 6. |

Without the key, lime-core compares the pairs with the lists of the supplied tables that it knows. If the file has the table `lime_related_base`, this list counts, and lime-core does not read the key. The readers are the upgrade, the renewal, and the merge in lime-core. No code of DIME or LIME reads the key. **LIME and DIME must not write the key into a file of a user.** The value 0 would say that the user made each supplied pair of LIME 6.

**Tables that exist only with their content.** They are not a part of the fixed form, because their existence has a meaning:

| Table | When it exists |
|---|---|
| `quick`, `quick_keys` | The file has a model with the index of 快拼. |
| `lime_related_base` | An upgrade or a renewal wrote the list of the supplied pairs. |
| `lime_score_base`, `lime_score_mark` | A merge wrote the known supplied scores. |
| `learn_*` | The exchange between the app and the keyboard of the iPhone uses them. |
| Other names with `lime_` | DIME keeps a table of LIME for the way back. |

**A file below version 105.** LIME 6 still upgrades its tables. If a table is there already, it does not fill the table. So such a file gets only the tables that LIME 6 does not know, the two indexes of `related`, and the number 1. After LIME 6 or LIME 7 raised it to 105, the next call gives it the full form.

**The number alone is no proof.** LIME 6 can work with the file and make its own indexes again. So the functions also look at the indexes of `related` and at `pair_decision`. A file with a number above 2 stays as it is.

### 1.3 The tables of the desktop programs

| Table | Content | Rows |
|---|---|---:|
| `array40` | 行列40. It has the columns of a LIME table, and 8 rows repeat a code and a word. | 14,738 |
| `array_ext_b`, `array_ext_cd`, `array_ext_ej` | The characters of 行列30 in the extensions B, C and D, and E to J of Unicode | 49,417, 4,985, 29,948 |
| `array_shortcode` | 簡碼: 930 codes with 10 places each | 9,300 |
| `array_special` | 特別碼 | 394 |
| `array_phrase` | 行列詞庫 | 60,368 |
| `phonetic_symbol` | The punctuation of 注音 | 1,141 |

- `position` counts the rows of one code from 1. The search uses it, because a merge or an export can change `_id`.
- In `array_shortcode`, the place is the selection key. So an empty place stays as a row with the word `⎔` (U+2394). The user cannot select it.
- All tables except `array40` have no score. They belong to the supplier, and the user cannot edit them.
- `im` has the version, the source, and the number of the rows of each table. The version starts with `lime-core-array-` or `lime-core-phonetic-symbol-`. lime-core replaces only a table with such a version, and never a table of the user.
- If the user removed a supplied table, its name is in the key `removed_tables` of `metadata`. An upgrade does not bring it back. The table `table_decision` has the time of each removal and each installation that the user made ([DESIGN_MERGE_SYNC.md](DESIGN_MERGE_SYNC.md), section 5.2).
- A phone shows each code of `im` as an input method. So a package has these tables without rows and without their rows in `im`. If a package has rows of `array_shortcode` or `array_special` that no program supplied, a phone keeps them without the rows in `im`.
- A database can have `array_special` without `position` from an old merge. A merge accepts this form, and the order of the rows gives the places.
- `array_phrase` serves only the 行列 input method. Its rows never go into `ngram`, `related`, the next words, or another input method.

## 2. How lime-core uses the file

| Part | What it does |
|---|---|
| 智慧選字, 連打, 快拼, next words | Each search is one short read transaction. One row of a word has the score of the model and the uses of the user. |
| Input tables | lime-core reads them itself. `lime_ld_open` can also take the rows from a callback of the host. |
| Learning | One transaction in `ngram`, for each product. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md) has the rules. |
| Reset | It takes the uses and the decisions away. It deletes only rows without a `basescore`. **It never deletes a row of the model.** |
| Conversion of LIME 6 | One transaction. `lime_core` keeps the state. |
| Merge | The larger number of uses counts, and the later decision, see section 6 |
| New model | It changes only `basescore`, and the index of 快拼, see section 5 |
| Scores for an import | It reads the model in one transaction |

## 3. One copy of SQLite

**All connections of one process to `lime.db` must be from the same copy of SQLite.** Android has its own SQLite, and lime-core has another copy inside. SQLite protects a file with locks that belong to the process. SQLite knows its own connections, but it does not know the ones of another copy. If one copy ends a read, the system also removes the locks of the other copy.

**Measured.** A program used SQLite 3.45.1 on Linux, which has the same kind of locks as Android. Two connections wrote in turn to one file, 600 rounds:

| | One copy | Two copies |
|---|---|---|
| Both start a write at the same time | Refused | **Possible** |
| Another process writes during an open write, mode DELETE | Refused | **Possible** after a read of the second copy |
| Result, mode DELETE | 600 writes, file correct | **File damaged** |
| Result, mode WAL | 600 writes, all there | 1,197 successful writes, **only 599 in the file** |

So the mode WAL does not help. It only hides the loss.

| Way | Judgment |
|---|---|
| **LIME uses the SQLite of lime-core** | **Selected.** One copy has all connections. LIME also gets the same version of SQLite on each phone. |
| lime-core uses the SQLite of the system through callbacks | Not possible on old phones. lime-core needs 3.34. The [documentation of Android](https://developer.android.com/reference/android/database/sqlite/package-summary) gives 3.9 for API 24, 3.32 for API 31 to 33, and 3.39 for API 34. LIME supports API 25. |
| Only one of them opens the file at a time | Not selected. Each key needs both. A mistake in one place damages the file. |

So no part of LIME on Android opens `lime.db` with the classes of `android.database.sqlite`, also not to read or to copy it. A copy of the live file without the backup function of SQLite is also forbidden, because the close of the file removes the locks.

On the iPhone and on macOS, LIME and lime-core both use the SQLite of the system. On Windows, only lime-core opens the file. So there is one copy too.

## 4. Files, processes, and the journal mode

**The iPhone has two files with one format.** The app and the keyboard are two programs. Two facts prevent one common live file:

- Without Full Access, the keyboard cannot write into the folder that both can read.
- iOS can stop a program that holds a lock on a file in this folder. So the file of the keyboard is in its private folder.

| | File of the app | File of the keyboard |
|---|---|---|
| Content | Tables, model, learning | Tables, model, learning |
| Backup | Yes. It is the only file that the user sees. | No |
| With Full Access | Gets the learning of the keyboard | Sends its learning, and takes the changes of the app |
| Without Full Access | Does not get the learning | Learns in its own file, and takes the changes of the app. It sends its learning after the user gives Full Access. |

The exchange has only the rows of the user, and it changes no `basescore`. [DESIGN_LD_QP.md](DESIGN_LD_QP.md#52-the-two-files-on-the-iphone) describes it. Android, macOS, and Windows have one file.

**The journal mode.** lime-core works with the modes DELETE and WAL, and it does not change the mode of the live file. DIME uses the mode DELETE. There, a write waits for the end of a search. One search is short, and a busy write can try again.

- On Apple systems, no connection opens `lime.db` only for reading while another connection of the same process writes. All connections of one process use the lock of the first reader. If this reader opened the file only for reading, the write fails at once with the error 10. lime-core opens the file for reading and writing with `query_only`.
- After a change from WAL to DELETE, the SQLite of Apple leaves an empty file `-wal` and a file `-shm`. They have no data, and lime-core accepts them.
- Without write access to the folder, a file in the mode WAL is only readable while its files `-wal` and `-shm` are there.

## 5. The model in the file of the user

**First installation:** LIME copies the supplied `lime.db`.

**Update from LIME 6:** the file has the tables and no model. A worker adds the rows of `ngram` in short transactions. During this work, the sessions use the model of the supplied file, see section 5.1. `ngram_data` gets its number at the end, so a stopped update continues at the next start.

**The number of the model:** `ngram_data` in `metadata` is a whole number. A file without it has the number 0. Each release with another model gets a larger number, because an update compares only this number. The number does not change `user_version` or `ngram_schema`. `scripts/build_common_seed.py` writes it.

**New version of the model:** `lime_model_renew` compares 4,000 rows at a time and writes only the differences. DIME uses the same code.

- It never changes `userscore` and `customorder`.
- A supplied row that is not in the new model goes away. If the user has data for it, only its `basescore` goes away.
- There are many short transactions. In a test, one statement for all rows held the lock for about 3 seconds, and the learning waits only 1 second for it.
- A stop leaves old and new scores together. Each search can use them. The next call continues.
- **The index of 快拼 changes with the model.** During the change, the index and the model do not agree. So the first transaction marks the index as not valid, and the session gives 連打 without 快拼. After the last model rows, the step replaces the index in the same way and removes the mark.

**Measured on one PC** (603,371 model rows, supplied file 25.8 MB, release build):

| | Time | Longest write | Size of the file | Additional space |
|---|---|---|---|---|
| New model, 5 %, 30 %, or 100 % of the rows changed | 5.1 to 5.4 s with the pauses | About 30 ms, in another measurement | 0.3 to 0.4 MB more | Journal: 0.17 MB at most |
| Model into a LIME 6 file | 7.8 s without pauses, 151 writes | 71 ms | 4.1 MB to 23.7 MB | |

The learned word, the used word, and the removed row of the test were correct after the renewal. The index of 快拼 needs about 4 MB more. It was not in this measurement.

### 5.1 The first model: the sessions read the supplied file

The work on the first model takes some seconds on a PC and can take longer on a phone. The user types during this time. The supplied file has the same model, so the sessions read it there.

**The way.** `lime_model_renew` writes the key `model_file` into `metadata` of the live file before its checks. The value is the number of the model and the path of the supplied file. A session that finds this key attaches the supplied file. Temporary views then show the rows of the user from the live file and the other rows from the supplied file. Each statement of the search stays the same. The transaction that writes `ngram_data` also removes the key, and the next search reads only the live file.

**The key exists only while the first model is incomplete.** During a change from an older complete model, each session keeps the older model as before.

**A session checks the file each time it attaches it.** These cases are no error, and the session works without a model until the end of the work:

- The file is missing, or this process cannot open it.
- The file has no complete model, or the number of the model is not the number in the key.
- A page of the file is damaged. The search that finds it starts again without the file.

**A correction of a word needs an answer.** `lime_learning_move` asks if the model has the old word. If the supplied file is missing, not readable, or another one, the function returns an error and changes nothing.

**After an error or a stop,** the key stays, and the next call continues. If the supplied file or the live file is not usable, `lime_model_renew` removes the key.

**The supplied file is only read.** SQLite opens it with `mode=ro` and `immutable=1`. So it makes no journal and no lock beside the file, and the folder needs no write permission.

**Privacy.** The path can contain the name of a user. No message and no package has it. These functions remove it: `lime_package_write` in the copy, `lime_learning_restored`, and `lime_merge_files`. `lime_convert_files` removes it if the file does not exist on the device. SQLite writes zeros over the removed row.

**The size of a part follows the disk.** This is only for the first model of LIME. DIME, and each update of an older model, keep 4,000 rows and their pauses.

| Rule | Value |
|---|---|
| First part | 4,000 rows |
| A write is faster than 20 ms | The next part has two times the rows, 20,000 at most. |
| A write is slower than 50 ms | The next part has half of the rows, 500 at least. If a smaller part does not help, the size goes back. |
| Pause after a write | The time of the write, 5 ms at least and 1 s at most |

**Measured on one PC** (release build, file of LIME 6.1.38, the search asks again after 80 ms): the open session has the model 0.1 to 0.7 s after the start of the call. The work takes 3 to 4 s with this typing. The longest search takes 102 ms, and 124 ms without the time between the searches. These times contain the search itself, which takes 1 to 25 ms after the work. One wait for the file ends after 100 ms, but a search can wait two times.

**Space.** The supplied file stays in the application, and the live file is a second copy. On the iPhone, the supplied file and two live files need about 75 to 85 MB. This is an estimate from the sizes above.

## 6. The package

A LIME 7 package has one `lime.db`, the settings, and the manifest. **It has no `learning.sqlite` and no supplied model rows.** `ngram` in the package has only the rows with data of the user, without `basescore`.

| Source | Target | What the restore does |
|---|---|---|
| LIME 7 | LIME 7, all platforms, full restore | It replaces the data of the user. The supplied rows come from the installation. |
| LIME 7 | LIME 7, all platforms, `lime_merge_files` | It joins the learning, the decisions, and the tables of two devices. If each device merges the package of the other one, both have the same data. |
| LIME 7 | DIME 2.0 | It merges `ngram`, `phrase_time`, and the tables. The model of DIME stays. The next words of DIME also use the pairs that the user deleted or added in LIME. |
| DIME 2.0 | LIME 7 | It merges the rows with data of the user from the complete database in the package. It ignores the model rows of the package. |
| DIME 2.0 | DIME 2.0, `lime_restore_apply` | It replaces the database. |
| DIME 2.0 | DIME 2.0, `lime_restore_merge` | It joins the learning, the decisions, and the kept tables of LIME. The model, the supplied tables, the table files, and the settings of the target stay. |
| LIME 6 | LIME 7, `lime_merge_files`, and DIME 2.0 | It converts the scores of the tables into `ngram`. |

**Backup files.** `lime_package_write` never replaces a file. Windows uses a move that fails if the destination exists. macOS, iOS, Linux and Android 11 use a rename with the same rule. Where a system or a volume does not have it, the function uses a hard link. Android before version 11 has neither. There the function first makes an empty file with the destination name, and only one program can get this name. Then the rename replaces the empty file. A stop can leave the empty file. A program that writes into this file directly before the rename can lose its data, so give a name that no other program uses. See `publish` in [lime_files.rs](../src/lime_files.rs).

**The journal mode.** A database in a package always has the mode DELETE, also if the live file has the mode WAL.

Rules for each merge:

- **Uses:** the larger number counts. So the second restore of the same package changes nothing. A sum would count the same use two times.
- **Added and removed phrases, deleted pairs:** the later time wins. With equal times or without times, the removal wins. So two devices always get the same result.
- **After a reset of the learning:** the old scores in the tables stay in the file. `lime_core` keeps them as a base in the key `lime_reset`, and only the part above the base counts as learning.
- **Two versions of the model:** the merge takes only `userscore`, `customorder`, and the times. It never takes `basescore`. A word that is supplied on one side only becomes a learned word on the other side.
- **Converted tables:** if `lime_core` and `metadata` of the package have the same value `lime_learning`, the scores of the old tables are already in `ngram`. The restore does not read them again. Otherwise a deleted phrase comes back.
- **Supplied tables of 行列 and 注音:** a LIME target without the table takes it with its `im` rows. If both sides have it, the rows of the user travel, also between two supplied versions. DIME keeps its own table in each slot. It keeps the table of LIME under its second name, for example `lime_phonetic`, only if it has a row that the user added or scored.
- **The place of a new row:** no present row moves. With the same source, a new row gets the place of its `basescore`. With another source, it goes behind all rows of its code.
- **The common file of DIME:** `lime_backup_create_with` with the option `SharedFile` leaves the supplied model rows out and keeps the supplied tables `array`, `array_shortcode`, `array_special` and `phonetic`. The usual backup of DIME has the model rows and not these tables.
- **A LIME package never has the product name DIME.** DIME restores a package of DIME completely, and it merges a package of LIME. If a package for DIME lacks the model rows, DIME takes them from its installed file.

`lime_merge_files` also reads the backups of LIME 6, and the packages of the test versions of LIME 7, which had the learning in `learning.sqlite`. DIME and LIME read them with the same code, [lime_package.rs](../src/lime_package.rs), and nothing is lost. The tests in [merge_backups.rs](../src/dbserver/tests/merge_backups.rs) do each direction of a merge.

**One limit for LIME 6.** LIME 6 keeps no time for a deleted pair. So a pair that the target uses or added stays, and each other deleted pair of the backup goes away. The places of deleted pairs that the model of the target does not have are not kept, so a later model can show such a pair.

## 7. The way back to LIME 6

`user_version` stays 105, and the tables of LIME 6 keep their form. So LIME 6 can read the tables, and it knows nothing about `ngram`.

- The scores of the characters and the pairs in `related` stay.
- Phrases that only `ngram` has are not visible in LIME 6. A new update to LIME 7 or a restore of the package in LIME 7 brings them back.
- **Tested:** the package has the names, the version, the columns, and the rows that the restore code of LIME 6.1.38 needs on Android and iOS. If the user types in LIME 6 after that, LIME 7 later takes the new uses, and the phrases from before are still there. The test is `lime_6_can_restore_a_package_and_come_back`.
- **Limit:** the tests check the format. They do not run the application LIME 6 on a phone.

## 8. Tests

| File | Content |
|---|---|
| [src/common/tests.rs](../src/common/tests.rs) | The form of the file, the upgrade, and old files |
| [src/renew/tests.rs](../src/renew/tests.rs), [src/first_model/tests.rs](../src/first_model/tests.rs) | A new model with a stop at each write, the index of 快拼, and the sessions during the first model |
| [src/lime_files/tests.rs](../src/lime_files/tests.rs) | The package in each direction of section 6, also two times and with two versions of the model, and the way back to LIME 6 |
| [src/merge/tests.rs](../src/merge/tests.rs), [src/converter/tests.rs](../src/converter/tests.rs) | The merge and the conversion of LIME 6 |
| [src/learn/tests/](../src/learn/tests/) | The learning in a file with a model, the reset, and random work with two files |
