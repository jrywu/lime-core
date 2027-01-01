# Issue 14: a mode that gives only the rows of the table

- Issue: https://github.com/jrywu/lime-core/issues/14
- LIME report: https://github.com/lime-ime/limeime/issues/450

## Problem

A host can switch phrase building off, but a session still runs the 連打 search.
With `build`, `quick`, `sort`, and `near_codes` at 0, the list still has known phrases, pairs, and predictions.

## Change

- New call: `LimeResult lime_ld_rows_only(LimeLd *session, int32_t only)`. The default 0 keeps the present list. No structure changes.
- With 1, the list has only rows of the table. [Design, section 10](DESIGN_LD_UNFINISHED.md) has the order.
- Rows for a start of the keys stay in the list, also with `near_codes` 0. In 倉頡, `amyoo` gives 是, and `o` stays typed.
- The marks of the user that hide a text do not apply in this mode.
- `cuts` is empty for a phrase.
- `src/codes.rs` has a new method `written`. The search does not use it.

## Tested revision

Branch `jrywu/issue-14`, base commit `e5be752`, with the changes of this issue not yet committed.

## Test evidence

Windows, x64.

- `cargo test --features backup,continuous rows_only`: 5 passed, 1 ignored. The ignored test is the next one.
- `cargo test --release --features backup,continuous rows_only::the_supplied -- --ignored`: passed.
  `LIME_ROWS_ONLY_TABLES` named the tables `array`, `array10`, `cj`, `cj5`, `cjbig5`, `cjhk`, `ez`, `cj4` (hahacj), `phonetic`, `scj`, and `tricode`
  of the LIME `.limedb` files, and `cj` of `DIME/installer/lime.db`.
  Each table was in a database with older learned data. The test compared each code that a keyboard can type with the `_id` order of the table.
  It also made up to 200 picks in each table, opened a new session, compared again, and found the database file unchanged.
- `cargo test --features backup,continuous ld_ffi::tests::table`: 23 passed.
- `cargo check` with the default features: passed.
- `cargo clippy --features backup,continuous --all-targets`: one error and 38 warnings, none in the new code.
  The error is `approx_constant` in `src/ld_ffi/tests/table.rs`.

## Limits

- The supplied `phonetic` table has no phrase rows. Only a small test table covers phrases in 注音.
- For `phonetic`, the check of the supplied table covers the rows that take all keys, not the rows for a start of the keys.
- For the keyboards 許氏 and 倚天26, only a small test table covers this mode. There, the characters of a code come before its phrases.
- The supplied table check used `sort` 0 and `near_codes` 0. Small test tables cover `sort` 1 and `near_codes` 1.
- The check did not include the file `array30-regular-2026-1.11.lime`, because it is not a database.
- The full test suite did not run. No test ran on Linux, Android, or Apple systems.
