# Manual merge and daily sync

This is the shared design for all products: one lime-core, one database format, one `lime.db`. Model, tables and learning are common. There is no second database, no separate model file and no platform schema. [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md) has the file and the package. Each product has its own document for its platforms.

Marks: **[exists]** is in the source at `393f5ce`, the base of this document. **[to build]** is not written. **[not tested]** has no test. **[open]** needs a decision.

## 1. The two steps

1. **Manual merge**, built first. Beside 備份 and 還原 there is 合併 (proposed label, not confirmed). The user picks a backup. 還原 still replaces.
2. **Daily sync.** The same merge with one bridge file, and then the combined result is written back.

The sync is off until the user turns it on.

## 2. The bridge file

It is a normal backup package: a `.limedb` ZIP file with `manifest.json`, one `lime.db` without the supplied model rows, and optionally the settings (`lime_package_write` in `lime_files.h`) **[exists]**. So a user can merge a bridge file by hand, and a backup can start a sync.

- One file for all devices, not a folder. The first device saves it. Each other device picks it once.
- It can be in any place where the user can pick a file: iCloud Drive, OneDrive, Google Drive, a local folder. LIME has no sign-in to Google or Microsoft.
- A device updates the same file, so that the other devices keep their link.
- A merge reads no settings. The sync does not carry settings.
- The package is **not encrypted** and has words that the user typed. See section 10.
- Size: it has all installed tables, so each run can read and write the whole file. The LIME 7 table downloads are 1.9 MB for 注音, 2.0 MB for 倉頡 and 0.6 MB for 行列 (5.7, 4.2 and 1.1 MB unpacked). A typical bridge of some MB is an estimate from these numbers **[not tested]**. `lime_package_write` needs free space for two copies of the database.

## 3. A manual merge

1. Copy the chosen file to a private folder. Never open it in place.
2. Make a safety backup of the present database with `lime_package_write`.
3. Make a private copy of the database, with journal mode DELETE.
4. `lime_merge_files(copy, package, temp)` **[exists]**.
5. Put the copy in the place of the live file. A merge is not a restore: do not call `lime_learning_restored`, so that waiting learning stays valid.
6. Reload the lists and show the report, with each table that did not take all rows.

If a step fails or the user cancels, delete the copy. The live file did not change. Each product describes how it keeps the learning that comes between steps 3 and 5.

## 4. What a merge does

| Data | Result |
|---|---|
| Uses of phrases and pairs, scores, picks of a row | The larger number counts. Two counts of 3 give 3, not 6. |
| Added and removed phrases, added and deleted pairs | The later time wins. With equal or no times, the removal wins. |
| Rows of an input table | Union. **A row that the user deleted comes back** if another side has it. |
| Related pairs | Merged with the rules in `lime_files.h` |
| A second merge of the same package | Changes nothing |
| Settings | Not merged |

A merge only adds and raises, except for decisions with a time. So these changes on one device **can be undone by a later merge**:

- A lowered count (a rejected first result).
- 清除學習 (`lime_learning_reset`). The other side still has the uses.
- 還原 of an older backup. The next sync brings the newer data back.
- A deleted table row, a deleted table's learning (`lime_learning_forget_table`), and a corrected record (`lime_learning_move`): the old text can return.

A product must say this at the place where the user does such an action while the sync is on. It must not turn the sync off without telling the user. What it offers there is **[open]**.

## 5. Input methods

The aim: an input method installed on one device is available on the others after a sync.

### 5.1 A table that the target does not have

