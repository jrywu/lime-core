# The shared calls for the download and the upgrade of input tables

Draft. Nothing here is built. **[owner]** = decided by the owner. **[code]** = in the code today. **[proposed]** = a proposal of this page. The rules for the packages and the pages of LIME are in `docs/LIME_TABLE_UPDATE.md` of LIME (branch `jrywu/docs-table-update`), below "the LIME page". The rules for the sync are in [DESIGN_MERGE_SYNC.md](DESIGN_MERGE_SYNC.md).

**The split** (agreed between LIME and DIME, [proposed]): the app fetches bytes and gives local paths. lime-core reads the list, compares the version codes, checks the files, applies them, keeps the rows of the user, and writes the code.

## 0. Problems found

1. **One SQL transaction for a complete table locks DIME for too long.** DIME waits at most 120 ms for a read (`SmartSelection.h:100`). One write of all model rows held the lock for 550 ms on one PC, and 4,000 rows needed about 30 ms (`renew.rs:32-33`). The largest table on `master` has 190,506 rows (`hs.zip`). So lime-core writes the new table beside the old one, and only the exchange of the two is one transaction (section 2).
2. **`basescore` contradicts the row order in 27 of the 35 tables on `master`** (counted on 2026-12-28 in each file; `lime.zip` has no rows). Examples: 3,411 codes in `scj.limedb`, 1,276 in `ez.limedb`, 1,071 in `hs.zip`. Only `array`, `cj`, `cj5`, `cjbig5`, `cjhk`, `hahacj`, `phonetic` and `tricode` (`.limedb`) agree. LIME lists by the uses, `basescore` and `_id` while 啟動選取排序 is on, which is the default, and by `_id` while it is off. DIME lists an own table by `_id` only (`RustModel.h:31-32` of DIME). So one file gives two orders. Question 1 in section 5. Also, all 77,295 rows of `scj.limedb` have a `score` of 358 to 500, which looks like learning of the user (question 1).
3. **An older installer replaces a newer table today.** The renewal compares the version texts only for "equal" (`renew/supplied.rs:50`, `renew/table.rs:24`), so an older text also replaces the rows.
4. **DIME takes a table of LIME for a table of the user.** A version text that ends with `-lime` means "selected by the user" (`renew/table.rs:12-14`, `renew/supplied.rs:24`). `cj.limedb` and `phonetic.limedb` on `master` end so. DIME would then rename a downloaded 注音 to `lime_phonetic` and use the installed rows again. The version code must decide.
5. **The checksum of the LIME page does not see the order between codes.** A pattern search lists the rows of several codes in the order of the table (`reader.rs:26-27`). So the diff and the full table could give different lists. Section 3.2 has a checksum over the complete order.
6. **A code and a word are not a unique key.** `hs.zip` has 401 pairs more than one time, and `array.zip` has 8. So a diff works with the complete list of a code, as the LIME page says, and never with one pair.
7. **A full table package cannot have a license file.** LIME 6 on Android refuses a ZIP with a second file (LIME page, "What a LIME 6 import does"). Section 3.3 has another place for the text.
8. **"No valid code is always upgraded" needs a limit, because it also hits tables that the user made.** A legacy download often has no version text at all (`ez.limedb` and all `.zip` files), so it looks like an own import. Section 4 and question 4.

## 1. The C calls [proposed]

They go into `lime_files.h`, with the types, the error numbers and the callbacks that it has today. `database` is the live `lime.db`. Texts and paths are UTF-8.

