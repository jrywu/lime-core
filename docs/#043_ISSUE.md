# Issue 43: rows-only mode orders 注音 unlike LIME 6.1.39

## Cause

LIME 6.1.39 reads the rows of all shorter codes in one query.
With 選字排序 on, it orders them by `score`, `basescore`, code length and `_id`.
Rows-only mode listed them in fixed groups: the starts of the keys, longest first, and then the rows without tones.
Issue 38 changed only tables without tones.

## Fix

The change applies only to `lime_ld_rows_only`, on a session of `lime_ld_open_table`, for `phonetic` with `sort` 1, not 許氏 or 倚天26.

- The rows of all typed keys and of longer codes keep their places at the top.
- With a tone in the keys, the rows without tones and of longer codes come before all shorter codes.
- The rows of all shorter codes are one list in the order of LIME 6.1.39.
- The list has the same rows as before. Rows keep their number of keys. A word that also has the typed or a longer code takes all keys.
- A row that LIME 6.1.39 does not have (another tone) stays after the rows that it has.

Full 智慧組詞, tables without tones, callback hosts, desktop DIME and `sort` 0 do not change. No word is screened.

## Before and after

Standard keys, `sort` 1, the `phoneticcomplete` table of LIME.

| Keys | Before | After, as 6.1.39 |
| --- | --- | --- |
| `suclw` | 你好, 妳好, 你, 妳 | 你, 呢, 妳, 兒 (你好 is at place 25) |
| `sm3c96` | ㄋ at place 7 | ㄋ is last |
| `5j4` | 列, 諸 before 之 | 之, 只, 知, 支 before 列 |

## Checks

- A Python model of the 6.1.39 query and of `withFrontCharacters` gave the expected lists. The LIME app did not run.
- The model has no limit of similar rows. The comparison used the common rows of its first 210.
- With `sort` 1, 31 inputs with standard keys have no difference. Before the change, 15 of them had one.
- `cargo test --features backup,continuous --lib ld`: 181 passed, 9 ignored.
- New test: `the_shorter_codes_of_a_sorted_phonetic_list_are_one_list`.
- `cargo clippy --all-targets` stops at an old error in `src/ld_ffi/tests/table.rs`.

## Not changed, but different from 6.1.39

`sort` 0:

- `sm3c96` and `su3cl3` list ㄋ too early.
- `1u0 2u4` lists phrases of longer codes after the shorter codes.
- `56j4` and `hk4g4`: 6.1.39 puts the characters that start the first phrases first, also with `sort` 0.
  lime-core does this only with `sort` 1.

許氏 and 倚天26:

- No complete list of 6.1.39 was made, because the model has only standard keys.
- Some lists put a row with `basescore` 0 before a common character, for example ㄋ before 嗯 for `ne`.
  The order of 6.1.39 does not allow this. These keyboards probably have the same fault.

## What LIME must do

- Build with this lime-core. The C interface does not change.
- Remove a Space that is no tone before the search, as `withoutPickingSpace` of 6.1.39 does.
  lime-core reads the Space in `sucl w` as the first tone. The list then differs from 6.1.39 from place 25.
- Keep the limit of similar rows in LIME. lime-core does not apply it.
