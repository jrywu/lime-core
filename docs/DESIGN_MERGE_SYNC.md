# Backup, restore and sync

This is the single source for DIME 2, LIME 7 and lime-core: one engine (lime-core), one `lime.db` format on all platforms, no second database, no separate model file on a device, no platform schema. LIME has its platform parts in `docs/LIME_MERGE_SYNC.md` of its repository. DIME writes its page from this one.

**Marks.** **Decided**: the owner said it or confirmed it. **Proposed**: the owner has not answered. **Open**: not decided, and no answer is assumed. **Code**: a fact read in the source (lime-core `a1271a7`, LIME `lime7`), with file and line. **To build**: does not exist. Nothing here was run or tested. The independent review of the common branch `jrywu/lime-core-common` is still open, and nothing ran on a phone or a Mac.

## 1. The idea

| What | Where it comes from | Mark |
|---|---|---|
| Everything from LIME or DIME (input tables, base language model) | Only listed by name and version. A new device downloads it again, as apps on a new phone | **Decided** |
| Input tables | GitHub, a version code for each table, full or diff (LIME `docs/LIME_TABLE_UPDATE.md`) | **Decided** |
| Base language model | Ships with the app, with its own version. A retrain is a new base, a season is a delta | **Decided** |
| The user's records | One small file, for backup and for sync | **Decided** |

- **Decided:** devices with different base versions still sync.
- **Decided:** the file has its own format version. An older app that meets a newer format leaves the file untouched, stops syncing and asks for an app update.
- **Decided:** the daily sync carries the user's records only, never prebuilt rows or `basescore`. It has no base, delta or snapshot.
- **Proposed:** the owner's "never prebuilt rows or `basescore`" is read as about supplied rows. A row that the user added, and a related pair that the user edited, carries its `basescore` or its place (section 3).
- **Decided:** backup and sync use the one small file. The backup and restore mechanism is rewritten for it.
- **Decided:** one shared file, once a day. A new device points at it and is set up like a restore.
- **Decided:** the ZIP password is optional and off by default.
- **Decided:** 清除學習 is dropped.
- **Proposed:** every retrain and delta keeps the `basescore` scale, with a check before shipping.

## 2. Open questions

1. **Tables that the user imported into LIME from an own file.** Still open. (For the own `.cin` files of DIME see section 3.) GitHub cannot return them. Proposed: they go into the file whole. The file is then not small: a table can be several MB, and each run that reads or writes the file moves all of it.
2. A lowered count that comes back (section 6). A solution is proposed there, unverified.
3. A table that appears in the list during a daily sync: does the device download it at once, or ask?
4. Does LIME for macOS keep its built-in 大易 when another device removes it? (Section 7.)
5. How a delta of the base model reaches a device.
6. **No test yet** for a keyboard of iOS that takes the new copy after a merge without a change and then sends its answer. DIME adds it with the next lime-core commit (section 4).

## 3. The file

### What the sync file carries today

**Code** (`bridge.rs`; the calls are in section 4). A ZIP with `manifest.json` and `learned.db`:

| Part | Content |
|---|---|
| `manifest.json` | Format number 1, the kind `learned-sync`, a random ID, and the list of the files (`bridge.rs:25-31`, `346-379`) |
| `ngram` | `context`, `word`, `userscore`, `customorder`, for each row with a use or with any `customorder` (`bridge.rs:32-40`, `192-207`) |
| `pair_decision` | Added and deleted pairs, with time |
| `phrase_time` | The time of each added and removed phrase |
| `table_decision` | `name`, `removed` and `time`: the installed and removed input methods (section 7). The format number is still 1. A file of a trial version can lack this table, and it is still readable (`bridge.rs:38`, `327-337`) |