| Case | Today |
|---|---|
| Most tables | **[exists]** The merge copies the table and all its rows of `im` (`name`, `version`, `source`, `import`, `keyboard`, `selkey`, `endkey`, `imkeys`, `disable` and so on). |
| 注音 (`phonetic`) and 行列 (`array`) with a supplied version (`lime-core-phonetic-…`, `lime-core-array-…`) | **Skipped.** `merge_tables` does not take supplied input tables. The LIME 7 tables have such versions. The table, its `im` rows and the rows that the user added or scored in it do not travel. Learned phrases and the order of picks are in `ngram` and do travel. **[to build]**, section 9. |
| `array_shortcode`, `array_special` | Taken only if not supplied and the target has no rows |
| Other desktop tables (`array40`, `array_ext_*`, `array_phrase`, `phonetic_symbol`) | Not merged. Each program supplies its own. |
| The table `keyboard` (layouts) | Not merged. A layout that the target does not have is not installed. |
| Windows 大易 | Never goes to LIME |

If both sides have the table, a LIME target keeps its own `im` rows. A later change of the keyboard choice, the name or the key settings does not travel.

### 5.2 Removal

Today a removed input method **comes back** from each device or bridge file that still has it. The merge does not read `removed_tables`; only the upgrade of supplied tables does **[exists]**.

Proposed rule **[open]**: a removal is local.

- The device writes the name into `removed_tables` in `metadata` (existing key, no schema change).
- A merge leaves out each table in the target's `removed_tables`, with a report line. It never takes the list from a package.
- An install on this device removes the name.
- The other devices keep their table. Learned words of the removed table stay or go as the user chose at the removal.

If the owner wants a removal to travel, a name list is not enough: it has no time, so a new install could not win. That needs a common table such as `table_decision(name, removed, time)`, in the way of `pair_decision`, for all products.

### 5.3 Two versions of one table

The merge compares `source`, `import`, `version` and `name` in `im`.

| Case | Result |
|---|---|
| All present values equal | Union of the rows, with the larger score. Rows that one side removed come back. |
| One value differs | Rows do not mix. The target takes only learned rows (with the supplied scores known) and raises scores of common rows. The report has `other-table`. |
| Values missing on a side | The same as "differs" |

So **an updated table does not travel**: each device keeps its version until the user updates it there. `import` is the time of the import, so the same file imported by hand on two devices counts as two different tables, and rows that the user added may not travel **[not tested]**. A table that arrived by a merge has the same values.

## 6. One sync run

Trigger: about once a day, when the app opens, and with 立即同步. The product shows 上次同步 and the last error. There is no question before a run.

1. Download a private copy of the bridge file.
2. If the file and the local database are as at the end of the last run, stop.
3. Check the package. A damaged or incomplete file is skipped: change nothing, do not write, try later.
4. Merge it as in section 3.
5. If the bridge lacks something that the device has, write a new package to a temporary file and copy it over the same bridge file. Do not write if the read or the merge failed.
6. Record the states for step 2, and 上次同步.

Only the app database and the bridge file are part of the schedule.

A safety backup is made before a run that changes the database. The product keeps the last ones and can restore them.

Step 5 has no lime-core function today. A merge report says what the target gained, not what the package lacks (section 9). The rule "write only if the user changed something here" is not enough: if another device overwrote our data in the bridge, we would never write it again.

## 7. Why the devices converge

Uses take the maximum, rows the union, and decisions the latest time. For these, the order and the number of merges do not change the result, and no device removes its own data in a merge.

- Two devices write at the same time: one file replaces the other. Each device still has its own data, and its next run merges and writes it again. After each device ran again, and then once more, all have the common data.
- The same holds for a stale copy from the storage service.
- **Deletions:** a removed phrase and a deleted pair have a time, so they win over older uses on each device. Table rows have no decision, so they return.
- **Wrong clock (known risk):** a device with a clock in the future makes decisions that win until the real time passes them. A clock in the past makes its decisions lose. Nothing detects this.

Limits:

- A device that never runs again cannot repeat its write. Data that another device overwrote before reading it stays only on that device.
- The bridge is only as complete as its last writer. A writer with another table version, or an older version of LIME, leaves out what it cannot hold. The owner of that data writes it again at its next run.
- Different table versions never converge (section 5.3).
- A service can keep a conflict copy under another name. A device that is linked to it then syncs with a different file **[not tested]**.

