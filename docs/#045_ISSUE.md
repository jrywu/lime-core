# Issue 45: rows-only mode orders 注音 unlike LIME 6.1.39 with `sort` 0 and with 許氏 and 倚天26

## Cause

- `sort` 0, standard keys: issue 43 ordered the shorter codes only with `sort` 1.
- `sort` 0: LIME 6.1.39 moves the characters that start the first phrases to the front. lime-core did this only with `sort` 1.
- 許氏 and 倚天26: LIME 6.1.39 reads all codes of the keys in one query. lime-core listed fixed groups.
  Some rows were not there at all, for example 你好 for `nefhwf` and `nejhzj`.

## Fix

The change applies only to `lime_ld_rows_only`, on a session of `lime_ld_open_table`, for `phonetic`.

- `sort` 0 with `near_codes`: the shorter codes are one list, the longest code first.
- Both `sort` values: the characters that start the first phrases go first.
- 許氏 and 倚天26 with `near_codes`: `Tables::dual_rows` makes the query of LIME 6.1.39, with its key maps.
  The list has this order. A row that only lime-core has stays after it. No row of the old list is lost.

Full 智慧組詞, tables without tones, callback hosts and desktop DIME do not change.
Standard keys with `sort` 1 give the same lists. No word is screened.

## Checks

A Python model of the 6.1.39 query gave the expected lists. The LIME app did not run.
The issue does not list the inputs of its counts, so these inputs are new. The numbers show equal top 10 lists.

| Case | Before | After |
| --- | --- | --- |
| Standard keys, `sort` 0 | 63/69 | 69/69 |
| Standard keys, `sort` 1 | 69/69 | 69/69 |
| 許氏, `sort` 1 / 0 | 12/25 / 12/25 | 25/25 / 25/25 |
| 倚天26, `sort` 1 / 0 | 9/25 / 11/25 | 25/25 / 25/25 |

- 319 standard inputs and 200 random inputs for each of 許氏 and 倚天26 were also compared.
- In the first 210 rows, the rows that both lists have are in the same order.
- `cargo test --features backup,continuous --lib ld`: 183 passed, 9 ignored.
- `cargo clippy --all-targets` stops at an old error in `src/ld_ffi/tests/table.rs`.

## What still differs

- lime-core can have more rows than 6.1.39, after the rows of 6.1.39.
  If 6.1.39 has fewer than 10 rows, the top 10 is longer, for example for `bl3`, `bl4` and 倚天26 `jzj`.
- lime-core does not apply the limit of similar rows or the limit of 210 rows. LIME does this.
- A Space that is no tone is the job of LIME, as in issue 43.

## What LIME must do

- Build with this lime-core. The C interface does not change.
- Count again with the inputs of the issue, in the app.