```c
enum {
    LIME_TABLE_NOTHING = 0,   /* The table is new enough, or it is not installed. */
    LIME_TABLE_DIFF = 1,      /* Download `file` and call lime_table_apply. */
    LIME_TABLE_FULL = 2,      /* The same with the full table. */
    LIME_TABLE_DONE = 3,      /* The new table is in lime.db. */
    LIME_TABLE_REFUSED = 4    /* `reason` tells why. Nothing changed. */
};
enum {
    LIME_REASON_NONE = 0,
    LIME_REASON_REMOVED = 1,  /* The user removed this input method. */
    LIME_REASON_OWN = 2,      /* The table is probably one of the user. */
    LIME_REASON_OLDER = 3,    /* The package is older than the table. */
    LIME_REASON_ORDER = 4,    /* `basescore` contradicts the row order in the package. */
    LIME_REASON_LICENSE = 5,  /* The package lacks its license text. */
    LIME_REASON_PRODUCT = 6,  /* This product does not take the table: 大易 in DIME. */
    LIME_REASON_VARIANT = 7   /* A legacy table can be of several offers. Ask the user, and give `entry`. */
};
enum {
    LIME_TABLE_INSTALL = 1,   /* The user tapped 下載. The new table replaces the present one. */
    LIME_TABLE_UPDATE = 2     /* The user tapped 更新碼表. Also upgrade a table that is probably an own one. */
};

typedef struct {
    int32_t step, reason;
    uint32_t installed;       /* The code of the present table. 0: legacy or not installed */
    uint32_t version;         /* The code after the upgrade */
    uint64_t size;            /* The size of the download in bytes */
    char file[128];           /* The path of the file beside the list, for example "tricode.update.limedb" */
} LimeTable;

/* Read the list and compare. Only reads. */
LimeResult lime_table_check(LimeUtf8 database, LimeUtf8 list, LimeUtf8 entry,
                            uint32_t options, LimeTable *table);

/* Check the downloaded file and apply it. */
LimeResult lime_table_apply(LimeUtf8 database, LimeUtf8 list, LimeUtf8 entry, LimeUtf8 file, LimeUtf8 temp,
                            uint32_t options, LimeTable *table, LimeProgress, LimeReport, void *context);

/* The user added (0) or removed (1) one row by hand. An edit is a removal and an addition. */
LimeResult lime_table_row_decide(LimeUtf8 database, LimeUtf8 table, LimeUtf8 code, LimeUtf8 word, int32_t removed);
```

- **`entry`** is the name of the offer in the list, for example `cjhk`. Several offers fill one table (section 4, families), so the name of the table is not enough. An empty `entry` takes the offer that the table has now.
- **`options`:** without an option (the automatic upgrade), a call never installs a missing or removed table, never changes the offer, and never touches a table that is probably an own one.
- **Result.** `LimeResult` tells if the call worked. `step` is the answer. After an error, the old table is in use, and the next run tries again. The numbers have their present meaning: `LIME_DAMAGED` (also a wrong size or checksum), `LIME_TOO_LARGE`, `LIME_UNSAFE`, `LIME_NEWER` (the app needs an update), `LIME_DISK_FULL`, `LIME_IO`, `LIME_DATABASE_BUSY`, `LIME_CANCELLED`, `LIME_ARGUMENT`.
- **`LIME_TABLE_FULL` from `lime_table_apply`:** the diff does not fit the present rows. Nothing changed. The app downloads the full table and calls again. The SHA-256 shows lime-core which of the two files it got.
- **`lime_table_row_decide`** writes only the record. The app changes the row itself: it calls the function before a removal and after an addition. An import or a merge makes no record. An upgrade makes one only for a kept row without a record (section 4).
- **Threads:** each call works in the calling thread. Do not use the thread of the user interface or of a key.
- **Locks:** `lime_table_apply` holds the maintenance lock of the folder (`maintenance.rs`) from the start to the end, and waits at most 1 second for it. So no other upgrade and no restore runs at the same time. The app must not hold this lock itself. `lime_table_check` needs no lock.
- **The app** calls `lime_table_apply` only when no composition uses this table. A session finds the new rows before its next search (`lime_ld.h:220`). DIME keeps a header of an own table with the generation as its mark (`TableDatabase.cpp`, `Choose`). This call does not change the generation, because the exchange on iOS would start again. So DIME must add the version code to this mark.

## 2. One run