## 8. Failure cases

| Case | Behaviour |
|---|---|
| File not reachable, not downloaded, or no network | Skip, try later, show the last success |
| Half uploaded or damaged (`LIME_NOT_BACKUP`, `LIME_DAMAGED`) | Skip and do not write. If it stays damaged, the sync stops until the user acts. Show the error and offer to write a new bridge file from this device. |
| Package or database from a newer version (`LIME_NEWER`) | Do not merge and do not write. Tell the user to update. |
| A backup without a manifest (`LIME_SAME_PRODUCT`) | Today refused, section 9 |
| Disk full, database busy, cancelled, process stopped | The live file does not change |
| Failure during the write of the bridge | The device keeps its data. The next run writes again. Others skip the bad file. |
| Link to the file lost or permission removed | Say so and ask the user to pick it again |

## 9. Gaps in lime-core

| Gap | Needed for |
|---|---|
| Take a supplied `phonetic` or `array` that the target lacks, and merge rows that the user added or scored in these tables **[to build]** | Section 5.1, the owner's aim for input methods |
| Leave out the target's `removed_tables` **[to build]** | Section 5.2, after the decision |
| Accept a package without a manifest: LIME 6 (planned by dime), and the present backups of LIME 7 test apps on Android and iPhone, which must be checked against that work **[to build]** | Manual merge of existing backups |
| Say if a package lacks data of a database, for example with a digest of the user data **[to build]** | Section 6, step 5 |
| Merge a DIME package into DIME. `lime_restore_apply` replaces the database for a DIME package **[to build]**, a merge into the live DIME database is planned by dime | Sync between two Windows computers |
| Encrypted package. The reader refuses encrypted ZIP entries. **[open]** | Section 10 |
| A time for reset and restore that a merge obeys **[open]** | Section 4 |

`lime_merge_files` writes the new learning state in the same transaction as the merge, so that an iPhone keyboard notices it **[exists]**. The keyboard ignores a copy that is older than the last complete one. So to undo a merge, restore the safety backup (with `lime_learning_restored`); do not put an old file back. If an app does go back to an older file, `lime_learn_transfer` must run first. A product must use a lime-core with these changes.

dime plans these on the same branch, after `393f5ce`: LIME 6 backups in `lime_merge_files`, a merge into the live DIME database, and a function that lists the input tables.

## 10. Privacy and encryption

The data stays in the storage that the user chose. The sync needs a clear choice by the user, and the screen says that the file has words that the user typed.

**[open]** Encryption. Proposal: one sync password, set on each device. It needs a format in lime-core. A lost password means a new bridge file from a device.

## 11. Tests

All **[to build]**. Product documents add platform cases.

| Test | Expected |
|---|---|
| Two devices, each learns other words, sync A, B, A | Both have both |
| Three devices in several orders | Same user data |
| Same merge two times | Second changes nothing |
| Remove a phrase and delete a pair on A | Stays removed everywhere; a later add on B wins |
| Delete a table row, lower a count, reset, restore an old backup | Returns as section 4 says |
| Two devices write from the same old bridge | All data after the next runs |
| Cut, changed or newer bridge file | Nothing changes, no write |
| Stop the process at each step | Live file and bridge stay usable |
| Learning during a merge | All words in the result |
| LIME 6 backup, present LIME 7 backup, DIME package | As section 9 says |
| Install each table on one device | Usable on the others, with its `im` rows |
| Removed table, then merge | Stays removed there |
| Two versions of one table | No mixed rows, report has `other-table` |
| Clock of one device one day ahead | The documented result |
| Each pair of platforms, in both directions | Same user data for the tables both can hold |

## 12. Open decisions

1. The labels 合併 and the other new labels.
2. Removal of an input method: local (proposed) or travelling.
3. Encryption and the sync password.
4. What LIME offers at 還原 and 清除學習 while the sync is on.
