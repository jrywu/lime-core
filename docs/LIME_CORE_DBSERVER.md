# DBServer in lime-core

This document defines `DBServer` in lime-core. `DBServer` does the maintenance of `lime.db`: backup, restore, upgrade, import, and export. The core has code for backup and restore on Windows. This document also defines the common database of DIME and LIME, the restore between the two products, and the converter for old LIME learning.

- [LIME_CORE.md](LIME_CORE.md#5-dbserver-upgrades-and-recovery) has the rules for schema upgrades, model updates, and table installation.
- [LIME_MACOS_PORT.md](LIME_MACOS_PORT.md#database-maintenance-and-dbserver) describes the current LIME code on Android and iOS.
- The marks are **decided** (by the owner), **proposal**, and **open**. LIME checked the plan in sections 7 to 13 on 2026-12-23. This version contains the corrections.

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
3. Copy the database with the SQLite backup function. Do not copy the file directly, because an application can write at the same time. If `lime.db` does not exist yet, use `Phrase.db`. Then run `VACUUM` on the copy, because the copied pages also have the text of deleted rows.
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

**Maintenance lock.** One lock for each user permits one backup, restore, or import at a time. Typing does not use this lock. The upgrade of section 7.4 also holds `database-update.lock`. A backup or a restore waits 5 seconds for the maintenance lock, and 15 seconds more during such an upgrade. Then it returns the code `Updating` (21), and DIME tells the user to try again in one minute.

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
4. DIME gets 倉頡 (`cj`) in its next release. In both products, `cj` is Cangjie3-Plus and `cj5` is Cangjie5. Both use the MIT license. See section 11.
5. One converter in lime-core serves old LIME backups and the upgrade of LIME. The largest score of a phrase counts. The first version skips single characters.
6. The Dayi table is never in the installer, the supplied `lime.db`, or a public repository. DIME builds it on the PC of the user. A backup of the user can contain it.
7. The supplied rows of `related` are built again from the language model. The old 64,326 rows are not used.
8. The 倉頡 and 注音 downloads of LIME are built again. They keep `basescore` for users of released LIME. See section 7.7.
9. The work on LD and QP in lime-core has started.

### 7.2 Tables

The shipped `lime.db` has 4,114,432 bytes and `user_version` 105. Only `related`, `keyboard`, and `android_metadata` have rows (measured). This confirms the numbers 64,326 and 22.

| Table | Rows in the LIME file | In DIME now | In the next DIME seed | Who fills it |
|---|---:|---|---|---|
| `ngram` | Absent | 509,252 | 509,252 | Model builder. Learning adds rows. |
| `metadata` | Absent | 1 | `model`, `ngram_schema`, `ngram_data`, `related_rows` | lime-core |
| `related` | 64,326 | No | New rows from the language model | Seed. LIME learns into it. DIME does not use it. |
| `keyboard` | 22 | No | 22 | Seed. DIME does not use it. |
| `cj` | 0 | No | 116,122 rows of Cangjie3-Plus | Seed in DIME. The set for LIME is open, see section 13. |
| `dayi` | 0 | On the PC only | **Always 0** | DIME, from the Windows file of the user |
| `im` | 0 | With `dayi` only | Rows for `cj` only | The import of each table |
| `cj5` | 0 | No | 0. The seed builder can fill it with Cangjie5. | LIME downloads. In DIME, only a restore fills it. |
| `array`, `array10`, `cj4`, `custom`, `ecj`, `ez`, `hs`, `phonetic`, `pinyin`, `scj`, `tricode`, `wb`, `imtable2` to `imtable10` | 0 | No | 0 | LIME downloads. In DIME, only a restore fills them. |
| `dictionary` | 0 | No | 0 | Android fills it at the first start: 100,000 words |
| `emoji_data`, `emoji_user` | 0 | No | 0 | LIME fills `emoji_data` at the first start: 1,707 rows |
| `emoji_fts` and four helper tables | 0 | No | 0 | LIME builds the index |
| `mapping`, `imlist` | 0 | No | 0 | Nobody |
| `android_metadata` | 1 | No | 1 | Android |

Rules for the seed (**proposal**):

- Use the columns of the LIME tables. **Compare column names, and do not compare the `CREATE` text.** In LIME files, `basescore` can have the declared type `type integer`, and a table that iOS made can lack the column `related`.
- Read and write by column name, because the column order on iOS is different. Read numbers as integers.
- Create the index `cj5_idx_code` on `cj5(code)`. LIME measured 3.6 to 12.7 ms for one key without it, and 0.02 ms with it. `ecj` and `wb` have no such index either.
- Leave out the index `idx_related_cword`. It is a copy of `related_idx_cword`. LIME agrees.
- The old `related` rows have 12 duplicate pairs and one row without `cword` (measured). A database of a user can contain them. Do not add a unique key.
- A copy of the seed page by page needs the same page size in both files.
- Do not add the 100,000 words and the 1,707 emoji. The shipped file does not contain them, LIME fills them itself, and Windows does not use them. They add about 7 MB before compression (measured by LIME).

**`im` rows.** LIME needs these rows for each filled table: `name`, `source`, `version`, `amount`, `import`, and `keyboard`. If the table has them, it also needs `selkey`, `endkey`, `limeendkey`, `spacestyle`, `imkeys`, and `imkeynames`. The `keyboard` row uses the column `keyboard`, and the other rows use the column `desc`. A copy must keep all columns of these rows.

**License of the model rows.** The language model uses the license [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The file `installer/Phrase-LICENSE.txt` of DIME names its sources:

- 國家教育研究院[「通用詞頻表」](https://coct.naer.edu.tw/page.jsp?ID=41) (定稿 1141208), CC BY 4.0
- MozTW [繁體中文例句](https://github.com/moztw/cc0-sentences/tree/b473f2a3ee52/zh-TW), CC0 1.0
- Tatoeba [華語例句](https://tatoeba.org/zh-tw/downloads), CC BY 2.0 FR
- 數位發展部 datasets [163760](https://data.gov.tw/dataset/163760), [163762](https://data.gov.tw/dataset/163762), and [175337](https://data.gov.tw/dataset/175337), CC0 1.0
- Datasets with the [政府資料開放授權條款](https://data.gov.tw/license):
  - 衛生福利部食品藥物管理署 [11060](https://data.gov.tw/dataset/11060) and [17148](https://data.gov.tw/dataset/17148)
  - 環境部 [6298](https://data.gov.tw/dataset/6298)
  - 內政部警政署 [7505](https://data.gov.tw/dataset/7505) and [38262](https://data.gov.tw/dataset/38262)
  - 國家發展委員會 [22927](https://data.gov.tw/dataset/22927)
  - 國家科學及技術委員會 [41257](https://data.gov.tw/dataset/41257)
  - 客家委員會 [178226](https://data.gov.tw/dataset/178226)
  - 勞動部勞動力發展署 [11205](https://data.gov.tw/dataset/11205)
  - 國立科學工藝博物館 [173797](https://data.gov.tw/dataset/173797)
  - 經濟部智慧財產局 [16414](https://data.gov.tw/dataset/16414)
  - 新竹科學園區管理局 [41245](https://data.gov.tw/dataset/41245)
  - 金融監督管理委員會 [11024](https://data.gov.tw/dataset/11024)
- The readings and the phrase frequencies of [McBopomofo](https://github.com/openvanilla/McBopomofo/tree/154a5537b6e2/Source/Data), MIT

All rows that are made from the model have the license CC BY 4.0. The data of each source keeps its own license. This applies to `ngram`, the new `related` rows, and phrase frequencies in LIME downloads. A product or a download with these rows must include the notice.

**License of the 倉頡 rows.** Cangjie3-Plus, Cangjie5, and McBopomofo use the MIT license. A product with these rows must include `data/NOTICE.txt` of lime-core. That file is on the branch `jrywu/cangjie-tables`.

### 7.3 Size

| File (measured) | Bytes | Compressed, LZX:18 | Compressed, LZX:21 |
|---|---:|---:|---:|
| DIME seed today | 16,232,448 | 5,189,851 | 4,811,039 |
| `lime.db` of LIME | 4,114,432 | 1,486,111 | 1,068,983 |
| Common seed | 17,793,024 | 6,107,591 | 5,663,073 |
| Common seed with a filled `cj` | 19,075,072 | 6,639,627 | 6,215,863 |

- The seed increases by 1.6 MB. Each MSI increases by about 0.9 MB, or about 1.4 MB with a `cj` table.
- `DIME-Universal.exe` contains two MSI files. It increases by about 1.8 MB, or about 2.9 MB with `cj`. The last trial file has 22.2 MB.
- The table above contains the old `related` rows. **The complete seed with the new rows of `related` and `cj` has 21,794,816 bytes, and 7,040,855 bytes with LZX:21** (measured with `scripts/build_common_seed.py`). Each MSI thus increases by about 2.2 MB.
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

**A third number, `ngram_data` in `metadata`, gives the version of the supplied model rows.** A missing number means 0. A release with other rows of `ngram` or `related` gets a larger number, and the other two numbers stay. The seed builder needs the number as an argument and can compare it with the seed of the last release. The manifest of a backup contains it.

- The first part of the upgrade adds tables, and an upgraded database keeps its number or gets 0. The second part replaces the supplied rows if the number of the seed is larger. It writes the number of the seed at the end.
- A merge does not change the number, because it takes learning only. A full restore takes the number of the package.
- `lime_model_upgrade` for DIME and `lime_model_renew` for LIME do the second part. The code is in `src/renew.rs`. The proposal is in section 14 of [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) on the branch `jrywu/ld-qp-core`. The code has two differences from it:
  - It writes `ngram` in parts of 4,000 rows. One transaction for all rows had a lock of 550 ms on a fast PC, and a slow disk needs more. After a stop, the database has old and new scores until the next call.
  - It finds the pairs of the user in `related` with the list of section 8.3, so an edited base score stays.
- DIME.dll does this step without the feature `backup`, because many users never open DIMESettings. In `related`, this build replaces the rows only if the table has no list of section 8.3 and each row is a supplied row without use. Otherwise it leaves the table and writes the old number as `related_data` in `metadata`. A build with the feature then replaces these rows at its next call and removes `related_data`.
- DIME calls the function in each application. A call without work only reads. One process does the work, and another call returns 0 at once. An app container cannot write, so DIME does not call the function there.
- **The text of the old rows (measured with the real models).** `PRAGMA secure_delete=ON` writes zeros over deleted rows and pages. At the end, the step also overwrites the pages that were free before it, and it empties a write-ahead log. A search for 1,193 old rows found 1,148 of them in the file before this change, and 4 after it.
  - The last ones are single copies in the unused part of pages that are in use. SQLite leaves them when it moves rows between pages. Only `VACUUM` removes them, and its lock is too long for a live database. A new backup had none of them.
  - Old backups and old safety backups keep the complete old model. The free space of the disk can also have deleted files of SQLite.
- **The pause after each write is two times as long as the write, but at least 15 ms and at most 1 second.** The step has about 115 writes, so all pauses together need less than about two minutes. A key can read most of the time.

  | Delay for each sync (simulated) | Keys that failed before | Keys that fail now | Total time now |
  |---|---|---|---|
  | None | 0% | 0% | 5.4 s |
  | 30 ms | 59% | 13% | 60 s |
  | 60 ms | 50% | 16% | 97 s |
  | 100 ms | 65% | 15% | 150 s |

  The test had one key each 40 ms and a Windows timer of 1 ms. The value before for 100 ms is from a normal timer. A real slow disk is not measured.
- The step opens the seed for reads only, and it stops before the first change if `integrity_check` finds damage. This check does not find each wrong character or score. A wrong row then stays until the next number. A hash of the content needs a new value in the seed (**proposal** for a later release).
- A seed without the LIME tables gives its model rows only. Later calls then return 1, because there is nothing to do.
- After the step, no row has a score of the old model. A row of the old model that the new model does not have stays only if the user used, imported, or added it. Then it has the text and the data of the user, and an empty `basescore`.
- A restore of an older backup brings its old rows and its old number back. DIME must call `lime_model_upgrade` after each restore.

**Upgrade of a personal database in DIME:**

1. Take the maintenance lock. Start one write transaction. Check the state again, because another process can finish first.
2. If the number is 1 or 2, do the present upgrade of the model to version 3. **This must come first.** After 105 is written, the number no longer shows that the model is old.
3. Create each missing table and index. Keep each existing table, for example `dayi` and `im`.
4. Copy the rows of `related`, `keyboard`, and `cj` with its `im` rows from the installed seed, but only into a new table.
5. Write `ngram_schema` 3 only if the model has the version 3. Write `ngram_data` 0 if the number is missing. The model upgrade ignores a failure today (read), so step 2 must return its result.
6. **Read `ngram_schema` again.** Write `user_version` 105 only if the value is 3. Commit.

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
3. The check of a package permits one virtual table: `emoji_fts` with `fts4` or `fts5`. LIME up to version 6.1.15 also has `dictionary` with `fts3`. A LIME package can have this table too, and the merge does not read it.
4. A restore between the products never copies `emoji_fts` and its helper tables. LIME builds the index again. The merge deletes the search indexes in its private copy before the page check, because an empty index with filled emoji data does not pass this check.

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

### 7.7 New download files of LIME

LIME publishes these files. Released LIME downloads from the branch `master`, without a checksum. A changed file reaches all users about five minutes later (read and measured by LIME). These rules apply:

1. Give the new files new names. Test them with the released version 6.1.38 before a LIME version uses them.
2. Keep the present `basescore` of each existing code and word exactly. A new code of an existing character gets the present value of that character. Only new characters get new values.
3. Use integers from 0 to 1,000,000. The value 0 means "no frequency". `score` is 0 in each row.
4. Put exactly one file into each ZIP. The notice must then be next to the ZIP and in the application.
5. Use the journal mode `delete`, not WAL.

The rows of `cj` in the DIME seed use the scale of `data/README.md` of lime-core. The DIME seed has no old users, so it does not need the present LIME values.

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

For the second reason, the learning entry also ends in `.sqlite`. **Store the entry `databases/learning.sqlite` without compression.** Released iOS refuses a package if one entry has a compression ratio above 100, if the total is above 500 MB, or if it has more than 10,000 entries (read by LIME). An almost empty learning file is close to this ratio.

The manifest gets `format` 2. It has these additional fields:

- The role of each database, and `ngram_schema`
- The supplied model rows: included or left out
- The source product and its version
- The version and the source of each filled table. For `scj`, this is the version of the supplied file.
- The identity of the converter, if the converter ran. See section 9.3.
- The role "The table cj of LIME" for `lime_cj`, and the same for `lime_cj5` and `lime_dayi`, if the package has these tables
- `ngram_data`, the version of the supplied model rows

DIME continues to read format 1 with `databases/dime.db`, because trial users have such backups. A trial version refuses format 2 with the message for a newer version (read).

### 8.3 Merge rules

**A package is untrusted data.** lime-core puts each database of a package alone into a new empty folder. SQLite never gets a WAL file or another file of the package. The only exception is a rollback journal that passes the check below.

**A backup from an interrupted change.** Released LIME copies its files, also during a change. The package then has a damaged database and a rollback journal that repairs it. But a journal can also have the name of any file at its end, and some SQLite versions delete that file (proved in a review with SQLite 3.51.2). Thus lime-core checks the journal first:

| Journal | What occurs | Report |
|---|---|---|
| No content | lime-core deletes it. The database is complete. | No detail |
| Content, no name at its end, and a correct size in its header | SQLite repairs the private copy. | `repaired` |
| Content, but a name at its end or a wrong size | lime-core deletes it. The restore continues only if the database passes the integrity check. | `interrupted-change` |

SQLite makes the database as large as the header of the journal says. The size is correct if it is not larger than both files together. If the preparation fails, the error names the journal.

The rules use names, codes, and words. They do not use `_id` as an identity. Two exceptions exist: the first rows of `scj`, and the number of supplied `related` rows in the seed of DIME.

| Data | Rule |
|---|---|
| Empty or missing table in the package | Keep the table of the target. Report "kept". |
| Table filled only in the package | Add all rows with all common columns, and the `im` rows of the table. |
| `cj`, `cj5`, `dayi` | DIME fills these tables. It keeps the LIME table under the names `lime_cj`, `lime_cj5`, and `lime_dayi`. See section 8.4. |
| Score of a row in both tables | For the same code and word, take the larger `score`. If the list of changed rows is known, take the side that changed. See below. |
| Table filled in both, DIME only keeps it, same or unknown source | Add each row that the target does not have, also with `score` 0. Take the `im` rows of the package. |
| Table filled in both, DIME only keeps it, different source | Take the table of the package with its `im` rows. Keep the learned rows of the old table. Report the number of its other rows. |
| Table filled in both, in use (`cj` in DIME, each table in LIME) | The same source: add each row that the target does not have. A different or unknown source: add only learned rows, and report the number of the others. |
| `<table>_user` | Take it, also if its table is empty. If both sides have it, add the missing rows and take the larger scores. |
| `related` | Take the larger `score` for each pair. Add each unknown pair that has a score. Also add a pair of the user with `score` 0. Keep a `basescore` that the user wrote. For duplicate pairs, `basescore` comes from the edited row, or from the row with the largest `score`. |
| Later tables for 行列 | Copy them completely if the target has none. See section 12.2. |
| A table that lime-core does not know, or a table without a necessary column | Leave it out, name it in the report, and continue. |
| `ngram` | Take only learned rows and phrases of the user. Take the larger `userscore`. Keep `basescore` of the target. Add the import order of the package after the rows of the target. A phrase that the user added on one side is an added phrase in the result. See section 8.6. |
| `dictionary`, `emoji_user` | Take rows with use. Take the larger count and the newer time. LIME fills its own words and emoji first. |
| Settings | Take none until the mapping table exists. An unknown key does not stop the restore. |
| `keyboard`, sync tables of iOS, `generation`, `emoji_data`, `emoji_fts` | Never take them. |
| `dayi` | See section 8.4. |

- **Larger value, never the sum.** A second restore of the same package then changes nothing.
- **The source of a table:** compare the `im` rows `source`, `import`, `version`, and `name`. A missing row says nothing, because an iOS backup can have old or missing `im` rows.
- **One principle for the report:** "merged" means that no row stayed out. In each other case, the report names the table, the number of rows, and the reason. `include/dbserver.h` lists the reasons.
- **Warnings and information:** some numbers occur in each normal merge, for example the supplied pairs of LIME (`supplied-pairs`) or the rows that are only in the LIME table (`only-in-lime-table`). They are information, and the status stays `Done`. A warning gives the status `Partial`.
- **`larger-score`** is also information. The package has a lower score than the target for the same row, and the larger score stayed. This occurs with an older backup. It also occurs with `scj` if both sides changed the row.
- **`scj` has supplied scores.** All 77,295 rows of `scj.limedb` have one (measured). A pick on Android can also make the score of other rows lower (read by LIME). The larger value is thus not always the learned value.
- **List of changed rows (proposal of LIME, in the code).** `lime_score_base(tbl, code, word, score)` has each changed row with its supplied score, or NULL for a new row. `lime_score_mark(tbl)` has the name of each table with a complete list. LIME writes the old score in the transaction of the first change. An import empties the list of its table and sets the mark. DIME keeps the list with the table.
- **With a list:** if one side changed a row, take that side, also if the score is lower. If both changed it, take the larger score. A list on one side is sufficient if both tables have the same source.
- **Tables from before the list:** lime-core contains the supplied scores of `scj.limedb` (34 KB). It uses them if the first 77,295 rows have exactly the codes and words of that file. It then writes the list, so this occurs one time. The older `scj.zip` has the score 0 in each row, so the larger score is correct. If the source is unknown, the scores of the target stay, and the report says so.
- The built-in scores have priority over a list. Released LIME does not write the list, so a list can have gaps after a downgrade.
- **`<table>_user`** is a copy of learned records that LIME makes when the user deletes a table. It can be the only copy. Its counts can be old, and it can contain phrases that the user deleted later.
- **Learning after a downgrade:** if both converter identities agree, the converter does not run. The report gives the number of rows with more learning in the tables than in the model. They stay in the kept tables.
- **Pairs of the user and edited pairs in `related`:** LIME changes only `score` when it learns. The edit page of Android writes only `basescore` (read in the code of LIME). lime-core compares each row with the supplied rows. A row with the same words and the same `basescore` is an unchanged supplied row. The number `_id` has no effect.
  - The library contains a list for each known supplied table: LIME up to 6.1.38 (64,325 pairs, 217 KB), and the table of `d9466e7` (93,301 pairs, 362 KB, CC BY 4.0). A list has a part of a hash and the base score for each pair, and no text. All releases up to 6.1.38 with `basescore` have the same table (compared in the Git history of LIME).
  - A database carries the list of its supplied rows in the table `lime_related_base`. Section 8.7 has the format, and the rules for a database without a good list. LIME 6 does not write this table (decided). `lime_related_update` writes it. DIME writes it before the first merge, from the number `related_rows` of its seed.
  - A pair of the user with an empty `basescore` and without a score counts. If it is not certain who made a pair, the pair stays. LIME before 2015 had other supplied rows without a number, and they stay too.
- **Order for `emoji_user`:** its `value` refers to a row of `emoji_data`. DIME has no such rows, so it keeps the usage rows for LIME.
- **Transactions:** DIME has one file, so all database changes of one restore are in one transaction. LIME has two files. It writes `learning.db` first and `lime.db` second. Each step can run again with the same result.
- **Order in LIME: convert first, then merge.** A merge puts learned rows of DIME into the tables. A conversion after it would take them for old learning and bring back phrases that the user deleted. Thus `lime_merge_files` converts first if the learning file is not converted.
- **Generation:** a merge does not change it, because existing learning stays valid. In DIME, SQLite reports the change to the caches through `data_version`. LIME on iOS must publish a new snapshot and increase the revision of the table. LIME on Android must clear its Java caches.
- **Deletion by the user:** if the user deletes a phrase or resets the learning, the product deletes the table row and the model row. A restore of a package from before the deletion brings the phrase back. This is normal for a restore. The text for users must say this.
- The safety backup comes first. No restart is necessary.

**Tables that DIME keeps for LIME (decided).** The restore report says "kept, not used in DIME". The `im` rows are necessary, because LIME identifies and shows a table with them. DIME keeps only the learned rows of `dictionary`, because LIME fills the other words itself (**proposal**).

| Example of a kept table (measured) | MB |
|---|---:|
| `ez`, `wb`, `tricode` | 0.6 to 0.8 |
| `array`, `pinyin`, `phonetic` | 1.2 to 2.0 |
| `scj` | 2.9 to 3.5 |
| `dayiunip`, `phoneticcomplete`, `hs` | 6.6 to 9.4 |

The copy uses the same loop as the other merges, so the additional work is small. The cost is space in `lime.db`, in each backup, and in up to five safety backups. The time for a large table in a live database is not measured.

**New supplied `related` rows for a present LIME user.** An update of the app does not bring new rows, and the import of released LIME deletes the learned rows. `lime_related_update` starts with the new rows and merges the old table of the user into them, in one transaction.

| Pair in the old table | Result |
|---|---|
| With a score, also in the new file | The score stays. The pair gets the new `basescore`. |
| With a score, not in the new file | The pair stays, and keeps its place with a new number. If a later file has it again, it gets the supplied number. |
| With a `basescore` from the user, or with an old number and not in the new file | The pair stays, and gets a new number for its old place. See the rules below. |
| Unchanged supplied pair without a score | It stays out if the new file does not have it. |
| Supplied pair that the user deleted, or whose words the user changed | It stays out. The list of supplied rows has it, and the old table does not. |

- LIME calls the function for a new installation too, before the user can edit a pair, and after each restore of a backup. The first call uses the file that the database started from. It writes the list of the supplied rows, also without other work. A second call changes nothing. `lime_model_renew` has the same rule.
- **Limit:** a database that started from a table that the library does not know has the number of its supplied rows, but no list. If the first call already has a newer file, the function cannot see earlier edits and deletions.
- **Only the edit page of Android writes `basescore`** (0 to 9,999). The page of iOS writes `score`.
- **An edited pair keeps its place, and not its number (decided by LIME).** The old supplied values are 1 to 725, and the new values go up to 625,018.
  - Raised, or without an old supplied number: the same number of pairs stays before it.
  - Lowered: the same number of pairs stays behind it. The number is never above the new supplied number.
  - The new table has no pair with this first word: the number stays.
  - The place is after the last pair: the lowest number minus 1, but at least 0.
  - Several edits of one first word: from the largest old number to the smallest, so that their order stays.
  - Between two equal numbers or two following numbers there is no space. The pair then gets the number of the next pair.
  - **The direction stays for later updates.** The new number of a raised pair can be less than its new supplied number, so a comparison would show the wrong direction at the next update. `lime_related_base` therefore has a mark for each pair with a number of the user: a hash, the direction, and the number that the update wrote. A number between this number and the supplied number keeps the old direction. A number outside of both is a new edit.
  - A raised pair can get the same number as the supplied row by chance. The mark shows that it is an edit, so it does not go away later.
  - The function calculates only if the list in the database differs from the list of the new file. So a second call does not move a pair.
- **A deleted pair stays out, but a doubt brings the row.** All new rows come if the old table is empty, or if more than 1 in 20 supplied rows is missing since the last call. Then an import probably replaced the table. The mark of a deletion shows which rows an earlier call knew. With this mark, a deleted pair also stays out if one file does not have it and a later file has it again. A row also comes if two new pairs fit one missing entry of the list.
- The list has a part of a hash. If the new file does not have the deleted pair, another new pair can fit its entry by chance. The probability is about 1 in 45,000 for each deleted pair (calculated). The new pair then stays out in later updates too. This case is accepted.
- **Android:** the rows get a new `_id`. LIME opens the database again and clears its suggestion cache after the call.
- **iOS:** LIME calls the function only when no learning waits in the keyboard. It raises the revision together with a table fence.

### 8.4 The tables that DIME fills: `cj`, `cj5`, and `dayi`

**`cj` and `cj5`.** DIME fills `cj`, and it can fill `cj5` later. A LIME user can have another table with this name, and LIME users keep their table until they agree. So DIME keeps the table of the user as `lime_cj` or `lime_cj5`, with all rows, its `im` rows, and `<table>_user`.

- LIME to DIME: the scores also go to `cj` by code and word. A learned row that `cj` does not have becomes a row of the user in `cj`. The other rows are only in `lime_cj`, and the report gives their number.
- DIME to LIME: `lime_cj` goes back into `cj`. Then `cj` takes the scores and the learned rows of the DIME table. A LIME without a `cj` table gets the DIME table only if the package has no `lime_cj`.

**`dayi`:**

The Windows Dayi table and the Dayi table of LIME are different tables. DIME keeps both. The Windows table never goes to LIME, to the seed, or to a repository.

| Table in DIME | Content | Use |
|---|---|---|
| `dayi` | The table that DIME builds from the Windows file | Input in DIME |
| `lime_dayi` | The Dayi table of a LIME user, with all columns. Its `im` rows have the code `lime_dayi`. | None. The report says "kept, not used in DIME". |

**LIME to DIME:**

1. Put the LIME table into `lime_dayi`. If `lime_dayi` is filled, use the merge rules of section 8.3.
2. Never write LIME rows into an empty `dayi`. `dayi_store` treats a filled table without a DIME version as a table of the user and never builds its own table (read). The Dayi lookup and 二碼模式 would then lose their table.
3. If DIME has its `dayi` table, raise the `score` of each row with the same code and word. A LIME score for a different code stays in `lime_dayi`.
4. Convert the learned phrases as for each other table.

**DIME to LIME:**

1. If LIME has no Dayi table, put `lime_dayi` back as `dayi`, with its `im` rows. If LIME has one, use the merge rules of section 8.3.
2. Merge the scores of the DIME table `dayi` by code and word. Add no other row of a table with a `dime-dayi-` version. If LIME has no Dayi table and the package has no `lime_dayi`, the report asks the user to download the Dayi table and to restore again.
3. The report says that a choice of a Dayi character in DIME does not move this character in LIME. See section 11.2.

Thus the path from LIME to DIME and then to a new phone loses no Dayi table. `lime_dayi` is in each DIME backup.

A DIME backup that DIME restores contains both tables.

### 8.5 What each direction gives

| Case | Restored | Left out | Protection of old versions |
|---|---|---|---|
| DIME to new LIME | Learned phrases and pairs, the learned order of `cj`, kept LIME tables with their `im` rows, `lime_cj` as `cj`, `lime_dayi` as `dayi` | Supplied model, Windows Dayi table, settings until the mapping table exists, readings that LIME cannot use yet (it stores them) | |
| DIME to released LIME | Nothing | Everything | No entry ends in `lime.db`, `.db`, or `.limedb`. LIME refuses the package before it changes data (read by LIME). |
| New LIME to DIME | Learning, the learned order of `cj`, all other tables as kept tables, `cj` as `lime_cj`, `dayi` as `lime_dayi` | Layouts, emoji data, sync tables, settings until the mapping table exists | A DIME trial version refuses format 2. |
| Old LIME to DIME | The same. The converter first makes `ngram` rows. | The same | |
| New LIME to released LIME | All tables and their scores | Learning that is only in the model | The entry `lime.db` keeps the number 105. |
| DIME trial backup to new DIME | Everything, after the upgrade. This also applies to a safety backup that the trial version makes from a common database. | Nothing | |

A user can still make a ZIP file by hand from the DIME file `lime.db`. Released LIME then accepts it and replaces its data. Only a LIME update can prevent this.

### 8.6 Phrases that the user adds

A user can add a phrase in 智慧選字. DIME and LIME use the same functions of lime-core for it: add, remove, tell the state, and list. The headers are `include/model.h` for DIME and `include/lime_phrases.h` for LIME. DIME gives the input method, and LIME gives the name of the table.

**The row.** One phrase is one row of `ngram`. A new phrase has 2 to 8 Chinese characters, and each has its key. This limit does not depend on the limit of the automatic learning. The context is `@` and the keys, with one space between them. Each key starts with the prefix of its table.

**The prefixes.** The automatic learning sets the uses of the other words with the same keys to 0. With a shared prefix, one table could erase the learning of another table. Thus each table has its own prefix:

| Table of LIME | Input method of DIME | Prefix |
|---|---|---|
| `phonetic` | 注音 | None |
| `dayi` | 大易 | `#d/` |
| `dayi`, in 二碼模式 | 二碼模式 | `#e/` |
| `array` | 行列 | `#a/` |
| `cj` | 倉頡 | `#c/` |
| `custom` | The own table of the user | `#g/` |
| Each other table: `array10`, `cj4`, `cj5`, `scj`, `ecj`, `ez`, `hs`, `pinyin`, `tricode`, `wb`, and `imtable2` to `imtable10` | None | `#`, the name, and `/`, for example `#cj5/` |

- A key of `cj` starts with `#c/` for each 倉頡 file that the table can contain.
- The functions of `lime_phrases.h` take the name of the table, and the list gives it back. The name for 二碼模式 is `dayi_two_key`. Each other name is an error. A key with the prefix of another table is also an error.
- LIME must use the same prefixes for all keys that it gives to the learning of lime-core.
- A backup keeps each row. A merge handles a row with an unknown prefix in the same way as each other row. The list of LIME gives an empty name for such a phrase, and the user can remove it.
- The list of DIME shows the phrase of a LIME table such as `cj5` with the method 注音 and with the prefix in its keys. DIME can remove it.
- The converter for old LIME learning (section 9) writes rows without keys. A row of a LIME table has only the joined code of all characters, so the keys of each character are not known. These rows have no prefix, and all tables share them.
- The rows with an empty context and the pairs of words also have no keys. All tables share them.

**The mark is a negative number in `customorder`.** No new column is necessary.

| `customorder` | In a row with the context `@...` | In a row with an empty context |
|---|---|---|
| NULL | Not added | Not from Phrase.cin |
| 1 or more | Added by a DIME 2.0 trial version | The import order of Phrase.cin |
| -1 | Added | Not used |
| -2 | Reserved for a blocked phrase | Not used |
| -3 | Added, but a newer correction in 二碼模式 replaced it | Not used |

- The graph tests only if the number is 0. Thus -1 gives the same score and the same order as the old mark 1.
- Add returns the old state. For an undo, the application removes the phrase only if the old state was "not added".
- Only add has the strict check. The list shows each row with a mark, also a row of an earlier version with one character or with punctuation. Remove and state accept each phrase of the list.
- The state of a mark that this version does not know is "reserved". An add replaces such a mark, for example a block of a later version. The application must not undo such an add with remove.
- Remove takes back the mark. `basescore` and `userscore` stay. It deletes the row only if both are empty.
- Add has an option that also counts one use of the text, in the row with the empty context. It is off by default. The undo with the same option takes back this one use. LIME uses the option. The owner has not decided this for DIME.
- The synchronization of Phrase.cin and `clear` do not change an added phrase. The effect of a correction in 二碼模式 is below.
- A read-only database and a different generation refuse add and remove.
- The merge does not change the order numbers of Phrase.cin into marks. It leaves out a mark that it does not know, and the report says `unknown-mark`.

**Effect of a correction in 二碼模式.** One newer correction of the same keys wins against an added phrase. The row gets the mark -3 and loses its uses. The graph then does not see the row, as if it did not exist. The list still shows the phrase, and the user can remove it. A new selection of the phrase counts as for a phrase without a mark. A new add writes the mark -1 again.

The version before the marks (`88aaa4e`) deleted the row. A test compares both versions with 300 random profiles and 6 corrections each. Half of the profiles have added phrases. The order and all path scores are equal, bit for bit. In the other modes, a correction of the same phrase gets -0.6, so one correction is sufficient (read in the code).

**An older DIME does not know the mark -3 (accepted).** It shows the replaced phrase as an active added phrase. The next correction there removes the phrase, also from the list. No other data of the user is lost. This case needs a user who goes back to an older version, or who restores a new database there.

**The undo is not exact in these rare states:**

| State before the add | After the add and its undo |
|---|---|
| A row without a score, a use, or a mark | The row does not exist. No function of lime-core makes such a row. |
| The text has 1,000,000 uses, and the option counts one use | 999,999 uses |
| The mark -2 of a later version | The add replaced the mark. The state "reserved" tells the application to make no undo. |
| Added, but replaced by a correction (-3) | The phrase is active again. Its state was "added", so the application makes no undo. |

**Removal of a phrase that has uses.** The row stays with its `userscore`, so the phrase can still be first. A separate function "forget this phrase" must do more than remove:

- It sets `userscore` to 0 in the rows of the text with the contexts empty, `@`, `*`, and `+` for the same keys. It deletes the rows that are then empty.
- It decides about the pairs that contain the text. A pair does not show if it came from this phrase.
- It cannot be undone without a copy of the old scores.
- A phrase with a supplied score can still be a candidate.

**Blocked phrases (decided for LIME, a later step).** A removed phrase is blocked. The search and the automatic learning skip it, and only a new add brings it back. The block applies to the text, in all input methods. The code does not block phrases yet.

**Proposal for the block and for a phrase without keys:**

1. A row keeps the keys if they are known. A row for the text only has the context `@` without keys. A block is one such row with the mark -2.
2. The block has priority over each added row with the same text.
3. A new add deletes this row and returns the state "blocked". An undo of the add writes the row again.
4. The search reads all blocked texts one time and keeps them in memory. It reads them again after a change of `data_version` or of the generation. One key then needs no additional query.
5. The index `imported` on `customorder` finds the marks. It exists in the DIME seed, and lime-core makes it in a new learning file of LIME. A new index and a second row for each added phrase are not necessary.
6. The synchronization of Phrase.cin changes only rows with an empty context, so it cannot remove a block. The phrase stays in the import, and the search skips it.
7. In a merge, blocked is the result if one side has the block. The rows have no time, so the merge cannot know the last action. After a block on one device and a later add on the other device, the user must add the phrase again.
8. A DIME version that does not know -2 handles the row as follows: it never searches the context `@`, so the row has no effect.

| Query on the DIME seed with 509,252 rows (measured, one PC, SQLite 3.51.2) | Time |
|---|---:|
| State of one text, row with the context `@` | 0.03 ms |
| State of one text with the index, 300 marks | 0.06 ms |
| The same with 50,000 rows of Phrase.cin | 0.06 ms |
| State of one text without the index, all rows with `@` | 19 ms |
| List of all added phrases, as in the code now | 17 ms |
| A new index on `word` | 285 ms and 8.9 MB |

The condition `customorder<0` is important. With `customorder IS NOT NULL`, the query also reads each row of Phrase.cin (2.1 ms). A row of a trial version has the mark 1, so an upgrade must first change 1 to -1 in the rows with keys.

### 8.7 The table `lime_related_base`

The table has the list of the supplied pairs, and marks for the pairs that the user changed. Only lime-core and `scripts/build_related_base.py` write it. An operation that copies or replaces `related` must copy or delete this table in the same transaction. lime-core also finds the case where this did not occur.

```sql
CREATE TABLE lime_related_base(part INTEGER PRIMARY KEY, data BLOB NOT NULL)
```

**Parts.** The list and the marks are two streams of bytes. The parts 0, 1, and so on have the list. The parts 1,000,000, 1,000,001, and so on have the marks. A stream is the content of its parts, in the order of `part`. A part has at most 200,000 bytes. Without marks, there is no part from 1,000,000. A merge can write marks into a database without a list, because its rows can be from several tables. The table then has no part below 1,000,000, and `lime_related_update` writes the list later. The table has exactly these two columns. If it has others, lime-core makes it again.

**Start of each stream, version 1.**

| Bytes | Content |
|---:|---|
| 3 | `LRB` in ASCII |
| 1 | The version: 1 |
| 32 | SHA-256 of the 4 bytes before it and of all bytes after it |
| Others | The packed data: raw DEFLATE, without a zlib header |
| 0 to 5 | Only for the list: the number of the table, as one LEB128 number |

**Number of the table.** It shows which of two supplied tables is older. LIME 6.1.38 has the number 1, `d9466e7` has the number 2, and each later table has a larger number. `scripts/build_related_base.py --into <database> <number>` writes it.

- If the table of `supplied` has a smaller number than the table of the user, `lime_related_update` changes nothing and returns `LIME_NEWER` with the detail `related`. `lime_model_renew` renews the model, leaves the pairs, and reports `newer-table`.
- If a number is absent, the table has no age. The update then works as before. For a list with exactly the rows of a known table, lime-core knows the number. If a database has the rows of two known tables, the larger number counts.
- The number stays with its list. A backup and a restore copy both. A merge keeps the rows, the list, and the number of the target.
- lime-core before this number (for example `9d5e3f8`) ignores the bytes after the packed data. All tests of `9d5e3f8` pass with a number in each list. If this version installs a new table, it writes the list without a number.

**Numbers.** The unpacked data has only LEB128 numbers without a sign: 7 bits in each byte, the lowest bits first, and the bit 128 if more bytes follow.

- **List:** the number of rows `n`. Then `n` places from the smallest to the largest, each as the difference to the place before. Then `n` base scores in the same order. A negative or empty base score is 0.
- **Place of a pair:** `hash * n * 65536 >> 64`, calculated with 128 bits. The hash is the first 8 bytes, big-endian, of the SHA-256 of the first word, one zero byte, and the second word, in UTF-8.
- **Marks:** four numbers for each mark: `rows`, the place, the note, and the value. They are sorted.
  - Notes: 0 raised, 1 lowered, 2 pair that always stays and whose number is not from the user (a learned pair, or a pair of unknown origin), 3 deleted.
  - For a deleted pair, `rows` is the number of rows of the list that had it, and the value is 0. For the other notes, `rows` is 4,294,967,296, and the value is the number that the update wrote.
- **Limits:** a list has 1 to 1,000,000 rows and at most 16 rows at one place. There are at most 1,000,000 marks. A stream has at most 32 MiB of stored data and 32 MiB of unpacked data. lime-core checks the stored size before it reads a part. A stream above a limit is damaged. The largest real list has 93,301 rows and 362,000 bytes.

The same rows always give the same unpacked data. The packed bytes can change with another version of the DEFLATE library, so compare the unpacked data.

**What the start tells.**

| Start | Result |
|---|---|
| Version 1, correct sum | The stream is used. |
| `LRB`, but a wrong sum or the version 0 | The stream is damaged. A damaged list has the effect of no list. Damaged marks have the effect of no marks. |
| Higher version, correct sum | `lime_related_update` and `lime_model_renew` change nothing and return `LIME_NEWER` with the detail `lime_related_base`. A merge leaves `related`, reports `newer-list`, and merges the other tables. DIME renews its model and leaves `related`. |
| No `LRB` | The format of `d21a50a`: only the packed data. lime-core reads it. The next `lime_related_update` writes it with the start. |

A later version must keep the first 36 bytes, so that an old version can recognise it. The sum includes the version, so a changed bit in the version is damage. A version before this format takes the new format for a damaged list.

**A database without a good list.** This can occur after LIME 6, after a restore, or after an import that replaced only `related`. The rules are the same for a list that is missing, is damaged, or does not describe the rows.

1. A list describes the rows if at least half of its pairs are present, and 9 of 10 of these have the number of the list or of a mark. A list with fewer than 1000 rows always describes them. Such a list is the only origin of the rows.
2. In the other cases, lime-core compares the rows with the list in the database, the known tables, and the new table. The table with the most equal rows is the best one.
3. If the best table describes the rows (rule 1, for each number of rows), a pair with its number is a supplied pair. A pair of this table with another number is an edit of the user. A second table counts in the same way if 9 of 10 pairs that only this table has are present with its number.
   In all other cases, it is not certain who made a pair with the number of a table, or a pair of a table without a number. Such a pair always stays, also if a later table does not have it. It takes the number of the new table, and a mark keeps this knowledge.
4. A missing pair of the best table was deleted by the user. The limit of 1 in 20 rows stays. The same rule is used for the pairs that only a second table has, if at least 95 of 100 of them are present.
5. A pair can be in several tables with different scales. The 32 rows before it and after it show which table gave the numbers there. Only an edit with the scale of another table gets a new number. If no table has the number of a pair, these rows also decide for a pair that only the old table has, or that no table has. The import of LIME 6 gives such a pair a calculated number in the new scale.
6. If `related_rows` tells the number of supplied rows and no known table with this number of rows describes them, the first rows are the supplied ones. This number counts only if the table `lime_related_base` does not exist, at least 19 of 20 of these rows are present, and each of them has a number above 0.

Limits:

- An edit that has by chance the number of a known table is lost. With a good list, this does not occur. The table shows how often it occurs for the 31,400 pairs that are in both known tables:

  | New number of the edit | Rows of the new table, number of the old table | Rows of the old table, number of the new table |
  |---|---:|---:|
  | 1 | 5.35% | 0.01% |
  | 10 | 2.15% | 0.10% |
  | 100 | 0.18% | 0.25% |
  | Random, up to 2 times the old number | 0.38% | 0.16% |
  | 0 or 9,999 | 0% | 0% |

- If an import brings a deleted pair back, no data shows the deletion.
- The edit page of Android permits 0 to 9,999. If the pairs of the old table still have their old numbers, a pair with 9,999 is the first one, and it stays the first one after the update. If two pairs of one first word have 9,999, only one of them can be the first one. In the new table, some first words have larger numbers. There, a user cannot move a pair to the first place on this page.
- LIME before 2015 had other supplied pairs without a `basescore`. An imported text file can have the same form, and nothing shows who made the pairs. So all these pairs stay, also the old supplied ones. They have the number 0, so they come after the supplied pairs.
- If most of the known pairs have no number, each number of the user is above them, also the number 1. This rule applies to a first word if none of its supplied pairs has a number. If the number of the user is by chance the number of a known table for this pair, the edit is still lost. In a test with 2,100 raised pairs for each table, these numbers of pairs were not the first ones after a restore: 34 for the table of 2015 (1,219 before this rule), 120 for the table of 2010 (812 before), and 8 for a text file with 20,000 pairs (978 before). In 1,400 of the 2,100 edits, the user wrote 9,999, and all of them were correct.
- If an import stopped after a part of a new table, the pairs of this part are not certain. They stay after later updates. In a test with 30 of 100 rows of the new table, 2,164 old pairs stayed.

**An import of a table of a user.** LIME replaces the rows of `related`. If the file is a database with `lime_related_base`, LIME takes this table too. For each other file, LIME empties `lime_related_base` and does not delete it. Then LIME calls `lime_related_update`. In a test with real tables and 5,000 imported pairs without numbers, all pairs stayed after three updates. The same was true for 4,982 pairs with the number 1. Before this rule, 97 and 1,036 of them went away. `include/lime_files.h` has the steps.

**A table that lime-core does not know.** Without a list, more than 1 in 10 of the pairs with a number usually have a number that none of the compared tables has. Pairs without a number do not count here. A user does not edit so many pairs. lime-core then uses the numbers of the new table, also for real edits of the user. The scores stay. A pair that the new table does not have stays, and it looks like a pair of the user from then on. The report has `unknown-table=<rows>` and the status Partial. In a test with an invented later table, no supplied pair of the new table had a wrong number after the first update. 1,046 old pairs stayed, and 100 of 200 deleted pairs came back. Before this rule, 84,349 pairs had a wrong number.

**A merge.** The package and the database can have different tables. An edited pair of the package gets a number for its place, as in an update, and a mark. A pair with the scale of the database keeps its number. If the user also edited the pair in the database, the larger number stays. The deletions of the package have no effect. In a test with real tables and 1,456 edits, all 1,000 raised pairs were the first ones after the merge and after the next update. Before this rule, 411 of them were.

**A later supplied table.** Each table that we publish must have its list. Run `python -I scripts/build_related_base.py --into <database>` as the last step. `lime_related_update` accepts only a supplied file with a list of exactly its rows, or a known table. For another file, it returns `LIME_ARGUMENT` with the detail `no-list`. So an exported table of a user never counts as supplied. `lime_model_renew` does not need a list, because its file is the database of the installation.

If a table was published without a list, make a list file with the same script, and add one line to `KNOWN` in `src/merge/pairs.rs`. Add the license of the table to `THIRD_PARTY_NOTICES.md`.

**DIME.** A restore in DIME uses the same rules. A DIME of `fd38e9f` knows only the released table and its own seed. If its seed is later than the table in a backup of LIME 6, it takes supplied pairs for edits. In a test with an invented later table, 84,757 of 87,770 pairs got the number of the old table, and 7,151 old pairs came in. With the same seed as the backup, the result was correct. DIME must therefore use this version of lime-core before it gets a later table.

## 9. Converter for old LIME learning

### 9.1 Input and output

**Input:** the tables of a LIME database without the converter mark. **Output:** learned rows in `ngram`. The converter is one function in lime-core. It never changes the input. In LIME, Java or Swift reads the rows and gives them to the function, because lime-core does not open `lime.db` there.

### 9.2 Rules

| No. | Rule |
|---|---|
| 1 | Read each table of an input method, `custom`, and `imtable2` to `imtable10`. Read `<table>_user` only if its table is empty or missing. |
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

Each conversion has one random **identity**. LIME stores it in both files: in `metadata` of `learning.db` with the key `lime_learning`, and with the same key in the small table `lime_core(key, value)` of `lime.db`. The converter runs if the identity is missing in one file or different in the two files.

The order in LIME is:

1. Write the rows and the mark into `learning.db` in one transaction.
2. Write the identity into `lime.db`.

A stop between the two steps repeats the work. The larger value makes this safe. DIME has one file, so one transaction is sufficient.

A mark in `learning.db` only is not sufficient. A user can return to released LIME, restore an old backup there, and upgrade again. Released LIME replaces `lime.db` and does not know `learning.db`. The old mark would then stop the converter.

| Case | Result |
|---|---|
| The process stops before the first commit | No rows and no mark. The next start repeats the work. |
| The process stops between the two files | The identity is missing in `lime.db`. The next start repeats the work and changes no count. |
| The converter starts again | The same identity in both files stops it. |
| A run without the mark | No count doubles. A phrase that the user deleted comes back (measured). So the mark is necessary. |
| LIME restores an old LIME backup | The restored `lime.db` has no identity. The converter runs one time. |
| LIME restores a new LIME backup | Both files contain the same identity. No conversion. |
| Released LIME restores an old backup, then LIME gets the upgrade | `lime.db` has no identity. The converter runs one time. |
| DIME restores an old LIME backup | The converter works on the unpacked package. The live DIME database gets no mark. A second restore changes no count. |
| Downgrade of LIME and a new upgrade | No conversion. Learning from the time of the downgrade stays in the old tables. The search of all rows still finds it. A restore in DIME reports the number of these rows. |

The identity never comes from the content. LIME continues to raise scores in the same tables, so a hash would change after each pick and deleted phrases would come back. LIME agrees.

### 9.4 Tests

| Test | Result |
|---|---|
| Fixed cases: LD and QP rows of one phrase, `<table>_user`, characters outside the first Unicode plane, six characters, one character, negative score, limit, `scj`, duplicate pairs, empty words, each kind of sign, existing `ngram` rows | Passed |
| Second run with and without the mark. Deleted phrase. | Passed |
| 30 supplied packages without learning | 0 records |
| 5,000 phrases and 2,000 pairs in a database of 19.9 MB | 132 ms, all counts correct |
| 20,000 phrases and 8,000 pairs in a database of 21.5 MB | 210 ms, all counts correct |

All rows are measured. **All learning in these tests was generated. No real learned data of a LIME user was tested.** The script is a prototype of the rules. The Rust code passes the same cases on Windows, also with 30 supplied packages and with a stop between the two files. Android and iOS are not tested.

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

**The work on LD and QP in lime-core has started (decided).** The next LIME release needs them before `phonetic` can stop using its phrase rows. The necessary steps are 3 to 9 and 13 to 15 in section 11 of [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md). LD for `cj` is not in these steps.

Until LD and QP are ready, LIME writes each new phrase into its table **and** into the model. LIME plans this for all input methods that stay on the present search. The learning is then in the model, and the user loses nothing. The better predictions come later.

## 11. 倉頡 in DIME

DIME uses `cj` in its next release (**decided**). A restore takes the table and its learning in both directions with the rules of section 8.3. The supplied tables are **decided**: `cj` is Cangjie3-Plus, and `cj5` is Cangjie5. Both use the MIT license. The branch `jrywu/cangjie-tables` of lime-core has the sources, the rules, and the script for the rows. Do not copy `cj`, `cj5`, `cjbig5`, `cjhk`, or `ecj` from LIME, because LIME does not name their sources.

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

The present `cj` table of LIME agrees with version 3 in 26,717 of 28,571 pairs and with version 5 in 26,006 (measured by LIME). LIME users thus keep most of their codes.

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

The branch `jrywu/common-db` has the seed builder, the upgrade, the converter, package format 2, and the merge in both directions. These are the steps 1, 3, 4, and 5 for lime-core. The DIME parts of these steps are open. A LIME backup of 12.6 MB with six real tables and generated learning took 2.1 seconds to restore, with its safety backup (measured). The longest read of another connection was 49 ms. An earlier run with 29 MB took 1.6 to 3.0 seconds.

DIME must do this work:

- Accept a seed with the number 105 in the C++ model.
- Call `lime_model_upgrade` from a worker.
- Show the lines with `Part::Rows` in the restore report, with the new status `Partial` and the reasons.
- Show the new code `ReadOnly`.
- Build the installed `lime.db` with `scripts/build_common_seed.py`, and add the notices.

**The C interface for LIME exists on the same branch.** `include/lime_files.h` has the conversion, the merge, and the package writer. `include/lime_phrases.h` has the phrases of the user. Both headers are plain C with UTF-8.

- LIME gives the paths of private copies. lime-core closes each file, in the journal mode DELETE.
- A callback gives the progress and can stop the work. It can also call the functions for other files. The result codes do not change later.
- iOS uses the system library of SQLite. Android uses a copy in lime-core, because API 25 has no UPSERT.
- lime-core sets foreign keys off, because its own copy of SQLite has them on by default. `emoji_user` can have rows without their row in `emoji_data`.
- The system library of Apple keeps the WAL file after the last connection closes. lime-core changes this setting before it changes the journal mode.
- The workflow runs the tests on Linux and macOS. It compiles and links four Android and three iOS targets. No device ran the code.
- The functions of `lime_phrases.h` open the live learning file. On Android, only lime-core can have this file open.

The Java and Swift parts, the AAR, and the XCFramework do not exist.

### 12.2 Next steps

The line counts are estimates without tests.

| Step | Work | Where | Size | Needs |
|---|---|---|---|---|
| 1 | Package name `databases/dime.sqlite`, format 2 with roles, read format 1 | lime-core | Small, 150 to 250 | |
| 2 | Restore fixes of LIME: temporary file, table check, safety copy, one transaction | LIME | Medium | |
| 3 | Script that builds the common seed. Upgrade to 105. New `inspect`. | lime-core, DIME | Medium, 300 to 500 | New `related` rows as an input |
| 4 | Converter with the test cases | lime-core | Small, 200 to 300 | 3 |
| 5 | Merge of a LIME package in DIME, kept tables, report | lime-core, DIME | Medium, 500 to 800 | 1, 3, 4 |
| 6 | 倉頡 with `cj.score` | DIME, lime-core | Medium, 1,000 to 1,600 | 3 |
| 7 | Merge of a DIME package in LIME. iOS needs its fence rule. | LIME | Large | 1, 2, 3 |
| 8 | SQLite access for iOS and Android, two model files, bindings | lime-core, LIME | Large | 3 |
| 9 | `learning.db` and the converter in LIME, with writes into the table and the model | LIME | Large on iOS, medium on Android | 4, 8 |
| 10 | LD and QP for `phonetic` | lime-core, LIME | Large | 8. The engine work has started. |
| 11 | Exchange tests with real packages in all directions | Both | Medium | 5, 7 |
| 12 | 行列 in the database | lime-core, DIME | Not estimated | 1 to 5 |

**Step 12: 行列 (decided, after the common database).** Do not build it now.

| Table | Columns | Rule |
|---|---|---|
| `array` | The columns of the LIME table | The full codes. It is the same table as in LIME. |
| `array_shortcode` | `code`, `position`, `word` | The digit is a position. Empty positions are important, so a row can have no word. |
| `array_special` | `code`, `word` | DIME reads it in both directions. |

- LIME keeps `array_shortcode` and `array_special` without use. A backup and a restore do not change them. The merge and the package format can keep these two tables now (tested with generated rows).
- A `.cin` file of the user still comes first in DIME.
- When DIME fills `array`, it must keep the table of a LIME user as `lime_array`, as for `cj`.
- **The license of these tables is not checked.** Do not put them into the seed or a public repository before this check.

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
11. The DIME seed and the supplied `lime.db` contain no rows in `dayi`.
12. LIME to DIME to a new phone keeps `ez` with its `im` rows and learning.
13. A second restore of the same package changes nothing. An empty table never replaces a filled one.
14. A LIME package with a filled `dayi` does not stop the Dayi table of DIME, before and after its first build. LIME to DIME to a new phone keeps the LIME Dayi table with its `im` rows and learning.
15. DIME works on a Windows version without FTS4.
16. If the model upgrade fails, the database does not get the number 105.
17. The converter runs again after a stop between the two LIME files, and after a restore in released LIME.
18. A merge of `scj` gives the correct value for each case of section 8.3.
19. The `cj` table of a LIME user goes through DIME to a new phone without a change, also with rows with `score` 0.
20. A second backup adds its new rows. A changed table replaces the old one. The learning of a deleted table arrives.
21. A journal in a package cannot change another file or make the database too large. A journal of an interrupted change repairs the private copy.
22. Backups of LIME up to 6.1.15, a damaged search index, and unusual columns do not stop the restore.
23. An added phrase stays in the list after the synchronization of Phrase.cin, `clear`, a correction, and a merge. Undo gives the same rows as before, with a new row and with an older row.
24. Convert and merge give the same learning in LIME in both orders.
25. The order after corrections is the same as before the marks, for 300 random profiles.
26. New supplied `related` rows keep the learned, added, and edited pairs. A second call and a stop are safe. The number of supplied rows can change.

### 12.4 Not tested

- Real learned data of a LIME or DIME user, and the effect of LIME counts on 智慧選字
- Windows 10, and Android and iOS devices
- The Rust code with the real `DIME.dll` and with real applications
- An MSI with the common seed
- A package exchange between real versions of DIME and LIME

## 13. Open decisions

| No. | Question for the owner | Recommendation |
|---|---|---|
| 1 | Does LIME use the small or the full 倉頡 set? LIME asks the owner. | LIME recommends the small set, because LD loses fewer phrases with it. The builder permits both. |
| 2 | Can LIME use separate files for the model and the learning? | Yes. DIME keeps one file. |

These smaller points follow the recommendation unless the owner objects:

| Point | Recommendation |
|---|---|
| User tables on the target that are not in the package | Keep them and name them in the report. |
| Number of safety backups | Keep the newest five. Delete older ones only after a successful restore. |
| Common settings | DIME and LIME make the mapping table together. Until then, a merge takes no settings. |
| Phrases of five to eight characters | Do not convert them in the first version. Keep their rows. |
