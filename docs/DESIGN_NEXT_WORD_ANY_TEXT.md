# 聯想字 for each text: the design

**State: built, for DIME and for the phones. LIME agreed to the form `@>`. No table and no format number changed.**

## 1. The gap that this design closed

聯想字 did not learn or list some texts:

| Text | Example | The reason |
|---|---|---|
| It starts with `@`, `~`, `*`, `+`, `-`, or `!#e/` | @home, +1, -OK | `ngram` keeps internal rows and texts in the same columns. |
| It is the text before the next word, and it is `^^`, `$$`, or starts with `^#` | 😀 after `^^` | The model has rows with these contexts for the start and the end of a sentence. |
| It has more than 64 characters | An address from 自建詞庫 | Only a number in the code |
| It has a line break or another control character | An address with two lines | Only a rule in the code |

The user did not ask for these limits.

## 2. The form in the file

**An escape in the column `word`.** A text that starts with a reserved sign is stored as `@>` and the text:

| The user picks | `context` | `word` |
|---|---|---|
| 晴 after 今天 (as before) | `@>今天` | `晴` |
| @home after 今天 | `@>今天` | `@>@home` |
| 晴 after @home | `@>@home` | `晴` |
| 😀 after `^^` | `@>^^` | `😀` |

- `@>` was already the start of the context of a typed pair. So the context needs no new form: after `@>`, each text is only a text.
- A reader removes `@>` from the word. A text that starts with `@>` gets the escape too, so each text comes back as it was.
- Only a text with a reserved start gets the escape. So each text has one form, and no present row changes.
- A picked pair and each pair of the phones have the context without `@>`. Only a first text with a reserved start, or with the form of a mark for a sentence, has `@>` in its context. For such a first text, the typed uses and the picked uses are in one row.
- A reader takes `@>` away only if the rest has a reserved start. So a row of 智慧選字 for the key `>`, for example `@>:乎`, is no text.

Four functions in [ngram.rs](../src/ngram.rs) are the only place that writes or reads the form: `word_of`, `text_of`, `context_of`, and `first_of`.

**No escape is necessary for a completion.** For -OK after 卡拉, only the complete phrase 卡拉-OK goes into the file. This pick counts now.

**`pair_decision` keeps the plain text.** It has no internal rows. A search compares its texts with the text after the removal of `@>`.

**No limit of 64 characters.** The learning, the list, the deletion, and the own pairs of the host take each length. The search needs the complete last commit, so the host gives at least this text.

**Control characters.** The learning and the list take each one as it is: the tab, the line breaks, and the characters U+0001 to U+001F and U+007F to U+009F. **The apps show a line break as a visible sign in the list, for example ⏎.** They commit the text as it is. A text that has only punctuation, spaces, and control characters is no word, so its use starts no new pair. The user can still add such a pair.

### What the library refuses

`storable` in [ngram.rs](../src/ngram.rs) has these cases. The file cannot keep these texts as they are:

| Text | The reason |
|---|---|
| It is empty. | The rows of the phrases have the empty context. |
| It has a NUL. | The functions of SQLite end the text there. |
| It has half of a surrogate pair. | UTF-8, the form of the text in the file, has no form for it. |
| It has U+FFFE or U+FFFF. Unicode has no character with these numbers. | SQLite gives U+FFFD back. |
| It starts with U+FEFF, the mark for the order of the bytes. | SQLite removes the character. |

The host always gets a report: the functions for the phones return `LIME_ARGUMENT`, and the functions for DIME return 0. Nothing is cut.

`pairs::valid` has one more rule: the first text must be in the form that `pairs::first` gives. The functions make this form themselves, so the host never gets an error for it.

### Why the first text has at most 8 Chinese characters

A text with a Chinese character at its end gives only the Chinese characters there, at most 8 (`next::CONTEXT`). No pair is lost:

- The search looks only for the ends of the text with 1 to 8 Chinese characters. It finds the pair with the last 8 characters after each text that ends with them.
- A pair with a longer first text would be a row that no search reads.
- The learning, the deletion, the conversion of `related`, and the correction of a pair all use the same function. So a pair has one row.
- Two long texts with the same last 8 characters share this row, and both have the next word.

Each other first text stays complete, for example 3C or an address with 5,000 characters. The second text always stays complete.

### The exchange on the iPhone

