# 聯想字 for each text: a design

**State: a proposal. No code exists. LIME must agree before a program writes the new rows.**

## 1. The gap

聯想字 does not learn or list some texts:

| Text | Example | Where the code refuses it |
|---|---|---|
| It starts with `@`, `~`, `*`, `+`, `-`, or `!#e/` | @home, +1, -OK | `reserved` in [ngram.rs](../src/ngram.rs), used by `next::is_text`, `next::other`, `uses::picked`, and `pairs::valid` |
| It is the text before the next word, and it is `^^`, `$$`, or starts with `^#` | 😀 after `^^` | `boundary` in [ngram.rs](../src/ngram.rs), used by `next::other` |
| It has more than 64 characters | An address from 自建詞庫 | `LONGEST` in [next.rs](../src/next.rs) and [pairs.rs](../src/pairs.rs) |

The user did not ask for these limits. The first two exist because `ngram` keeps internal rows and texts in the same columns. The third one is only a number in the code.

## 2. The proposal

**An escape in the column `word`.** A text that starts with a reserved sign is stored as `@>` and the text:

| The user picks | `context` | `word` |
|---|---|---|
| 晴 after 今天 (as today) | `@>今天` | `晴` |
| @home after 今天 | `@>今天` | `@>@home` |
| 晴 after @home | `@>@home` | `晴` |
| 😀 after `^^` | `@>^^` | `😀` |

- `@>` is already the start of the context of a typed pair. So the context needs no new form: after `@>`, each text is only a text.
- A reader removes `@>` from the word. A text that starts with `@>` gets the escape too, so each text comes back as it was.
- Only a text with a reserved start gets the escape. So each text has one form, and no present row changes.
- The rows of the phones have the context without `@>`. For a first text with a reserved start, a phone writes and reads the form with `@>`.

**No escape is necessary for a completion.** For -OK after 卡拉, only the complete phrase 卡拉-OK goes into the file. Remove the refusal in `uses::picked` for this kind.

**`pair_decision` keeps the plain text.** It has no internal rows. A search compares its texts with the text after the removal of `@>`.

**No limit of 64 characters.** The columns have no limit. Remove the limit for the learning and for the list. The search needs the complete last commit, so the host gives at least this text. `lime_next_words` must also accept a longer own pair, because it now returns an error.

## 3. The other way: a column for the kind

A new column `kind` tells if a row is internal. It must be a part of the primary key, because one text can be both.

| | Escape | Column |
|---|---|---|
| Change of the file | None. Only new rows have the new form. | SQLite must build the table with its 604,000 rows again. |
| Present statements with `ON CONFLICT(context,word)` | Work | Fail in each older program |
| Number of the format | Stays | A higher `ngram_schema`, so each older program refuses the backup |
| Merge in an older program | Keeps the row | Loses the kind |

**Recommendation: the escape.**

## 4. The effect on files and programs

| Part | Effect |
|---|---|
| A released model | None. The model of the release has no context and no word with `@>`. |
| Backup, restore | None. The rows are normal rows of `ngram`. |
| Merge, sync of the learned data | None. The larger count of the same `context` and `word` counts. A program that does not know the escape gives the rows to the next one. |
| An older `lime_next_words` (phones) | It keeps the row and does not list the text, because it starts with `@`. |
| An older `lime_model_next` (DIME) | **It lists the text with `@>`, for example `@>@home`.** Its search takes each word after a typed context without a test for an internal row. |
| LIME 6 | None. It does not read `ngram`. |
| 智慧選字, 連打 | They look for `@`, the keys, and `:` in the column `word`. An escaped text fits only if the keys start with `>`. DIME has `>` as a key of 注音標點. A test must show that no search with this key takes an escaped text. |
| A long text | An older program lists it as a next word. It finds no pair after a long first text. |

So the reader must come first. DIME 2.0 is not released. If the common version has the reader and the writer before this release, no released DIME shows a wrong text.

## 5. The steps

1. LIME agrees to the form `@>`.
2. One function in `ngram.rs` writes the form, and one reads it. All callers use them.
3. `next::find` and `next::weighed::find` read the form. `uses` and `pairs` write it. The limit of 64 goes away.
4. DIME and LIME take this version. No number of the format changes.

**Tests:** each reserved start as the first and as the second text, typed and picked, a deletion and its return, a text that starts with `@>`, a text of 65 and of 5,000 characters, a merge and a sync through an older program, and an equal result of 智慧選字 with and without the new rows.

## 6. Questions for LIME

1. Is the form `@>` right for the rows of the phones too?
2. Must the exchange on the iPhone between the keyboard and the app accept a text of more than 64 characters?
3. A text with a line break is not listed today, because `next::is_text` refuses each control character. Must 聯想字 show such a text of 自建詞庫?
