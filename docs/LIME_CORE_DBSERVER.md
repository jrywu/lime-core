# DBServer in lime-core

This document defines `DBServer` in lime-core. `DBServer` does the maintenance of `lime.db`: backup, restore, upgrade, import, and export. The core has code for backup and restore on Windows. This document also defines the common database of DIME and LIME, the restore between the two products, and the converter for old LIME learning.

- [LIME_CORE.md](LIME_CORE.md#5-dbserver-upgrades-and-recovery) has the rules for schema upgrades, model updates, and table installation.
- [DIME_LIME_MACOS_PORT.md](DIME_LIME_MACOS_PORT.md#database-maintenance-and-dbserver) describes the current LIME code on Android and iOS.
- The marks are **decided** (by the owner), **proposal**, and **open**.

## Summary

1. `DBServer` is a module of lime-core, next to `SearchServer` (**decided**).
2. Stage 1 is backup and restore, as in LIME (**decided**). The first platform is Windows.
3. A backup is one ZIP file with the extension `.limedb` (**decided**). It contains the database, the settings, and the tables of the user. It does not contain files that the installer supplies.
4. The package has one format on Windows, macOS, Android, and iOS (**decided**). The restore of the settings is best effort.
5. A restore writes the data into the live `lime.db` through SQLite. It never replaces the file (**proposal**). A test with a full-size database found no damage and no mixed data. See section 6.
6. No application must close, and no restart is necessary.
7. In the next release, DIME and LIME restore the backups of each other (**decided**). Both use the same tables. The common number in `user_version` is 105, and `ngram_schema` gives the version of the model tables (**proposal**). See section 7.
8. A restore inside one product replaces the database. A restore between the products merges it (**proposal**). See section 8.
9. DIME keeps the LIME tables that it does not use, and puts them into its backups (**decided**).
10. One converter moves old LIME learning into `ngram` with the largest score of each phrase (**decided**). See section 9.
11. Section 12 has the work and the order. Section 13 has the open decisions.

## 1. Responsibilities

| lime-core | Native application |
|---|---|
| Make a consistent copy of the database | Select the file, get permissions, use Android URIs |
| Make, check, and read the package | Show progress and messages |
| Upgrade an old database before the restore | Supply the list of settings files and table files |
| Restore the database and change the generation | Read and write its own settings |
| Leave supplied files out of the backup | Share or save the package |
| Hold the maintenance lock | iOS: synchronize its two copies |

**Windows.** `DIMESettings.exe` and its command line call lime-core. There is no background service.

**Android and iOS.** The class `DBServer` stays, with the same functions. It calls lime-core for the work on the database.

**Size (proposal).** The ZIP code is an optional part of the build. `DIMESettings.exe` contains it. `DIME.dll` does not, because each application loads this file.

## 2. The package

### 2.1 Layout

```text
manifest.json
databases/dime.sqlite             DIME: the database (decided)
databases/lime.db                 LIME: the tables (proposal)
databases/learning.sqlite         LIME: the learning (proposal)
preferences/lime_prefs.json       settings that other platforms can use
preferences/windows/*.ini         the settings files of DIME, not changed
tables/*.cin, tables/*.txt        the tables of the user
```

A package contains the databases of one product. The present code still writes `databases/dime.db`. This name must change before the first release. See section 8.2. All names in the package use `/` and UTF-8.

`manifest.json` contains:

| Field | Example | Use |
|---|---|---|
| `format` | `2` | The version of the package. A newer version is refused. DIME also reads format 1 of the trial versions. |
| `kind` | `full-backup` | Identifies a full backup. |
| `product`, `platform`, `version` | `DIME`, `windows`, `2.0` | Information, and the selection of the settings rules |
| `created` | Date and time in UTC | Information |
| `database` | Path, schema name `common`, schema version, `ngram_schema` | The check before the restore. Section 8.2 has the additional fields. |
| `files` | Path, role, size, SHA-256 | The check of each file. The role is, for example, `dayi-main` or `array-custom`. |

The manifest contains no user name, computer name, or full path.

### 2.2 The extension `.limedb` has two meanings

LIME uses `.limedb` today for one table: a ZIP file with exactly one SQLite file. The [LIME specification](https://github.com/lime-ime/limeime/blob/be9fa5adf4600e74829076775bfd1ed3b8d1eb41/docs/LIMEDB_SPEC.md) says that it is not a full backup.

| File | Content | How to identify it |
|---|---|---|
| Table package | One SQLite file, no manifest | The current format |
| Full backup | `manifest.json` with `kind` = `full-backup` | The new format |

- The table import of released LIME for Android refuses a ZIP file with more than one file. Released LIME for iOS takes the first entry that ends in `.db` or `.limedb`. It could replace one table of the user.
- The full restore of released Android versions accepts each ZIP file that has a name ending in `lime.db`. It then overwrites its database. So a DIME package uses the name `databases/dime.sqlite` (**decided**). Released LIME versions then refuse it on both platforms.
- The LIME specification needs an update when LIME supports the new format.

### 2.3 Content on Windows

| Data | In the backup | Reason |
|---|---|---|
| The personal database in `%LOCALAPPDATA%\DIME` | Yes | Learning, order of phrases, model |
| `DayiConfig.ini`, `ArrayConfig.ini`, `PhoneConfig.ini`, `GenericConfig.ini` | Yes | Settings |
| `Dayi.cin`, `Phone.cin`, `Generic.cin`, `Phrase.cin` | Yes, if they are not a supplied version | Tables that the user loaded |
| `*-CUSTOM.txt`, `*-CUSTOM.cin` | Yes | Phrases of the user |
| `Array*.cin`, `TCSC.cin`, `TCFreq.cin` | Only if the user changed them | DIME copies these files from the installation folder to the user folder. |
| All files in `%ProgramFiles%\DIME` | No | The installer supplies them (**decided**). |
| `*-Big5.cin` | No | DIME generates them. |
| `TableTextService*.txt` | No | DIME copies them from Windows. They belong to Microsoft. |
| The table `dayi` in the database | Yes (**decided**) | See section 2.4. |
| Other files, for example logs | No | The backup uses a fixed list of roles. |

**How to find a supplied file.** The name is not sufficient, because the user can load a table with the same name. DIME compares the content with two sources:

1. The file in the installation folder.
2. A list of SHA-256 values of the tables in earlier releases. Without this list, an old copy in the user folder looks like a table of the user. A restore would then put the old table above a newer one.

A file with unknown content is a file of the user. The backup includes it.

### 2.4 The Dayi table

The backup contains the whole database, with the table `dayi` that DIME built from the Windows file (**decided**). The backup is a private file of the user. The installer, the supplied `lime.db`, and the public repositories must not contain this table (**decided**).

After a restore, DIME does its usual check of the table version. If the Windows file on the target is different, DIME builds the table again and keeps the learned scores.

### 2.5 Use on other platforms

| Data | Windows to Windows | To or from LIME |
|---|---|---|
| Database | Exists | Next release, with the merge rules of section 8.3. Until then, the target refuses the package before it changes data. |
| Tables of the user | Exists | Later. The report names them. |
| Settings with the same meaning | Exists | Best effort, through `lime_prefs.json` |
| Other settings | Exists, from the `.ini` files | Ignored and reported |

The file `lime_prefs.json` keeps the current rules of LIME: a list of permitted keys, a type for each key, and unknown keys are ignored. Candidates for shared keys are the phonetic keyboard, the related phrases, and the conversion between Traditional and Simplified Chinese. The values need a mapping table (**open**).

Some settings stay on Windows: the reverse lookup uses Windows identifiers, and the current keyboard mode is a state. A font can be absent on the other computer. DIME then uses its default font.

## 3. Backup

1. Take the maintenance lock of the user.
2. Make a private temporary folder.
3. Copy the database with the SQLite backup function. Do not copy the file directly, because an application can write at the same time. If `lime.db` does not exist yet, use `Phrase.db`.
4. Check the copy.
5. Copy the settings files and the tables of section 2.3.
6. Write the manifest and the ZIP file. Open the ZIP file again and check each SHA-256 value.
7. Move the package to the location that the user selected. Delete the temporary folder, also after an error.

Typing continues during the backup. A key press can wait while SQLite copies the database.

The package is not encrypted. It contains words that the user typed. The settings program must say this.

## 4. Restore

This section describes a restore inside one product. Section 8 describes a restore between DIME and LIME.

### 4.1 Check, without a change to live data

1. Unpack into a private temporary folder. Refuse unsafe paths, repeated names, too many files, and too much data.
2. Check the manifest and each SHA-256 value.
3. Check the database: integrity, schema name, version, and required tables. Refuse a newer version.
4. Upgrade an older database in the temporary folder.
5. Show the user the content of the package. Ask for a confirmation.

### 4.2 Change the live data

1. Take the maintenance lock.
2. Make a safety backup of the current state in a new file, with the date and time in its name. It has the same format, so the user can restore it. Never replace the file that is the input of the restore.
3. Read the generation of the live database. Write a new generation into the prepared database.
4. Write the prepared database into the live `lime.db` with the SQLite backup function. This is one transaction. If the file is busy, try again for a limited time. If it stays busy, stop. The old data stays.
5. Replace the tables of the user. Write each file under a temporary name and then rename it. Set the file time to the time of the restore. DIME copies a supplied table over the user table when the supplied file is newer.
6. Apply the settings. An error here does not cancel the restore of the database.
7. Report the result of the database, each table, and the settings separately.

**Files in use.** If an application has a table file open, use the method of the DIME installer: rename the old file, put the new file in its place, and delete the old file later. If Windows does not permit the rename, report the file and ask the user to try again.

**Tables that the backup does not contain.** A user table on the target that is not in the package stays (**proposal**). The report names it.

### 4.3 Why the restore does not replace `lime.db`

The installer renames the loaded `DIME.dll` and puts a new file in its place. This is possible because Windows opens a DLL with permission to rename it. SQLite does not give this permission. A rename or a replacement of an open `lime.db` fails.

A special file layer in SQLite could permit the rename. It is not safe. SQLite finds the file `lime.db-journal` by its name. Old and new databases would use the same journal name, and this can damage the new database.

A DLL needs a new file because nobody can change its content while it is in use. A database permits this change.

## 5. Generation number

The table `metadata` gets the key `generation`. A restore changes it in the same transaction as the data. A table import also changes it.

| Process | Rule |
|---|---|
| Reader | Read the generation in each read transaction. If it is different, clear all caches and candidates. |
| Learning | Compare the generation in the write transaction. If it is different, discard this learning. |
| Restore | Use a value that the live database did not have before. |

SQLite also has `PRAGMA data_version`. lime-core uses it today to clear the cache of the model. It changes with each learned word too, so it cannot identify a restore.

An old `DIME.dll` that is still in memory does not know the generation. It cannot damage the database, but it can add some old learning after a restore.

**Maintenance lock.** One lock for each user permits one backup, restore, or import at a time. Typing does not use this lock.

## 6. Safety test

[restore_safety_test.py](../scripts/restore_safety_test.py) uses `winsqlite3.dll` 3.53.4, the same library as DIME. It works on a temporary copy of the supplied `lime.db` with 509,252 records. Six processes read and three processes learn. A different process restores a database at the same time. The test also stops the restoring process at random times.

| | SQLite backup function | Copy table by table, one transaction | Control: overwrite the file |
|---|---|---|---|
| Completed restores | 10 | 10 | 6 |
| Restores that the test stopped | 50 | 25 | 0 |
| Stopped with an open journal | 39 | 25 | |
| Mixed or damaged data | **0** | **0** | **Yes**, in the two runs |
| State after a stop | Always the old data | Always the old data | |
| New learning that was lost | 0 of 731 | 0 of 408 | 2 of 22 in one run |
| Old learning after a restore | 0 | 0 | Yes |

| Database size | Restore time, backup function | Longest time without a successful read |
|---|---|---|
| 18 MB | 0.10 to 0.16 s | 0.15 s |
| 100 MB | 0.51 to 0.58 s | 0.75 s |

Other results:

- The backup function refused the restore while a process had an open read transaction. The old data stayed. The restore was successful after that transaction ended.
- Ten of ten backup copies were correct while a different process learned, for each size.
- The control shows that the test finds damage.

**Conclusion.** The method is safe for the cases in this test. **Proposal:** use the backup function for a full restore. It copies all tables and needs no list of tables. Use a transaction for the import of one table.

**A read can wait longer than 30 ms.** DIME sets a wait limit of 30 ms for reads. In the test, one read waited up to about 170 ms and then was successful. A separate check of a blocked read ended after 266 ms. The cause is probably the resolution of the Windows timer. A key press can thus have a short delay during a restore.

**Not tested:**

- A loss of power. The test ends a process, but Windows and the disk continue.
- The real `DIME.dll` and real applications.
- A full disk, a network folder, antivirus programs, and a slow disk.
- The restore of settings and tables.
- Android, iOS, and macOS.

## 7. Common database

### 7.1 Marks and measurements

In sections 7 to 13, **measured** means a result of [common_database_test.py](../scripts/common_database_test.py) on 2026-12-23. The script uses `winsqlite3.dll` 3.53.4 on one Windows 11 PC, the DIME seed with 509,252 model rows, and the shipped `lime.db` and table packages of LIME commit `be9fa5ad`. **Read** means read in the code. No LIME app and no phone ran.

**Decided** on 2026-12-23:

1. In the next release of both products, a DIME backup restores in LIME and a LIME backup restores in DIME.
2. The first database of DIME contains everything that the shipped `lime.db` of LIME contains. The next LIME release also contains `ngram` and `metadata`, and LIME moves its learning to them.
3. DIME keeps the LIME tables that it does not use, with their learned words. It puts them into its backups. It does not use them for input.
4. DIME gets 倉頡 (`cj`) in its next release. See section 11.
5. One converter in lime-core serves old LIME backups and the upgrade of LIME. The largest score of a phrase counts. The first version skips single characters.
6. The Dayi table is never in the installer, the supplied `lime.db`, or a public repository. DIME builds it on the PC of the user. A backup of the user can contain it.

### 7.2 Tables

The shipped `lime.db` has 4,114,432 bytes and `user_version` 105. Only `related`, `keyboard`, and `android_metadata` have rows (measured). This confirms the numbers 64,326 and 22.

| Table | Rows in the LIME file | In DIME now | In the next DIME seed | Who fills it |
|---|---:|---|---|---|
| `ngram` | Absent | 509,252 | 509,252 | Model builder. Learning adds rows. |
| `metadata` | Absent | 1 | `model`, `ngram_schema` | lime-core |
| `related` | 64,326 | No | 64,326 | Seed. LIME learns into it. DIME does not use it. |
| `keyboard` | 22 | No | 22 | Seed. DIME does not use it. |
| `cj` | 0 | No | The new 倉頡 table, if a table with a clear license exists | Seed in DIME, download in LIME |
| `dayi` | 0 | On the PC only | **Always 0** | DIME, from the Windows file of the user |
| `im` | 0 | With `dayi` only | Rows for `cj` only | The import of each table |
| `array`, `array10`, `cj4`, `cj5`, `custom`, `ecj`, `ez`, `hs`, `phonetic`, `pinyin`, `scj`, `tricode`, `wb`, `imtable2` to `imtable10` | 0 | No | 0 | LIME downloads. In DIME, only a restore fills them. |
| `dictionary` | 0 | No | 0 | Android fills it at the first start: 100,000 words |
| `emoji_data`, `emoji_user` | 0 | No | 0 | LIME fills `emoji_data` at the first start: 1,707 rows |
| `emoji_fts` and four helper tables | 0 | No | 0 | LIME builds the index |
| `mapping`, `imlist` | 0 | No | 0 | Nobody |
| `android_metadata` | 1 | No | 1 | Android |

Rules for the seed (**proposal**):

- Copy the `CREATE` statements of LIME without a change. Read and write by column name, because the column order on iOS is different.
- Leave out the index `idx_related_cword`. It is a copy of `related_idx_cword`. LIME agrees.
- `related` has 12 duplicate pairs and one row without `cword` (measured). Do not add a unique key.
- Do not add the 100,000 words and the 1,707 emoji. The shipped file does not contain them, LIME fills them itself, and Windows does not use them. They add about 7 MB before compression (measured by LIME).

**License.** The license file of LIME does not name a source or a license for `related`. LIME uses GPL 3.0, and DIME uses the BSD license. The owner must confirm that DIME can supply these rows. See section 13.

### 7.3 Size

| File (measured) | Bytes | Compressed, LZX:18 | Compressed, LZX:21 |
|---|---:|---:|---:|
| DIME seed today | 16,232,448 | 5,189,851 | 4,811,039 |
| `lime.db` of LIME | 4,114,432 | 1,486,111 | 1,068,983 |
| Common seed | 17,793,024 | 6,107,591 | 5,663,073 |
| Common seed with a filled `cj` | 19,075,072 | 6,639,627 | 6,215,863 |

- The seed increases by 1.6 MB. Each MSI increases by about 0.9 MB, or about 1.4 MB with a `cj` table.
- `DIME-Universal.exe` contains two MSI files. It increases by about 1.8 MB, or about 2.9 MB with `cj`. The last trial file has 22.2 MB.
- These are estimates from `makecab`. No MSI was built. The `cj` row used the present LIME table only for its size. A table with extended characters is larger.

### 7.4 `user_version`, schema names, and the upgrade

**Proposal: one number serves both products. It is 105.** It gives the version of the LIME tables. A second number, `ngram_schema` in `metadata`, gives the version of the model tables. It starts at 3.

| `user_version` | `ngram_schema` | Meaning |
|---|---|---|
| 1, 2 | Absent | Old DIME model |
| 3 | Absent | Released DIME 1.3.730 and the DIME 2.0 trial data |
| 105 | Absent | LIME database without a model |
| 105 | 3 | Common database |

Reasons for 105:

- Released LIME for iOS refuses a backup above 105. Released LIME for Android sets a higher number back to 105 (read by LIME). A new number would break the exchange with old LIME versions.
- `Model::open` in lime-core and the C++ model act only on the numbers 1 and 2 (read). The present core opened the common database with 105, learned a word, and did not change the number (measured).
- The next change of a LIME table changes the number for both products.

**Never decide from the number alone.** The tables and `ngram_schema` identify the content. The manifest of a backup uses the schema name `common`. A DIME trial version accepts only the name `dime`, so it refuses the new package.

**Upgrade of a personal database in DIME:**

1. Take the maintenance lock. Start one write transaction. Check the state again, because another process can finish first.
2. If the number is 1 or 2, do the present upgrade of the model to version 3. **This must come first.** After 105 is written, the number no longer shows that the model is old.
3. Create each missing table and index. Keep each existing table, for example `dayi` and `im`.
4. Copy the rows of `related`, `keyboard`, and `cj` with its `im` rows from the installed seed, but only into a new table.
5. Write `ngram_schema` and `user_version` 105. Commit.

If a step fails, the v3 database stays and input continues. The next start tries again. Run the upgrade on a worker, because a key must not wait for it.

**Measured:** the upgrade took 65 ms and 96 ms in two runs. A v3 database with learned words, a phrase of the user, a generation number, and a `dayi` table kept all rows. Its schema was equal to the schema of the seed.

Two other places need a change:

- The upgrade from version 1 or 2 accepts only a seed with the number 3. The Rust core and the C++ core must also accept 105 with `ngram_schema` 3.
- `inspect` in `src/dbserver.rs` refuses each number above 3 and each virtual table. It must accept the common database.

### 7.5 FTS4

**`winsqlite3.dll` supports FTS4** (measured). Version 3.53.4 reports `ENABLE_FTS3`, `ENABLE_FTS4`, and `ENABLE_FTS5`. The 64-bit file opened the LIME table, built the index, and found words. The 32-bit file created and searched an FTS4 table. **Windows 10 is not tested.**

DIME must also work without FTS4. A table with an unknown module simulates this case:

| Action without the module (measured) | Result |
|---|---|
| Read and write other tables, `integrity_check`, `VACUUM`, backup function | Works |
| Read or delete the table with the unknown module | Error |

Rules (**proposal**):

1. DIME never reads, writes, or deletes `emoji_fts`.
2. The seed contains the empty table. In an upgrade, an error in this one statement does not stop the upgrade.
3. The check of a package permits exactly one virtual table: `emoji_fts` with `fts4` or `fts5`.
4. A restore between the products never copies `emoji_fts` and its helper tables. LIME builds the index again.

### 7.6 One content, different live files

LIME proposes three files: `lime.db`, `model.db`, and `learning.db`. **Recommendation: accept this for LIME on iOS and Android. DIME keeps one file.** The content and the columns are the same.

| | DIME | LIME |
|---|---|---|
| Tables of LIME | `lime.db` | `lime.db`, number 105, no `ngram` |
| Supplied model | `lime.db` | `model.db`, read only, from the app package |
| Learned rows of `ngram`, `metadata` | `lime.db` | `learning.db` |
| Who opens the files | lime-core only | LIME opens `lime.db`. lime-core opens the other two files. |

Reasons:

- iOS keeps up to three copies of its database. LIME measured about 43 MB more with the model in `lime.db`, and 167 ms in place of 37 ms for each publication.
- On Android, lime-core must bring its own SQLite. Two SQLite libraries in one process must not open the same file, because this can damage it.
- An old LIME version finds an unchanged `lime.db` after a downgrade.
- One library opens the DIME file, so DIME has none of these problems.

"One common content" is then true for the tables, the columns, the rules, and the package format. It is not necessary for the number of live files.

## 8. Restore between DIME and LIME

### 8.1 Replace or merge

| Case | Method |
|---|---|
| DIME to DIME, LIME to LIME | Full replacement, as today |
| DIME to LIME, LIME to DIME | **Merge (proposal)**. LIME agrees. |

A full replacement between the products would delete data. DIME has no installed `ez` table, for example, and a LIME package has no supplied model rows.

### 8.2 Package

Both products use one format with one manifest. The roles in the manifest select the files, so the reader needs no fixed names.

| Role | DIME package | LIME package |
|---|---|---|
| Tables | `databases/dime.sqlite` (**decided**) | `databases/lime.db` (**proposal**) |
| Learning | The same file | `databases/learning.sqlite` (**proposal**) |
| Supplied model rows | Included | Left out |
| Settings | `preferences/lime_prefs.json` and `.ini` files | `preferences/lime_prefs.json` |

**The LIME package keeps the name `lime.db`.** Released LIME versions can then restore a new LIME backup. They ignore the other entries. The file in a DIME package needs the new name for two reasons:

- A name that ends in `lime.db` makes released LIME replace its whole database.
- The table import of released iOS takes the first entry that ends in `.db` or `.limedb`. With `databases/dime.db`, it could replace the Dayi table of the user.

For the second reason, the learning entry also ends in `.sqlite`.

The manifest gets `format` 2. It has these additional fields: the role of each database, `ngram_schema`, the supplied model rows (included or left out), and the version and source of each filled table. DIME continues to read format 1 with `databases/dime.db`, because trial users have such backups. A trial version refuses format 2 with the message for a newer version (read).

### 8.3 Merge rules

The rules use names, codes, and words. They never use `_id`.

| Data | Rule |
|---|---|
| Empty or missing table in the package | Keep the table of the target. Report "kept". |
| Table filled only in the package | Add all rows with `code3r`, `score`, and `basescore`, the `im` rows of the table, and `<table>_user` if it exists. |
| Table filled in both | Keep the rows and the `im` rows of the target. For the same code and word, take the larger `score`. |
| Row with a score and a code that the target does not have | Add it as a row of the user. |
| `related` | Take the larger `score` for each pair. Add unknown pairs that have a score. |
| `ngram` | Take only learned rows and phrases of the user. Take the larger `userscore`. Keep `basescore` of the target. Add the `customorder` rows of the package after the rows of the target. |
| `dictionary`, `emoji_user` | Take rows with use. Take the larger count and the newer time. |
| `keyboard`, sync tables of iOS, `generation`, `emoji_data`, `emoji_fts` | Never take them. |
| `dayi` | See section 8.4. |

- **Larger value, never the sum.** A second restore of the same package then changes nothing.
- A supplied table can have scores. All 77,295 rows of `scj.limedb` have one (measured). LIME compares them with the supplied file of the same version. A different value is learning.
- A merge does not change the generation, because existing learning stays valid. SQLite reports the change to the caches through `data_version`.
- All database changes of one restore are in one transaction. The safety backup comes first. No restart is necessary.

**Tables that DIME keeps for LIME (decided).** The restore report says "kept, not used in DIME". The `im` rows are necessary, because LIME identifies and shows a table with them. DIME keeps only the learned rows of `dictionary`, because LIME fills the other words itself (**proposal**).

| Example of a kept table (measured) | MB |
|---|---:|
| `ez`, `wb`, `tricode` | 0.6 to 0.8 |
| `array`, `pinyin`, `phonetic` | 1.2 to 2.0 |
| `scj` | 2.9 to 3.5 |
| `dayiunip`, `phoneticcomplete`, `hs` | 6.6 to 9.4 |

The copy uses the same loop as the other merges, so the additional work is small. The cost is space in `lime.db`, in each backup, and in up to five safety backups. The time for a large table in a live database is not measured.

### 8.4 The table `dayi`

`dayi` is an exception in both directions (**proposal**).

- **LIME to DIME:** never add a LIME table `dayi` to DIME. `dayi_store` treats a filled table without a DIME version as a table of the user and never builds its own table (read). The Dayi lookup and 二碼模式 would then lose their table. DIME builds its table first and then takes the scores and the rows of the user. If DIME cannot build it, DIME takes only the converted phrases and reports the table as left out.
- **DIME to LIME:** a `dayi` table with a `dime-dayi-` version comes from a Windows file. LIME does not add it. If LIME has a Dayi table, it merges the scores and the rows of the user. If it has none, the report asks the user to download the Dayi table and to restore again.

A DIME backup that DIME restores contains the full table, as before.

### 8.5 What each direction gives

| Case | Restored | Left out | Protection of old versions |
|---|---|---|---|
| DIME to new LIME | Learned phrases and pairs, `cj` with its order, kept LIME tables with their `im` rows, common settings | Supplied model, Windows Dayi table, `.ini` files, readings that LIME cannot use yet (it stores them) | |
| DIME to released LIME | Nothing | Everything | No entry ends in `lime.db`, `.db`, or `.limedb`. LIME refuses the package before it changes data (read by LIME). |
| New LIME to DIME | Learning, `cj` with its order, all other tables as kept tables, common settings | Layouts, emoji data, sync tables | A DIME trial version refuses format 2. |
| Old LIME to DIME | The same. The converter first makes `ngram` rows. | The same. Settings only if `lime_prefs.json` exists. | |
| New LIME to released LIME | All tables and their scores | Learning that is only in the model | The entry `lime.db` keeps the number 105. |
| DIME trial backup to new DIME | Everything, after the upgrade | Nothing | |

A user can still make a ZIP file by hand from the DIME file `lime.db`. Released LIME then accepts it and replaces its data. Only a LIME update can prevent this.

## 9. Converter for old LIME learning

### 9.1 Input and output

**Input:** the tables of a LIME database without the converter mark. **Output:** learned rows in `ngram`. The converter is one function in lime-core. It never changes the input. In LIME, Java or Swift reads the rows and gives them to the function, because lime-core does not open `lime.db` there.

### 9.2 Rules

| No. | Rule |
|---|---|
| 1 | Read each table of an input method, `custom`, `imtable2` to `imtable10`, and each `<table>_user`. |
| 2 | Take rows with an integer `score` above 0 and a word of two to four characters. Count Unicode characters, because one character can have two UTF-16 units. |
| 3 | Do not use `basescore` to find learned rows. A new row has no value on Android and 0 on iOS. The supplied phrases of `hahacj` also have 0. |
| 4 | Subtract the supplied score of a known supplied row. Only two phrase rows of all 30 packages need this: the text `2000` in `scj.limedb`, with the score 500. |
| 5 | For each word, take the **largest** result of all tables. Limit it to 1,000,000. Write it with an empty context. |
| 6 | From `related`, take pairs with `score` above 0 and two filled words. Write `pword` as the context and `cword` as the word. Take the largest value of duplicate pairs. |
| 7 | Skip a text that starts with a reserved sign: `@`, `~`, `*`, `+`, or `-`. This applies to the phrase, `pword`, and `cword`. Skip a text with a NUL character. |
| 8 | If the row exists in `ngram`, keep the larger `userscore`. Never change `basescore` or `customorder`. |
| 9 | Report the numbers of converted phrases and pairs, skipped single characters, skipped phrases of five or more characters, and skipped signs. |

The signs have these meanings in `ngram`: `@` a reading, `~` a supplementary transition, `*` and `+` learning of the two-key mode, and `-` a command that removes learning (read).

**Why the largest value.** One use can raise an LD row, a QP row, and rows of other codes. In the generated data, the sum of all rows gave 89,444 for 35,462 uses (measured). The largest value is an estimate. It can be lower than the real number of uses if the user used several codes.

**Phrases of five to eight characters.** LIME can learn them from its automatic phrases (read, `SearchServer.java:1305`). The first version does not convert them. Their rows stay.

**Parts of a sentence.** The same LIME code raises each beginning of a selected automatic phrase. So some converted rows can be parts of words. The converter cannot find them.

**Weight.** DIME adds log10(1 + 30 × count) to the score of a word (read). One use adds 1.5, and 500 uses add 4.2. DIME counts mainly corrections, and LIME counts each use. So LIME counts can be too strong in 智慧選字. A test with real data must show if a lower limit is necessary.

### 9.3 Mark and repeated runs

The converter writes the key `lime_learning` into `metadata` in the same transaction as the rows. The value contains the rule number and the identity of the source.

| Case | Result |
|---|---|
| The process stops before the commit | No rows and no mark. The next start repeats the work. |
| The converter runs again | The mark stops it. |
| A run without the mark | No count doubles. A phrase that the user deleted comes back (measured). So the mark is necessary. |
| LIME restores an old LIME backup | The restore gives a new `learning.db` without a mark. The converter runs one time. |
| LIME restores a new LIME backup | The backup contains the mark. No conversion. |
| DIME restores an old LIME backup | The converter works on the unpacked package. The live DIME database gets no mark. A second restore changes no count. |
| Downgrade of LIME and a new upgrade | No conversion. Learning from the time of the downgrade stays in the old tables. |

**One difference from the LIME plan.** LIME wants a new run if the source changed. The identity must then come from the restore, for example the epoch on iOS. It must not come from the content. LIME continues to raise scores in the same tables, so a hash would change after each pick and deleted phrases would come back.

### 9.4 Tests

| Test | Result |
|---|---|
| Fixed cases: LD and QP rows of one phrase, `<table>_user`, characters outside the first Unicode plane, six characters, one character, negative score, limit, `scj`, duplicate pairs, empty words, each kind of sign, existing `ngram` rows | Passed |
| Second run with and without the mark. Deleted phrase. | Passed |
| 30 supplied packages without learning | 0 records |
| 5,000 phrases and 2,000 pairs in a database of 19.9 MB | 132 ms, all counts correct |
| 20,000 phrases and 8,000 pairs in a database of 21.5 MB | 210 ms, all counts correct |

All rows are measured. **All learning in these tests was generated. No real learned data of a LIME user was tested.** The script is a prototype of the rules. The Rust code needs the same cases, a stop at each step, and the same input on Windows, Android, and iOS.

### 9.5 Single characters

The learned order of single characters stays in the column `score` of each table. A model row has no code and no input method, so one shared count would change the order in all input methods. LIME continues to raise `score`. For DIME, see section 11.2.

## 10. Phrase rows after the conversion

### 10.1 Are they still necessary?

| Rows | Necessary? |
|---|---|
| Learned LD and QP rows, while LIME uses its present search | **Yes.** The present search finds a phrase only through its row. |
| Learned LD and QP rows, with the LD and QP search of lime-core | No. The core can derive the code. |
| Supplied phrases and phrases of the user with another code | **Yes, always.** |
| Phrases of five or more characters | **Yes.** The converter skips them. |

### 10.2 Rule for the two groups

A row is **derived** if its word has two to four characters and one of these conditions is true:

1. The code is the joined codes of the characters, with one code of the same table for each character.
2. For `phonetic`, the same comparison is true after the removal of the tones `3`, `4`, `6`, `7`, and the space.
3. For `phonetic`, the code has one key for each character, and each key is the first key of a code of that character.

A row is **unclear** if one character has no row of its own in the table. Treat an unclear row as a row with another code: it stays.

| Package (measured) | Phrases | Derived, in the vocabulary | Derived, only in the readings | Derived, not in the model | Another code | Unclear | Five or more characters |
|---|---:|---:|---:|---:|---:|---:|---:|
| `phoneticcomplete` | 60,191 | 48,602 | 10,006 | 1,025 | 558 | 0 | 0 |
| `phoneticcompletebig5` | 60,177 | 48,594 | 10,006 | 1,009 | 558 | 10 | 0 |
| `dayiunip` | 90,332 | 8,957 | 1,496 | 1,353 | 76,592 | 29 | 1,905 |
| `hs` | 147,205 | 8,051 | 960 | 1,293 | 120,034 | 99 | 16,768 |
| `hs1` | 13,605 | 423 | 14 | 18 | 9,892 | 7 | 3,251 |
| `hs2` | 13,605 | 412 | 14 | 18 | 9,903 | 7 | 3,251 |
| `hs3` | 25,736 | 2,058 | 99 | 77 | 20,249 | 0 | 3,253 |
| `hahacj` | 10,569 | 0 | 0 | 0 | 10,541 | 0 | 28 |
| `array`, `cjhk`, `ez`, `scj`, `tricode` | 1 to 22 each | 0 | 0 | 0 or 1 | 0 to 5 | 0 to 22 | 0 to 5 |

- The other packages have no phrases.
- A derived phrase is available without its row only if the model has it. 1,025 phrases of `phoneticcomplete` are not in the model.
- The core needs the change of the model builder in [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) for the phrases that have only a reading row.
- A free code of the user that is equal to a derived code is in the first group. The same keys then still give the same text.
- **The rule does not show who made a row.** 99% of the supplied phrases of `phoneticcomplete` have the same form as learned rows.

### 10.3 Next release

**Search all rows. Remove duplicate words from the candidate list. Skip and delete no row (proposal, agreed with LIME).**

- The user sees each phrase one time, also when the row and the model give it.
- If the row is derived and the core also finds the phrase, use the position from the core. The old row gets no new score, so its position would never change.
- After a downgrade, the old version finds all its rows.

### 10.4 Deletion in a later release

**Recommendation: do not delete these rows.** 10,000 learned rows use 0.87 MB, and 40,000 use 3.3 MB, with their indexes (measured, generated rows). Duplicates are already gone from the list. A deletion cannot be undone, it breaks a downgrade, and iOS needs a synchronization record for each row.

If the owner wants a deletion, all these conditions apply:

1. The supplied file of the same table and version is known and does not contain the row. If the source is unknown, the row stays.
2. The input method does not use the present LIME search anymore.
3. The converter mark exists, and the model has the phrase with its count.
4. The row is derived. The word has two to four characters.
5. The earliest time is the release after the next one.

### 10.5 Dependency

**LD and QP in lime-core are planned but on hold. No code exists.** The next LIME release needs them before `phonetic` can stop using its phrase rows. The necessary steps are 3 to 9 and 13 to 15 in section 11 of [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md). LD for `cj` is not in these steps.

If LD and QP are not ready, LIME can write each new phrase into its table **and** into the model. LIME plans this for all input methods that stay on the present search. The learning is then in the model, and the user loses nothing. The better predictions come later.

## 11. 倉頡 in DIME

DIME uses `cj` in its next release (**decided**). A restore takes the table and its learning in both directions with the rules of section 8.3. The source and the license of the supplied table are **open**. A different task searches for a free table with extended characters. Do not copy `cj`, `cj5`, `cjbig5`, `cjhk`, or `ecj` from LIME, because LIME does not name their sources.

### 11.1 What DIME needs

| Part | Work (proposal) |
|---|---|
| Profile | A new profile GUID, name, icon, registration, and removal in both MSI files. A new `IME_MODE`. |
| Table | The table `cj` in `lime.db`, filled in the seed. `basescore` holds the supplied order, and `score` is 0. The `im` rows hold the version and the source. A Store app reads the installed seed. |
| Table reader | Lookup by code, by pattern, and by word through lime-core. The reader of `dayi` is the model for it. |
| Table of the user | An optional `.cin` file, as for Dayi. It has priority over the supplied table. |
| Settings | A settings page, a configuration file, the command line, the reverse lookup list, and new roles in the backup. |
| 智慧選字 | It works for all present input methods. A code has one to five letters. Space ends it. The digits stay free for the selection, and ↓ opens the corrections. |
| `cj5` | A separate table. Do not mix codes of version 3 and version 5. DIME keeps `cj5` for LIME and does not use it in this release. |

The version is **open**. The present `cj` table of LIME agrees with version 3 in 26,717 of 28,571 pairs and with version 5 in 26,006 (measured by LIME). **Recommendation: version 3**, because LIME users then keep more of their codes.

**Size: medium.** `IME_MODE_ARRAY` and `IME_MODE_GENERIC` occur in 109 lines of 15 source files (read). Each place needs a check. The estimate is 900 to 1,400 lines without tests: about one third for the reader, and two thirds for the profile, the settings, and the installer.

### 11.2 Learned order of single characters

LIME asks that DIME also raises `score` in the table when the user picks a character.

| Subject | Answer |
|---|---|
| `cj` | **Yes (proposal).** Sort by code, `score`, `basescore`, and `_id`, as LIME does. Raise only the picked row. |
| `dayi` | **No (proposal).** DIME shows the Windows order, and users know the positions. A pick must not write into the managed rows. DIME keeps scores that come from LIME. |
| Write cost | One additional `UPDATE` in the transaction that already saves the learning. A key press without a pick writes nothing. The median of 400 picks changed from 2.90 to 2.97 ms, and from 3.07 to 3.28 ms in a second run (measured). A worker does the write. |
| Read cost | 0.04 ms for one code in score order (measured) |
| 智慧選字 | Give the supplied order to the graph, because it uses the order for equal scores. Then `score` does not change the sentences. Raise `score` only for a character that the user selects from a list. An automatic conversion does not count. |
| Work | Small: about 100 to 200 lines in lime-core and DIME. A manual pick must also reach the learning function. |

## 12. Work

### 12.1 State

Backup and restore from DIME to DIME, the generation number, and the maintenance lock exist in `main`. The page in `DIMESettings` and the commands exist on the DIME branch.

### 12.2 Next steps

The line counts are estimates without tests.

| Step | Work | Where | Size | Needs |
|---|---|---|---|---|
| 1 | Package name `databases/dime.sqlite`, format 2 with roles, read format 1 | lime-core | Small, 150 to 250 | |
| 2 | Restore fixes of LIME: temporary file, table check, safety copy, one transaction | LIME | Medium | |
| 3 | Script that builds the common seed. Upgrade to 105. New `inspect`. | lime-core, DIME | Medium, 300 to 500 | License of `related` |
| 4 | Converter with the test cases | lime-core | Small, 200 to 300 | 3 |
| 5 | Merge of a LIME package in DIME, kept tables, report | lime-core, DIME | Medium, 500 to 800 | 1, 3, 4 |
| 6 | 倉頡 with `cj.score` | DIME, lime-core | Medium, 1,000 to 1,600 | 3, a table with a license |
| 7 | Merge of a DIME package in LIME. iOS needs its fence rule. | LIME | Large | 1, 2, 3 |
| 8 | SQLite access for iOS and Android, two model files, bindings | lime-core, LIME | Large | 3 |
| 9 | `learning.db` and the converter in LIME, with writes into the table and the model | LIME | Large on iOS, medium on Android | 4, 8 |
| 10 | LD and QP for `phonetic` | lime-core, LIME | Large | The start of the engine work, 8 |
| 11 | Exchange tests with real packages in all directions | Both | Medium | 5, 7 |

**Step 1 must be in the first DIME release.** Released LIME users have no other protection. Steps 1 to 5 permit the restore of LIME backups in DIME. Steps 2 and 7 permit the other direction. Neither direction waits for LD and QP.

### 12.3 Tests

Tests for backup and restore in DIME:

1. A backup and a restore on a second Windows computer give the same candidates, learning, phrases, and settings.
2. The safety test of section 6 is successful with the Rust code.
3. A stop at each step leaves the old data or the new data.
4. A damaged package, a newer version, an unsafe path, and a full disk change no live data.
5. The package contains no supplied table file, no `TableTextService*.txt`, and no full path. The database in the package has all rows of the live database.
6. A supplied table of an earlier release is not in the package. A changed table is in the package.
7. A released LIME version refuses the package and keeps its data.
8. A table package of LIME is not accepted as a full backup.
9. A missing font or an unknown setting does not stop the restore.

Additional tests for the common database:

10. Databases with the versions 1, 2, and 3 and trial data with `dayi` upgrade without a loss. A stop at each step leaves the old database.
11. The seed and the packages in the repository contain no rows in `dayi`.
12. LIME to DIME to a new phone keeps `ez` with its `im` rows and learning.
13. A second restore of the same package changes nothing. An empty table never replaces a filled one.
14. A LIME package with a filled `dayi` does not stop the Dayi table of DIME, before and after its first build.
15. DIME works on a Windows version without FTS4.

### 12.4 Not tested

- Real learned data of a LIME or DIME user, and the effect of LIME counts on 智慧選字
- Windows 10, Android, and iOS
- The Rust code for the upgrade, the merge, and the converter. It does not exist yet.
- The live upgrade and a large merge while applications type
- An MSI with the common seed
- A package exchange between real versions of DIME and LIME

## 13. Open decisions

| No. | Question for the owner | Recommendation |
|---|---|---|
| 1 | LD and QP are on hold, but the next LIME release needs them for better predictions. Start now, or release without them? | Start with `phonetic`. If it is not ready, release with writes into the table and the model. |
| 2 | Can DIME supply the 64,326 rows of `related`? The LIME repository names no source. | Confirm the source and the license before the first release. Without an answer, supply the empty table. |
| 3 | Which 倉頡 version does `cj` use in both products? | Version 3, if the license of the table is clear. |
| 4 | Can LIME use separate files for the model and the learning? | Yes. DIME keeps one file. |
| 5 | Does LIME leave out the Dayi table that DIME built from the Windows file? | Yes. It takes only the learning. |
| 6 | Are old learned phrase rows deleted in a later release? | No. The saved space is small, and a deletion cannot be undone. |

These smaller points follow the recommendation unless the owner objects:

| Point | Recommendation |
|---|---|
| User tables on the target that are not in the package | Keep them and name them in the report. |
| Number of safety backups | Keep the newest five. Delete older ones only after a successful restore. |
| Common settings | DIME and LIME make the mapping table together. |
| Phrases of five to eight characters | Do not convert them in the first version. Keep their rows. |