| Step | Who | A failure here |
|---|---|---|
| 1. Fetch `update-index.json` | App | No network: no offer and no error. Nothing is called. |
| 2. `lime_table_check` for each installed offer | lime-core | Newer list: `LIME_NEWER`. Damaged list: `LIME_DAMAGED`. |
| 3. Fetch `file` into a temporary folder. Stop above `size`. | App | The app deletes the part and tries again at the next run |
| 4. `lime_table_apply`: take the lock, then do step 2 again | lime-core | A lock of another task: `LIME_DATABASE_BUSY` |
| 5. Check the size and the SHA-256 before the ZIP is opened. Unpack. Check the pages, the objects, the columns, the order and the license. | lime-core | `LIME_DAMAGED`, `LIME_TOO_LARGE`, `LIME_UNSAFE`, or a reason |
| 6. Make the new table in a private file in `temp`: official rows, then the rows of the user at their places. Compare `rows_sha256`. | lime-core | Diff does not fit: `LIME_TABLE_FULL`. Full disk: `LIME_DISK_FULL`, and `temp` is empty again. |
| 7. Copy it into `lime.db` as `lime_new_<table>`, 4,000 rows in each transaction, with the pauses of the renewal | lime-core | Full disk or stop: the old table is in use. The next call deletes the rest. |
| 8. **The exchange, one transaction:** see below | lime-core | SQLite takes it back completely |
| 9. Delete the old rows in parts, then drop that table | lime-core | The new table is in use. The next `lime_table_apply` finishes the work. |
| 10. Delete the download | App | |

**The exchange.** It takes the write lock and checks that the present table did not change since step 6, and that `table_decision` has no new removal. A change starts step 6 again, at most three times, and then gives `LIME_DATABASE_BUSY`. Readers can still read during this check. Then it renames the old table, gives the new one its name, writes the version rows of `im` and the record of the user rows, and commits. It writes only a few pages, so the lock is short. **Not measured.** The limit for the tests is 50 ms.

**The names of the indexes [proposed].** SQLite keeps the name of an index when a table is renamed, and a new index over the complete table would be a long write. So the new table has its indexes under a free second name, for example `cj_idx_code_2`. `phonetic` has two of them, for `code` and for `code3r`.

**Code that uses the names today** would then make a second index over the same column, and must look at the table and the columns (`PRAGMA index_list`, `index_info`):

- lime-core: `common.rs:336-353` (all indexes of the schema), `common.rs:660` (`create_for`, also for `renew/supplied.rs:117` and `merge.rs:895`), `merge.rs:836` and `898`, `renew/supplied.rs:133-137` (a rename, with `DROP INDEX` by name), and `dayi.rs:16-18` and `159-160`. The last one runs only for the Windows table of DIME, which this design never exchanges. For `related`, `common.rs:373-389` looks at the columns already.
- LIME: `LimeDB.java:2537`, `3054`, `4892`, `4910`, and `LimeDB.swift:3336`, `3355`, `4152`.
- A name does not even show the table today: the index of `pinyin` is `imtable1_idx_code` (`schema.sql:62`).

**After a stop,** each reader sees the complete old table (before step 8) or the complete new one.

**Costs.** During the work, `lime.db` has the table two times. The file grows by at most the size of the table (largest: 9.4 MB) and does not get smaller, but SQLite uses the free pages later. With 4,000 rows and pauses of two times the write, 190,506 rows need about 4 seconds on the measured PC (calculated from 30 ms for each part).

## 3. The files [proposed]

The names are those of the LIME page. The full tables keep their present places and names **[owner]**.

### 3.1 The list `Database/update-index.json`

```json
{ "format": 1,
  "tables": { "cjhk": {
      "table": "cj", "products": ["LIME", "DIME"],
      "offer": 2026122801, "version": 2026122801, "rows": 37210, "rows_sha256": "…",
      "full": { "file": "cjhk.limedb", "size": 640000, "sha256": "…" },
      "diff": { "file": "cjhk.update.limedb", "size": 4096, "sha256": "…", "base": 2026120101 },
      "known": [ { "version": 2026120101, "rows_sha256": "…" } ] } } }
```

- **`format`** changes only for a content that an older program would read wrongly. A higher number gives `LIME_NEWER`. Unknown fields and entries have no effect.
- **The version code** is a whole number from 1 to 4294967294, for example `2026122801` for the first package of a day. `offer` can be `4294967295` (0xFFFFFFFF, "forces all" **[owner]**). lime-core stores it in `im` as `tableversion`, with `tablepackage` (the SHA-256 of the last package) and `tableoffer` (the name of the entry). `im.version` stays the text that the user sees.
- **The decision:**

