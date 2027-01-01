# Daily sync, merge and backup

This page has the shared design for DIME 2, LIME 7 and lime-core. It has one engine (lime-core), one `lime.db` format on all platforms and one live `lime.db` on each device. LIME has its platform parts in `docs/LIME_MERGE_SYNC.md` of its repository ([pull request 413](https://github.com/lime-ime/limeime/pull/413)). DIME 2 has its own page for Windows, `docs/SYNC_WINDOWS.md`.

**Marks.** **Decided**: the owner said it or confirmed it. **Proposed**: the owner has not answered. **Open**: not decided. **Code**: a fact read in the source of lime-core at `e5be752`. **To build**: does not exist.

**State: design only.** Nothing of the daily sync in this page is built or tested.

**History.** On January 1, 2027, the daily sync with bridge databases replaced two older designs of December 28, 2026: one small shared ZIP file, and immutable snapshots under unique names. Later that day, versions replaced times in the merge order.

## 1. Goals

- **Decided:** what the user taught LIME or DIME reaches all devices of the user, about once a day.
- **Decided:** there is no server of ours. The cloud storage of the user only carries whole files. Each device talks to the service itself and works on a local copy.
- **Decided:** the sync only carries rows of `lime.db`. No device gets a second live database.
- **Decided:** only what the user taught the program, added, removed, imported or set is synced. No unchanged supplied table row and no supplied model row is synced.
- **Decided:** a clash of files must not lose learned words. It may delay them by a run.
- **Decided:** the sync is off until the user turns it on. Typing and learning work the same with and without it.
- **Decided:** the Windows 大易 table is outside the sync. The 大易 of LIME syncs between LIME devices. A word that the user added by hand to 大易 syncs like other added words, also from Windows. Only the added words go.
- **Decided:** 清除學習 does not go across devices.
- **Decided:** no word is screened or filtered.
- **Decided:** devices with different base models can sync.

| Data | In the sync | Mark |
|---|---|---|
| Learned words and phrases, their counts and their order | Yes | **Decided** |
| Removed words, phrases and pairs | Yes | **Decided** |
| A removed input method | Yes, it is removed on all devices. Only Windows keeps the four methods that come with DIME 2 (section 7) | **Decided** |
| The language model and supplied tables | No. They come with the program or are downloaded again | **Decided** |
| Settings | Yes, phone to phone and desktop to desktop, each setting by itself (section 10) | **Decided** |
| Tables that the user imported (自建 and others) | Yes. Each is a `.limedb` file in the folder `tables`. Only a note about it goes through bridge, merge, `outbound.db` and `main.db` (section 3) | **Decided** |
| The upgrade of a table to a newer version | No. The user starts it on each device, as today | **Decided** |
| Words that the user added to a table by hand, in DIME 2 the 自建詞庫 | Yes, as learned words: bridge, merge, `outbound.db` and `main.db`. No file of their own | **Decided** |
| Recent emoji, scores of English words | Yes, as rows of the same databases, with no file of their own (section 3) | **Decided** |
| Rows that the user removed from an input table | Yes, as rows of the user (section 5) | **Decided** |

## 2. Open for the owner

The questions of the earlier page are answered: settings, recent emoji and English scores sync. The sync files have no password and no encryption. A Mac follows removals of input methods. Words that the user added to 大易 sync.

Still open:

1. Whether the pick counts that DIME keeps for the Windows 大易 table (`@#dayi/`) and its keyed words (`#d/`, `#e/`) sync. The decision on added words does not cover them.
2. Whether the words of a `Phrase.cin` import travel as records or as an imported table (section 3).

## 3. The files

| File | Writer | Readers | Content |
|---|---|---|---|
| `bridge-<id>.db` | That device only | The merge runner | The latest state of every word, phrase, pair and table row that this device taught, added or removed, its settings, recent emoji and English scores, a note for each table that it imported, and the version it has applied |
| `outbound.db` | The merge runner only | All devices, read-only | The changes of all devices since the running base (outbound delta) |
| `main.db` | The merge runner only | The merge runner, and a new or long-absent device | All merged records and removals, the settings, recent emoji and English scores, and a note for each installed table. No unchanged table row and no language model |
| `tables/<name>.limedb` | The sync of the device that imported the table | All devices, read-only | One imported table |
| claim | The merge runner | All devices | Who is merging |

- **Decided:** the databases are plain SQLite with fixed names. The current files need no version in the name and no day code.
- **Decided:** versions decide, not dates. A date can be wrong, and an old file that arrives late has a new date.
- **Proposed:** `<id>` is a random device ID. The name of the device is inside the database, because others who share the folder can see a file name.

### A bridge is not cleaned up

A bridge has one row for each word, phrase or pair, with the latest state. A word used 1,000 times is one row. The file grows with the vocabulary of the user. So `main.db` and `outbound.db` can be built again from the bridges at any time. A device never removes a row because the others have it: an old `main.db` that arrives months late could then replace the new one when no bridge has the rows.

### What `main.db` holds

**Decided:** `main.db` is not a full `lime.db`. It has the learned records, the removals, the rows of the user in input tables, the settings, recent emoji and English scores and, for each installed table, a note with its name, version and source. It has no unchanged table row and no language model. The language model comes with the program.

In `lime.db` the learning is in the table `ngram` with the model, so only the rows that the user taught, changed or removed go into the sync files. Each row is complete: the word or pair, its count and its marks. A row of an input table has its table, code and word, and says whether the user added or removed it. So a row applies on a device with another model version, or with a model that lacks the word.

A new device reads the notes and gets each table from its source. A table of LIME comes from GitHub, in the version that GitHub has then, which can be newer than the note. An imported table comes from the folder `tables`. Then the device applies the learned records. A table that cannot be downloaded yet does not stop the others, and the device tries again in the next run.

**Code: a row is complete without the model, with these limits.**

- `userscore` is the count of the user. It does not depend on `basescore`, which is the score of the model (`src/ld.rs:1-6`, `src/learn.rs:1-3`). lime-core already puts a user row over a supplied model by its context and word, also if the model lacks the word (`src/first_model.rs:148-160`). The sync files carry no `basescore` of the model.
- **Old counts can still be in a table.** LIME learning from before lime-core is in the `score` column of the table rows, until the converter moves it into `ngram` (`src/converter.rs`). `main.db` has no table rows. **To build:** run `converter::update` before the device writes its bridge, and after a table of the user or an old backup arrives.
- **`customorder` is not always the user's.** In a row with an empty context, a positive number is the order of an imported `Phrase.cin` (`src/phrases.rs:1-7`). It means something only among the rows of one device, and today's merge numbers these rows again (`src/merge.rs:174-186`). **Open:** whether the words of a `Phrase.cin` import, which the user did not teach, travel as records or as an imported table. **Proposed:** a row with no use and no mark of the user does not travel.

### Imported tables

**Decided:** a table that the user imported, for example 自建, syncs as a file of its own, as the tables of LIME on GitHub. It cannot be downloaded from anywhere else.

| Part | Way |
|---|---|
| The table | One `.limedb` file in the folder `tables`. The sync of the device that imported the table makes it from the table in `lime.db`, once for each import |
| The note: name, version, check sum, there or removed | Bridge, merge, `outbound.db` and `main.db`, as a word. An import and a removal are decisions of section 6 |

- A device that reads a note of a table that it does not have downloads the file, checks it against the check sum and installs it, as a table from GitHub. If the file is not there yet, it tries again in the next run.
- **Decided:** in its next run after an import, the device makes the `.limedb`, uploads it, and then writes the note into its bridge. So a note normally has its file already.
- **Decided:** this is the same on every platform, also in DIME 2. **To build:** one common function of lime-core writes a `.limedb` table file, and one reads it.
- **Decided:** in DIME 2, an imported `.cin` goes into the table of that input method in `lime.db`, as the built-in tables. DIME types from there, and the `.cin` stays as fallback. DIME reads the file today (`docs/SYNC_WINDOWS.md` of DIME has the work).
- **Decided:** every table without a version code, such as a table from before LIME 7, is a user table. It is not upgraded and not compared with known releases. It syncs as a file of its own. Its rows get a `basescore` above 0 once, in the same order.
- **Proposed:** that is no decision of the user, so such a table never replaces the table of another device.
- **Decided:** if the user installs the table of LIME, it replaces the whole table by the choice of the user, with the words in the old one.
- A removal removes the table on every device.
- There is no list file in the folder, because it would have many writers. The notes are the list.
- **Proposed:** each import has its own file name. If two devices have different tables in the same place, the later decision wins, and the file of the other one stays.
- **Proposed:** a device installs a table only when the note changes, and records the note that it applied. So an upgrade by the user is not undone by an older file.
- Learned words of the table sync as all other words.
- **Decided:** the upgrade of a table is not part of the sync. The user starts it on each device.

**Code: what speaks against it today.**

1. **Nothing marks a table as imported by the user.** A downloaded table and a file of the user go through the same import of LIME, which writes `source`, `version`, `name`, `amount` and `import` into `im` (`LimeDB.java` and `LimeDB.swift` of LIME at `70645726a`). **To build:** the import writes the note and the file, and supplied tables get a version code.
2. **lime-core cannot read or write a table file.** LIME makes it itself: a ZIP file with one database, with the rows in a table `custom` (`DBServer.swift` of LIME). The `.limedb` of `src/package.rs` is another format, a whole backup with a manifest. DIME has no such function. **To build:** the common write and read function above.
3. **`table_decision` cannot hold the note.** It has only `name`, `removed` and `time` (`src/table_decision.rs`). **To build:** a version mark, the file name and the check sum.
4. **A removal does not reach every device.** LIME on a Mac and DIME ignore a removal of `dayi`, `array`, `array40`, `phonetic` and `cj` from another device (`src/table_decision.rs:57-63`). **To build:** the Mac follows the removal (section 7). DIME keeps LIME tables under `lime_*` names (`src/common.rs:50-58`). **Open:** what an imported table in one of these places does on Windows.
5. **The Windows 大易 table** is in `lime.db` as `dayi`, with a `version` that starts with `dime-dayi-`. DIME builds it from the file of Windows, and a backup of the user can carry it. It must never be written to `tables`, get a note, or go into a public repository. Today's merge skips the whole table by this `version` (`src/merge.rs:629-638`). The sync must use the same test for the table, and still send the rows that the user added.
6. **DIME types from its imported files today.** It must put them into `lime.db`, and mark them as imported by the user. Without a mark, the renewal of lime-core takes their rows for a LIME table (`src/common.rs`).

### Words that the user added by hand

**Decided:** a word that the user adds to a table, with its code, syncs as a learned word. It needs no file of its own. This includes 大易, on Windows too. In DIME 2, the 自建詞庫 goes into `lime.db`, and its files stay as fallback.

**Decided:** each such word is a row of the input table, with `basescore` 0 or empty and a `userversion` (section 5). This replaces the earlier proposal of a row of `ngram` with the context `@#table/code`.

- A row names its table. **Proposed:** a device without that table keeps the row in the sync files and uses it when the table is installed.
- An addition, a removal and an edit are decisions of section 6. An edit is a removal and an addition. A removal on one device removes the word on all devices.
- An upgrade or a new import of the table keeps these words.
- Only the added words of 大易 go. No row of the Windows 大易 table goes.

**To build, and what is hard:**

- **Order.** The order of the table rows never changes. **Proposed:** added words of one code keep the order of the device that has them, and new ones follow. In DIME, the setting that puts the 自建詞庫 before or after the table stays.
- **Removal and edit.** DIME users edit a text file. DIME must compare it with `lime.db` to find a removed or changed line, and record it. A file that is missing or cannot be read is no removal.
- **Writing back.** A word from another device goes into `lime.db`, into the `*-CUSTOM.txt` file and into the compiled `*-CUSTOM.cin`. DIME keeps a copy of the file before it changes it.
- **What `lime.db` cannot hold.** A line with a lower-case or wildcard code stays in the files only.
- **Code: renewals can lose these rows.** The renewal of 倉頡 deletes a row with `score` 0 that the new table lacks and that has no selection (`src/renew/table.rs:96-101`). The renewal of 行列 and 注音 replaces all rows (`src/renew/supplied.rs`). Both must keep the rows of the user. The build of the Windows 大易 table keeps added rows (`src/dayi.rs`, `fill`), but it does not keep a removal of a supplied row.

### Settings, recent emoji and English scores

**Decided:** they go through bridge, merge, `outbound.db` and `main.db`, with no file of their own. Section 10 has the settings.

- **Code:** the recent emoji are in `emoji_user` (last use and number of uses), and the English scores are in `dictionary` (`score`).
- Only rows that the user used go into the sync, not the list of English words.
- An English word follows section 6, as a learned word. For an emoji, the later last use and the higher number of uses win. This is the only place where a time decides. A wrong clock can change the order of the recent emoji and nothing else.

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

**Code: the present schema cannot store the marks, `userversion`, source or change number of a learned row.**

- `ngram` has `context`, `word`, `basescore`, `userscore` and `customorder`, with the key `(context, word)` (`src/common.rs:449-450`).
- The only times are for decisions: `phrase_time` (one for each word), `pair_decision` and `table_decision` (`src/common/schema.sql`).
- `sync_state` is one counter for the whole file (`src/sync_state.rs:10-20`).
- The merge keeps no origin (`src/merge.rs:165-173`).

**To build:**

1. **Decided:** `ngram` and each input table get the column `userversion` (section 5).
2. A side table with the key of `ngram`, for the two marks of section 6, the source device and the change number. **Code:** an added column does not make an older program refuse the file, if `ngram_schema` stays 3. lime-core refuses only a higher number (`src/lime_files.rs:267-283`). Its statements name their columns, and today's merge leaves out the values of an unknown column and counts them (`src/merge.rs:224`, `512-535`).
3. The marks of a removed row stay after the row is deleted. Today many writers delete the row, for example `model.rs:184`, `learn.rs:1512` and `phrases.rs:355`.
4. The marks of a word belong to all its key codes (`phrases.rs:376-395`). A pair and its count travel and merge together.
5. Only changes of the user make marks and change numbers. Changes of `userscore`, `customorder` and removals by the user count. An upgrade of `basescore` (`model.rs:197-204`, `renew.rs:328`), a reset of the learning (`learn.rs:1523-1527`) and a renewal of the model do not.
6. Every writer of `ngram` must keep the marks. Writers are in `model.rs`, `uses.rs`, `learn.rs`, `phrases.rs`, `pairs.rs`, `forget.rs` and `merge.rs`. Hosts also write with their own SQL (`include/lime_files.h:250-262`). Older programs write without marks, unless SQL triggers catch them. **Proposed:** triggers. Not tested, and the effect on typing speed is not measured.
7. A `REPLACE` on `ngram` fires a delete trigger only with `recursive_triggers` (SQLite documentation, not tested). No lime-core writer of `ngram` uses `REPLACE`. The SQL of the hosts was not checked. Either turn the setting on, or do not use `REPLACE` on `ngram`.
8. A merged row keeps the source and change number of its origin. Else each receiver sends it again as its own.
9. The row that a device writes into its bridge is never lower in the order of section 6 than the row that it replaces. A local clearing of the learning lowers a count with no mark. The next use must not put the lower row over the higher one.
10. The device ID and the change number do not travel with a backup or a restore. Today only `sync_last` and `sync_seen` are removed from a package (`src/sync_state.rs:87-93`).

### What lime-core has today

**Code:** lime-core has a run for one common ZIP file, `manifest.json` and `learned.db` (`src/bridge.rs`, `include/lime_files.h`). It carries `ngram` rows with a use or a `customorder`, `pair_decision`, `phrase_time` and `table_decision` (`src/bridge.rs:32-39`). It has no device name and no time for a learned row. The new design replaces this file. The function names `lime_bridge_*` mean this common file, not `bridge-<id>.db`.

## 4. The daily run

1. A device reads `outbound.db` if it is newer than what it has applied. It merges the rows into its own `lime.db` and records the version and code in the same transaction. It ignores a file with a lower version.
2. It writes its bridge and uploads it once a day, if it has changes.
3. If a merge is due and there is no valid claim, it becomes the merge runner. Any active device can do this. It writes the claim.
4. The runner merges the bridges and its own published rows into `main.db`, updates `outbound.db`, applies the result to its own `lime.db`, and removes the claim.

**Proposed:** right before it uploads, the runner reads the version of `main.db` at the service again. If it is not the version that it started from, another runner was faster. The runner then uploads nothing and starts again in its next run. This makes an overwrite rare.

A merge is due if a bridge has another change number than `main.db` records for it, or if the version or code of `main.db` and `outbound.db` do not match, or if one of them is missing or older than a version that the device knows. So an overwrite is also repaired on a day when nobody typed.

- **Decided (hold period):** while a device sees a valid claim, it uploads no new bridge. It keeps learning and uploads after the claim ends.
- The claim has its own random code. Each device saves when it first saw a claim, and counts the limit from then, also over several starts of the program. After the limit the claim is ignored. The limit is **10 minutes** (**decided**). A runner stops if its own time is over when it wants to publish, for example after the computer slept. It removes only its own claim.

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

## 5. Rows of the user in the input tables

**Decided:** two columns mark a row. This replaces the earlier proposals for `userversion`.

| Column | Question | Values |
|---|---|---|
| `basescore` | Whose row is it? | Above 0: supplied with the table. 0 or empty: added by the user. Below 0: removed by the user |
| `userversion` (new, in input tables and in `ngram`) | When did it change on this device? | The user version at that change. Empty: not changed here |

- **Decided:** the sync sends the rows with a `userversion` above that of the last upload. So it does not compare all rows, and the base stays out.
- A row that comes from another device has no `userversion` here, so it is not sent back.
- The user version counts on one device only. The sync does not compare it between devices. Section 6 decides.
- A removed row stays as a mark and is never shown. Each search, list, count and text export must leave it out. **Proposed:** it keeps its former score as a negative number.
- An edit is a removal and an addition.
- An upgrade changes only rows of the table. It adds no row if the user has one with the same code and word, also a removed one.
- **Decided:** every table without a version code is a user table (section 3). It is not upgraded and not compared with known releases. If the user installs the table of LIME, it replaces the whole table.
- Edits from before the column exists cannot all be found.

**Code: what lime-core and DIME 2 must change.**

- Today no column marks a row of the user. The Windows 大易 build writes `basescore` 0 for every supplied row (`src/dayi.rs:165`, `179`). It must write a value above 0.
- `cj` uses a `basescore` below 0 for rows that a later table added (`src/reader.rs:10-11`, `src/cj.rs:103`). Under the new rule these rows would be removed rows.
- These places compare with 0: `src/table.rs:24`, `src/reader.rs:67`, `76`, `77`, `src/cj.rs:103` and `src/ld/table.rs:197`. If all scores of a table go up by one amount, the order by `basescore` stays. The order of characters and phrases stays only if these comparisons go up by the same amount.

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

1. **A file that cannot be read does not stop the others.** The runner goes on without that bridge. `main.db` records only what was merged, so the bridge is merged when it can be read. If `main.db` cannot be downloaded, the runner waits for the next run. If it stays unreadable, the runner recovers it (section 3).
2. **No live database in the cloud.** A file is built locally, closed, in rollback journal mode and with no side file, and then uploaded. A device downloads a file and checks it before it opens it. A damaged file changes nothing in `lime.db`.
3. **Two files of one name.** Google Drive identifies a file by an ID, so two devices that create a file at the same time can leave two files of one name. A service can also make a conflict copy. The program updates a file by its ID and does not create a second one if one exists. The runner merges each valid `main.db` and then deletes all but one. It deletes extra copies of `outbound.db`. A second bridge that is no older version of the first means that two devices use one ID. Both are merged, and each device then takes a new ID.
4. **A restore gives the device a new ID** and makes it take `main.db`. The rows keep their marks, so an old backup does not bring back what was removed later.
5. **A newer file format** of any file stops the sync of an older program before it writes anything.
6. **Typing goes first.** The merge works in short write steps. A learned word that finds the database busy waits and is written later. It is never dropped. **Code:** DIME 2 meets this since [pull request 282](https://github.com/jrywu/DIME/pull/282). A word that cannot be written waits in memory and is tried again until it is written or the data is replaced. A word that still waits when the program closes is lost, and the queue holds at most 1000 waiting jobs.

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
- **Decided:** only Windows keeps 大易, 行列, 注音 and 倉頡, because they are installed with DIME 2 and registered in Windows.
- **Decided:** a Mac follows the removals of other devices as the phones do, for 大易 and for every other input method. The user can download a removed one again.
- **Code:** `table_decision` has `name`, `removed` and `time`, one row for each input method. The present merge takes the later decision, and the removal at equal times. Learned words stay. The code keeps `dayi`, `array`, `array40`, `phonetic` and `cj` on a Mac and in DIME (`table_decision.rs:57-63`, `177-179`). **To build:** the Mac no longer keeps them.
- **Code:** the LIME apps for Android and iPhone call `lime_table_decide` after an installation or removal by the user, in a second step. If the app stops between the two steps, the other devices do not learn of it. **To build:** save both together.
- **Proposed:** the removal travels in the sync files with a version, in the order of section 6.

## 8. Setup and access: sign in, seed or join

**Decided:** the user chooses a cloud service, not a folder. The first device seeds the folder of LIME. Every other device chooses the same service and account. The Windows parts are in `docs/SYNC_WINDOWS.md` of DIME.

### The service

**Decided:** LIME 7 and DIME 2 offer Google Drive and OneDrive. iCloud and Dropbox are not offered. The user signs in and authorizes the app. The app reads and writes the files through the interface of the service.

| | Google Drive | OneDrive |
|---|---|---|
| Access | `drive.file`: only files that the app created, or that the user opened with it | `Files.ReadWrite.AppFolder`: only the folder of the app |
| Folder | The app creates it | The service creates it under `Apps` |
| Phones | Sign-in | Sign-in |
| Computers | Sign-in | Sign-in |

- **Decided:** every device signs in, computers too, for both services. The setup is the same on every device, the user does not need the sync program of the service, and the program knows when the service has a file. A file that a computer puts into a synced folder is probably not visible with `drive.file` (**not tested**).
- The sign-in page opens in the browser of the system. The program never sees the password. The sign-in is kept in the protected storage of the system, never in `lime.db`, in a sync file or in a backup. The keyboard itself does not sign in.
- **Decided:** LIME and DIME use one common registration at each service. The registration is new; the one of the old LIME for Android is not used again. Whether LIME and DIME then see the same files is **not tested**.
- **Decided:** the registration steps, IDs and keys stay out of the public repositories. The official builds add the values at build time. A build from the source or a fork has no sync until its builder adds an own registration, and everything else works. With an own registration it probably does not see the files of the official builds (**not tested**).
- **Open:** the [Google API terms](https://developers.google.com/terms) say that developer credentials may not be embedded in open source projects. Build-time addition keeps them out of the source, but an official program still holds them. Whether this meets the terms is not established.
- **Cost:** none for the user. **Doc:** a project on the standard level of the Drive interface [never gets Google Cloud charges](https://developers.google.com/workspace/drive/api/guides/limits). The charges from April 1, 2027 apply to projects on the paid level, after a daily free amount. That the standard level needs no billing account was checked by LIME.
- **Doc:** the [limits](https://developers.google.com/workspace/drive/api/guides/limits) are 1,000,000 quota units in a minute for all users of the registration together, and 325,000 for one user. A daily sync of one device needs about 1,500 (**estimate**). When a service slows or refuses requests, the program waits and tries again later. **Proposed:** devices start at different minutes.
- **Decided:** a service can have more than one account. The user chooses the account at the sign-in, and the 同步 page shows its name. All devices must use the same account.
- OneDrive of a company or school: Microsoft documentation says that `Files.ReadWrite.AppFolder` is for personal accounts. Whether it works for these accounts is **not tested**. A company can also block the authorization. A note says that a company or school may be able to read the files, and that the access ends when the user leaves.
- If the authorization ends, the program says so and asks for a new sign-in. Typing and learning go on, and the next sync carries everything.
- The user can sign out on the 同步 page. The files in the cloud stay.

### First device or join

**Decided:** the setup is the same on a phone and on a computer, also right after a fresh installation. The program finds out by itself if this is the first device. The user is not asked. A sync group is all devices that use the same account and service.

1. The user chooses the service and signs in.
2. The program asks the service for the list of its files, and reads the whole list.
3. It shows the account and what it found, with one button to start.

| The program finds | What it does |
|---|---|
| No files | This is the first device. It says that this account has no sync data yet, and seeds the folder |
| A sync group | It shows the devices with their last sync date and joins: it reads the table notes of `main.db`, gets the tables, merges the records and writes its own bridge. It never seeds over a group |
| Bridges without a usable `main.db`, for example because the first device stopped half way | It joins, builds `main.db` from the bridges, and gets the tables of the notes |
| Files of a newer format | It asks for an update and changes nothing |
| No answer, or an incomplete answer, from the service | It does not decide. It tries again later and never takes this as "no files" |

- The name of the account is shown before the start, because a wrong account looks like a first device.
- The user can skip the setup and do it later on the 同步 page. Typing works without it.
- A device that has learned words keeps them in both cases. They are merged with those of the group.
- **Proposed:** the group has a random ID inside its files. Two groups are never merged without a question, for example after a change of the account.
- **Seed:** the program uploads the imported tables to `tables`, writes `main.db` from the learned records, removals and table notes of this device, and writes its own bridge with all of them. When the service has accepted the files, it tells the user to turn on sync on the other devices with the same service and account.
- Which device is first makes no difference. Each later device keeps its data and adds it. If two devices seed at the same time, the next merge adds the rest from the bridges.

### Files at the service

- To replace a file, the program uploads new content to the same file. The old copies of section 3 are files of their own. The version history of a service is not used for recovery, because the service can delete old versions.
- A download gets the whole file. The program asks for the file data first and downloads only a changed file.
- The list of files can come in pages. The program reads all pages.

## 9. Backup, restore and 合併

These are separate from the daily sync and use a file that the user keeps.

- **Decided:** the backup uses one small file with the records of the user. Input tables and the base model are listed by name and version and downloaded again. This backup format is **to build**. `lime_package_write` writes the whole database today, and a restore and `lime_merge_files` refuse the common ZIP file.
- **Decided:** an optional ZIP password for backup and restore, off by default. It does not protect the sync files.
- **Decided:** the sync files have no password and no encryption of their own. They are plain SQLite in the account of the user, which has its own sign-in. They hold words that the user typed, also removed ones, and words that the user added. They also hold removals, the settings, recent emoji, English scores, table notes, device names and imported tables. The cloud service and everyone with access to the account can read them, and the 同步 page says so. The program never learns in password fields.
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

**Decided:** phones share their settings with phones, and computers with computers. A change on a phone never changes a computer.

- Each setting is a row of its own, with its group, its name and its value.
- A change by the user is a decision of section 6. Changes of two different settings on two devices both stay.
- A new device takes the settings of its group when it joins. If it is the first of its group, its own settings are the start.
- Not in the sync: the sign-in, the name and ID of the device, and what belongs to one device only.
- A device ignores a setting that it does not know, and keeps the row for the others.
- **To build:** common names for the same setting in LIME for macOS and DIME 2, and a change mark for each setting.

## 11. What lime-core must build

| Item | Today |
|---|---|
| The two marks, source device and change number of each row, and removal records | New (section 3) |
| `userversion` and the new meaning of `basescore`, and renewals that keep the rows of the user | New (sections 3 and 5) |
| Rows of settings, recent emoji and English scores | New |
| The order of section 6 | Today's merge keeps the larger count and depends on the order for phrases |
| A merge in short write steps that a learned word can wait for | New. DIME can drop a picked word today |
| A shared way to know the keyed words of the 大易 of Windows | New. Only a list places `@#dayi/` (`uses.rs:27-33`). Windows 大易 also uses the key prefixes `#d/` and `#e/` (`phrases.rs:59-67`) |
| A device ID that a restore does not copy | New |
| The versions, codes and change numbers of section 3 | New |
| `bridge-<id>.db`, `outbound.db`, `main.db`, the claim, the old copies and the recovery | New |
| Sign-in, storage of the sign-in, and the list, download and upload at each service | New, in the apps or in lime-core |
| The list of devices and the removal of a device | New |
| Replacement of a file under a fixed name | New. `publish` never replaces a file (`lime_files.rs:206-207`). At the service, the upload replaces the content |
| A format number that an older program refuses | Exists for the common ZIP file (`bridge.rs:286-290`) |
| A change counter that tells if there is something to send | Exists (`sync_state.rs`, `lime_data_changed`) |
| `table_decision` | Exists and the LIME phone apps call it. Save it together with the installation or removal |
| Imported tables: a mark at the import, the table file (write, read, check, install) and the note | New (section 3) |

The 大易 of LIME uses the same key prefixes `#d/` and `#e/` as the 大易 of Windows. So the prefix alone does not tell the two apart, and the source program must. **Proposed:** until the owner answers (section 2), DIME does not send its own pick counts with `@#dayi/` or its keyed words with `#d/` or `#e/`. It passes on such rows of LIME unchanged. A pair word can also hold such a key.

## 12. Tests [to build]

| Test | Expected |
|---|---|
| The same bridges in each order, and twice | The same rows |
| Two runners at once; the late file replaces the newer one | All rows are on all devices after the next run |
| A removed phrase, then a device returns after a long absence | It stays removed |
| An old `main.db`, an old `outbound.db` or both come back after months, with each device as the next runner and no typing | Nothing is lost, and a removed phrase stays removed |
| A lower count after a rejection, with a device that holds an older higher count | The lower count |
| A local clearing of the learning, one use, then `main.db` is built again from the bridges | The higher count from before |
| `main.db` cannot be downloaded; a bridge that stays unreadable; a newer format; `main.db` and `outbound.db` of two runs | No wrong publication and no change in `lime.db` |
| A damaged `main.db`, a damaged bridge and a bridge with missing rows | The next runner recovers each one without a question |
| A runner stops after each step; a program that starts only once a day | The claim ends |
| Wrong clocks on one device | No change in any result |
| A restore of an old backup | A new device ID, then `main.db`; newer changes stay |
| Seed, join, two seeds at once, wrong account; the first device stops after its bridge or after `main.db` | All records are in the result; no seed over a group |
| No answer or half a file list from the service; the authorization ends | No seed; a request for a new sign-in; typing goes on |
| Remove a device; it comes back; a dead device | The bridge stays; the removed device stops its sync |
| Typing during a large first merge | No learned word is dropped |
| Import, new import and removal of a table on two devices; a file that arrives after its note | The same table on both; a later try installs it |
| A table upgrade on one device | The other devices keep their version |
| A word added by hand, then edited and removed, in DIME also in the text file | The same on all devices; the order of the table rows does not change |
| A device with the Windows 大易 table, also after a restore of its backup | No file, no note and no row of that table |
| A word added by hand to the Windows 大易 | It reaches the 大易 of LIME |
| A hand-added and a removed row, then a table upgrade | Both stay |
| Settings changed on two devices; a phone and a computer | Both changes stay in one group; the other group does not change |
| Recent emoji and English scores on two devices | The same result on both |
| An input method removed on a phone | The Mac removes it; Windows keeps its four |
| Two runners: the slower one finds a newer `main.db` at the service | It uploads nothing |

## 13. Not checked

- How long each cloud service needs to show an uploaded file to another device, and what it does when two devices upload one name.
- The size of the files with real learned data.
- The two permissions with one common registration, on each platform.
- The real number of requests of a daily sync, and the limits of OneDrive.