- It has no `basescore`, no supplied row, no input table, no setting and no name of a device. It is not encrypted (`lime_files.h:185-192`). It has no list of input methods, only the decisions about them.
- A newer format number gives `LIME_NEWER` and the file is not written (`bridge.rs:294-298`). Files, fields, tables and columns that this version does not know are kept (`bridge.rs:346-379`).
- **It is not a backup:** `lime_merge_files` and a restore refuse it (`lime_files.h:192`). So the decision "backup and sync use the one small file" (section 1) is not met by the code today.

### Proposed content

Only the parts above exist in the sync file.

| Part | Content |
|---|---|
| Format version | A whole number of this file format |
| Input methods | Name, version code, origin (downloaded or the user's own file), and removal marks with time |
| Learned records | Each `ngram` row with `userscore` > 0 **or** any `customorder`: `context`, `word`, `userscore`, `customorder` |
| Decisions, with time | See the decision records below |
| Sync ID | Random, not a number. Readable without the password, and repeated inside (today: `id` in the manifest only) |
| Table rows of the user | Rows added, changed or deleted in a downloaded table, also rows added in the desktop tables |
| Recent emoji | `emoji_user`: value, last use, number of uses |
| English word scores | `dictionary`: word and `score`, without `basescore` |
| Own tables | Whole (open question 1) |
| Settings | Phone group and desktop group |
| Base model version | For information only |
| Keyboard choice of each input method | `keyboard` in `im` |
| Files of DIME | The user's own `Phrase.cin` (聯想詞彙表), `TCSC.cin`, `TCFreq.cin` and 自建詞庫. No download returns them (reported by DIME, not checked here) |
| Edited related pairs | `basescore` of pairs that the user edited on Android |

- **Proposed:** the record of a row that the user added always has its place in its code, and its `basescore` too. **Code:** LIME for macOS lists a table by `basescore`, the largest first, and then by `_id` (`DESIGN_MACOS_DESKTOP.md`). DIME lists by `_id` only (reported by DIME, not checked here).
- **Code and Proposed:** `ngram` rows with `customorder` > 0 and an empty context are a copy of `Phrase.cin` in DIME (`phrases.rs:4-5`). They may travel, so that LIME knows the words. DIME uses the order of its own `Phrase.cin`, never these rows from another device.

### Decision records

**Confirmed by DIME from the code,** and checked here where a line is given:

| Record | Content |
|---|---|
| Marks of phrases | `ngram.customorder` -1 (added), -2 (removed), -3 (replaced) in rows whose context starts with `@`, with the time in `phrase_time` (`phrases.rs:23-35`) |
| `phrase_time` | The time of the last decision for a word |
| `pair_decision` | Added and deleted related pairs, with time |
| `table_decision` | Removed and installed input methods (section 7). In `lime.db`, in backups and in the sync file |
| **To build:** rejected results | Section 6 |
| **To build:** rows of input tables | Section 5 |
| **To build:** lines of 自建詞庫 | Below |

- A mark with count 0 must travel, else a removal is lost.
- A mark without a time is older than each mark with a time (`phrases.rs:23-24`).
- **Proposed:** table versions have an order, a larger code is newer, and an older installer never replaces a newer table.
- **Proposed by DIME, for 自建詞庫:** a deleted line needs a removal record with time, or it comes back each day. The program compares with the lines of the last complete run and records what is gone.
- **Code:** the places that the user picked in the list of a code are rows of `ngram` with the context `@#table/code` (`converter.rs:4-9`), so they are learned records.
- The ZIP with `manifest.json` and a small SQLite file **exists** (above). **No entry is named `lime.db`** (section 9). **Code:** `emoji_user` and `dictionary` scores merge from a database (`merge.rs:1282-1320`), not from the sync file.
- **Decided:** LIME 大易 is shared between LIME devices, as a list entry. DIME ignores the entry and must keep it when it writes the file.
- **Decided:** Windows 大易 is out of the sync.
- **Decided** (told by DIME, 2026-12-28): DIME 2.0 downloads its input tables from GitHub, and its release waits for this. DIME never downloads the Windows 大易 table and does not take the 大易 tables of LIME.
- **Decided** (told by DIME, 2026-12-28), only for the own `.cin` files of DIME: if two Windows PCs have different own `.cin` files for the same input method, the file changed later replaces the other, and DIME puts the replaced file into a safety backup. A phone or Mac that writes the shared file keeps these files in it unchanged. **Code:** the sync file has no `.cin` file today; `lime_bridge_write` keeps files that it does not know (`bridge.rs:346-379`). Carrying them is **to build**.
- **Proposed:** a writer keeps every entry that it does not use: tables it does not have, the other settings group, unknown entries. A new file is always the old file plus the data of the device. **Code:** `lime_bridge_write` works so (`bridge.rs:157-190`).
- Size, measured with sample words and made-up scores: 5,000 learned records about 60 KB zipped, 20,000 about 210 KB. Decisions, user rows, recent emoji, English scores, settings and own tables are not in this measurement. Those of the user rows, emoji and scores are expected to be small.
- The file has words that the user typed, also removed ones. **Proposed:** the screen says so.
- **Proposed:** the password uses AES-256 in a standard ZIP. There is one result for "password needed" and one for "wrong password or damaged file". **Code:** the package reader refuses encrypted entries today (`package.rs:279`), and the sync file is not encrypted, so this is to build.

## 4. The actions

| Action | What it does | Mark |
|---|---|---|
| 備份 | Writes the file | **Decided** (the small file) |
| 還原 | Starts from the database in the app, downloads the listed tables at their latest version, then applies the user's data | **Proposed** |
| 合併 | Keeps the data of the device and adds the file | **Proposed** (the texts are approved) |
| Daily sync | 合併, then writes the file back | **Proposed** |

**Decided,** the texts of 合併:

| Place | Text |
|---|---|
| Button | 合併 |
| Card | 合併另一部裝置的備份檔 / 保留目前的資料，並加入備份檔的詞語和學習紀錄 |
| Question | 合併會將備份檔的詞語、學習紀錄和碼表加入目前的個人詞庫。目前的資料和設定會保留。LIME 會先自動備份目前的資料。確定要合併嗎？ |
| Result | 合併完成。 |
| Failure | 無法合併，目前的資料沒有變更。 |

### 還原

- **Proposed:** all work happens in a private copy. The live database changes only at the end, in one step.
- **Proposed:** without a network, the user's data applies at once and the tables follow when the device is online. A table that the device has already stays until its download is there. User rows for a table that is not there yet wait in `lime.db`.
- **Proposed:** a failure, or a table that is not on GitHub any more, is shown by name. It is never silent and never damages the present data. So **published tables must stay on GitHub**.
- A restore gives the latest version of a table, so candidates can differ from those at the time of the backup.

### The daily run

- **Decided:** once a day. A device should not need to download each time. The file has only the learned records of the user, and there is no base, delta or snapshot.
- **Code:** lime-core has the run (`lime_files.h:202-218`, `bridge.rs`). The program that syncs does the file work and holds its own lock. No LIME app calls these functions yet (**to build**).
  1. `lime_bridge_check` with no file (`lime_files.h:236`, `lime_files.rs:788`) compares the date and size of the shared file and the change counter with those of the last complete run. Both unchanged: stop, no download.
  2. Else the program takes a private copy and calls it again. Another random ID, no last run, a last run that is seven days old, an update of lime-core, or a restored file: full run. Same ID and only the device changed: write without a merge. Nothing new: stop (`bridge.rs:100-122`).
  3. Full run: the program makes a safety backup, then `lime_bridge_merge` (`lime_files.h:242`, `lime_files.rs:700`), one transaction.
  4. `lime_bridge_write` (`lime_files.h:248`, `lime_files.rs:717`) makes the new file from the old one plus the data of the device, with a new random ID, only if a row is new. The program looks at the shared file again before it puts the new one in place.
  5. `lime_bridge_done` (`lime_files.h:254`, `lime_files.rs:801`), only after a complete run, keeps the state of the run in `lime.db`.
- **Proposed:** a full run also after a new password. There is no password yet.
- **Code:** the change counter exists. It is `sync_state` in the table `lime_core`, a number with a random text (`sync_state.rs:9-18`). The writers of lime-core raise it in their own transaction. A merge raises it only if a row changed that the sync carries, so a second merge of the same data starts no run (a merge of a backup: `sync_state.rs:22-57`, `merge.rs:1360-1376`, `dbserver.rs:1147-1162`; the merge of the sync file: `merge.rs:495`). A program that changes learned data with its own SQL calls `lime_data_changed` (`lime_files.h:256-262`, `lime_files.rs:810`); without it the change goes with the next full run. The state of the last run is not in a backup (`sync_state.rs:65-68`, `87-93`).
- **Code:** `lime_core` has two values. `sync_state` is the change counter of the daily sync, and `lime_bridge_check` reads it (`bridge.rs:82-84`, `102-125`). `learning_state` is only for the exchange between the app and the keyboard on one phone (`learn.rs:87`, `915`, `1267`). `lime_bridge_check` does not read it, and it must keep changing after a merge (`learn.rs:260-267`).
- **Proposed,** the rule for iOS: run `lime_bridge_check` on the database of the app and follow its answer. A changed `learning_state` is no reason for a sync.
- **Not tested:** which storage services give date and size without a download.
- **Proposed:** the safety backup stays on the device. It is the only way to undo a merge completely. Each product limits how many it keeps. **Code:** DIME keeps five (`dbserver.rs:87`). **Proposed** for LIME: three. A copy of the database with the model rows is about 40 MB before ZIP (figure of DIME, not measured here). **Code:** `lime_package_write` leaves the supplied model rows out (`lime_files.rs:564-584`), so such a package is smaller.
- **Proposed:** 還原 pauses the daily sync on that device until the user turns it on again. **Why:** the shared file still has what the restore removed, and a merge only adds, raises and follows newer decisions. So the next sync would bring it back. The screen must say that sync is paused. A restore removes nothing on other devices.
- **Proposed:** 清除關聯字庫 acts on one device, so a later sync can bring those phrases back.

### After a merge, and how to undo it

- **Code:** after a merge, do **not** call `lime_learning_restored`. A merge does not need it (`lime_learn.h:242-244`).
- To undo a merge: call `lime_learn_transfer` first, and then restore the safety backup with `lime_learning_restored` (`lime_learn.h:249`). The keyboard of iOS ignores a copy that is older than the last one (`lime_learn.h:150-156`). A restore removes nothing from the shared file, so the sync stays paused (above).

### A new device

- **Decided:** it points at the shared file and is set up like a restore.
- **Proposed:** this setup does **not** pause the sync. The device takes everything from the shared file, so there is nothing to bring back.
- **Proposed:** an empty device and a device with data use the same merge step. At the first join the file wins for each setting that it has.

## 5. Rows that the user added, changed or deleted in a downloaded table

**This cannot be done reliably today.**

**Code:**

- `lime.db` keeps no record of an edit of an input table. Add, update and delete change the table only (LIME `LimeDB.java:5486-5575`, `LimeDB.swift:627-661`).
- A row that the user adds has no `basescore` on Android (`LimeDB.java:1440-1480`) and `basescore` 0 on the iPhone (`LimeDB.swift:2022-2037`). Supplied rows can have either, so this marks nothing.
- `score` does not mark them: supplied rows of most tables have 0, but picks made before the first start of LIME 7, and by LIME 6, also changed `score`.
- **Scores of input tables (checked):** the conversion writes every positive `score` into `ngram` as a place, `@#table/code`, also for one character and long words (`converter.rs:100-119`, `164-175`). It covers the 24 input tables (`common.rs:20-24`), not the desktop tables or `mapping`. After the first start a pick no longer changes `score` (`LimeDB.java:1461`, `LimeDB.swift` `learnPick`). A score that an import or an edit writes later reaches `ngram` only through `lime_learning_update`, and only if it is larger. **Proposed:** run it before the file is written, and do not put table `score` into the file. Not run or tested.
- An update changes `code` or `word` in the same row and leaves `basescore`. A delete leaves nothing.
- `lime_score_base` lists changed rows, but only a merge writes it (`merge/scores.rs:108-118`), not an edit.

| Way | Added | Changed | Deleted | Limit |
|---|---|---|---|---|
| Compare with the table of the installed version | yes | as delete and add | yes | The device does not keep that table. GitHub has the latest one and a diff, not each old version |
| Compare with the rows of all known releases (`old_rows`) | mostly | as added | **no** | A row added by the user that a release once had looks official |
| Record at the time of the edit | yes | yes | yes | Only for edits after it is built |

**Proposed:** lime-core records each single edit (table, code, word, added or removed, place, time) **[to build]**. A change is a removal and an addition. The later time wins; at equal times the removal wins. For edits from before the record, LIME compares once with the known releases; **deleted rows from that time are lost** at a restore on a new device.

- **Proposed:** when the records meet a newer version of the table, an added row stays, and a removal of a row that no longer exists does nothing.

## 6. Merging from several devices

### Counts

- **Code:** `userscore` takes the larger value, at most 1,000,000 (`merge.rs:160-176`). `@#` places are such rows too.
- So the same file read every day adds nothing twice.
- **The limit, plainly:** uses on two devices are not added. 3 picks here and 3 there give 3, not 6.
- **A lowered count comes back.** A rejection lowers counts in three ways. lime-core halves the count of a rejected first result (`uses.rs:241-243`, rows with an empty context). In the two-key mode it also handles the learned words of the same keys that differ from the selection, in the contexts `@keys`, `*keys` and `+keys`: a row without a mark is deleted, a row with a mark gets count 0 (`model.rs:171-195`, called at `model.rs:493`). The file still has the old values, and the next merge brings them back. The third way is the general one of 智慧選字: a correction sets the count to 0 for each other word with the same context and the same reading (the part of the word up to its last `:`), for contexts or words that start with `@` (`model.rs:507-521`). No row is deleted. So **each correction in 智慧選字, with every input method, has this fault**. A row with count 0 and no mark is also not a learned record, so it does not travel. With "larger wins" alone this cannot work. It is **open**.
- **Proposed (LIME and DIME agree, no code exists):** each row keeps the number of its rejections, for its **context and word**. A merge compares the pair (number of rejections, count), and the larger pair wins:
  - The side with more rejections gives its count, also if this count is lower, or if the row is gone.
  - With equal numbers of rejections, the larger count wins, as today.
  - No time is used for this rule. A wrong clock has no effect.
  - The result does not depend on the order of the merges, and a repeated merge changes nothing, because the larger one of two pairs is always the same.
  - **Cost:** the uses that another device made before it received the rejection are lost.
  - The number stays also after the row of `ngram` is gone, so it needs a place in `lime.db` and in the file. A program without the rule brings the old count back.

### Corrections and phrases with keys

- **Code:** a correction of one character in 智慧選字, in a table whose prefix is its full name (for example `cj5` or 行列40), has its own context, `@#cj5/ab #cj5/` or `@#array40/ab #array40/` (`uses.rs:61-70`, `selection.rs:1196`). `place()` and `IS_PLACE` refuse this form, so list picks keep their counts. The sync file and a merge carry both rows. An old correction in the row of the place counts until the user corrects this code again (`selection.rs:221-232`).
- **Code:** a phrase under `#g/` (the own `Generic.cin` of DIME and `custom` of LIME) appears only if each of its characters is a candidate of its key in the table in use (`selection.rs:234-245`, `683`, `717`). So a phrase of another table does not appear. Two tables with the same characters on the same keys share the counts.

### Decisions

- **Code:** for added and removed phrases the later `phrase_time` wins, and the removal at equal times (`merge.rs:241-311`). Deleted and added pairs merge by their time in `pair_decision` (`pairs.rs:288`, called at `merge.rs:468`).
- **Code:** a phrase order (`customorder`) that the target has stays; new ones follow it (`merge.rs:177-193`). So two devices can keep different orders.
- **Code:** a reset or restore removes pair decisions older than it (`learn.rs:1309`).
- **Known risk:** a device with a clock in the future makes decisions that win until real time passes them. Nothing detects this.

### Two devices writing at the same time

- One file replaces the other. No file service that LIME uses through the system file picker gives a lock or a compare-and-write **[not tested]**.
- Nothing is lost while the loser still has its data: at its next run it merges and writes again. All devices have the common data only after each device ran again, and then once more. With one run a day this takes some days.
- **What is lost:** records of a device that never runs again, or that was erased or restored before its next run.
- Entries that only the file holds (other settings group, tables another device does not have) survive, because every writer starts from the old file. They are lost if the overwritten write was the one that added them and its device never runs again.
- A service can keep a conflict copy under another name. A device linked to it then syncs with a different file **[not tested]**.

### Limits today

- **Cleared learning comes back.** `lime_learning_forget_table` deletes the learned places of one table (`learn.rs:1542-1554`). No record of this travels. With the sync on, the shared file and the other devices still have the rows, so the next full run brings them back. A merge of a backup can do the same, but there the user starts it (`lime_learn.h:193`). The record of rejections above could cover this. **Open.**
- **A picked completion counts only with 2 to 8 characters** (**Code:** `learn_ffi.rs:102-105`, `chinese.rs:6`, `33-35`; `picked` 1 of `lime_learn_phrase`). No reason is written here. It is to be named, or the limit removed.
- **A later installation does not bring the table.** It wins over a removal, but the sync file has no input table. A device where the table is gone gets the decision only; the table comes from a download, a backup or an import (`lime_files.h:195-197`).

## 7. Removing an input method

- **Decided:** a removal removes the input method on all devices.
- **Decided:** 大易, 行列, 注音 and 倉頡 stay in DIME.
- **Proposed:** LIME for macOS keeps its built-in 行列, 注音 and 倉頡, as DIME does. **Code** does so, and keeps 行列40 and 大易 too (`table_decision.rs:55-65`). Whether it keeps 大易 stays **Open** (question 4).
- **Code:** the sync file has `table_decision` with its time (`bridge.rs:38`, `202`). The file only passes the decisions on. `lime_table_decide` raises the change counter, so a removal alone starts a sync (`table_decision.rs:125-126`). The apps must call it at each installation and removal (**to build**).
- **Code:** `table_decision` exists. It has `name`, `removed` and `time`, one row for each input method. A program calls `lime_table_decide` for an action of the user (`lime_files.h:169-183`, `lime_files.rs:819-830`, `table_decision.rs:119-127`). No LIME app calls it yet.
- **Code:** `lime_merge_files` and the daily sync take the later decision, the removal at equal times, and applies it (`table_decision.rs:129-196`, called at `merge.rs:361` and `492`). A later installation wins over a removal. A missing or empty table is no removal. The learned words stay, and learned rows go to `<table>_user` (`table_decision.rs:198-246`).
- **Code:** DIME and LIME on a Mac keep 大易, 行列, 行列40, 注音 and 倉頡; LIME on phones keeps none (`table_decision.rs:55-65`). The decision still goes on to the next device.
- **Code:** after `lime_bridge_merge`, a line with the name and "removed" tells each input method that went away now. The app then reads its list of input methods again (`lime_files.h:238-241`). The library for Windows takes the database as the one of DIME.
- **Code:** `removed_tables` in `metadata` stays as the state of this file, without a time.

## 8. What the present backup has and the small file does not

The present backup is a copy of `lime.db` (on Android without the supplied model rows) and the settings files (`DBServer.java:507-550`, `DBServer.swift:1184-1290`).

| In the present backup | In the small file | What is lost, or changes |
|---|---|---|
| Supplied rows of input tables | No, downloaded again | The exact version of the table. A table that is no longer published. No restore of tables without a network |
| User rows in supplied tables | Proposed | Edits from before the record exists; deletions for certain (section 5) |
| `score` of table rows | As places in `ngram` (section 5) | An older app does not read them. A score that was lowered by hand after the conversion |
| Own imported tables (`custom`, `imtable2` to `imtable10` and others) | Proposed, whole (open) | Everything, if the answer is no |
| `<table>_user` copies, kept for 還原已學習記錄 after a delete | No | The learned rows of a removed table |
| `related`: supplied pairs | No | Nothing, the app has them |
| `related`: added and deleted pairs, uses | `pair_decision`, `ngram`; `basescore` of edited pairs (proposed) | Nothing, if the edited pairs are known (`lime_related_base`) |
| `ngram`: `userscore`, `customorder` | Yes | Nothing |
| `ngram`: `basescore` | No | Nothing, it comes with the base model |
| `phrase_time`, `pair_decision` | Yes | Nothing |
| `im`: version, source, names | The list | Names or 版本 texts that the user changed |
| `im`: on or off, keyboard, `selkey`, `endkey` | Proposed, as settings | Not restored from the other group (phone to desktop) |
| `keyboard` (layouts) | No | Any layout that the app does not supply **[not checked]** that there is one |
| `emoji_user` (recent emoji) | Proposed | Nothing |
| `dictionary` scores (English) | Proposed | Nothing. No write of these scores was found in LIME; DIME not checked |
| `emoji_data`, `emoji_fts`, `android_metadata`, `imlist`, `mapping` | No | Nothing for the first three. `imlist` and `mapping` **[not checked]** |
| Desktop tables (`array40`, `array_ext_*`, `array_shortcode`, `array_special`, `array_phrase`, `phonetic_symbol`) | Rows that the user added: Proposed. Supplied rows: no | Supplied rows come with the program. Rows added before the record exists cannot be told from supplied ones (section 5) |
| `metadata`: `removed_tables` | No. `table_decision` is in it | Nothing: `table_decision` has the removals with their time, in `lime.db`, backups and the sync file |
| `metadata`: schema numbers, model identity | No | Nothing, the app writes them |
| `lime_core`, `lime_related_base`, `lime_score_base`, `lime_score_mark` | No | The bases that tell later what the user changed. A restored device starts new ones |
| `learn_*`, `sync_meta`, `editor_fence`, `editor_table_fence`, `im_lifecycle_intent`, `supplied_version` | No | State of one device. Words that wait in an iPhone keyboard must reach the app before the file is written |
| Settings in the list of `PreferenceBackupAdapter` | Proposed | Restored only to the same group |
| Other values of the Android preference file (`shared_prefs.bak` has all) and of the iPhone preference list (`DBServer.swift:356-371`) | No | Counters, state and settings outside the list |

## 9. Old versions

- **Proposed:** LIME 7 keeps reading large LIME 6 backups. **Code:** the apps restore them today with their own code. `lime_merge_files` also merges them: a LIME 6 backup without a manifest, a package of LIME 7, and a backup of DIME (`lime_files.h:137-145`, `lime_files.rs:394-400`, `package.rs:398`). `LIME_SAME_PRODUCT` is not used now (`lime_files.h:56`).
- **Proposed:** LIME 6 cannot restore the new file. **Code:** LIME 6.1.39 refuses a ZIP without `lime.db` and keeps the old data (Android `DBServer.java:675`, iPhone `DBServer.swift:1260`, at tag `v6.1.39`; not run). A LIME 7 test build does the same today. So the new file must not have an entry named `lime.db`.

## 10. Settings

- **Decided:** settings sync only phone to phone and desktop to desktop. The other group passes through.
- **Proposed:** the later change wins for each setting. **Code:** no platform keeps a change time for a setting, so this is to build.
- **Proposed:** a manual 合併 keeps the present settings.

## 11. What lime-core must build

| Item | Today |
|---|---|
| Write and read the sync file, with a format number | **Exists** (`lime_bridge_check`, `_merge`, `_write`, `_done`; `bridge.rs`). `lime_package_write` still writes the whole database for a backup |
| The small file as the backup; the password | New |
| Refuse a newer format without a change to the file | **Exists** (`bridge.rs:294-298`) |
| Keep entries that this device does not use | **Exists** (`bridge.rs:346-379`) |
| Merge the records | **Exists** from the sync file: `ngram`, `phrase_time`, `pair_decision`, `table_decision` (`merge.rs:479-506`). From a database also `emoji_user`, `dictionary`; in the sync file to build |
| Keep a rejected result rejected (proposed, unverified) | New |
| The record of table edits, and its use after a download | New |
| `table_decision` and removal across devices | **Exists** in `lime.db`, in a merge of backups and in the daily sync (`table_decision.rs`, `bridge.rs`); the apps must call `lime_table_decide` and read the "removed" lines (**to build**) |
| The sync ID and the change counter | **Exists** (`bridge.rs:242-247`, `sync_state.rs`, `lime_data_changed`) |
| The user files of DIME in the file, and removal records for 自建詞庫 lines | New |
| The list of installed input methods with origin | New. The apps must record if a table was downloaded or imported |
| Settings with change times | New |
| 還原 from the file, with waiting user rows | New |
| Keep reading LIME 6 and present LIME 7 backups | **Exists:** the apps restore them, and `lime_merge_files` merges them (LIME 6, LIME 7, DIME) |
| A report that names each table that could not come | New |
| Check and apply a downloaded table (proposed) | New |

The download of tables is in the apps. **Proposed** (agreed between LIME and DIME): the apps only fetch the bytes, and lime-core checks and applies them (LIME `docs/LIME_TABLE_UPDATE.md`, section 10). lime-core has none of this today.

## 12. Tests

lime-core has tests of the sync file (`bridge/tests.rs`, `dbserver/tests/bridge.rs`). They were not run or compared with this list here. The list is what the finished design must pass.

| Test | Expected |
|---|---|
| Sync the same file seven days | No count changes |
| 3 uses on A, 3 on B, sync both | 3 |
| Remove a phrase and a pair on A, sync A and B twice | They stay removed |
| Reject a first result on A, also in the two-key mode, and correct a word in 智慧選字 with each input method, sync | Today the old counts return. With the proposed rule they stay lowered, 0 or gone |
| Recent emoji, an English score and a row added in a desktop table, then sync and restore | They are there |
| 還原, then the next day | No sync, and the screen says that it is paused |
| Set up a new device from the shared file | The sync is on |
| Two devices write from the same old file | Both have all data after the next runs |
| Daily run, file and counter unchanged | No download |
| Same sync ID, other date | Nothing is merged again |
| Seven days, a program update, a restore, a new password | A full merge |
| Remove a phrase with count 0, sync | It stays removed |
| Newer format; damaged file; wrong password | No change to device or file; the message for that case |
| Devices with different base versions | Both sync |
| Restore without a network, then with one | User data at once, tables later, missing tables named |
| Restore when one table is gone from GitHub | Named; present data undamaged |
| Add, change and delete a table row, restore on a new device | All three as on the old device |
| Remove an input method, sync all kinds of device | As section 7 |
| DIME writes a file with LIME 大易 | The entry is still there |
| Delete a line of 自建詞庫, sync twice | It stays deleted |
| A row that the user added, after restore | The same place in the list |
| An older installer over a newer table | The newer table stays |
| LIME 6 restores the new file | Refused, data unchanged |
| LIME 7 restores a large LIME 6 backup | Complete |