| The present table | Answer |
|---|---|
| `LIME_TABLE_INSTALL` | The full table |
| Not installed, or removed by the user | Nothing |
| `version` of the list is lower than the present code | Nothing, also for a forced offer |
| `offer` is 0xFFFFFFFF | Upgrade, except if `tablepackage` is this package |
| No valid code (legacy) | Upgrade **[owner]**, with the limit of section 4 |
| The present code is lower than `offer` | Upgrade |
| Else | Nothing |

An upgrade takes the diff if the present code is at least `base`. Else it takes the full table. A legacy table with the rows of a `known` version also takes the diff. `lime_table_apply` finds this, because it must read all rows.

- **Limits:** the list 1 MiB, the download 64 MiB, and an unpacked database 256 MiB, as for other files today (`dbserver.rs:85`). The size in the list is exact, so a longer file fails before it is unpacked.
- **What the checksum does not give:** the list and the packages come from the same place. The SHA-256 finds a damaged file. It does not find a list that somebody changed on GitHub. A signature is not in this design.

### 3.2 The diff

A ZIP with `manifest.json` (kind `table-update`), `diff.db`, and the license files. The package reader and its checks exist (`package.rs`, `check.rs`).

- `diff.db` has the table `codes(code)` and the table `rows(place, code, code3r, word, related, basescore)`. **Each changed code has its complete new list.** A code without rows goes away.
- **`place` is the number of the row in the new full table.** These rows take their places. All other official rows fill the free places in their present order. So the result is the full table, also in the order between the codes, from each version since the base. The second application changes nothing.
- **`rows_sha256`** is the SHA-256 of all official rows in the order of `_id`: code, tab, word, tab, `basescore` (empty is 0), line feed.
- Before the diff, lime-core makes the official table again: it leaves out the added rows of the record, and puts the removed ones back. If its checksum is not one of `known`, the answer is `LIME_TABLE_FULL`.

### 3.3 The full table

The same file as today, with one more row in `im` (`tableversion`), and the table `old_rows(code, word)` with the rows of all earlier releases. `old_rows` exists only in the scripts of LIME today, for three tables. lime-core has no code for it. The other tables need a list too.

**The license.** The diff has `LICENSE.txt` in the root of the ZIP. For the full table, I propose a table `license(name, text)` in its database, because LIME 6 ignores an unknown table by its code, on Android and on the iPhone (reported by LIME). LIME tests this before the publication. The ZIP keeps exactly one file. `Database/TABLES_NOTICE.txt` stays. The apps show license texts only on the page 版權說明.

### 3.4 The record of the user rows

`row_decision(name, code, word, removed, time, row, basescore)` in `lime.db`, with the key name, code and word. `row` is the `_id` in the table, so that a removed row can come back to its exact place for the checksum. The later time wins, and the removal wins at equal times, as in `pair_decision`. For a pair that is in a table two times, a removal removes both. The sync file can carry the table later without a new format number.

- An edit that changes only the score makes no record.
- `row` is empty if the row is official in the present table. The checksum then counts it as official.
- **The end of the records.** `lime_table_decide` takes the records of the table away, in its own transaction, for a removal and also for an installation. The app calls it for each removal or clear, and before each own import (`lime_files.h:169-183`). `lime_table_apply` with `LIME_TABLE_INSTALL` does the same in the exchange.
- **The records are not lost.** These calls give them the name `<table>_user`, beside the learned rows of the same name. After 還原已學習記錄, the app calls `lime_table_row_decide` with an empty `code` and `word`. lime-core then gives the kept records their old name. A time before the installation becomes the time of the installation. An added row that is not in the table comes back from its record, also if it was never used. `<table>_user` alone has only the used rows (`table_decision.rs:222`).
- A backup has the complete table `row_decision`, so a restore of a backup brings its records. A merge takes the later decision of both sides. It ignores a record that is older than the last decision in `table_decision` for this table. Else another device would bring the ended records back.

## 4. Platforms and rules [proposed]

| | How |
|---|---|
| **DIME** | Only DIMESettings calls the functions, for `Profile::database`. The other processes read during the parts. **An app in a sandbox cannot read this database** (`TableDatabase.cpp`, `Open`). It keeps the tables of the installed `lime.db`, so it lacks each download and each row of the user. Question 2 has the list. |
| **iOS** | Only the app calls them, for its own file. Then the present way of LIME brings the table to the keyboard. The keyboard reads no table version, so the version rows and `row_decision` need no copy there. LIME keeps the learning that still waits in the keyboard. Without a new open of the keyboard, the old table stays in use there. |
| **Android** | The settings page calls them, and later a daily job, which LIME must still build. LIME clears its search caches after an apply. `lime.db` must be open only with the SQLite of lime-core ([DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md), section 3). |
| **macOS** | One file, as on Android. The input method and the settings can be two processes, and the short locks are enough. |

