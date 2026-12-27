# The shared calls for the download and the upgrade of input tables

Draft. Nothing here is built. **[owner]** = decided by the owner. **[code]** = in the code today. **[proposed]** = a proposal of this page. The rules for the packages and the pages of LIME are in `docs/LIME_TABLE_UPDATE.md` of LIME (branch `jrywu/docs-table-update`), below "the LIME page". The rules for the sync are in [DESIGN_MERGE_SYNC.md](DESIGN_MERGE_SYNC.md).

**The split** (agreed between LIME and DIME, [proposed]): the app fetches bytes and gives local paths. lime-core reads the list, compares the version codes, checks the files, applies them, keeps the rows of the user, and writes the code.

## 0. Problems found

These points need attention before somebody writes code.

1. **One SQL transaction for a complete table locks DIME for too long.** DIME waits at most 120 ms for a read (`SmartSelection.h:100`). One write of all model rows held the lock for 550 ms on one PC, and 4,000 rows needed about 30 ms (`renew.rs:32-33`). The largest table on `master` has 190,506 rows (`hs.zip`). So lime-core writes the new table beside the old one, and only the exchange of the two is one transaction (section 2).
2. **`basescore` contradicts the row order in 27 of the 35 tables on `master`** (counted on 2026-12-28 in each file; `lime.zip` has no rows). For example, 3,411 codes in `scj.limedb`, 1,276 in `ez.limedb`, 1,071 in `hs.zip` and 307 in `array10.limedb`. Only `array`, `cj`, `cj5`, `cjbig5`, `cjhk`, `hahacj`, `phonetic` and `tricode` (`.limedb`) agree. LIME lists by `basescore`, and DIME lists an own table by `_id` only (`RustModel.h:31-32` of DIME). So one file gives two orders. Question 1 in section 5.
3. **An older installer replaces a newer table today.** The renewal compares the version texts only for "equal" (`renew/supplied.rs:50`, `renew/table.rs:24`), so an older text also replaces the rows.
4. **DIME takes a table of LIME for a table of the user.** A version text that ends with `-lime` means "selected by the user" (`renew/table.rs:12-14`, `renew/supplied.rs:24`). `cj.limedb` and `phonetic.limedb` on `master` end so. The next start of DIME would then rename 注音 to `lime_phonetic` and fill the table again from the installed file. The version code must decide.
5. **The checksum of the LIME page does not see the order between codes.** It takes the rows code by code. A pattern search lists the rows of several codes in the order of the table (`reader.rs:26-27`). A device with the diff and a device with the full table could then show different lists. Section 3.2 has a checksum over the complete table order.
6. **A code and a word are not a unique key.** `hs.zip` has 401 pairs more than one time, and `array.zip` has 8. So a diff works with the complete list of a code, as the LIME page says, and never with one pair.
7. **A full table package cannot have a license file.** LIME 6 on Android refuses a ZIP with a second file (LIME page, "What a LIME 6 import does"). Section 3.3 has another place for the text.
8. **"No valid code is always upgraded" also hits tables that the user made.** A legacy download often has no version text at all (`ez.limedb` and all `.zip` files), so it looks like an own import. Section 4 and question 4.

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
    LIME_REASON_PRODUCT = 6   /* This product does not take the table: 大易 in DIME. */
};
enum { LIME_TABLE_INSTALL = 1 };   /* The user tapped 下載 or 更新碼表. */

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

- **`entry`** is the name of the offer in the list, for example `cjhk`. For example, `cj`, `cjbig5` and `cjhk` all fill the table `cj`, and four files fill `hs`. So the name of the table is not enough. An empty `entry` takes the offer that the table has now.
- **`options`:** without `LIME_TABLE_INSTALL`, a call never installs a missing table, never replaces a removed one, and never touches an own one.
- **Result.** `LimeResult` tells if the call worked. `step` is the answer. An error has no `step`:

| `LimeResult` | Meaning here |
|---|---|
| `LIME_OK` | Read `step` |
| `LIME_DAMAGED` | Wrong size or checksum, no correct ZIP, or a damaged database. Download again at the next run. |
| `LIME_TOO_LARGE`, `LIME_UNSAFE` | A limit is exceeded, or a name is not permitted |
| `LIME_NEWER` | The list, the diff or `lime.db` has a later format. Tell the user to update the app. |
| `LIME_DISK_FULL`, `LIME_IO`, `LIME_SQLITE` | The system |
| `LIME_DATABASE_BUSY` | Another maintenance task or a long write. Try again at the next run. |
| `LIME_CANCELLED`, `LIME_ARGUMENT` | As today |

- **`LIME_TABLE_FULL` from `lime_table_apply`:** the diff does not fit the present rows. Nothing changed. The app downloads the full table and calls again.
- **Report:** one line `LIME_PART_ROWS` with the numbers of the added, changed and removed official rows, and the note `own-rows=<number>`.
- **Threads:** each call works in the calling thread. Do not use the thread of the user interface or of a key. Two calls can run in two threads. The second one waits for the maintenance lock.
- **Locks:** `lime_table_apply` holds the maintenance lock of the folder (`maintenance.rs`) from the start to the end, and waits at most 1 second for it. So no upgrade of the installer, no restore and no second download runs at the same time. The app must not hold this lock itself. `lime_table_check` needs no lock.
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

