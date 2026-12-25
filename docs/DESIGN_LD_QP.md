# 連打 and 快拼

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.
>
> **Departure:** The separate model file and `learning.db` describe `v0.7.0`. This departs from the rule. It goes away in `v0.8.0`, see [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md).

This document describes the continuous input of LIME in lime-core: the search, the typing session, and the learning. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library and [one key press as a diagram](ARCHITECTURE.md#6-one-key-press).

## 1. Purpose and state

| Name | Short name in the code | The user types | Example for 你好 (注音, 標準) |
|---|---|---|---|
| 連打 | LD | The complete codes of several characters, without an end key. Tones are not necessary. | `su3cl3` or `sucl` |
| 快拼 | QP, quick | Only the first key of each character | `sc` |

| Part | State |
|---|---|
| 連打: search, typing session, learning, exchange on the iPhone | Released in `v0.4.0` |
| 快拼 | Released in `v0.5.0` |
| 連打 for 許氏 and 倚天 26 | Open decision of the owner |
| 連打 in DIME | Designed, not built. DIME has [智慧選字](DESIGN_SMART_IM.md). |

LIME 7 is written for v0.4.0. Its switches for this search are off, and nothing with v0.4.0 has been built there yet. It will use the search for the table `phonetic` with 標準 or 倚天 41 first. All other tables and keyboards keep the search of LIME. LIME keeps 快拼 off (`quick` 0, section 6.2) until there are measurements on a phone.

**Terms**

| Term | Meaning |
|---|---|
| Input | All keys from the first key until the text is complete or canceled |
| Piece | Some keys that are one code of one character |
| Result | One entry of the list: a text, and the number of typed keys that it takes from the front |
| Cuts | The number of keys of each character of a result |
| Rest | The keys that stay after a pick |
| Open phrase | The picks of the present input |
| Idle key | A key without an effect, for example a Space between two syllables |
| Revision | The number of the present state of the keys and the picks |

## 2. Three sources

| Source | Who opens it | What lime-core takes |
|---|---|---|
| The language model | lime-core, read-only | Words, pairs, scores |
| The learning file `learning.db` | Only lime-core | Uses and marks of the user |
| The table in `lime.db` | Only LIME | Characters and rows for the codes, by the callback `LimeLdRead` |

- lime-core asks for all new codes of a search in one call. It keeps the rows until `lime_ld_table_changed`. So most keys need one call or none.
- The callback must not wait. If the database is busy, it returns `LIME_LD_READ_BUSY`, and the next search asks again.
- The order of the rows with the same code is the order of LIME. So a choice of the user in LIME stays visible.

[ARCHITECTURE.md](ARCHITECTURE.md#51-files) explains why lime-core never opens `lime.db`.

## 3. The search

### 3.1 From keys to results

```mermaid
flowchart LR
    typed["typed keys"] --> map["key map<br/>(keys.rs)"]
    map --> idle["tones and idle keys<br/>(codes.rs)"]
    idle --> pieces["pieces: each way<br/>to divide the keys"]
    pieces --> paths["paths: words of the model<br/>and joined words"]
    rows["rows of the table"] --> pieces
    model["model and learning"] --> paths
    paths --> list["list in a fixed order<br/>(continuous.rs)"]
    rows --> list
```

The search keeps the results for each position of the keys. A new key adds only one position, and Backspace removes one. Another beginning, another table state, or another state of the learning starts the search again.

The scores are the ones of [智慧選字](DESIGN_SMART_IM.md#42-score). For `phonetic`, a known phrase gets + 0.75. The text before the input has no effect.

### 3.2 Tones (table `phonetic`)

| The user types | Effect |
|---|---|
| No tone | All tones match |
| The correct tone | Only characters with this tone match |
| A wrong tone | The characters of the syllable are at the end of the list, with the flag `LIME_LD_OTHER_TONE` |
| Several tones after a syllable | The last one counts, if a character has it. `cl63` is `cl3`. |
| Space after the first syllable, or after a syllable whose earlier syllables all have a typed tone | The first tone |
| Space if an earlier syllable has no typed tone, or if no character has the first tone | An idle key. The list stays the same. It only divides two syllables that would otherwise join. |
| The neutral tone inside a phrase | It also matches a character that has it only in this phrase |

Mixed input is permitted: `su3cl` and `sucl3` both find 你好. [Section 13.10 of the old plan](LIME_CORE_LD_QP.md#1310-space-and-known-phrases-first) has examples for Space.

### 3.3 The order of the list

If all keys are **one code**, for example `su3`: the first character of the table comes first, then its other characters, then the phrases.

Otherwise:

1. At most three phrases
2. Five characters of the first syllable. The first character of the table is first. After a typed tone, the characters that start the first phrases follow it.
3. At most five characters for each other complete front syllable with a typed tone
4. The other phrases
5. All other characters
6. The results with another tone

**Decided by the owner (2026-12-24):** `56j4` gives 植物, 職務, 直, 植, 職. 直 is the first character of the table, and 植 and 職 start the first two phrases. Without a typed tone, the characters keep the order of the table. For example, `5j` gives 主, 著, 着, 竹, 住, and then phrases. The [comparison](LIME_LD_RESULTS.md#the-characters-that-start-the-first-phrases) has the reason.

Rules inside the phrases:

- A phrase that takes more keys comes first.
- With equal keys: rows of the table, then known phrases, then joined words.
- An **unfinished** phrase (`LIME_LD_UNFINISHED`) is a known phrase whose last syllable is not complete, for example 體育會 for `wu3m4cj`. The list has at most five. One of them can be the first result only if no complete phrase is there, the user typed a tone, and the user or the table has the phrase.

Each text is in the list one time. [lime_ld.h](../include/lime_ld.h) has the exact rules and all flags. [LIME_LD_RESULTS.md](LIME_LD_RESULTS.md) compares the list with the earlier search of LIME.

**Why characters come so early:** a wrong phrase costs the user more than one more pick. With the characters of the first syllable in the first places, the user can always go on from the front.

## 4. The typing session

`LimeLd` keeps the keys, the open phrase, and the present list. A host can also call only `lime_ld_search` and keep the keys itself. It must not mix the two ways in one input.

```mermaid
stateDiagram-v2
    [*] --> Empty
    Empty --> Typing: lime_ld_key
    Typing --> Typing: lime_ld_key, lime_ld_backspace, lime_ld_results
    Typing --> Picked: lime_ld_pick
    Picked --> Typing: lime_ld_confirm (1), a rest stays
    Picked --> Typing: lime_ld_confirm (0), nothing changed
    Picked --> Empty: lime_ld_confirm (1), no rest
    Typing --> Empty: last Backspace or lime_ld_end_input
    Picked --> Empty: lime_ld_end_input
```

### 4.1 Revision

Each change of the keys or the picks gives a new revision. A list belongs to one revision. A pick in an old list gets `LIME_OUTDATED` and changes nothing. So a fast tap on an old candidate never takes the wrong keys.

### 4.2 Pick, commit, confirm

1. `lime_ld_pick` gives an action, the number of `keys` that will leave, and the `rest`. Nothing changes yet.
2. The host commits the text to the application.
3. `lime_ld_confirm` with `applied` 1 removes the keys. With 0, everything stays, and the user can pick again.

**Split and rest.** The result takes its keys from the front. The rest is the next input of the same phrase. For `phonetic`, a Space directly after the pick also leaves, because it was the first tone or the end key of the pick. Example: `sucl`, pick 你, then the rest is `cl`.

**Between the pick and the confirm**, `lime_ld_key` and `lime_ld_backspace` give `LIME_ARGUMENT`, and the session does not have the key. **The host must keep such a key and give it again after the confirm.** Otherwise a fast user loses keys.

### 4.3 The end of a phrase

| Event | Open phrase |
|---|---|
| A pick takes the last key | One phrase, also with one pick |
| `lime_ld_end_input`, or Backspace removes the last key | Two or more picks: one phrase. One pick: dropped, because the user did not finish. |

The session keeps the last 64 ended phrases until `lime_ld_finish` takes them.

### 4.4 Example

```c
#include "lime_ld.h"
#include "lime_learn.h"

/* The host has these functions. */
int commit_text(LimeUtf8 text);        /* 1: the application has the text */
void write_later(LimeLearnBatch *batch); /* a worker: lime_learn_apply, then lime_learn_free */

/* One key, in the thread of the keyboard. It never waits for a search. */
LimeResult type_key(LimeLd *session, char key)
{
    LimeUtf8 keys = {&key, 1};
    return lime_ld_key(session, keys, NULL);
}

/* The user picked the entry `index` of the list of `revision`. `text` is the copy of the host. */
LimeResult pick(LimeLd *session, uint64_t revision, size_t index, LimeUtf8 text)
{
    LimeLdEdit edit;
    LimeResult result = lime_ld_pick(session, revision, index, &edit);
    if (result.code != LIME_OK) return result; /* LIME_OUTDATED: show the new list */

    int applied = commit_text(text);           /* the 繁簡 conversion happens in there */
    result = lime_ld_confirm(session, edit.action, applied, NULL);
    /* Now give the keys again that came between the pick and the confirm. */

    if (result.code == LIME_OK && applied && edit.rest == 0) {
        LimeLearnBatch *batch;
        if (lime_ld_finish(session, 0, &batch, NULL).code == LIME_OK) write_later(batch);
        result = lime_ld_end_input(session);   /* frees the memory of the search */
    }
    return result;
}
```

The list comes from `lime_ld_results` in the search thread. Its callback copies the texts and stores the revision only after the function returned `LIME_OK`.

## 5. Learning

### 5.1 What counts

| Event | Effect in `learning.db` |
|---|---|
| Two or more picks in one input, together two to four Chinese characters | The joined text: one use |
| One pick of a phrase for all keys | The phrase: one use |
| Two separate inputs that follow each other often | LIME decides with its related pairs and calls `lime_learn_phrase` |
| A single character | Nothing. LIME writes its score in `lime.db`. |

- With `known_only` 1 (自動學習新詞 is off), a text from several picks and a built result count only if the table, the model, or the learning has it. Each other picked result counts.
- A blocked phrase never counts. [Forced learning and blocking](DESIGN_SMART_IM.md#6-forced-learning-and-blocked-phrases) are the functions of `lime_phrases.h`.
- A learned phrase has no code. The search finds it by its characters. So it works with and without tones, on each keyboard, and in 快拼.

### 5.2 Batches

`lime_ld_finish` takes the ended phrases without waiting. `lime_learn_apply` writes the batch in one transaction, in a worker.

| Result | What the host does |
|---|---|
| `LIME_OK` | Free the batch. A second call has no effect. |
| `LIME_DATABASE_BUSY` | Try again with the same batch. Nothing was written. |
| `LIME_OUTDATED` | Free the batch. A restore or a reset came after the input. |

許氏, 倚天 26, and the tables without 連打 have no session. They use `lime_learn_batch` and `lime_learn_phrase`.

### 5.3 The two files on the iPhone

The keyboard and the app are two programs with one learning file each. The keyboard writes only its own file.

```mermaid
sequenceDiagram
    participant K as learning.db (keyboard)
    participant C as lime-core
    participant A as learning.db (app)

    Note over K: each use is saved two times in one transaction:<br/>in the table ngram, and as a waiting change
    C->>K: lime_learn_transfer: mark up to 500 changes
    C->>A: add the changes that the app does not have
    C->>K: remove the changes
    Note over A: the app changes phrases in its settings
    A->>A: lime_learning_settle, then a copy with a new name
    C->>K: lime_learn_take: merge up to 500 rows of the copy
```

- **Each use counts one time**, also if a process stops between two steps. The changes have numbers, and the app remembers the last number of each run of the keyboard.
- LIME holds its lock for the two files during `lime_learn_transfer`.
- **A phrase that is only missing never disappears.** Only a removal by the user removes it. So on the iPhone, a removal must use `lime_phrase_block` with `LIME_PHRASE_KEYBOARD` or `LIME_PHRASE_APP`.
- After a restore or a reset of the app, the keyboard takes exactly the phrases of the app and its own new changes.

[lime_learn.h](../include/lime_learn.h) has the rules for lost and older files. [Section 15.3 of the old plan](LIME_CORE_LD_QP.md#153-ios-two-learning-files) has the tables.

**Rejected:** replace the file of the keyboard with the file of the app. The keyboard would lose what it learned since the last exchange.

## 6. 快拼

快拼 is in `v0.5.0` and later. Nothing of it is in `v0.4.0`. The header [lime_ld.h](../include/lime_ld.h) has the exact rules, and [src/quick.rs](../src/quick.rs) has the code.

### 6.1 Input and data

- Each key is the first key of one character. The input has two to eight keys. A tone that a character has ends 快拼.
- It works only for the table `phonetic`.
- The phrases come from three places: an index in the model file, the learning file, and rows of the table with exactly these keys.
- **The index is a part of the model file.** A script on a developer's computer makes it, so the phone calculates nothing, and LIME cannot install a wrong pair of model and index. `lime_model_renew` changes the scores but not the index, so do not use it for a model with an index. DIME does not get the index.

### 6.2 C interface (new in v0.5.0)

| Name | Meaning |
|---|---|
| `LimeLdOptions.quick` | The new last field. 1: the list also has 快拼. |
| `lime_ld_quick` | The state of the session |
| `LIME_LD_QUICK_OFF`, `LIME_LD_QUICK_READY`, `LIME_LD_QUICK_NO_INDEX` | Off, in use, no usable index in the model |
| `LIME_LD_SHORT_CODE` | The flag of a result of 快拼. `cuts` has one key for each character. |

`LimeLdOptions` is larger than in `v0.4.0`. This is the case of [the rule about equal headers](ARCHITECTURE.md#41-the-header-and-the-library-must-be-equal).

```c
#include "lime_ld.h" /* v0.5.0 or later */

/* 0: use the search of LIME for the short codes. 連打 works in both cases. */
int has_quick(LimeLd *session)
{
    int32_t state = LIME_LD_QUICK_OFF;
    return lime_ld_quick(session, &state).code == LIME_OK && state == LIME_LD_QUICK_READY;
}
```

### 6.3 Order

The same keys can be 快拼 or the start of 連打. The list has both.

1. The first result of 連打 for all keys, usually a character
2. At most three learned phrases
3. The other results of 連打 for all keys
4. The other learned phrases
5. All phrases of the model with these keys, with the rows of the table between them
6. Rows of the table that the model does not have
7. Results that take fewer keys, and the unfinished phrases

**Exception.** If the user is probably in the middle of 連打, the first ten results stay in their places. This is so if 連打 has a result for fewer keys, and the first syllable has two or more keys (`suc`) or all keys are complete codes (`5u`). The learned phrases of number 2 still come before them. In all other cases, the best character of the first key follows the first three phrases.

**Why the exception:** with the strict order, all phrases with these initials would come before 你 for the keys `suc`. The [results](LIME_LD_RESULTS.md#快拼) have the comparison. The numbers ten and three can change after a test with a real keyboard.

### 6.4 Two corrections before the tag

| Fault | In `v0.5.0` |
|---|---|
| A longer unfinished phrase could be first, for example 時間表 for `gru01` | Unfinished phrases follow the phrases of 快拼 (group 7) |
| A damaged page in the index stopped the complete search | The errors of the index switch only 快拼 off. If only a part is damaged, only its codes have no phrases of the model. |

## 7. Rules for the host

1. Call `lime_sqlite_version` and `lime_learning_settle` at the start of the process, before `lime_ld_open`.
2. One session belongs to one table, one keyboard, and one pair of files. A change needs a new session.
3. Search in a worker. Call `lime_ld_cancel` before a new search, so that the old one ends soon.
4. Call the functions for keys and picks in the order of the user.
5. Call `lime_ld_table_changed` after each change of the table, after the commit. The learning file does not need it.
6. Call `lime_ld_end_input` after each input, also after a cancel. Otherwise the memory of the search stays.
7. Close in this order: `lime_ld_end_input`, `lime_ld_finish`, `lime_ld_close`. `dropped` tells how many phrases nobody took.
8. Close all sessions before a function of `lime_files.h` uses the learning file, and before a copy of it.
9. A new model gets a new file name. Nobody may change the model file while a session is open.
10. Commit the converted text, but keep the original text for the related words of LIME.

## 8. Damaged files

| Case | Result | What LIME does |
|---|---|---|
| A process stopped during a write of the learning | `lime_ld_open` gives `LIME_READ_ONLY` | Call `lime_learning_settle`. It finishes or takes back the write. |
| The learning file is damaged | `LIME_DAMAGED` | Put the file aside, and start with a new one. A session can also open without a learning file (size 0). |
| The model is missing, damaged, or no model | `LIME_SQLITE` with 14, `LIME_DAMAGED`, or `LIME_OTHER_SCHEMA` | Use the search of LIME |
| A row of the table has a wrong text | `LIME_HOST`, no result | Use the search of LIME for this input |
| The index of 快拼 is damaged | 連打 works, see 6.4 | Use the search of LIME for short codes |

A search writes no data. On Apple systems, a reader that can write the file can take back a write that did not end, as `lime_learning_settle` does. All complete writes stay. So an error in a search cannot make the damage worse.

## 9. Reasons

| Choice | Reason | Rejected |
|---|---|---|
| Consider each way to divide the keys, and let the model rank the results | The keys alone do not show where a character ends, and a table cannot have all phrases | One fixed way to divide the keys |
| The host gives the rows | Two copies of SQLite must not share a file | lime-core opens `lime.db` |
| Pick and confirm are two calls | The application can refuse a text | Remove the keys at the pick |
| The complete list in one callback | A list never changes while the user looks at it | Pages, with a new search for each page |
| An index for 快拼 with one row for each code | One search reads only a few pages | One row for each pair (larger), an index in memory (slow start) |
| Learned text without its code | One row works for each keyboard and tone | One row for each code |

## 10. Limits

- The first 200 keys of an input count.
- A code of one character has 1 to 64 keys.
- A phrase has at most eight characters. A phrase from several picks has two to four.
- 快拼 does not learn from a pick with five to eight characters.
- 許氏 and 倚天 26 have neither 連打 nor 快拼 in lime-core, because one key has several meanings there. [The key filter](DESIGN_FILTERS.md#4-the-key-filter-designed) is the first step for them.
- No time and no memory was measured on a phone. [LIME_LD_RESULTS.md](LIME_LD_RESULTS.md#time-and-memory) has the numbers of one PC.

## 11. Tests

| File | Content |
|---|---|
| [src/continuous/tests.rs](../src/continuous/tests.rs) | Order, tones, idle keys. The step-by-step search is equal to a new search after random changes. |
| [src/cases.rs](../src/cases.rs) | The [reference cases of LIME](../txt/ld_qp_cases.json), for the other tests |
| [src/ld_ffi/tests/examples.rs](../src/ld_ffi/tests/examples.rs) | More examples of LIME with real files. The files are not in the repository, so [a script](../scripts/evaluate_lime_ld.py) runs this test locally. |
| [src/typing/tests.rs](../src/typing/tests.rs), [src/ld_ffi/tests/session.rs](../src/ld_ffi/tests/session.rs) | Revision, pick, confirm, end of a phrase |
| [src/ld_ffi/tests.rs](../src/ld_ffi/tests.rs) | The callback, busy and damaged files, cancel, threads |
| [src/learn/tests.rs](../src/learn/tests.rs), [src/learn/tests/random.rs](../src/learn/tests/random.rs) | Learning, the two files, stops at each step, random work |
| [src/learn_ffi/tests.rs](../src/learn_ffi/tests.rs) | Batches and errors in C |
| [src/quick/tests.rs](../src/quick/tests.rs) | The order of 快拼, and a damaged index |
