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
- In 注音, except with 許氏 and 倚天26, a tone in the middle of the keys adds the rows of the keys without tones after all other rows, as LIME 6 does. In `56j4`, these are the rows of `5j` and of longer codes such as 住.
- `src/reader.rs` has a new search for the start of `code3r`. It is not a part of the C interface.
- `cuts` is empty for a phrase.
- `src/codes.rs` has a new method `written`. The search does not use it.

## Tested revision

Branch `jrywu/issue-14`, commit `e74d03b`, with the change for a tone in the middle not yet committed.

## Test evidence

Windows, x64.

- `cargo test --features backup,continuous rows_only`: 8 passed, 1 ignored. The ignored test is the next one.
- `cargo test --release --features backup,continuous rows_only::the_supplied -- --ignored`: passed.
  `LIME_ROWS_ONLY_TABLES` named the tables `array`, `array10`, `cj`, `cj5`, `cjbig5`, `cjhk`, `ez`, `cj4` (hahacj), `phonetic`, `scj`, and `tricode`
  of the LIME `.limedb` files, and `cj` of `DIME/installer/lime.db`.
  Each table was in a database with older learned data. The test compared each code that a keyboard can type with the `_id` order of the table.
  For `phonetic` with `near_codes` 1, it also compared the longer codes of 1554 keys.
  It also found 諸, 珠, 朱, and 住 for `56j4` in the supplied `phonetic` table.
  It also made up to 200 picks in each table, opened a new session, compared again, and found the database file unchanged.
- `cargo test --features backup,continuous ld_ffi::tests::table`: 23 passed.
- `cargo test --features backup,continuous reader::`: 11 passed.
- `cargo check` with the default features: passed.
- `cargo clippy --features backup,continuous --all-targets`: one error, and no warning in the new code.
  The error is `approx_constant` in `src/ld_ffi/tests/table.rs`.

## Limits

- The supplied `phonetic` table has no phrase rows. Only a small test table covers phrases in 注音.
- For `phonetic`, the check of the supplied table covers the rows that take all keys, not the rows for a start of the keys.
- For the keyboards 許氏 and 倚天26, only a small test table covers this mode. There, the characters of a code come before its phrases.
  The test of longer codes covers 許氏 with one case, and it does not cover 倚天26.
- The longer codes of 注音 with `sort` 1 have no test.
- The supplied table check used `sort` 0. It used `near_codes` 1 only for `phonetic`. Small test tables cover the other cases.
- The check did not include the file `array30-regular-2026-1.11.lime`, because it is not a database.
- The full test suite did not run. No test ran on Linux, Android, or Apple systems.

## Other differences from the table lookup of LIME 6

These come from a reading of `getMappingByCode` in `LimeDB.java`, tag `v6.1.38`, and of the functions that it calls.
No test compared the two programs. `SearchServer.java`, which calls this lookup, was not compared.

All tables:

- With the setting for similar codes at 0, LIME 6 shows only the rows of the typed code. This mode also shows the rows of the starts, and with `near_codes` the other codes.
- With another value, LIME 6 shows at most this number of rows that are not of the typed code. This mode has no such limit.
- LIME 6 takes a start of at most 5 keys. Step 3 of this mode takes each start.
- LIME 6 shows 15 rows and a mark for more, and at most 210 rows. This mode gives all rows unless the host calls `lime_ld_limit`.
- With sorting on, LIME 6 orders the rows of shorter codes by the number of uses and then the base score. Step 3 of this mode orders them by the length of the start.
- For the single key `,` or `<`, LIME 6 adds `，` at the fourth place. For `.` or `>`, it adds `。`. This mode adds neither.
- LIME 6 leaves out a word of only white space. This mode leaves out a word of only spaces.

行列:

- LIME 6 leaves out the row of a single key whose word is the name of that key. This mode shows it.

Keyboards:

- LIME 6 has key maps for the built-in keyboards of some phones (`desireZ`, `chacha`, `xperiapro`, and the Milestone models), and it maps `\` to a backquote for `ez` on the screen keyboard. This mode has none of these.
- For 許氏 and 倚天26, LIME 6 maps a key by its place, searches each other meaning as a second code, and removes a tone in the middle of each code. This mode reads each meaning of each key and does not remove tones.

注音:

- With a tone in the keys, LIME 6 compares a start with the whole `code`, so a start without a tone gives only rows without a tone. Step 3 of this mode reads a start as a syllable and shows each tone.
- With a tone in the middle, LIME 6 shows only the rows of the keys without tones. This mode shows them after the rows of steps 1 to 3.
- If a tone replaces an earlier tone, this mode reads only the later one in steps 1 to 3. LIME 6 compares the typed keys.
