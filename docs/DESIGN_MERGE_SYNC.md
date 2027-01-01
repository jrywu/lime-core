# Daily sync, merge and backup

This page has the shared design for DIME 2, LIME 7 and lime-core. It has one engine (lime-core), one `lime.db` format on all platforms and one live `lime.db` on each device. LIME has its platform parts in `docs/LIME_MERGE_SYNC.md` of its repository ([pull request 413](https://github.com/lime-ime/limeime/pull/413)). DIME 2 has its own page for Windows, `docs/SYNC_WINDOWS.md`.

**Marks.** **Decided**: the owner said it or confirmed it. **Proposed**: the owner has not answered. **Open**: not decided. **Code**: a fact read in the source of lime-core at `e5be752`. **To build**: does not exist.

**State: design only.** Nothing of the daily sync in this page is built or tested.

**History.** On January 1, 2027, the daily sync with bridge databases replaced two older designs of December 28, 2026: one small shared ZIP file, and immutable snapshots under unique names.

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
2. Whether a sign-in on phones is acceptable, and for which service first.
3. Whether the imported tables of the user go into `main.db` for a new device.
4. Whether settings, added table rows, recent emoji and English scores sync too.
5. Which rule decides for a word that the user rejected (section 6).
6. Whether the sync files need a password.
7. Whether LIME on a Mac keeps 大易 when another device removes it.

## 3. The files

| File | Writer | Readers | Content |
|---|---|---|---|
| `bridge-<id>.db` | That device only | The merge runner | The changes of this device (inbound delta), and what it has applied |
| `outbound.db` | The merge runner only | All devices, read-only | The changes of all devices since the running base (outbound delta), and what each device has applied |
| `main.db` | The merge runner only | The merge runner, and a new or long-absent device | All merged records |
| claim | The merge runner | All devices | Who is merging, and since when |

- **Decided:** the databases are plain SQLite with fixed names. They need no version in the file name, no day code and no kept copies. Versions are on the rows.
- **Decided:** each row has its source device, the running number of that device and the time of the change.
- **Proposed:** `<id>` is a random device ID. The name of the device is inside the database, because others who share the folder can see a file name.
- **Decided:** the running base is the oldest version that any active device has. `outbound.db` starts there. There is one number for each source device.
- **Proposed:** each file states, for each source device, which range it covers.
- **Proposed:** the applied records of all devices travel in `outbound.db`.

### What lime-core needs for the rows

**Code: the present schema cannot store the source, number or time of a learned row.**

- `ngram` has `context`, `word`, `basescore`, `userscore` and `customorder`, with the key `(context, word)` (`src/common.rs:449-450`).
- The only times are for decisions: `phrase_time` (one for each word), `pair_decision` and `table_decision` (`src/common/schema.sql`).
- `sync_state` is one counter for the whole file (`src/sync_state.rs:10-20`).
- The merge keeps no origin (`src/merge.rs:165-173`).

**To build:**

1. A side table with the key of `ngram`, for example `sync_row(context, word, device, number, time, removed)`. A side table is safer than new columns: a higher `ngram` schema number makes older programs refuse the whole file (`src/lime_files.rs:267-283`).
2. A record of what the device has applied for each source device, written in the transaction of the merge.
3. Every writer of `ngram` must stamp the row. Writers are in `model.rs`, `uses.rs`, `learn.rs`, `phrases.rs`, `pairs.rs`, `forget.rs` and `merge.rs`. Hosts also write with their own SQL (`include/lime_files.h:250-262`). **Proposed:** SQL triggers, which would also catch older programs. Not tested, and the effect on typing speed is not measured.
4. A merged row keeps the stamp of its source. Else each receiver sends it again as its own.
5. A removal leaves a record. Today many writers delete the row, for example `model.rs:184`, `learn.rs:1512` and `phrases.rs:355`.
6. The device ID and the running number do not travel with a backup or a restore. Today only `sync_last` and `sync_seen` are removed from a package (`src/sync_state.rs:87-93`).
7. **Proposed:** a row from before this change has no stamp and is older than each stamped row.

### What lime-core has today

**Code:** lime-core has a run for one common ZIP file, `manifest.json` and `learned.db` (`src/bridge.rs`, `include/lime_files.h`). It carries `ngram` rows with a use or a `customorder`, `pair_decision`, `phrase_time` and `table_decision` (`src/bridge.rs:32-39`). It has no device name and no time for a learned row. The new design replaces this file. The function names `lime_bridge_*` mean this common file, not `bridge-<id>.db`.

## 4. The daily run

1. A device reads `outbound.db` if it has changed. It merges the rows that it lacks into its own `lime.db`, and records what it has applied in the same transaction.
2. It writes its changes, and what it has applied, into its own bridge, and uploads it once a day.
3. If a merge is due and there is no valid claim, it becomes the merge runner. Any active device can do this. It writes the claim.
4. The runner merges the bridges into `main.db`, updates `outbound.db` from the running base, and removes the claim.

- **Decided (hold period):** while a device sees a valid claim, it uploads no new bridge. It keeps learning into its own `lime.db` and uploads after the claim ends.
- A claim ends after a limit, so that a runner that was closed or cut off stops nobody. The length is **open**. **Proposed:** each device counts the limit from the moment when it first saw the claim, because the clock of another device can be wrong.

**Decided:** phones are on all the time, computers only for part of the day. Computers send during the day and a phone merges at night.

| When | What happens |
|---|---|
| A computer starts or wakes | It reads `outbound.db` and sends its bridge right away |
| During the day | Phones read and send when the system lets LIME run |
| At night | A phone claims and merges, if possible while charging |
| In the morning | The first active device looks for the merge of last night. If there is none, it claims and merges. This can be a computer |

- Sending and merging are each due once per calendar day. Nothing is sent or merged if nothing changed. A new "applied" record is a change, so that a device that only reads still reports.
- **Proposed:** the first device in the morning waits a few minutes, so that the cloud service can deliver a merge of last night.
- **Proposed:** 立即同步 reads, sends and merges at once, and waits while another claim is valid.
- Most words arrive the next day. Words typed on a computer after it has sent go out the next day it is on.

### Two runners at the same time

A device does not know that it is disconnected, and it can miss a claim. Two devices can then merge at the same time, and the cloud service can replace the file of one with the file of the other. **Decided: this is accepted.**

- **Same bridges, same result.** The replacement changes nothing.
- **Different bridges.** The file that stays can lack rows that only the other runner saw. A later run merges them again from the bridge of their device, or from the `lime.db` of a runner that has them (section 6, rule 3). Devices that have the rows skip them.

### Absent, dead and removed devices

- **Decided:** a device can be away for months or years and still sync correctly. No device expires.
- **Decided:** a device that is too far behind for `outbound.db` takes `main.db` once, merges it, and sends what it learned.
- **Proposed:** the limit is 14 missed merges for every device. It counts merges, not days. After that, a device no longer holds the running base back. This needs a merge number in `main.db`, and the last applied one in each bridge. Two runners can make this number inexact, so a device still uses the ranges (rule 4) to decide if it needs `main.db`.
- **Decided:** a dead device stops nobody, and its bridge can stay forever. What it had not sent is lost with it.
- **Decided:** LIME keeps the list of devices itself, from the bridges in the folder. The user can remove a device and never has to. There is no separate list file. A bridge holds the name, the type and the last sync date of its device.
- **Proposed:** to remove a device, another device writes the removal into its own bridge. The next runner merges the last rows of the removed device, notes the removal in `main.db` and `outbound.db`, and deletes its bridge. What the device taught the others stays.
- **Proposed:** a removed device that comes back stops its sync and says so. The user can turn sync on there again.

## 5. Rows that the user added, changed or deleted in a downloaded table

These rows are not part of the sync (open, section 2). **They cannot be recorded reliably today**, which also limits a backup that keeps only user data:

- `lime.db` keeps no record of an edit of an input table. Add, update and delete change the table only.
- The columns `basescore` and `score` do not mark a row of the user.
- **Proposed:** lime-core records each single edit (table, code, word, added or removed, place, time). A change is a removal and an addition. The later time wins; at equal times the removal wins. Edits from before the record cannot all be found.

## 6. Merge order and rules

### Rules that make this safe

1. **Decided: the same merge gives the same result,** in any order and when repeated. For the same record the later change wins. With equal times, the device ID and then the running number decide. A removal is a change and stays as a row.
2. **Proposed:** a device removes a row from its bridge only after every active device has applied it. The applied records in `outbound.db` show this.
3. **Proposed:** a runner never publishes less than it knows. It merges `main.db`, all bridges and its own `lime.db`. If `main.db` or a bridge is there but cannot be read, for example because it is not downloaded yet, the runner does not publish. A new or long-absent device merges `main.db` before it can be the runner.
4. **Proposed:** no gaps. Each file states the range that it covers for each source device. A changed row gets a new number, so a range can have holes: "all present changes after N up to M". A device that lacks an earlier part does not mark a later part as applied. It takes `main.db`, or waits.
5. **Proposed:** `main.db` keeps each removal, each removed device and the last merged number of each device without a time limit.
6. **Proposed:** no live database in the cloud folder. A file is built locally, closed, in rollback journal mode and with no side file, and then put in place. A device copies a file before it opens it. A damaged file changes nothing in `lime.db`.
7. **Proposed:** the runner may delete conflict copies of `main.db` and `outbound.db` after it has merged every bridge. A conflict copy of a bridge means that two devices use one ID. Its rows are merged first, and one device gets a new ID.
8. **Proposed:** a restore gives the device a new ID and makes it read `main.db`, because its old numbers no longer fit.

### What today's merge cannot do

**Code:** today's merge does not meet rule 1.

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
- Times are whole seconds from the local clock (`common.rs:175-184`).

**To build:**

- One order for each record, (time, device ID, running number). The larger one wins for the whole row, also for a removal.
- **Proposed:** a new change of a row gets the larger of the clock and (the time of the row + 1), as `table_decision` does today.

**Effects of "the later change wins":**

- Uses of one word on two devices are not added. A later count of 1 replaces an earlier count of 10.
- A clock in the future makes changes that win until real time passes them. Nothing detects this.

**Rejected words (open).** "The later change wins" keeps a lowered count low. An older proposal of LIME and DIME keeps a number of rejections for each context and word, and the larger pair (rejections, count) wins without a time. That proposal does not fit rule 1. The owner chooses.

## 7. Removing an input method

- **Decided:** a removal removes the input method on all devices.
- **Decided:** 大易, 行列, 注音 and 倉頡 stay in DIME.
- **Proposed:** LIME for macOS keeps its built-in 行列, 注音 and 倉頡, as DIME does. Whether it keeps 大易 is **open**.
- **Code:** `table_decision` has `name`, `removed` and `time`, one row for each input method. A program calls `lime_table_decide` for an action of the user. No LIME app calls it yet. The present merge takes the later decision, and the removal at equal times. Learned words stay.
- **Proposed:** the removal travels in the sync files with its time.

## 8. Setup: choose a service, seed or join

**Decided:** the user chooses a cloud service, not a folder. LIME finds the services that are present and creates its folder. The first device seeds it. Every other device chooses the service, and LIME checks if the seeded database is there. How DIME finds the folders on Windows is in `docs/SYNC_WINDOWS.md` of DIME.

### Choose the service

- **Decided:** on computers LIME looks for the synced folder of iCloud Drive, OneDrive, Google Drive and Dropbox, not for the program, which can be installed without an account.
- **Proposed:** computers also offer 其他資料夾.
- **Decided:** on phones LIME lists the supported services, those with an installed app first. iCloud on iPhone needs no sign-in. The others probably need a sign-in inside LIME (**open**).
- **Proposed** order: iCloud and OneDrive first. Google Drive waits until it is known that a phone can read the files that a computer put there.
- A synced folder does not prove that an account is signed in. A service can have more than one account. The user confirms the account.
- LIME and DIME must use the same folder name and place in each service. The name is **open**.

### Seed or join

| LIME finds | What it does |
|---|---|
| A `main.db` that passes its check | Shows the devices with their last sync date, as far as their bridges have arrived. After the user confirms, it merges `main.db`, writes its own bridge and turns sync on |
| Any bridge, or a `main.db` that is not complete or not downloaded yet | Waits and says so. It never seeds when any bridge exists |
| Files of a newer format | Asks for an update and changes nothing |
| Nothing | Asks if this is the first device. If not, the user chooses again, or LIME checks again later |

- **Seed:** LIME creates the folder, writes `main.db` from the learned records and removals of this device, and writes its own bridge with all of them. When the upload is complete, where the service can report that, it tells the user to turn on sync on the other devices with the same service and account.
- Which device is first makes no difference. Each later device keeps its data and adds it.
- If two devices seed at the same time, the next merge adds the rest from the bridges.
- "Nothing" and "not downloaded yet" can look the same just after a sign-in. This is why LIME asks.

## 9. Backup, restore and 合併

These are separate from the daily sync and use a file that the user keeps.

- **Decided:** the backup uses one small file with the records of the user. Input tables and the base model are listed by name and version and downloaded again. This backup format is **to build**. `lime_package_write` writes the whole database today, and a restore and `lime_merge_files` refuse the common ZIP file.
- **Decided:** an optional ZIP password for backup and restore, off by default. It does not protect the sync files.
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
- **Proposed:** the later change wins for each setting. No platform keeps a change time for a setting today.

## 11. What lime-core must build

| Item | Today |
|---|---|
| Source device, running number and change time of each row, and removal records | New (section 3) |
| One merge order | Today's merge keeps the larger count and depends on the order for phrases (section 6) |
| A device ID that a restore does not copy | New |
| The applied records, the ranges of each file and a merge number | New |
| `bridge-<id>.db`, `outbound.db`, `main.db` and the claim | New |
| The list of devices and the removal of a device | New |
| Replacement of a file under a fixed name | New. `publish` never replaces a file (`lime_files.rs:206-207`) |
| A format number that an older program refuses | Exists for the common ZIP file (`bridge.rs:286-290`) |
| A change counter that tells if there is something to send | Exists (`sync_state.rs`, `lime_data_changed`) |
| `table_decision` | Exists; the apps must call `lime_table_decide` |

## 12. Tests [to build]

| Test | Expected |
|---|---|
| The same bridges in each order, and twice | The same rows |
| Two runners at once; the late file replaces the newer one | All rows are on all devices after later runs |
| A removed phrase, then a device returns after a long absence | It stays removed |
| A gap in `outbound.db` | The device does not mark later rows as applied |
| `main.db` or a bridge not downloaded; a damaged file; a newer format | No publication and no change |
| A device that only reads applies rows | The others learn that it applied them |
| A restore | A new device ID, then `main.db` |
| Seed, join, two seeds at once | No seed while a bridge exists; all records are in the result |
| Remove a device; it comes back | Its last rows are merged; it stops its sync |

## 13. Not checked

- How long each cloud service needs to deliver a file, and what it does when two devices upload one name.
- The size of the files with real learned data.
- The access of a phone to each service, and the limited permission that each service offers.
