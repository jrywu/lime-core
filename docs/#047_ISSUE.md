# Issue 47: upgrade `lime.db` to `user_version` 106

## Cause

DIME 2 and LIME 7 use one `lime.db` format.
Version 105 had a separate learning conversion, a number `common_schema`, and no column for changed or removed rows.

## Change

### Version

- `user_version` 106 is the newest number. A file of 105 or 106 is a working file.
- Only the upgrade writes 106. It writes the number last, in the same transaction.
- `common_schema` is not read or written. The form check looks for the tables, the indexes and the column `userversion`.
- `ngram_schema` stays 3.

### Upgrade of a LIME file (`lime_convert_files`)

- A file below 105 waits.
- A file of 105 is converted and gets 106.
- A file of 105 with two equal `lime_learning` values takes only the scores that grew.
- A file of 106 only gets a missing column or table again.
- `lime_learning_update` is the call for incoming data. It compares the scores also in a file of 106.
- A new conversion writes no `lime_learning` values.

### Upgrade of a DIME file (`lime_model_upgrade`)

- The entry point identifies a DIME file.
- The upgrade writes no `ngram` row from table scores.
- It stores the present scores as the base, so a later incoming-data call takes only new scores.
- It copies the 倉頡 counts with `cj::copy_places`. The larger count stays.
- The test for a number below 106 comes before the early return. The step needs no supplied file.
- A file of version 1 to 3 gets its tables first. The last transaction writes `userversion`, the counts, the base and 106.

### Rows with `userversion`

- The column is in the LIME tables, `array40`, `related` and `ngram`.
- Readers leave out rows with a negative number. An old table without the column still works.
- Merge, renewal of `cj` and of the supplied tables, the Dayi rebuild, `remove_supplied` and table removal keep marked rows.
- A merge copies the mark of the package to a target row without a mark. A mark of the target stays. It does not renumber the mark with a local counter.
- The two-key Dayi lookup also leaves out removed rows.
- Table removal copies the mark also to a row that the `_user` copy already has.
- No `basescore` value changes. Dayi keeps 0. The order of table candidates does not change.

### Version checks and scripts

- The checks of packages and backups accept 105 and 106.
- The safety backup of an older DIME 2 nightly (schema `dime`, 106 and 106) is accepted.
- `scripts/build_common_seed.py` writes 106. `scripts/build_quick_index.py` accepts 105 and 106.

## Tests and results

Features: `backup,continuous`, on Windows.

- New tests are in `src/lime_files/tests/upgrade_106.rs`. All pass.
- Existing tests changed for these reasons: the new column needs named columns in `INSERT`, `common_schema` is gone, 106 is no longer a newer number, and a converted file has 106.
- The test modules with a changed file pass.
- Tests with marked rows, including removed rows, cover the renewal of `cj` and of the supplied tables, the Dayi rebuild, `remove_supplied` with its refill, and table removal. The Dayi test uses generated rows only.
- These tests found the two faults above in the two-key Dayi lookup and in table removal. Both are fixed.
- An existing Dayi schema test still expected no `userversion` column. It is updated.
- The last run had the new marked-row tests and the `dayi` and `table_decision` test modules: 21 tests pass.
- The first CI run of the pull request failed in two old tests that assumed the former version numbers. Their setup is updated. The code did not change.
- `tests/test_build_filters.py` asked for a new reading of three changed build files. No database filter changed, so `docs/BUILD_FILTERS.md` is unchanged. `txt/build_filters.tsv` records the reading.
- `tests/test_common_seed.py`: 9 tests pass.
- `cargo check` passes with no features, with `backup`, and with `backup,continuous`. The build with only `backup` shows unused-code warnings.
- `cargo check --target aarch64-apple-darwin` passes with no features.

## Not done

- The full test suite did not run. Test modules without a changed file did not run.
- lime-core has no new functions that add, edit or remove a row with `userversion`. The apps and DIME must write the marks and the counter.
- A merge into a LIME file below 105 does not convert the file first. The app must raise the file to 105 before a merge.
- The app calls at each start, the Android, iPhone and Mac changes, the table files and the DIME repository are not part of this change.
- The Linux and Android builds were not checked.
- The upgrade time on a phone was not measured.
