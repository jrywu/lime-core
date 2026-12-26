# One database for LIME 7

This document describes how LIME 7 on Android, the iPhone, and macOS gets one `lime.db`, as DIME 2.0 has it. It is a design for `v0.8.0`. No version has the code yet. The rule behind it is in [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner).

**Open for the owner:** on the iPhone, the app and the keyboard each have an own `lime.db` with the same format (section 4). Nobody writes code for the exchange between them before the owner says yes.

## 1. The file

| Content | Place | Owner of the data |
|---|---|---|
| Tables of the input methods, `related`, `im`, `keyboard` | As in LIME version 105 | The supplier gives `basescore`. The user gives `score`. |
| Tables of the desktop programs: `array40`, `array_ext_b`, `array_ext_cd`, `array_ext_ej`, `array_shortcode`, `array_special`, `array_phrase`, `phonetic_symbol` | Each database has them. On a phone they have no rows. | Supplier |
| Model | `ngram`, column `basescore` | Supplier |
| Learning | `ngram`, columns `userscore` and `customorder` | User |
| Times of the added and removed phrases | `phrase_time` | User |
| Deleted and added pairs with their times | `pair_decision` ([design](DESIGN_NEXT_WORD.md#10-the-deleted-and-the-added-pairs-v080)) | User |
| Index of 快拼 | `quick`, `quick_keys` | Supplier. It belongs to one version of the model. |
| Version numbers | `user_version` 105, `ngram_schema` 3, `ngram_data` in `metadata`. Section 1.1 has the fixed limits. | |

This is the schema of DIME 2.0. DIME does not use the index of 快拼, and it ignores the two tables. A row of `ngram` can have data of the supplier and of the user at the same time. So each function that deletes or copies learning must look at the columns.

### 1.1 The version numbers: a fixed limit

**`ngram_schema` stays 3 in `v0.8.0` and in each later version.** The coordinator decided this on 2026-12-25. `user_version` stays 105 too.

The reason is DIME 2.0 (lime-core `ddc733a`). It refuses a package if `ngram_schema` is above 3 in the manifest or in the database, or if the number of the tables is above 105. Then it asks the user to update DIME. So a larger number stops each restore from LIME 7 into DIME 2.0.

**A new number for the common schema.** Each database has the key `common_schema` in `metadata` from `v0.8.0` on. The first value is 1: the file has the tables of the desktop programs ([desktop.sql](../src/common/desktop.sql)). An upgrade, `lime_convert_files`, and `lime_model_renew` add the missing tables and the number. The value 2 is from `v0.8.6` on: the file has the one form of section 1.2.

- It tells which tables and which kinds of rows the file can have. `user_version` and `ngram_schema` do not tell this.
- A file without the key has the form of DIME 2.0.
- DIME 2.0 does not read the key. A program that finds a larger number than its own must not refuse the file for this reason alone.

**How a new meaning gets into the file.** We read these effects in the code of `ddc733a`. They are for a restore of a LIME package into DIME 2.0:

| New content | What DIME 2.0 does | Permitted? |
|---|---|---|
| A new table | It leaves the table out. If the table has rows, the report has its name. | Yes. This is the best way for data of the user. |
| A new column in a known table | It leaves the values out and reports the number of the rows. | Only if the row has the same meaning without the column |
| A row of `ngram` with a context that starts with `@` and with a new negative `customorder`, for example -4, and without `userscore` | It leaves the row out and reports it as `unknown-mark`. | Yes |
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

## 2. What changes in lime-core

| Part | Today | In `v0.8.0` |
|---|---|---|
| Session of 連打, next words | They open an unchangeable model file and the learning file, and join the two rows of each text. | They open `lime.db` for reading and read one row. Each search is one short read transaction, as in DIME. |
| Learning | Writes `learning.db`. | Writes `ngram` in `lime.db`, as DIME does. |
| Reset | Deletes all rows of `ngram`. | Sets `userscore` to 0 and `customorder` to null. It deletes only rows without a `basescore`. **It never deletes a row of the model.** |
| Phrases, times, block | Work on a file with `ngram`. | The same code. The tests need a file with a model. |
| Conversion of old tables | Two files with one identity | One file and one transaction. The state in `lime_core` stays. |
| Merge | `merge_model` and `merge_tables` for DIME, and a second way for LIME | One way for both |
| Renewal of the model | `lime_model_renew` exists. It does not change the index of 快拼. | It also replaces the index. |
| Package | `lime.db` and `learning.sqlite` | One `lime.db` (section 6) |
| Scores for an import | Reads the model file as unchangeable. | Reads `lime.db` in one transaction. |

**The interface changes one time.** The parameters `model` and `learning` become one parameter for the database. The functions for keys, picks, lists, and phrases keep their form. The rows of the tables can still come from the callback of LIME in the first step.

## 3. Android: one copy of SQLite

Android has its own SQLite, and lime-core has another copy inside. SQLite protects a file with locks that belong to the process. SQLite knows its own connections, but it does not know the ones of another copy. If one copy ends a read, the system also removes the locks of the other copy.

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

**How.** The library exports the functions of its SQLite, and LIME gets a Java layer with the classes of `android.database.sqlite`. SQLite supplies such a layer for Android. Ten Java files of LIME use the present classes. No part of LIME can open `lime.db` with the classes of the system after this change. A copy of the live file without the backup function of SQLite is also forbidden, because the close of the file removes the locks.

**To check first:** the search in the emoji tables, the sort order of texts, and the size of the application.

## 4. The iPhone and macOS

LIME and lime-core both use the SQLite of the system. So one process has one copy, and two connections are safe. We read this in the code and did not test it on a phone.

**Two processes on the iPhone.** The app and the keyboard are two programs. Two facts prevent one common live file:

- Without Full Access, the keyboard cannot write into the folder that both can read.
- iOS can stop a program that holds a lock on a file in this folder. LIME decided for this reason that the file of the keyboard is in its private folder.

So the proposal is one format with two files. This is the point that the owner must decide:

| | File of the app | File of the keyboard |
|---|---|---|
| Content | Tables, model, learning | Tables, model, learning |
| Backup | Yes. It is the only file that the user sees. | No |
| With Full Access | Gets the learning of the keyboard. | Sends its learning, and takes the changes of the app. |
| Without Full Access | Does not get the learning. | Learns in its own file, and takes the changes of the app. It sends its learning after the user gives Full Access. |

The present exchange has tests for each stop. It can stay with these changes: it reads only rows with data of the user, it changes no `basescore`, and the copy that the app gives to the keyboard has only the rows of the user.

**macOS** has one process and one file.

**The journal mode.** DIME and Android use the mode DELETE. The iPhone keeps the mode WAL until LIME measures the mode DELETE there. lime-core works with both and does not change the mode of the live file.

- No connection opens `lime.db` only for reading while another connection of the same process writes. On Apple systems, this write fails.
- After a change from WAL to DELETE, the SQLite of Apple leaves an empty file `-wal` and a file `-shm`. They have no data, and lime-core accepts them.
- Without write access to the folder, a file in the mode WAL is only readable while its files `-wal` and `-shm` are there.

## 5. The model in the file of the user

**First installation:** LIME copies the supplied `lime.db`.

**Update from LIME 6:** the file has the tables and no model. A worker adds the rows of `ngram` in short transactions. During this work, the sessions use the model of the supplied file, see section 5.1. `ngram_data` gets its number at the end, so a stopped update continues at the next start.

**New version of the model:** `lime_model_renew` compares 4,000 rows at a time and writes only the differences. DIME uses the same code.

- It never changes `userscore` and `customorder`.
- A supplied row that is not in the new model goes away. If the user has data for it, only its `basescore` goes away.
- A stop leaves old and new scores together. Each search can use them. The next call continues.
- **The index of 快拼 is new in this step.** During the change, the index and the model do not agree. So the first transaction marks the index as not valid, and the session gives 連打 without 快拼. After the last model rows, the step replaces the index in the same way and removes the mark.

**Measured on one PC, not on a phone** (603,371 model rows, supplied file 25.8 MB, release build):

| | Time | Longest write | Size of the file | Additional space |
|---|---|---|---|---|
| New model, 5 %, 30 %, or 100 % of the rows changed | 5.1 to 5.4 s with the pauses | Not measured here. Earlier: about 30 ms | 0.3 to 0.4 MB more | Journal: 0.17 MB at most |
| Model into a LIME 6 file | 7.8 s without pauses, 151 writes | 71 ms | 4.1 MB to 23.7 MB | Not measured |

The learned word, the used word, and the removed row of the test were correct after the renewal. The index of 快拼 needs about 4 MB more. It was not in this measurement.

### 5.1 The first model: the sessions read the supplied file

The work on the first model takes some seconds on a PC and can take longer on a phone. The user types during this time. The supplied file has the same model, so the sessions read it there.

**The way.** `lime_model_renew` writes the key `model_file` into `metadata` of the live file before its checks. The value is the number of the model and the path of the supplied file. A session that finds this key attaches the supplied file. Temporary views then show the rows of the user from the live file and the other rows from the supplied file. Each statement of the search stays the same. The transaction that writes `ngram_data` also removes the key, and the next search reads only the live file.

**The key exists only while the first model is incomplete.** During a change from an older complete model, each session keeps the older model as before.

**A session checks the file each time it attaches it.** These cases are no error, and the session works without a model until the end of the work:

- The file is missing, or this process cannot open it.
- The file has no complete model, or the number of the model is not the number in the key.
- A page of the file is damaged. The search that finds it starts again without the file.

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

**Measured on one PC, not on a phone** (release build, file of LIME 6.1.38, the search asks again after 80 ms): the open session has the model 0.1 to 0.7 s after the start of the call. The work takes 3 to 4 s with this typing. The longest search takes 102 ms, and 124 ms without the time between the searches. These times contain the search itself, which takes 1 to 25 ms after the work. One wait for the file ends after 100 ms, but a search can wait two times. The times on a phone are not known.

**Space.** The supplied file stays in the application, and the live file is a second copy. On Android this is about the same as today, because the model file is also a copy. On the iPhone, the supplied file and two live files need about 75 to 85 MB. This is an estimate from the sizes above.

## 6. The package

A package has one `lime.db`, the settings, and the manifest. **It has no `learning.sqlite` and no supplied model rows.** `ngram` in the package has only the rows with data of the user, without `basescore`. DIME 2.0 reads such a package from its first release. The change for this is in work on another branch.

| Source | Target | What the restore does |
|---|---|---|
| LIME 7 | LIME 7, all platforms, full restore | It replaces the data of the user. The supplied rows come from the installation. |
| LIME 7 | LIME 7, all platforms, `lime_merge_files` | It joins the learning, the decisions, and the tables of two devices. If each device merges the package of the other one, both have the same data. |
| LIME 7 | DIME 2.0 | It merges `ngram`, `phrase_time`, and the tables. The model of DIME stays. DIME 2.0 does not use `pair_decision`. |
| DIME 2.0 | LIME 7 | It merges the rows with data of the user from the complete database in the package. It ignores the model rows of the package. |
| LIME 6 | LIME 7, DIME 2.0 | It converts the scores of the tables into `ngram`. |
| Test version of LIME 7 with `learning.sqlite` | DIME 2.0 | The old way stays for reading. `lime_merge_files` gives `LIME_SAME_PRODUCT` for such a package. |

**The journal mode.** A database in a package always has the mode DELETE, also if the live file has the mode WAL.

Rules for each merge:

- **Uses:** the larger number counts. So the second restore of the same package changes nothing.
- **Added and removed phrases, deleted pairs:** the later time wins. With equal times or without times, the removal wins. So two devices always get the same result.
- **After a reset of the learning:** the scores in the tables stay, because they give the order of the words. `lime_core` keeps them as a base in the key `lime_reset`, and only the part above the base counts as learning.
- **Two versions of the model:** the merge takes only `userscore`, `customorder`, and the times. It never takes `basescore`. A word that is supplied on one side only becomes a learned word on the other side.
- **Converted tables:** if `lime_core` and `metadata` of the package have the same value `lime_learning`, the scores of the old tables are already in `ngram`. The restore does not read them again. Otherwise a deleted phrase comes back.
- **A LIME package never has the product name DIME.** DIME restores such a package completely. Without model rows, DIME then has no model. A test with the core of DIME 2.0 showed this.

## 7. From the three files of the test versions

1. LIME closes all sessions and calls `lime_learning_settle` for `learning.db`.
2. lime-core adds the model rows to `lime.db`, as in section 5.
3. One transaction merges the learning, the times, and the state of the conversion from `learning.db` into `lime.db`, and writes that the move is complete.
4. LIME deletes `learning.db` and the model file only after this step. A stop before it repeats the merge, and the result is the same.

On the iPhone, the keyboard sends its waiting entries first. This part waits for the decision of the owner.

## 8. The way back to LIME 6

`user_version` stays 105, and the tables of LIME 6 keep their form. So LIME 6 can read the tables, and it knows nothing about `ngram`.

- The scores of the characters and the pairs in `related` stay.
- Phrases that only `ngram` has are not visible in LIME 6. A new update to LIME 7 or a restore of the package in LIME 7 brings them back.
- **Tested in lime-core:** the package has the names, the version, the columns, and the rows that the restore code of LIME 6.1.38 needs on Android and iOS. If the user types in LIME 6 after that, LIME 7 later takes the new uses, and the phrases from before are still there. The test is `lime_6_can_restore_a_package_and_come_back`.
- **Not tested yet:** the application LIME 6 itself on a phone. LIME does this test.

## 9. Journal mode

All products use the mode DELETE, as DIME does. LIME on the iPhone uses WAL today and must change it. In the mode DELETE, a write waits for the end of a search. One search is short, and a busy write can try again. If a measurement on a phone shows a problem, this decision comes back to the owner.

## 10. Order of the work

| Step | lime-core | LIME |
|---|---|---|
| 1 | Reset, learning, and phrases in a file with a model | Android: the Java layer on the SQLite of lime-core |
| 2 | Session and next words on the live file | Call the update of the model in a worker |
| 3 | Renewal with the index of 快拼, and the model into a LIME 6 file | Give one path to all functions |
| 4 | One package and one merge, `pair_decision` | Use the new package |
| 5 | Move of the test versions | Delete the old files after `LIME_OK` |
| 6 | Exchange on the iPhone, after the yes of the owner | Change the journal mode, and use the new exchange |

## 11. Tests

- The model rows are the same before and after each learning, reset, merge, and move.
- A stop at each write of the renewal, the update from LIME 6, and the move. The next call completes the work, and no use is lost.
- The same input gives the same candidates with two files in `v0.7.0` and with one file.
- Packages in each direction of section 6, also two times, and with two versions of the model.
- A package with each new table and each new kind of row goes into DIME 2.0 (`ddc733a`). The restore succeeds, and the report names what it leaves out.
- Two connections in one process on Android: LIME writes scores while lime-core learns and searches.
- Random work with learning, renewal, and restore.
- On a phone: the time of one key, the time of the renewal, and the space.

## 12. Open points

| No. | Point | Who |
|---|---|---|
| 1 | Two files with one format on the iPhone | Owner |
| 2 | Time and space on a real phone | LIME |
| 3 | The emoji search and the sort order with the other SQLite | LIME and lime-core |
| 4 | The way back to LIME 6 | lime-core tests the format, and LIME tests the application |
| 5 | Another way for the tables: lime-core reads them itself, without the callback | After step 2 |
