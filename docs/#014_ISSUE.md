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
- A phrase that the user removed (`customorder` -2) is not in the list. As in the other lists, a single character stays.
- With `near_codes`, 注音 has the rows of longer codes after the rows of the typed code. LIME 6 has the same rule.
- In 注音, a tone in the middle of the keys adds the rows of the keys without tones after all other rows, as LIME 6 does. In `56j4`, these are the rows of `5j` and of longer codes such as 住.
- With a last tone and at most 4 keys, 注音 also has the rows of the keys before the tone, for example of `5j` in `5j4`.
- With `near_codes`, 注音 phrases that have every typed tone are near the top, and the characters of the first syllable stay near the top.
- With `near_codes` and `sort` 1, the characters that start the first phrases go first, as in LIME 6. With `sort` 0, they stay in table order.
- `src/reader.rs` has a new search for the start of `code3r`. It is not a part of the C interface.
- `cuts` is empty for a phrase.
- `src/codes.rs` has a new method `written`. The search does not use it.

## Tested revision

Branch `jrywu/issue-14`, commit `7cce4cc`, with the two changes of the LIME review of it not yet committed.

## Test evidence

Windows, x64.

- `cargo test --features backup,continuous rows_only`: 15 passed, 1 ignored. The ignored test is the next one.
- `cargo test --release --features backup,continuous rows_only::the_supplied -- --ignored`: passed before the two latest changes, and did not run again.
  `LIME_ROWS_ONLY_TABLES` named the tables `array`, `array10`, `cj`, `cj5`, `cjbig5`, `cjhk`, `ez`, `cj4` (hahacj), `phonetic`, `scj`, and `tricode`
  of the LIME `.limedb` files, and `cj` of `DIME/installer/lime.db`.
  Each table was in a database with older learned data. The test compared each code that a keyboard can type with the `_id` order of the table.
  For `phonetic` with `near_codes` 1, it also compared the longer codes of 1554 keys.
  It also found 諸, 珠, 朱, and 住 for `56j4` in the supplied `phonetic` table.
  It also made up to 200 picks in each table, opened a new session, compared again, and found the database file unchanged.
- `cargo test --features backup,continuous ld_ffi::tests::table`: 23 passed.
- `cargo check` with the default features: passed.
- `cargo clippy --features backup,continuous --all-targets`: one error, and no warning in the new code.
  The error is `approx_constant` in `src/ld_ffi/tests/table.rs`.

## Limits

- The supplied `phonetic` table has no phrase rows. Small test tables cover phrases in 注音. A run with the `phoneticcomplete` table of
  LIME, which has about 60,000 phrase rows, showed 植物 first for `56j4`. The repository does not keep this run as a test.
- The order of phrases needs a session of `lime_ld_open_table`.
- For `phonetic`, the check of the supplied table covers the rows that take all keys, not the rows for a start of the keys.
- For the keyboards 許氏 and 倚天26, only small test tables cover this mode. There, the characters of a code come before its phrases.
  The test of longer codes covers 許氏 with one case, and it does not cover 倚天26.
- The longer codes of 注音 with `sort` 1 have no test.
- The supplied table check used `sort` 0. It used `near_codes` 1 only for `phonetic`. Small test tables cover the other cases.
- The check did not include the file `array30-regular-2026-1.11.lime`, because it is not a database.
- The full test suite did not run. No test ran on Linux, Android, or Apple systems.

## Differences from LIME 6.1.39

The LIME app handles these:

- the setting for similar codes (0, or a number of rows),
- the fullwidth punctuation for `,` and `.`,
- the row of a key name in 行列,
- words of white space, and
- the pages of the list.

These remain:

- A session of `lime_ld_open` has no `sort` option, so it does not move the characters that start the first phrases.
- A tone that replaces an earlier tone counts alone in some steps and not in others. This is not a fault.
