# The shared calls for the download and the upgrade of input tables

Draft. Nothing here is built. **[owner]** = decided by the owner. **[code]** = in the code today. **[proposed]** = a proposal of this page. The rules for the packages and the pages of LIME are in `docs/LIME_TABLE_UPDATE.md` of LIME (branch `jrywu/docs-table-update`), below "the LIME page". The rules for the sync are in [DESIGN_MERGE_SYNC.md](DESIGN_MERGE_SYNC.md).

**The split** (agreed between LIME and DIME, [proposed]): the app fetches bytes and gives local paths. lime-core reads the list, compares the version codes, checks the files, applies them, keeps the rows of the user, and writes the code.

## 0. Problems found

These points need attention before somebody writes code.

1. **One SQL transaction for a complete table locks DIME for too long.** DIME waits at most 120 ms for a read (`SmartSelection.h:100`). One write of all model rows held the lock for 550 ms on one PC, and 4,000 rows needed about 30 ms (`renew.rs:32-33`). The largest table on `master` has 190,506 rows (`hs.zip`). So lime-core writes the new table beside the old one, and only the exchange of the two is one transaction (section 2).
2. **`basescore` contradicts the row order in 27 of the 35 tables on `master`** (counted on 2026-12-28 in each file; `lime.zip` has no rows). For example, 3,411 codes in `scj.limedb`, 1,276 in `ez.limedb`, 1,071 in `hs.zip` and 307 in `array10.limedb`. Only `array`, `cj`, `cj5`, `cjbig5`, `cjhk`, `hahacj`, `phonetic` and `tricode` (`.limedb`) agree. LIME lists by `basescore`, and DIME lists by `_id` (reported by DIME). So one file gives two orders. Question 1 in section 5.
3. **An older installer replaces a newer table today.** The renewal compares the version texts only for "equal" (`renew/supplied.rs:50`, `renew/table.rs:24`), so an older text also replaces the rows.
4. **DIME takes a table of LIME for a table of the user.** A version text that ends with `-lime` means "selected by the user" (`renew/table.rs:12-14`, `renew/supplied.rs:24`). `cj.limedb` and `phonetic.limedb` on `master` end so. The next start of DIME would then rename 注音 to `lime_phonetic` and fill the table again from the installed file. The version code must decide.
5. **The checksum of the LIME page does not see the order between codes.** It takes the rows code by code. A pattern search lists the rows of several codes in table order in DIME. A device with the diff and a device with the full table could then show different lists. Section 3.2 has a checksum over the complete table order.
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