- **An older installer never replaces a newer table.** The installed `lime.db` gets `tableversion` too. The renewal and a restore take the installed rows only if the code is higher, or if the present table is legacy and a supplied one. A present code decides before the text of `im.version`.
- **The order.** The rows of the package keep their order. lime-core refuses a diff, or a full table with a version code, if `basescore` rises inside a code (`LIME_REASON_ORDER`). Inside its code, a row of the user stands behind the same official row as before, or behind the next earlier one if that row is gone. It gets the `basescore` of the row before it, so that both orders agree.
- **What stays:** the rows of the user, `score`, `ngram` with the picks (`@#table/code`), the pairs, and the name, the keyboard and the selection keys in `im` that the user changed.
- **What a legacy table loses:** rows of `old_rows` that the new table does not have. A row that is in no list stays as a row of the user.
- **Learned rows in the table.** LIME 6 and the present LIME 7 write learned phrases as rows into the input table (`LimeDB.java:1455-1465`, `LimeDB.swift`, `addOrUpdateMappingRecord`). They have no record, so no checksum fits. LIME plans to stop this in LIME 7. **When `lime_table_apply` keeps a row that is in no official list and has no record, it writes an "added" record for it in the exchange.** So the next upgrade can take the diff. The record gets the time of the last decision in `table_decision` for this table, or 0. So each real decision about a row is later. Limit: an old official row that is missing in `old_rows` stays for ever as a row of the user.
- **Families.** One table has one offer at a time: `cj`, `cjbig5`, `cjhk`; the four files of 注音; `ecj`, `ecjhk`; `dayi`, `dayiuni`, `dayiunip`; `hs` to `hs3`; `pinyin`, `pinyingb`. An upgrade stays in the offer of `tableoffer`. An installation replaces the complete table, also with another offer. The learned rows then go to `<table>_user`, as today.
- **The offer of a legacy table.** Three of the 注音 files, and both files of pinyin, have the same name and source in `im` and no version. So lime-core compares the rows with the checksums in `known` of each offer. If none is equal, the text of `im.version` decides. Else the answer is `LIME_REASON_VARIANT`, because the wrong offer would remove rows.
- **A removed input method** stays away (`table_decision`, checked again in the exchange). `LIME_TABLE_INSTALL` writes the installation in the same transaction, so the app does not call `lime_table_decide` for it.
- **An own table with the name of an offer.** A user can import any file into a table, so `im.source` is no proof. A legacy table counts as a download only if at least 90 of 100 rows are in the new table or in `old_rows`. Else the answer is `LIME_REASON_OWN`, and the app shows it. This is a limit of the rule "no valid code is always upgraded" **[owner]**. Question 4.
- **大易.** The library for Windows refuses each entry of the table `dayi`. In LIME, 大易 gets its code one time with a diff that has no code, and without a comparison of the rows.
- **The automatic upgrade** is a switch of the app for each input method, off at first **[owner]**. lime-core does not know it.
- **At user runtime**, no word is screened or filtered. The checks of section 2 only accept or refuse a complete package.

**Left out or limited:** no signature. No upgrade of the small desktop tables (question 3). No downloaded table in a sandbox of DIME (question 2). No table for an input method that the list does not have. No change of a table while somebody composes with it. An official row that the user deleted before the record exists can come back (already asked by LIME). A downloaded version cannot go back to an older code; the publisher gives the old rows a higher code.

## 5. New questions for the owner