**The names of the indexes [proposed].** SQLite keeps the name of an index when a table is renamed, and a new index over the complete table would be a long write. So the new table has its index under a second name, for example `cj_idx_code_2`, and the common schema accepts both names.

**What the app sees after a stop:** before step 8 the complete old table, after it the complete new table. No key of `unfinished_tables` is necessary, because no reader sees a part.

**Costs.** During the work, `lime.db` has the table two times. For the largest table (9.4 MB), it grows by about this size, and SQLite uses the free pages later. The file does not get smaller. With 4,000 rows and pauses of two times the write, 190,506 rows need about 4 seconds on the measured PC (calculated from 30 ms for each part).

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
| Not installed, or removed by the user, without `LIME_TABLE_INSTALL` | Nothing |
| `version` of the list is lower than the present code | Nothing, also for a forced offer |
| `offer` is 0xFFFFFFFF | Upgrade, except if `tablepackage` is this package |
| No valid code (legacy) | Upgrade **[owner]**, with the limit of section 4 |
| The present code is lower than `offer` | Upgrade |
| Else | Nothing |

An upgrade takes the diff if the present code is at least `base`. Else it takes the full table. A legacy table with the rows of a `known` version also takes the diff. `lime_table_apply` finds this, because it must read all rows.

- **Limits:** the list 1 MiB, the download 64 MiB, and an unpacked database 256 MiB, as for other files today (`dbserver.rs:85`). The size in the list is exact, so a longer file fails before it is unpacked.
- **What the checksum does not give:** the list and the packages come from the same place. The SHA-256 finds a damaged file. It does not find a list that somebody changed on GitHub. A signature is not in this design.
- The list and a package can be from different moments, because GitHub can deliver an older copy for some minutes. Then the checksum is wrong, nothing changes, and the next run works.

### 3.2 The diff

A ZIP with `manifest.json` (kind `table-update`), `diff.db`, and the license files. The package reader and its checks exist (`package.rs`, `check.rs`).

- `diff.db` has the table `codes(code)` and the table `rows(place, code, code3r, word, related, basescore)`. **Each changed code has its complete new list.** A code without rows goes away.
- **`place` is the number of the row in the new full table.** These rows take their places. All other official rows fill the free places in their present order. So the result is the full table, also in the order between the codes, from each version since the base. The second application changes nothing.
- **`rows_sha256`** is the SHA-256 of all official rows in the order of `_id`: code, tab, word, tab, `basescore` (empty is 0), line feed.
- Before the diff, lime-core makes the official table again: it leaves out the added rows of the record, and puts the removed ones back. If its checksum is not one of `known`, the answer is `LIME_TABLE_FULL`.

### 3.3 The full table

The same file as today, with one more row in `im` (`tableversion`), and the table `old_rows(code, word)` with the rows of all earlier releases. `old_rows` exists only in the scripts of LIME today, for three tables. lime-core has no code for it. The other tables need a list too.

**The license.** The diff has `LICENSE.txt` in the root of the ZIP. For the full table, I propose a table `license(name, text)` in its database, because LIME 6 ignores an unknown table (LIME page; not tested). `Database/TABLES_NOTICE.txt` stays. The apps show license texts only on the page 版權說明.

### 3.4 The record of the user rows

`row_decision(name, code, word, removed, time, row, basescore)` in `lime.db`, with the key name, code and word. `row` is the `_id` in the table, so that a removed row can come back to its exact place for the checksum. The later time wins, and the removal wins at equal times, as in `pair_decision`. For a pair that is in a table two times, a removal removes both. The sync file can carry the table later without a new format number.

## 4. Platforms and rules [proposed]

| | How |
|---|---|
| **DIME** | Only DIMESettings calls the functions, for `Profile::database`. The other processes read during the parts. **An app in a sandbox cannot read this database** (`TableDatabase.cpp`, `Open`). It keeps the tables of the installed `lime.db`, so it has older 行列, 注音 and 倉頡, and no table that came only by download. Question 2. |
| **iOS** | Only the app calls them, for its own file. Then the present way of LIME brings the table to the keyboard. It must also copy the three version rows and `row_decision`. Without a new open of the keyboard, the old table stays in use there. |
| **Android** | The daily job or the settings page calls them. `lime.db` must be open only with the SQLite of lime-core ([DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md), section 3). |
| **macOS** | One file, as on Android. The input method and the settings can be two processes, and the short locks are enough. |

