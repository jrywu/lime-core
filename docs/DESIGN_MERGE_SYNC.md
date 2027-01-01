# Daily sync, merge and backup

This page has the shared design for DIME 2, LIME 7 and lime-core. It has one engine (lime-core), one `lime.db` format on all platforms and one live `lime.db` on each device. LIME has its platform parts in `docs/LIME_MERGE_SYNC.md` of its repository ([pull request 413](https://github.com/lime-ime/limeime/pull/413)). DIME 2 has its own page for Windows, `docs/SYNC_WINDOWS.md`.

**Marks.** **Decided**: the owner said it or confirmed it. **Proposed**: the owner has not answered. **Open**: not decided. **Code**: a fact read in the source of lime-core at `e5be752`. **To build**: does not exist.

**State: design only.** Nothing of the daily sync in this page is built or tested.

**History.** On January 1, 2027, the daily sync with bridge databases replaced two older designs of December 28, 2026: one small shared ZIP file, and immutable snapshots under unique names. Later that day, versions replaced times in the merge order.

## 1. Goals

- **Decided:** what the user taught LIME or DIME reaches all devices of the user, about once a day.
- **Decided:** there is no server. The cloud storage of the user only carries whole files. Each device works on a local copy.
- **Decided:** the sync only carries rows of `lime.db`. No device gets a second live database.
- **Decided:** only what the user taught the program is synced. No input table and no supplied model row is synced.
- **Decided:** a clash of files must not lose learned words. It may delay them by a run.
- **Decided:** the sync is off until the user turns it on. Typing and learning work the same with and without it.
- **Decided:** the 大易 of Windows is outside the sync. The 大易 of LIME syncs between LIME devices.
- **Decided:** 清除學習 does not go across devices.
- **Decided:** no word is screened or filtered.
- **Decided:** devices with different base models can sync.

| Data | In the sync | Mark |
|---|---|---|
| Learned words and phrases, their counts and their order | Yes | **Decided** |
| Removed words, phrases and pairs | Yes | **Decided** |
| A removed input method | Yes, it is removed on all devices (section 7) | **Decided** |
| The language model and supplied tables | No. They come with the program or are downloaded again | **Decided** |
| Settings | Not decided for this design (section 10) | **Open** |
| Tables that the user imported | For a new device, in `main.db` only | **Open** |
| Rows that the user added to a supplied table, recent emoji, scores of English words | Not part of the design so far | **Open** |

## 2. Open for the owner

1. How long a claim is valid.
2. Which cloud service comes first, after a trial on phones (section 8).
3. Whether the imported tables of the user go into `main.db` for a new device.
4. Whether settings, added table rows, recent emoji and English scores sync too.
5. Whether the sync files need protection. They are plain SQLite and also hold words that the user removed.
6. Whether LIME on a Mac keeps 大易 when another device removes it.

## 3. The files

| File | Writer | Readers | Content |
|---|---|---|---|
| `bridge-<id>.db` | That device only | The merge runner | The latest state of every word, phrase and pair that this device taught or removed, and the version it has applied |
| `outbound.db` | The merge runner only | All devices, read-only | The changes of all devices since the running base (outbound delta) |
| `main.db` | The merge runner only | The merge runner, and a new or long-absent device | All merged records |
| claim | The merge runner | All devices | Who is merging |

- **Decided:** the databases are plain SQLite with fixed names. The current files need no version in the name and no day code.
- **Decided:** versions decide, not dates. A date can be wrong, and an old file that arrives late has a new date.
- **Proposed:** `<id>` is a random device ID. The name of the device is inside the database, because others who share the folder can see a file name.

### A bridge is not cleaned up

A bridge has one row for each word, phrase or pair, with the latest state. A word used 1,000 times is one row. The file grows with the vocabulary of the user. So `main.db` and `outbound.db` can be built again from the bridges at any time. A device never removes a row because the others have it: an old `main.db` that arrives months late could then replace the new one when no bridge has the rows.

### Versions

- Each merge gives `main.db` the next version: one more than the highest version that the runner finds in `main.db`, `outbound.db`, any bridge or its own `lime.db`.
- Each merge also has a random code. Two runners can make the same version, and the code tells them apart. `outbound.db` has the version and the code of its `main.db`.
- Each bridge counts its changes. `main.db` records, for each bridge, the change number that it has merged.
- `outbound.db` lists the versions with codes that it can start from. The oldest is the running base: **decided**, the oldest version that any active device has. A device whose version and code are in the list applies `outbound.db`. Any other device takes `main.db`.

### Old copies and recovery

**Decided:** some old versions stay, and the next merge runner finds a fault and does the recovery. The user does nothing.

| File | Old copies |
|---|---|
| Bridge | **Proposed:** 3, made and deleted by its own device only |
| `main.db` | **Proposed:** 3, made and deleted by the merge runner |
| `outbound.db` | None. It holds the changes of several versions, and can be made again from `main.db` |

- The name of an old copy has its version, for example `main-109.db`. A device never reads an old copy in a normal run.
- Copies are counted by version, so a group that was off for a holiday keeps all of them.

Before it merges, the runner checks each file: it opens, it passes the SQLite check, and its version and number of rows fit what was recorded before.

1. **`main.db` is damaged, missing or old:** the runner starts from the newest good file among `main.db` and its old copies. It then merges all bridges and makes a new version, higher than each one that it knows.
2. **A bridge is damaged, or has fewer rows than `main.db` recorded for it:** the runner also merges the newest good old copy of that bridge. To merge a row twice changes nothing. The device writes its bridge again in its next run.
3. **No good `main.db`:** the runner builds it from the bridges and its own `lime.db`.

**The worst case (decided):** the next runner builds `main.db` and `outbound.db` again. Each device takes the full `main.db` once and then goes back to the daily delta. Typing goes on, because each device has its own `lime.db`. A word is lost only if the bridge of its device, the old copies of that bridge and every `lime.db` with the word are all gone.

Old copies do not undo what a merge wrote into the `lime.db` of a device. The safety backup on each device is for that (section 9).

### What lime-core needs for the rows

**Code: the present schema cannot store the marks, source or change number of a learned row.**

- `ngram` has `context`, `word`, `basescore`, `userscore` and `customorder`, with the key `(context, word)` (`src/common.rs:449-450`).
- The only times are for decisions: `phrase_time` (one for each word), `pair_decision` and `table_decision` (`src/common/schema.sql`).
- `sync_state` is one counter for the whole file (`src/sync_state.rs:10-20`).
- The merge keeps no origin (`src/merge.rs:165-173`).

**To build:**

1. A side table with the key of `ngram`, for the two marks of section 6, the source device and the change number. A side table is safer than new columns: a higher `ngram` schema number makes older programs refuse the whole file (`src/lime_files.rs:267-283`).
2. The marks of a removed row stay after the row is deleted. Today many writers delete the row, for example `model.rs:184`, `learn.rs:1512` and `phrases.rs:355`.
3. The marks of a word belong to all its key codes (`phrases.rs:376-395`). A pair and its count travel and merge together.
4. Only changes of the user make marks and change numbers. Changes of `userscore`, `customorder` and removals by the user count. An upgrade of `basescore` (`model.rs:197-204`, `renew.rs:328`), a reset of the learning (`learn.rs:1523-1527`) and a renewal of the model do not.
5. Every writer of `ngram` must keep the marks. Writers are in `model.rs`, `uses.rs`, `learn.rs`, `phrases.rs`, `pairs.rs`, `forget.rs` and `merge.rs`. Hosts also write with their own SQL (`include/lime_files.h:250-262`). Older programs write without marks, unless SQL triggers catch them. **Proposed:** triggers. Not tested, and the effect on typing speed is not measured.
6. A `REPLACE` on `ngram` fires a delete trigger only with `recursive_triggers` (SQLite documentation, not tested). No lime-core writer of `ngram` uses `REPLACE`. The SQL of the hosts was not checked. Either turn the setting on, or do not use `REPLACE` on `ngram`.
7. A merged row keeps the source and change number of its origin. Else each receiver sends it again as its own.
8. The row that a device writes into its bridge is never lower in the order of section 6 than the row that it replaces. A local clearing of the learning lowers a count with no mark. The next use must not put the lower row over the higher one.
9. The device ID and the change number do not travel with a backup or a restore. Today only `sync_last` and `sync_seen` are removed from a package (`src/sync_state.rs:87-93`).

### What lime-core has today

**Code:** lime-core has a run for one common ZIP file, `manifest.json` and `learned.db` (`src/bridge.rs`, `include/lime_files.h`). It carries `ngram` rows with a use or a `customorder`, `pair_decision`, `phrase_time` and `table_decision` (`src/bridge.rs:32-39`). It has no device name and no time for a learned row. The new design replaces this file. The function names `lime_bridge_*` mean this common file, not `bridge-<id>.db`.

## 4. The daily run

1. A device reads `outbound.db` if it is newer than what it has applied. It merges the rows into its own `lime.db` and records the version and code in the same transaction. It ignores a file with a lower version.
2. It writes its bridge and uploads it once a day, if it has changes.
3. If a merge is due and there is no valid claim, it becomes the merge runner. Any active device can do this. It writes the claim.
4. The runner merges the bridges and its own published rows into `main.db`, updates `outbound.db`, applies the result to its own `lime.db`, and removes the claim.

A merge is due if a bridge has another change number than `main.db` records for it, or if the version or code of `main.db` and `outbound.db` do not match, or if one of them is missing or older than a version that the device knows. So an overwrite is also repaired on a day when nobody typed.

- **Decided (hold period):** while a device sees a valid claim, it uploads no new bridge. It keeps learning and uploads after the claim ends.
- The claim has its own random code. Each device saves when it first saw a claim, and counts the limit from then, also over several starts of the program. After the limit the claim is ignored. The limit is **open**. A runner stops if its own time is over when it wants to publish, for example after the computer slept. It removes only its own claim.

**Decided:** phones are on all the time, computers only for part of the day. Computers send during the day and a phone merges at night.

| When | What happens |
|---|---|
| A computer starts or wakes | It reads `outbound.db` and sends its bridge right away |
| During the day | Phones read and send when the system lets LIME run |
| At night | A phone claims and merges, if possible while charging |
| In the morning | The first active device looks for the merge of last night. If there is none, it claims and merges. This can be a computer |

- The date only plans the runs. A wrong date makes a run early or late, and changes no result.
- **Proposed:** the first device in the morning waits a few minutes, so that the cloud service can deliver a merge of last night.
- **Proposed:** 立即同步 sends, merges and reads at once, and waits while another claim is valid.
- Most words arrive the next day. Words typed on a computer after it has sent go out the next day it is on.

### Two runners at the same time

A device does not know that it is disconnected, and it can miss a claim. Two devices can then merge at the same time, and the cloud service can replace the file of one with the file of the other. A computer that wakes after months can also upload an old result as a new file. **Decided: this is accepted, and the next run repairs it.**

Example: `main.db` has version 110. A laptop wakes after three months and its waiting upload replaces it with version 20. Each device knows a higher version and ignores the file. The next runner sees that the bridges have newer change numbers than version 20 records. It merges all bridges and makes version 111. The devices do not find their version in the list of the new `outbound.db`, so they take `main.db` once. This works also if the laptop is the next runner, and if the devices that made the changes are switched off.

### Absent, dead and removed devices

- **Decided:** a device can be away for months or years and still sync correctly. No device expires.
- **Decided:** a device that is too far behind for `outbound.db` takes `main.db` once, merges it, and sends what it learned.
- **Proposed:** after 14 missed merges a device no longer holds the running base back. This only keeps `outbound.db` small.
- **Decided:** a dead device stops nobody, and its bridge stays. What it had not sent is lost with it.
- **Decided:** LIME keeps the list of devices itself, from the bridges in the folder. The user can remove a device and never has to. There is no separate list file. A bridge holds the name, the type and the last sync date of its device.
- **Proposed:** to remove a device hides it from the list. Its bridge stays, because it can be the only source of its words. Another device writes the removal into its own bridge, and `main.db` and `outbound.db` carry it.
- **Proposed:** a removed device that comes back stops its sync and says so. If the user turns sync on again there, it gets a new ID.
- To remove a device does not stop its access to the cloud folder. The screen says so.

## 5. Rows that the user added, changed or deleted in a downloaded table

These rows are not part of the sync (open, section 2). **They cannot be recorded reliably today**, which also limits a backup that keeps only user data:

- `lime.db` keeps no record of an edit of an input table. Add, update and delete change the table only.
- The columns `basescore` and `score` do not mark a row of the user.
- **Proposed:** lime-core records each single edit (table, code, word, added or removed, place, time). A change is a removal and an addition. The order of section 6 decides, with versions. Edits from before the record cannot all be found.

## 6. Merge order and rules

### Which change wins

A decision of the user and a normal use are different things. Only decisions have a version.

Each row has two marks and a count:

- **The decision mark:** the last time the user added, removed, moved or added the word again. It has the version that the device knew, a step, and the state: there or removed.
- **The rejection mark:** the last time the user rejected the word, so that its count went down. It has the version and a step.
- **The count** of uses. A normal use changes only the count, and keeps both marks.

A new decision or rejection takes the version that the device knows now. If the row has a mark of the same or a higher version, it takes that version and one step more. So a later change on one device is always higher than the one before.

For the same word this order decides. The first difference wins:

1. The decision mark: higher version, then higher step, then removed over there.
2. The rejection mark: higher version, then higher step.
3. The higher count.
4. The device ID, then the change number.

| The same word | Result |
|---|---|
| Removed on the PC at version 90, used on the phone at version 91 | Removed. A normal use never brings back a removed word |
| Removed at version 90 and added again on the same device, then used | There |
| Rejected and used again on the phone, removed on the PC | Removed |
| Removed on two devices, and added again on one of them later | There, if that device knew the other removal or made the last step at the same version |
| Rejected on the PC, count from 10 to 5; used on a laptop that was offline, count 12 | 5 |
| Used on two devices, counts 7 and 9, one of them offline for months | 9. Uses are not added |

- The result is the same in any order and when repeated, and it needs no clock. A row that a device writes is never lower in this order than the row that it replaces (section 3). So the latest rows of all bridges give the same result as all changes one after another.
- A decision about a phrase counts for all its key codes. A pair and its count travel together.
- A new language model, an upgrade or a local clearing of the learning is no change of the user. It makes no row, no mark and no removal.
- Records from before the sync have no marks, so they are the lowest. A removal without a version wins over a word without a version.
- Lowering a count by a rejection is a decision against the word: it sets the rejection mark, also when the row is deleted.
- **The limit:** if two devices decide differently about one word and do not know of each other, one decision wins. For example, a rejection loses against a newer addition that the rejecting device had not received. The user can decide again.
- **Open:** whether normal typing that learns a removed word again, on a device that knows the removal, counts as "added again".

### Rules that make this safe

All are **proposed** details.

1. **A file that cannot be read does not stop the others.** The runner goes on without that bridge. `main.db` records only what was merged, so the bridge is merged when it can be read. If `main.db` is not downloaded yet, the runner waits for the next run. If it stays unreadable, the runner recovers it (section 3).
2. **No live database in the cloud folder.** A file is built locally, closed, in rollback journal mode and with no side file, and then put in place. A device copies a file and checks it before it opens it. A damaged file changes nothing in `lime.db`.
3. **Conflict copies.** The runner merges a valid copy of `main.db` in the same way, and then deletes it. It deletes copies of `outbound.db`. A conflict copy of a bridge that is no older version of it means that two devices use one ID. Both are merged, and each device then takes a new ID.
4. **A restore gives the device a new ID** and makes it take `main.db`. The rows keep their marks, so an old backup does not bring back what was removed later.
5. **A newer file format** of any file stops the sync of an older program before it writes anything.
6. **Typing goes first.** The merge works in short write steps. A learned word that finds the database busy waits and is written later. It is never dropped. **Code:** DIME 2 does not meet this today: it drops a picked word after about 10 seconds of a write lock ([DIME issue 280](https://github.com/jrywu/DIME/issues/280)).

### What today's merge cannot do

**Code:** today's merge does not give the order above.

| Data | Rule today | Same in any order | Same when repeated |
|---|---|---|---|
| `userscore` | Larger value (`merge.rs:165-173`) | yes, if no count goes down | yes |
| `pair_decision` | Larger (time, state) (`pairs.rs:346-366`) | yes | yes |
| `table_decision` | Later time, removal at equal times (`table_decision.rs`) | yes | yes |
| Added or removed phrase | Later `phrase_time`, removal at equal times (`merge.rs:241-275`) | yes for added against removed | yes |
| Phrase order (`customorder`, no mark) | The target keeps its value (`merge.rs:175-186`) | **no** | yes |
| Marks -1 and -3 | The target keeps its value (`merge.rs:189-199`) | **no** | yes |
| Positive mark of an imported phrase | Arrives as -1 (`merge.rs:194`) | **no** | yes |

- A rejection halves a count (`uses.rs:242`), deletes a row or sets 0 (`model.rs:171-195`), and 智慧選字 sets 0 (`model.rs:507-521`). The larger old value comes back at the next merge.
- A row with count 0 and no mark is not exported (`bridge.rs:199-200`).
- To take back an added phrase deletes the row and its `phrase_time` (`phrases.rs:346-366`). Nothing records the removal, so another device adds the phrase again.

## 7. Removing an input method

- **Decided:** a removal removes the input method on all devices.
- **Decided:** 大易, 行列, 注音 and 倉頡 stay in DIME.
- **Proposed:** LIME for macOS keeps its built-in 行列, 注音 and 倉頡, as DIME does. Whether it keeps 大易 is **open**.
- **Code:** `table_decision` has `name`, `removed` and `time`, one row for each input method. The present merge takes the later decision, and the removal at equal times. Learned words stay. The code keeps `dayi`, `array`, `array40`, `phonetic` and `cj` on a Mac and in DIME (`table_decision.rs:57-63`, `177-179`).
- **Code:** the LIME apps for Android and iPhone call `lime_table_decide` after an installation or removal by the user, in a second step. If the app stops between the two steps, the other devices do not learn of it. **To build:** save both together.
- **Proposed:** the removal travels in the sync files with a version, in the order of section 6.

## 8. Setup: choose a service, seed or join

**Decided:** the user chooses a cloud service, not a folder. LIME finds the services that are present and creates its folder. The first device seeds it. Every other device chooses the service, and LIME checks if the seeded database is there. How DIME finds the folders on Windows is in `docs/SYNC_WINDOWS.md` of DIME.

### Choose the service

- **Decided:** on computers LIME looks for the synced folder of iCloud Drive, OneDrive, Google Drive and Dropbox, not for the program, which can be installed without an account.
- **Decided:** no sign-in inside LIME. A phone uses the cloud apps that are already set up. On iPhone, iCloud needs no further step. For the others the user picks the sync folder once in the file picker of the system.
- **Not tested:** whether each cloud app lets another app pick a folder. With single files only, a phone syncs but cannot be a merge runner. A group needs at least one device that sees the whole folder.
- **Proposed:** computers also offer 其他資料夾.
- **Proposed** order: iCloud and OneDrive first. Google Drive waits until it is known that a phone can read the files that a computer put there.
- A synced folder does not prove that an account is signed in. LIME shows when the last file of another device arrived.
- **Decided:** a service can have more than one account. The user chooses the account, and the list has one line for each. All devices must use the same account.
- **Proposed:** the personal account comes first. A note says that a company or school may be able to read the files, and that the access ends when the user leaves.
- LIME and DIME must use the same folder name and place in each service. The name is **open**.

### First device or join

**Decided:** the setup is the same on a phone and on a computer, also right after a fresh installation. The user chooses if this is the first device, or if it joins a sync group. A sync group is all devices that use the same sync folder.

1. The user chooses the service and the account.
2. The user chooses 這是第一部裝置 or 加入現有的同步 (labels **proposed**).
3. LIME checks the folder against the choice.

| LIME finds | The user chose "first device" | The user chose "join" |
|---|---|---|
| Nothing | Seeds the folder | Names the account that it looked in. The user checks again later, or chooses another account |
| A sync group | Says so, with its devices, and offers to join. It never seeds over it | Shows the devices with their last sync date, as far as their bridges have arrived. Merges `main.db`, writes its own bridge and turns sync on |
| A bridge without a usable `main.db`, or files that are not downloaded yet | Waits and says so | Waits and says so. If `main.db` does not come, for example because the first device stopped half way, the user can continue, and LIME builds `main.db` from the bridges |
| Files of a newer format | Asks for an update and changes nothing | The same |

- The user can skip the setup and do it later on the 同步 page. Typing works without it.
- A device that has learned words keeps them in both cases. They are merged with those of the group.
- **Proposed:** the group has a random ID inside its files. Two groups are never merged without a question, for example after a change of the account.
- **Seed:** LIME creates the folder, writes `main.db` from the learned records and removals of this device, and writes its own bridge with all of them. When the upload is complete, where the service can report that, it tells the user to turn on sync on the other devices with the same service and account.
- Which device is first makes no difference. Each later device keeps its data and adds it.
- If two devices seed at the same time, the next merge adds the rest from the bridges.

## 9. Backup, restore and 合併

These are separate from the daily sync and use a file that the user keeps.

- **Decided:** the backup uses one small file with the records of the user. Input tables and the base model are listed by name and version and downloaded again. This backup format is **to build**. `lime_package_write` writes the whole database today, and a restore and `lime_merge_files` refuse the common ZIP file.
- **Decided:** an optional ZIP password for backup and restore, off by default. It does not protect the sync files, which are plain SQLite.
- **Decided:** 清除學習 is dropped.
- **Proposed:** LIME 7 keeps reading large LIME 6 backups. The new file has no entry named `lime.db`, so LIME 6 refuses it.

**Decided,** the texts of 合併:

| Place | Text |
|---|---|
| Button | 合併 |
| Card | 合併另一部裝置的備份檔 / 保留目前的資料，並加入備份檔的詞語和學習紀錄 |
| Question | 合併會將備份檔的詞語、學習紀錄和碼表加入目前的個人詞庫。目前的資料和設定會保留。LIME 會先自動備份目前的資料。確定要合併嗎？ |
| Result | 合併完成。 |
| Failure | 無法合併，目前的資料沒有變更。 |

- **Proposed:** 還原 works in a private copy and changes the live database at the end, in one step.
- **Proposed:** 還原 pauses the sync on that device until the user turns it on again, and says why. Else the next run brings back what the restore removed.
- **Proposed:** a safety backup before 還原, before 合併 and before the first merge of `main.db`. Daily runs keep their own.
- **Proposed:** 清除關聯字庫 acts on one device, so a later sync can bring those phrases back.
- Cleared learning (`lime_learning_forget_table`) can come back, because 清除學習 does not go across devices.

## 10. Settings

- **Open:** whether the daily sync carries settings.
- **Decided on December 28, 2026, to be confirmed for this design:** settings sync only phone to phone and desktop to desktop.
- **Proposed:** the later change wins for each setting, with a version. No platform keeps a change mark for a setting today.

## 11. What lime-core must build

| Item | Today |
|---|---|
| The two marks, source device and change number of each row, and removal records | New (section 3) |
| The order of section 6 | Today's merge keeps the larger count and depends on the order for phrases |
| A merge in short write steps that a learned word can wait for | New. DIME can drop a picked word today |
| A shared way to know the keyed words of the 大易 of Windows | New. Only a list places `@#dayi/` (`uses.rs:27-33`). Windows 大易 also uses the key prefixes `#d/` and `#e/` (`phrases.rs:59-67`) |
| A device ID that a restore does not copy | New |
| The versions, codes and change numbers of section 3 | New |
| `bridge-<id>.db`, `outbound.db`, `main.db`, the claim, the old copies and the recovery | New |
| The list of devices and the removal of a device | New |
| Replacement of a file under a fixed name | New. `publish` never replaces a file (`lime_files.rs:206-207`) |
| A format number that an older program refuses | Exists for the common ZIP file (`bridge.rs:286-290`) |
| A change counter that tells if there is something to send | Exists (`sync_state.rs`, `lime_data_changed`) |
| `table_decision` | Exists and the LIME phone apps call it. Save it together with the installation or removal |

The 大易 of LIME uses the same key prefixes `#d/` and `#e/`. So the prefix alone does not tell the two apart, and the source program must. **Proposed:** DIME does not send its own rows with the context `@#dayi/`, `#d/` or `#e/`, also when it is the runner. It passes on such rows of LIME unchanged, and does not apply them to its own `lime.db`. A pair word can also hold such a key.

## 12. Tests [to build]

| Test | Expected |
|---|---|
| The same bridges in each order, and twice | The same rows |
| Two runners at once; the late file replaces the newer one | All rows are on all devices after the next run |
| A removed phrase, then a device returns after a long absence | It stays removed |
| An old `main.db`, an old `outbound.db` or both come back after months, with each device as the next runner and no typing | Nothing is lost, and a removed phrase stays removed |
| A lower count after a rejection, with a device that holds an older higher count | The lower count |
| A local clearing of the learning, one use, then `main.db` is built again from the bridges | The higher count from before |
| `main.db` not downloaded; a bridge that stays unreadable; a newer format; `main.db` and `outbound.db` of two runs | No wrong publication and no change in `lime.db` |
| A damaged `main.db`, a damaged bridge and a bridge with missing rows | The next runner recovers each one without a question |
| A runner stops after each step; a program that starts only once a day | The claim ends |
| Wrong clocks on one device | No change in any result |
| A restore of an old backup | A new device ID, then `main.db`; newer changes stay |
| Seed, join, two seeds at once, wrong account; the first device stops after its bridge or after `main.db` | All records are in the result; no seed over a group |
| Remove a device; it comes back; a dead device | The bridge stays; the removed device stops its sync |
| Typing during a large first merge | No learned word is dropped |

## 13. Not checked

- How long each cloud service needs to deliver a file, and what it does when two devices upload one name.
- The size of the files with real learned data.
- The access of a phone to each service, and the limited permission that each service offers.