1. In 27 published tables, the order of the rows and the numbers for the order disagree. Which one is right? **Recommendation:** the order that LIME users see today. The new files then put the rows in this order. With 啟動選取排序 on (the default), no candidate moves in LIME, and DIME shows the same list. **With it off, LIME lists by `_id`, so these users see candidates move.** The other choice, new numbers that follow the present order of the rows, moves candidates for the default users. For `scj`, the owner must also decide that its scores of 358 to 500 are no learning of the user. **Recommendation:** yes. lime-core already treats them so in a conversion and a merge (`merge/scores.rs:13`, `scj_scores.bin`). The new file then has the score 0, and an upgrade keeps only a score that differs from the published one.
2. Apps in a Windows sandbox can read only the tables of the DIME installer. They do not get: a newer 行列, 注音 or 倉頡 before the next DIME version, an input method that is there only by download (a 自建 input method with such a table uses the `Generic.cin` of the user there and shows a message; without that file, it has no candidates), and the rows that the user added. Is this acceptable? **Recommendation:** yes for DIME 2.0. A copy for these apps in a common folder can come later.
3. 行列40, 簡碼, 特別碼, 行列詞庫, the 行列 extensions and the punctuation of 注音 exist only in DIME and on the Mac. Do they also come by download? **Recommendation:** no, they come with the installer.
4. May the rule "no valid code is always upgraded" have this limit: if most rows of the table are in no published version, it is probably an own table, and the automatic upgrade leaves it alone? **Recommendation:** yes. The app shows that the table was left alone, and why. A tap on 更新碼表 still upgrades it, and the own rows stay.

The other open questions are in the LIME page and in DESIGN_MERGE_SYNC.md.

## 6. Tests and work packages

**Tests in lime-core:**

- Each row of the table in section 3.1, and the numbers 0, 1, 4294967294, 4294967295 and a text as a code.
- From each earlier release to the new one, by the diff and by the full table: the same rows, the same `_id` order, and the same lists for one code, a pattern and a word. Two times: no change.
- Added, edited and removed rows, picks and learned phrases stay, also in a changed code and for a pair that is there two times.
- For each step of section 2: a stop of the process, a full disk, and a lock of another process. The old or the new table is complete, and the next call finishes.
- Each damaged, oversized, unsafe or newer file of section 2, and a missing license.
- A second process reads all the time during the upgrade of `hs` (190,506 rows): no read waits longer than 120 ms, and the exchange stays below 50 ms. Also on a slow disk.
- An open session of `lime_ld.h` during the exchange, with prepared statements and in the middle of a list. The next search has the new rows and no error. The session compares `schema_version` for the longest code (`ld/table.rs:66-81`), and SQLite prepares its statements again. A pick from the old list counts for its own word, or gives `LIME_OUTDATED`. The same for an open `Model` of DIME.
- After two exchanges and an upgrade of the schema, each column has one index, also `code` and `code3r` of `phonetic`.
- A legacy table with learned rows: the first upgrade takes the full table, and the second one takes the diff.
- Each family: an upgrade keeps the offer, an installation replaces it, and an unknown variant changes nothing.
- Remove, install, and 還原已學習記錄: the records and the added rows are there again. Without it, no old record has an effect.
- An older installer over a newer table, and a newer one over an older table, for 行列, 注音 and 倉頡. A restore of an older backup.
- A removal and a second upgrade during the work. `dayi` on Windows. A backup between steps 7 and 9 has no `lime_new_` table.

**Tests in the apps:** no network, sandbox (DIME), app and keyboard (iOS), a composition during the upgrade, and LIME 6 with each new file on Android and on the iPhone.

| Order | Work package | Needs |
|---|---|---|
| 1 | The version code in the renewal and in the restore: an older installer never replaces a newer table. **DIME 2.0 needs this in its first release,** because a released installer cannot be changed later. | Nothing |
| 2 | `row_decision` and `lime_table_row_decide` | The agreement of DIME and LIME |
| 3 | The indexes: lime-core and LIME look at the columns and not at the names | Nothing |
| 4 | The script of the publisher: codes, `old_rows`, checksums, the diff, the list, the order check | Question 1 |
| 5 | `lime_table_check` | The format of the list |
| 6 | `lime_table_apply` with the full table, and the measurement of the locks | 1 to 5 |
| 7 | The diff | 6 |
| 8 | DIME and LIME call the functions. LIME removes its own code and writes no learned row into a table any more. | 6 |
| 9 | New files on `master`, after the test with LIME 6 | 4, and the questions of LIME |

The diff can come after the first release: without it, each upgrade takes the full table, and the result is the same.