- **An older installer never replaces a newer table.** The installed `lime.db` gets `tableversion` too. The renewal and a restore take the installed rows only if the code is higher, or if the present table is legacy and a supplied one. A present code decides before the text of `im.version`.
- **The order.** The rows of the package keep their order. lime-core refuses a diff, or a full table with a version code, if `basescore` rises inside a code (`LIME_REASON_ORDER`). A row of the user stands behind the same official row as before. If that row is gone, it stands behind the next earlier one. Its `basescore` is that of the row before it.
- **What stays:** the rows of the user, `score`, `ngram` with the picks (`@#table/code`), the pairs, and the name, the keyboard and the selection keys in `im` that the user changed.
- **What a legacy table loses:** rows of `old_rows` that the new table does not have. A row that is in no list stays as a row of the user.
- **A removed input method** stays away (`table_decision`, checked again in the exchange). `LIME_TABLE_INSTALL` writes the installation in the same transaction, so the app does not call `lime_table_decide` for it.
- **An own table with the name of an offer.** A legacy table counts as a download only if `im.source` names a known source, or if at least 90 of 100 rows are in the new table or in `old_rows`. Else the answer is `LIME_REASON_OWN`. This limits the rule "no valid code is always upgraded" **[owner]**, so it is question 4.
- **大易.** The library for Windows refuses each entry of the table `dayi`. In LIME, 大易 gets its code one time with a diff that has no code, and without a comparison of the rows.
- **The automatic upgrade** is a switch of the app for each input method, off at first **[owner]**. lime-core does not know it.
- **At user runtime**, no word is screened or filtered. The checks of section 2 only accept or refuse a complete package.

**Left out or limited:** no signature. No upgrade of the small desktop tables (question 3). No downloaded table in a sandbox of DIME (question 2). No table for an input method that the list does not have. No change of a table while somebody composes with it. An official row that the user deleted before the record exists can come back (already asked by LIME). A downloaded version cannot go back to an older code; the publisher gives the old rows a higher code.

## 5. New questions for the owner

1. In 27 published tables, the order of the rows and the numbers for the order disagree. Which one is right? **Recommendation:** the order that LIME users see today. The new files then put the rows in this order. No candidate moves in LIME, and DIME shows the same list.
2. Apps in a Windows sandbox can read only the tables of the DIME installer. Is it acceptable that they get a new table only with the next DIME version? **Recommendation:** yes for DIME 2.0. A copy for these apps in a common folder can come later.
3. 行列40, 簡碼, 特別碼, 行列詞庫, the 行列 extensions and the punctuation of 注音 exist only in DIME and on the Mac. Do they also come by download? **Recommendation:** no, they come with the installer.
4. An input method has no version code, and most of its rows are in no published version. It is probably an own table. Shall the automatic upgrade leave it alone? **Recommendation:** yes. A tap on 更新碼表 still upgrades it, and the own rows stay.

The LIME page and DESIGN_MERGE_SYNC.md have the other open questions. This page does not repeat them.

## 6. Tests and work packages

**Tests in lime-core:**

- Each row of the table in section 3.1, and the numbers 0, 1, 4294967294, 4294967295 and a text as a code.
- From each earlier release to the new one, by the diff and by the full table: the same rows, the same `_id` order, and the same lists for one code, a pattern and a word. Two times: no change.
- Added, edited and removed rows, picks and learned phrases stay. A changed code with a user row. A pair that is there two times.
- For each step of section 2: a stop of the process, a full disk, and a lock of another process. The old or the new table is complete, and the next call finishes.
- Wrong size, wrong checksum, damaged ZIP and database, a trigger or a view, too many files, a name with `..`, a file above each limit, a later list format, a missing license.
- A second process reads all the time during the upgrade of `hs` (190,506 rows): no read waits longer than 120 ms, and the exchange stays below 50 ms. Also on a slow disk.
- An older installer over a newer table, and a newer one over an older table, for 行列, 注音 and 倉頡. A restore of an older backup.
- A removal during the upgrade. A second upgrade at the same time. `dayi` in the library for Windows.
- A merge or a backup between steps 7 and 9 has no `lime_new_` table.

**Tests in the apps:** no network, sandbox (DIME), app and keyboard (iOS), a composition during the upgrade, and LIME 6 with each new file on Android and on the iPhone.

| Order | Work package | Needs |
|---|---|---|
| 1 | The version code in the renewal and in the restore: an older installer never replaces a newer table. **DIME 2.0 needs this in its first release,** because a released installer cannot be changed later. | Nothing |
| 2 | `row_decision` and `lime_table_row_decide` | The agreement of DIME and LIME |
| 3 | The script of the publisher: codes, `old_rows`, checksums, the diff, the list, the order check | Question 1 |
| 4 | `lime_table_check` | The format of the list |
| 5 | `lime_table_apply` with the full table, and the measurement of the locks | 1 to 4 |
| 6 | The diff | 5 |
| 7 | DIME and LIME call the functions, and LIME removes its own code | 5 |
| 8 | New files on `master`, after the test with LIME 6 | 3, and the questions of LIME |

The diff can come after the first release: without it, each upgrade takes the full table, and the result is the same.
