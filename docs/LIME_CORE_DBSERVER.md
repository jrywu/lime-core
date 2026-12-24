# DBServer in lime-core

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.
>
> **Departure:** The separate learning file of LIME in the functions and in the package describes `v0.7.0`. This departs from the rule. It goes away in `v0.8.0`, see [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md).

> **Old plan.** [ARCHITECTURE.md](ARCHITECTURE.md) and the design documents that it lists describe the present code.

This document defines `DBServer` in lime-core. `DBServer` does the maintenance of `lime.db`: backup, restore, upgrade, import, and export. This document is the plan from before the work.

**State:** stage 1 of section 7 is built, and DIME 2.0 uses it. [src/dbserver.rs](../src/dbserver.rs), [src/package.rs](../src/package.rs), and [src/merge.rs](../src/merge.rs) have the code, and [dbserver.h](../include/dbserver.h) has the exact rules. LIME uses the functions of [lime_files.h](../include/lime_files.h) for the merge and the package. Stage 2, the import and the export of one table, is not built. The [README](../README.md#backup-and-restore) describes the present behavior. If this document and the README differ, the README is correct.

- [LIME_CORE.md](LIME_CORE.md#5-dbserver-upgrades-and-recovery) has the rules for schema upgrades, model updates, and table installation.
- [LIME_MACOS_PORT.md](LIME_MACOS_PORT.md#database-maintenance-and-dbserver) describes the current LIME code on Android and iOS.
- The marks are **decided** (by the owner), **proposal**, and **open**.

## Summary

1. `DBServer` is a module of lime-core, next to `SearchServer` (**decided**).
2. Stage 1 is backup and restore, as in LIME (**decided**). The first platform is Windows.
3. A backup is one ZIP file with the extension `.limedb` (**decided**). It contains the database, the settings, and the tables of the user. It does not contain files that the installer supplies.
4. The package has the same layout on Windows, macOS, Android, and iOS (**decided**). The restore of the settings is best effort.
5. A restore writes the data into the live `lime.db` through SQLite. It never replaces the file (**proposal**). A test with a full-size database found no damage and no mixed data. See section 6.
6. No application must close, and no restart is necessary.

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
databases/dime.sqlite             the database, schema of DIME
databases/lime.db                 the database, schema of LIME (instead of dime.sqlite)
preferences/lime_prefs.json       settings that other platforms can use
preferences/windows/*.ini         the settings files of DIME, not changed
tables/*.cin, tables/*.txt        the tables of the user
```

A package contains one database. All names in the package use `/` and UTF-8.

`manifest.json` contains:

| Field | Example | Use |
|---|---|---|
| `format` | `2` | The version of the package. A newer version is refused. |
| `kind` | `full-backup` | Identifies a full backup. |
| `product`, `platform`, `version` | `DIME`, `windows`, `2.0` | Information, and the selection of the settings rules |
| `created` | Date and time in UTC | Information |
| `database` | Path, schema name, schema version | The check before the restore |
| `files` | Path, role, size, SHA-256 | The check of each file. The role is, for example, `dayi-main` or `array-custom`. |

The manifest contains no user name, computer name, or full path.

### 2.2 The extension `.limedb` has two meanings

LIME uses `.limedb` today for one table: a ZIP file with exactly one SQLite file. The [LIME specification](https://github.com/lime-ime/limeime/blob/be9fa5adf4600e74829076775bfd1ed3b8d1eb41/docs/LIMEDB_SPEC.md) says that it is not a full backup.

| File | Content | How to identify it |
|---|---|---|
| Table package | One SQLite file, no manifest | The current format |
| Full backup | `manifest.json` with `kind` = `full-backup` | The new format |

- The table import of released LIME versions refuses a ZIP file with more than one file. So it cannot import a full backup by mistake.
- The full restore of released Android versions accepts each ZIP file that has a name ending in `lime.db`. It then overwrites its database. The DIME database does not have the tables of LIME. So a DIME package uses the name `dime.sqlite`. A released LIME version then refuses it.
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
| Database | The restore replaces the database | A merge of the learning, the phrases of the user, and the tables |
| Tables of the user | Stage 1 | Import into the input method that the role names |
| Settings with the same meaning | Stage 1 | Best effort, through `lime_prefs.json` |
| Other settings | Stage 1, from the `.ini` files | Ignored and reported |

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

## 7. Work

Stage 1 and the common schema of stage 3 are built.

| Stage | Work |
|---|---|
| 1a | Generation number and maintenance lock in lime-core. DIME uses the generation for reads and learning. |
| 1b | Backup and restore in lime-core, with the package of section 2 |
| 1c | `DIMESettings`: a page for backup and restore, and the commands `--backup <file>` and `--restore <file>` |
| 2 | Import and export of one table |
| 3 | The common schema for DIME and LIME. Full backups can then go between all platforms. |
| 4 | Android, then iOS. `SearchServer` and `DBServer` of Android move together, because they use one connection. iOS keeps its two copies. |

### Tests for stage 1

1. A backup and a restore on a second Windows computer give the same candidates, learning, phrases, and settings.
2. The safety test of section 6 is successful with the Rust code.
3. A stop at each step leaves the old data or the new data.
4. A damaged package, a newer version, an unsafe path, and a full disk change no live data.
5. The package contains no supplied table file, no `TableTextService*.txt`, and no full path. The database in the package has all rows of the live database.
6. A supplied table of an earlier release is not in the package. A changed table is in the package.
7. A released LIME version refuses the package and keeps its data.
8. A table package of LIME is not accepted as a full backup.
9. A missing font or an unknown setting does not stop the restore.

## 8. Open questions

| No. | Question | Recommendation |
|---|---|---|
| 1 | Does a restore delete user tables that are not in the package? | No. Keep them and name them in the report. |
| 2 | How long does DIME keep the safety backup? | Keep the newest five. Delete older ones only after a successful restore. With one file, a second restore can destroy the only copy of the original data. |
| 3 | Which settings have the same meaning in DIME and LIME? | Make the mapping table with the LIME project. |