The keyboard and the app give each text whole in both directions. One call takes at most 500 rows, as before. It now also ends after 524,288 UTF-16 units (1 MB), because the keyboard has little memory. The next call continues there. A longer text is a part of its own. So a part is never empty, and no text is cut. The host already repeats the call while `more` is not 0, so it does not change.

## 3. The other way: a column for the kind

This way was not taken. A new column `kind` tells if a row is internal. It must be a part of the primary key, because one text can be both.

| | Escape | Column |
|---|---|---|
| Change of the file | None. Only new rows have the new form. | SQLite must build the table with its 604,000 rows again. |
| Present statements with `ON CONFLICT(context,word)` | Work | Fail in each older program |
| Number of the format | Stays | A higher `ngram_schema`, so each older program refuses the backup |
| Merge in an older program | Keeps the row | Loses the kind |

## 4. The effect on files and programs

| Part | Effect |
|---|---|
| A released model | None. The model of the release has no context and no word with `@>`. |
| Backup, restore | None. The rows are normal rows of `ngram`. |
| Merge, sync of the learned data | None. The larger count of the same `context` and `word` counts. A program that does not know the escape gives the rows to the next one. |
| An older `lime_next_words` (phones) | It keeps the row and does not list the text, because it starts with `@`. It also does not list a text with a control character. |
| An older `lime_model_next` (DIME) | **It lists the text with `@>`, for example `@>@home`.** Its search takes each word after a typed context without a test for an internal row. |
| LIME 6 | None. It does not read `ngram`. |
| 智慧選字, 連打 | None. They look for `@`, the keys, and `:` in the column `word`. An escaped text fits only if the keys start with `>`, and then a second reserved sign must follow. The only code of 注音 with `>` is `>` alone, and each other table has its name after `@`. Tests compare the results with this key, with and without such rows. |
| Marks of phrases | None. A mark has a `customorder`, and a pair has none. |
| Clearing one table | None. The statements take the contexts from `@#table/` to `@#table0`. A pair after the text @#cj/ab has the context `@>@#cj/ab`. |
| Emptying the list of the pairs | It also removes the rows with `@>`. It keeps the context `@>` alone, because this is a correction of 智慧選字 for the key `>`. Before, this row went away. |
| A long text | An older program lists it as a next word. It finds no pair after a long first text. |

The reader must come first. DIME 2.0 is not released, and the common version has the reader and the writer together. So no released DIME shows a wrong text.

**One case stays open.** A first text that starts with a normal space gives the context `@> `, and 智慧選字 has this context for a phrase of 注音 whose first key is `>`. 智慧選字 takes such a row only if its word has one character of the table for each key. No supplied table has a Chinese character with the key `>`.

## 5. The tests

| What | Where |
|---|---|
| Each reserved start, each mark of a sentence, control characters, and texts of 65 and 5,000 characters, as the first and as the second text: typed, picked, deleted, allowed again | `src/uses/any_text.rs` for DIME, `src/pairs_ffi/tests/any_text.rs` for the phones |
| Each storable character comes back from SQLite, and each refused text does not | `uses::any_text::the_file_keeps_each_text_that_is_storable` |
| The exchange on the iPhone in several parts, with 130 texts of 5,000 characters and with one text that is longer than a part | `pairs_ffi::tests::any_text::the_exchange_takes_long_texts_in_parts` |
| The sync between three devices. The code before this design (`48a938f`) also passed this test, so an older program keeps the rows. | `bridge::tests::each_text_of_a_pair_goes_through` |
| 智慧選字 and 連打 with the key `>`, with and without the rows | `a_pair_with_a_reserved_sign_changes_no_result` in `selection::tests` and in `ld_ffi::tests::table` |
| The marks of phrases, and a cleared table | `a_mark_of_a_phrase_is_never_a_pair`, `a_pair_is_no_phrase_of_the_user`, `a_cleared_table_keeps_each_pair` |

## 6. The cost

One PC, x64, a release build, and the model of DIME. The values are medians.

| | Before (`48a938f`) | Now |
|---|---:|---:|
| The complete list after 的, 5,023 texts | 3.1 ms | 3.1 ms |
| The complete list after 今天天氣很好的, 5,023 texts | 3.6 ms | 3.5 ms |
| One learned pick | 3.1 ms | 3.1 ms |

The lists are identical.

## 7. The answers of LIME

1. The form `@>` is right for the rows of the phones too.
2. The exchange on the iPhone carries each text whole, in parts if it is long.
3. A text with a line break is learned and listed as it is. The apps show the break as a visible sign.
