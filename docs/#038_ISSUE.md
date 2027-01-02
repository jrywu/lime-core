# Issue 38: rows-only mode orders 行列10 unlike LIME 6.1.39

## Cause

Rows-only mode listed the longest start of the keys first.
LIME 6.1.39 with 選字排序 on orders the shorter codes by `score`, then `basescore`, then length.

The LIME app writes the typed keys if the keys after the first row begin no code.
Thus the order of the starts decides what the app writes:

| Keys | First row before | First row after |
| --- | --- | --- |
| `12345` | 㔿, keeps `45` (a code) | 一, keeps `2345` (no code), so the app writes `12345` |
| `2026` | 㕣, keeps `26` | 乙, keeps `026` |

With `near_codes`, the shorter codes also came in through the rows of longer and shorter codes, longest first.

## Fix

The change applies only to `lime_ld_rows_only`, on a session of `lime_ld_open_table`, for a table without tones.

- The start with the highest `basescore` comes first. With `sort` 1, `score` counts before `basescore`.
- Between equal starts, the longest one comes first, up to 5 keys, as in LIME 6.
- The rows of all typed keys stay first. The rows of longer codes keep their place.
- The rows of one code keep their order.

With `sort` 0, the user's picks move no row.
A table without `basescore` values keeps its order, for starts of up to 5 keys.
Full 智慧組詞 results, 注音, sessions of `lime_ld_open`, and desktop DIME do not change. No word is screened.

## Other tables

大易 `hello` and 倉頡 `iphone` had the same fault: the first row left keys that begin a code.
Now both leave keys that begin no code.
大易, 倉頡, 速成, 行列 and 輕鬆 can also get another first row for other keys, because the rule is the same.

## Tests

- New: `the_shorter_codes_of_a_table_without_tones_come_as_in_lime_6`.
- `cargo test --features backup,continuous --lib ld`: 179 passed, 9 ignored.
- `the_supplied_tables_give_their_rows_in_their_order`, with the new order, passed on the 行列10 table of LIME (32120 rows).
- A script compared the first row before and after on the LIME tables. It did not run the LIME app.

## What LIME must do

- Build with this lime-core. The C interface does not change.
- Run `DefaultChoiceTest` on Android and the matching iOS tests with 智慧組詞 off.
