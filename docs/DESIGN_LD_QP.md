# 連打 and 快拼

This document describes the continuous input of LIME in lime-core: the search, the typing session, the learning, and the exchange on the iPhone. [ARCHITECTURE.md](ARCHITECTURE.md) has the fixed rule of the owner, the structure of the library, and [one key press as a diagram](ARCHITECTURE.md#7-one-key-press). [lime_ld.h](../include/lime_ld.h) and [lime_learn.h](../include/lime_learn.h) have the exact rules of each function.

## 1. Purpose

| Name | Short name in the code | The user types | Example for 你好 (注音, 標準) |
|---|---|---|---|
| 連打 | LD | The complete codes of several characters, without an end key. Tones are not necessary. | `su3cl3` or `sucl` |
| 快拼 | QP, quick | Only the first key of each character | `sc` |

- 連打 works for each input table, and for the 注音 keyboards 標準, 倚天 41, 許氏, and 倚天 26. 快拼 works for the table `phonetic` with 標準 and 倚天 41.
- The goal is fewer taps on a touch keyboard. The user types no end key for each character.
- DIME has no 連打. It has [智慧選字](DESIGN_SMART_IM.md), in which each code has an end key. DIME does not change its mode for the touch keyboard of Windows.
- 二碼模式 of 大易 is another mode with its own rules, see [LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md).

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

## 2. The data

All data is in one file, `lime.db`:

| Data | Place | What the search takes |
|---|---|---|
| The language model | `basescore` in the table `ngram` | Words, pairs of words, scores |
| The learning | `userscore` and `customorder` in `ngram` | Uses and decisions of the user |
| The input table | For example `phonetic` | Characters and rows for the codes |
| The index of 快拼 | `quick` and `quick_keys` | The phrases for each short code |

- `lime_ld_open_table` reads the input table itself. It finds each change of the table before the next search. `lime_ld_open` gets the rows from a callback of the host. One search core works behind both.
- The search asks for all new codes of a key in one call and keeps the rows. So most keys need one read or none.
- With `lime_ld_open_table`, `LimeLdTable.sort = 0` keeps exact-code rows in table order. A value of 1 uses LIME 6 ordering, including selection counts. With `lime_ld_open`, the host supplies the rows through a callback. [ARCHITECTURE.md](ARCHITECTURE.md#13-the-order-of-the-candidates) has the rule for desktops and phones.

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

- The search keeps the results for each position of the keys. A new key adds one position, and Backspace removes one. Another beginning, another table, or another state of the learning starts the search again.
- The search considers each way to divide the keys. The model selects between them. The keys alone do not show the borders: `vu0` is 先 or 西安.
- The scores are the ones of [智慧選字](DESIGN_SMART_IM.md#42-score). For `phonetic`, a known phrase gets + 0.75.
- [lime_ld_before](../include/lime_ld.h) gives the text before the input. It changes only the order of the results. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md) has the rules and the measurement.
- The order depends only on the keys and the data. The speed of the user has no effect.

**A single symbol is no syllable.** The table `phonetic` also has rows for symbols, for example `s` for ㄋ. The search uses such a row only if the input is this one piece. Without tones, 14 of the 437 pieces are symbols. The filter reduced the median number of ways to divide an input from 8 to 4 and the time by about one quarter. No wanted phrase changed its place.

**A border key has no use.** A test gave the search all borders of 1,000 phrases for each group. The wanted phrase was first in 90.8% with and without the borders (phrases of the model), and in 79.4% and 79.2% (phrases of the table). So there is no such key.

### 3.2 Tones (table `phonetic`)

| The user types | Effect |
|---|---|
| No tone | All tones match |
| The correct tone | Only characters with this tone match |
| A wrong tone | The characters of the syllable are at the end of the list, with the flag `LIME_LD_OTHER_TONE` |
| Several tones after a syllable | The last one counts, if a character has it. `cl63` is `cl3`. If no character has it, the keys stay as typed: `su37` gives the list of `su3`. |
| Space after the first syllable, or after a syllable whose earlier syllables all have a typed tone | The first tone |
| Space if an earlier syllable has no typed tone, or if no character has the first tone | An idle key. It gives the same words. A pick takes it with the character before it. It also closes the last syllable: a known phrase that needs these keys as the start of its reading comes after the phrases with their own reading. For example, `5g` with a Space puts 直射 (ㄓˊㄕㄜˋ) later than `5g` does. |
| The neutral tone (`7`) inside a phrase | It matches a character of a known phrase with another tone. `a8a87` gives 媽媽. |

- The user can mix the forms: `su3cl` and `sucl3` both find 你好.
- An idle key belongs to the character before it. A pick takes it too. The later keys do not change its function.
- In a table other than `phonetic`, `3`, `4`, `6`, and `7` are normal keys.

| Keys | First results | Reason |
|---|---|---|
| `vu0` | 現, 現 in 簡, 見, 先, 西安 | One syllable, no tone |
| `vu0` and Space | 先, 仙, 鮮 | One syllable: the first tone |
| `sucl` and Space | 你好, as without Space | Several syllables without tones: no change |
| `su3cl` and Space | 你蒿 | The earlier syllable has a tone: the first tone |
| `5 ul4` | 只要, 祇要 | No syllable is before `5`: the first tone |
| `suvu 0` | 你西安, and no phrase with 先 | `vu` and `0` would join to `vu0`: a border |

**Why Space is idle without earlier tones.** With one more Space after 635 inputs without tones, the wanted phrase stayed first in 73.7%. With the first tone in all cases, it was 18.9%. The cost: if the user types each tone and leaves out only the last one, a Space can remove the wanted phrase.

### 3.3 The order of the list (table `phonetic`)

If all keys are **one code**, for example `su3`: the first character of the table comes first, then its other characters, then the phrases. At most five characters are before the phrases.

Otherwise:

1. At most three phrases
2. Five characters of the first syllable. The first character of the table is first. After a typed tone, the characters that start the first phrases follow it.
3. At most five characters for each other complete front syllable with a typed tone
4. The other phrases
5. All other characters
6. The results with another tone

`56j4` gives 植物, 職務, 直, 植, 職. 直 is the first character of the table, and 植 and 職 start the first two phrases. Without a typed tone, the characters keep the order of the table: `5j` gives 主, 著, 着, 竹, 住, and then phrases.

Rules inside the phrases:

- A phrase that takes more keys comes first.
- With equal keys: rows of the table, then known phrases, then joined words. So a joined phrase such as 工開賽 is never before 公開賽.
- An **unfinished** phrase (`LIME_LD_UNFINISHED`) is a known phrase whose last syllable is not complete, for example 體育會 for `wu3m4cj`. The list has at most five. One of them can be the first result only if no complete phrase is there, the user typed a tone, and the user or the table has the phrase.
- Each text is in the list one time. A phrase never removes a character of the first syllable from the list.
- Many known phrases with a started last syllable can take all typed keys. The first 15 characters of the first syllable then start at place 21 at the latest. The phrases after them move down by up to 15 places ([#034_ISSUE.md](%23034_ISSUE.md)).

[lime_ld.h](../include/lime_ld.h) has the order for a table without tones, and all flags.

**Why characters come so early.** A wrong phrase costs the user more than one more pick. With the characters of the first syllable in the first places, the user can always go on from the front.

**Why at most three phrases.** A list that starts with ten phrases needed 0.03 fewer taps for each character at most. A wanted phrase in the places 4 to 10 moves down by five places.

**The characters that start the first phrases.** This table shows the place of a character that the user wants alone, at 8,336 places of real texts (UD Chinese-GSD, table `phoneticcomplete`). The numbers are the characters in the first 4, 6, and 8 places, and the average place.

| Version | No tones | All tones |
|---|---|---|
| Without this rule | 5,056, 6,281, 7,103, 10.49 | 6,108, 7,453, 7,842, 5.96 |
| These characters always first | 2,965, 5,805, 6,981, 11.48 | 5,202, 7,433, 7,898, 5.94 |
| **The rule**: only after a typed tone, and after the first character of the table | 5,056, 6,281, 7,103, 10.49 | 6,108, 7,541, 7,898, 5.78 |

### 3.4 許氏 and 倚天 26

One key has two or three meanings on these keyboards. [keys.rs](../src/keys.rs) has the meanings of each key. [codes.rs](../src/codes.rs) finds the possible readings of each piece, and the model selects between them. `code` of a result has the reading. These keyboards have no 快拼 and no unfinished phrases.

### 3.5 Tables without tones

- A short code (簡碼) of 行列 is one more code of the character. The character can end there, or the code continues. The next keys and the model decide. The user can mix short and full codes.
- A row with exactly the typed code comes first, in the order of the table, also a word before a character.
- A text from parts is offered only if the model or the user knows the step at each place. A step to or from punctuation or a space needs no knowledge. Each other sign, such as ○, each letter, and each digit needs it. A text that the model or the user knows as a whole stays.
- A joined text from digit keys also has `LIME_LD_LOOSE` if it has punctuation or a space and no two other characters are side by side ([issue 21](#021_ISSUE.md)). 注音 does not have this rule.
- The flag `LIME_LD_LOOSE` shows a joined text that is probably a number or an English word. [src/spoken.rs](../src/spoken.rs) and [src/ld/shares.rs](../src/ld/shares.rs) have the scores.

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

[ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md) has the rules for what counts. They are the same for each program. This section has the functions of LIME.

- A learned phrase has no code. The search finds it by its characters. So one use works with and without tones, on each keyboard, in each table, and in 快拼.
- A phrase from several picks of one input has two to four Chinese characters. One picked result can have up to eight.
- If two separate inputs follow each other often, LIME decides with its related pairs and calls `lime_learn_phrase` with `picked` 0.
- A phrase that the user removed never counts. Only an addition brings it back.
- A learned phrase can start a longer phrase.

### 5.1 Batches

`lime_ld_finish` takes the ended phrases without waiting. `lime_learn_apply` writes the batch in one transaction, in a worker.

| Result | What the host does |
|---|---|
| `LIME_OK` | Free the batch. A second call has no effect. |
| `LIME_DATABASE_BUSY` | Try again with the same batch. Nothing was written. |
| `LIME_OUTDATED` | Free the batch. A restore or a reset came after the input. |

A program without a session uses `lime_learn_batch` and `lime_learn_phrase`.

### 5.2 The two files on the iPhone

The keyboard and the app are two programs with one `lime.db` each. Both files have the same tables. The keyboard writes only its own file. Without Full Access, it cannot write to the app at all.

```mermaid
sequenceDiagram
    participant K as lime.db (keyboard)
    participant C as lime-core
    participant A as lime.db (app)

    Note over K: each use is saved two times in one transaction:<br/>in the table ngram, and as a waiting entry
    C->>K: lime_learn_transfer: mark up to 500 entries
    C->>A: add the entries that the app does not have
    C->>K: remove the entries
    Note over A: the app changes phrases in its settings
    A->>A: writes a copy with a new name
    C->>K: lime_learn_take: merge up to 500 rows of the copy
```

**Data for the exchange.** These tables are only in the files of LIME on iOS. A package does not have them.

| Place | Content |
|---|---|
| `lime_core`, `learning_name` | The random name of this file. A new file, a restored copy, and a file after a reset get a new name. |
| `lime_core`, `learning_counter` | The number of the last entry. It grows in the same transaction as the entry. |
| `lime_core`, `learning_run_time` | Keyboard: the last run that wrote an entry. After a transfer, only its time. |
| `lime_core`, `learning_revision` | App: the number of the last decision of the user |
| `lime_core`, `learning_state` | App: a number that each change of the learning increases, and a random text. It makes each copy different, and it shows which copy is older. The same transaction writes the change and this state. |
| `lime_core`, `learning_app`, `learning_app_name`, `learning_app_lost` | Keyboard: the generation, the revision, and the name of the app that it saw last, and the name of the last file that the app lost |
| `lime_core`, `learning_sent`, `learning_done` | Keyboard: the last number that a transfer sends, and the last entry that the app confirmed |
| `lime_core`, `learning_taking*`, `learning_taken`, `learning_taken_state` | Keyboard: the place in the present merge, the last complete copy, and the generation, the number of the state, and the name of the app in it |
| `lime_core`, `learning_pairs*` | Keyboard: the decisions about pairs that the app does not have, with the place of a transfer. Both files: the last empty list of the pairs. |
| `learn_waiting` | Keyboard: number, run, kind, phrase, uses, and the generation and the revision of the app |
| `learn_decided`, `learn_rejected` | Keyboard: the decisions and the rejections that the app has already. A copy from before them does not undo them. A newer copy removes the row. |
| `learn_taken` | App: for each run, the last number that the app has |
| `learn_changed` | App: each phrase that the user decided in the app, with its revision |
| `learn_files` | App: for each keyboard, the place of the first transfer, or that it is complete |

**A run.** Each process of the keyboard makes a random number at its start. The run is this number, the name of the file, and the time of its first entry. A run ends at a transfer, or when another process writes an entry. The next entry begins a new run. So the app never forgets the run of a new use, also if the process lives long. The time of a later run is always larger, also with a wrong clock. The app stores the last number of each run. A restored phone can send new entries.

- The app keeps the 2,000 runs that sent entries last. For the older runs of one keyboard, it keeps the time of the last one. An entry of such an old run does not count. If a restored keyboard file contains an unsent entry from such a run, the app can skip that use. Older versions also wrote run identifiers without a time. After the app discards their records, it can count a replayed entry from an undated run again.

**Kinds of entries**

| Kind | Effect in the file of the app |
|---|---|
| Use | Uses + the number of the entry. A removed phrase stays removed. |
| Add | The phrase gets the mark of the user, and it is not blocked. |
| Remove | The phrase is blocked. Its number of uses stays in the row. |
| Reject | The user did not want the first result. The count gets the half, rounded down, one time. |

- The app takes the entries in their order. So a rejection has the same effect in both files.
- **The later decision about a phrase wins**, also if its side did not see the earlier one. Each decision has a time in `phrase_time`. With equal times, the removal wins. A decision of an old version has no time. Then a decision in the app that the keyboard did not see wins.
- The decisions about pairs have their own times in `pair_decision`. One transfer sends at most 500 of them and keeps its place.

**Transfer: from the keyboard to the app**

1. LIME holds its lock `keyboard.flush.lock`. The write lock of SQLite is not enough, because the app can replace its file.
2. The keyboard marks the entries that it sends, so that no join gives them new numbers.
3. One transaction in the file of the app adds the entries that `learn_taken` does not have, and saves the last number of each run.
4. After this commit, another transaction removes these entries from the file of the keyboard.

| Stop | Result of the next transfer |
|---|---|
| Before the commit of step 3 | The app has nothing. All entries come again. |
| After step 3, before the commit of step 4 | The app knows the numbers. It adds nothing, and step 4 removes the entries. |
| After step 4 | Nothing is left. |

**Take: from the app to the keyboard**

- The app writes a complete copy under a new name. The keyboard reads it with `immutable=1` and never changes it.
- For each phrase, the keyboard takes the larger one of two numbers: its own uses, and the uses of the copy together with the waiting entries that the copy does not have.
- A copy that is older than the last complete one of the same file changes nothing. The number of the state shows it. If a transfer finds that the app went back to an older state of its file, for example on a restored phone, the next copy counts again.
- A phrase that is only missing never disappears. Only a removal by the user removes it. So on the iPhone, a removal must use `lime_phrase_block` with `LIME_PHRASE_KEYBOARD` or `LIME_PHRASE_APP`.
- A phrase that the user learns or changes during the merge stays.

**A restore and a reset** make a new generation. It is larger than the one of both files and not smaller than the number of seconds since 2020. The waiting entries of the old generation then have no effect. The keyboard takes exactly the learning of the app and its own new entries. Until this take is complete, a transfer sends nothing.

**A new file of the app.** LIME makes a new file if the old one is damaged. It has a smaller generation, or another name. The keyboard keeps its learning and sends all rows to the new file, 500 in each transaction. The larger number of uses counts. The waiting uses and rejections come after the rows. The last copy of the lost file has no effect. An older file of the app, for example on a restored phone, also gets all rows again.

**More than 10,000 waiting entries.** `lime_learn_apply` joins the uses of each phrase in one transaction. Uses from before a decision or a rejection of the same phrase stay separate from the uses after it. With many different phrases, the next join comes only when the list is two times as long.

**Limits**

- A generation comes from the clock. If the clock was wrong at a reset or a restore, and the app then got a new file, a reset before the next transfer can have no effect in the keyboard. A second reset after the transfer works.
- A keyboard without Full Access does not take the copies of a new file of the app with a smaller generation. They look like old copies. The same applies to a file of the app that went back to an older state, until its state has a larger number again.

**Why the keyboard does not replace its file with the one of the app:** it would lose what it learned since the last exchange.

## 6. 快拼

[src/quick.rs](../src/quick.rs) has the code. `quick` 1 in the options switches it on, and `lime_ld_quick` gives its state.

### 6.1 Input

- Each key is the first key of one character. The input has two to eight keys.
- A tone that a character has ends 快拼, also the first tone with a Space. A tone that no character has is without an effect, so `wf4` gives the phrases of `wf`.
- A row of the table whose code is a consonant alone is no part of a longer input. So `gf` gives 事情 first.
- 行列, 大易, and 倉頡 have no 快拼. 行列 has its short codes.

### 6.2 Order

The same keys can be 快拼 or the start of 連打. The list has both.

1. The first result of 連打 for all keys, usually a character
2. At most three learned phrases
3. The other results of 連打 for all keys
4. The other learned phrases
5. All phrases of the model with these keys, with the rows of the table between them
6. Rows of the table that the model does not have
7. Results that take fewer keys, and the unfinished phrases

**Exception.** If the user is probably in the middle of 連打, the first ten results stay in their places. This is so if 連打 has a result for fewer keys, and the first syllable has two or more keys (`suc`) or all keys are complete codes (`5u`). The learned phrases of number 2 still come before them. In all other cases, the best character of the first key follows the first three phrases. The constants are `OPENING` and `BEFORE_FIRST_KEY`.

**Why the exception.** With the strict order, all phrases with these initials would come before 你 for `suc`. The numbers count the front characters of the 8,336 places in section 3.3, typed without tones, table `phonetic`:

| Order | 1 to 4 | 1 to 6 | 1 to 8 | Average place |
|---|---:|---:|---:|---:|
| Without 快拼 | 5,056 | 6,281 | 7,103 | 9.31 |
| All phrases of 快拼 before each result with fewer keys | 0 | 0 | 0 | 20.23 |
| The first ten results stay | 5,056 | 6,281 | 7,103 | 9.33 |

If the last syllable is open and the first syllable has one key, the wanted first character is in the first eight places in 47.7% of the inputs. Without 快拼, it is 64.4%. The next key brings the other characters back.

### 6.3 The index

- The index is a part of the supplied `lime.db`. [A script](../scripts/build_quick_index.py) makes it from the model and the table `phonetic`. The phone calculates nothing. `lime_model_renew` brings the index together with the model.
- `quick` has one row for each code, with all its phrases in the order of the model. `quick_keys` has the first keys of each character. So one search reads only a few pages. One row for each pair would need more than two times as much space.
- A character can have several first keys. The builder keeps all codes from the readings of the phrase in the model. It adds up to 64 combinations of the first keys of the characters. If the model gives readings for the phrase, each extra code gets a score 0.5 lower. So 大氣 stays behind the usual phrases of another code.
- The score of a phrase is the better one of two: the phrase as one word, and the phrase as joined words. The texts of the model divide some usual phrases nearly always. With the joined score, 不是 for `1g` moved from place 352 to 1.
- The list has all phrases of a code. The largest code has 914. `lime_ld_limit` gives a short list for each key.
- DIME does not get the index.
- A damaged index switches only 快拼 off. If only a part is damaged, only its codes have no phrases of the model.
- A text of two words such as 有很多 has no initials in 快拼, except if it is a learned phrase or a row of the table.

### 6.4 The places of the wanted words

The words are from real texts (UD Chinese-GSD). The input is the first key of each character, with the table `phonetic`. "Before" has only the rows of the table.

| Characters | Words | Version | Place 1 | 1 to 3 | 1 to 5 | 1 to 10 | 1 to 20 | 1 to 100 |
|---:|---:|---|---:|---:|---:|---:|---:|---:|
| 2 | 9,625 | Before | 0.5% | 0.8% | 0.8% | 6.2% | 6.9% | 8.8% |
| | | 快拼 | 17.0% | 32.6% | 39.8% | 52.0% | 64.0% | 90.3% |
| 3 | 173 | Before | 0.6% | 0.6% | 0.6% | 3.5% | 3.5% | 3.5% |
| | | 快拼 | 66.5% | 82.1% | 86.7% | 89.0% | 95.4% | 97.7% |
| 4 | 114 | Before | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% | 0.0% |
| | | 快拼 | 86.8% | 88.6% | 88.6% | 88.6% | 93.0% | 93.0% |

Two keys have only 914 codes for 74,337 pairs of a phrase and its reading, so most phrases with two characters cannot be in the first places. One use of a phrase moves it to the learned phrases near the start.

## 7. Rules for the host

1. Call `lime_sqlite_version` at the start of the process.
2. One session belongs to one table, one keyboard, and one file. A change needs a new session.
3. Search in a worker. Call `lime_ld_cancel` before a new search, so that the old one ends soon.
4. Call the functions for keys and picks in the order of the user.
5. With `lime_ld_open`, call `lime_ld_table_changed` after each change of the table, after the commit. `lime_ld_open_table` finds a change itself.
6. Call `lime_ld_end_input` after each input, also after a cancel. Otherwise the memory of the search stays.
7. Close in this order: `lime_ld_end_input`, `lime_ld_finish`, `lime_ld_close`. `dropped` tells how many phrases nobody took.
8. Close all sessions before you replace or delete `lime.db`.
9. Commit the converted text, but keep the original text for the learning.
10. Clear the text of `lime_ld_before` in a private field.

## 8. Damaged files

| Case | Result | What LIME does |
|---|---|---|
| A process stopped during a write | The next open repairs the file if it can write there. If not, `lime_ld_open` gives `LIME_READ_ONLY`. | Call `lime_learning_settle` in a process that can write the file. |
| The file is damaged | `LIME_DAMAGED` | Put the file aside, and start with a new one or with a backup. |
| The file has no model yet | The session works with the table and the learning. During the first `lime_model_renew`, it reads the supplied file. | Nothing |
| The callback gives a wrong text | `LIME_HOST`, no result | Use another search for this input |
| The index of 快拼 is damaged | 連打 works | Nothing |

A search writes no data. So an error in a search cannot make damage worse.

## 9. Reasons

| Choice | Reason | Rejected |
|---|---|---|
| Consider each way to divide the keys, and let the model rank the results | The keys alone do not show where a character ends, and a table cannot have all phrases | One fixed way to divide the keys |
| Pick and confirm are two calls | The application can refuse a text | Remove the keys at the pick |
| The complete list in one callback | A list never changes while the user looks at it | Pages, with a new search for each page |
| An index for 快拼 with one row for each code | One search reads only a few pages | One row for each pair (larger), an index in memory (slow start) |
| The phrase rows of a table stay, and they come first for exactly their code | The model does not have all of them. It has 98.6 % of the phrases of `phoneticcomplete`, 76.1 % of `dayiunip` (street names, sentences), and 48.4 % of `hs` (texts of laws). | Only the phrases of the model |
| Each phrase of the model has a row with an empty context | A search without readings, for example in 大易 or 行列, finds a phrase by its first character. 69,593 phrases, for example 你好, had only a row with a reading. | Only a row with a reading |
| 快拼 lists only known phrases | With all pairs of words, for example 她去, 402 of 500 phrases of the model moved down, and 43 left the first ten | Each pair of words as a phrase |
| Learned text without its code | One row works for each keyboard and tone | One row for each code |
| The run has the name of the file and a time | The numbers of a new or an old file start again | One counter for each phone |

## 10. Limits

- The first 200 keys of an input count.
- A code of one character has 1 to 64 keys.
- A phrase has at most eight characters. A phrase from several picks has two to four.
- `lime_phrase_add` needs the codes of the phrase.
- After a removal, no function gives back the old number of uses. `lime_phrase_add` gives the state from before, so a program can take back an addition.
- 妳好好 is before 你好好 for `suclcl`, because the model has no good pair 你 and 好好. No rule in the search corrects one pair of the model.
- A test with the search during a write uses another connection of the same process.

## 11. Measurements

[ARCHITECTURE.md](ARCHITECTURE.md#9-tests) says where the times come from.

### 11.1 Differences from LIME 6

`scripts/evaluate_lime_ld.py` compares the search with the 76 reference cases of LIME in [txt/ld_qp_cases.json](../txt/ld_qp_cases.json). In the last comparison, 46 cases were equal, and 27 had a difference. Three cases for 許氏 and 倚天 26 were not in it. The differences:

| Difference | Example |
|---|---|
| The first character of the table stays before the characters that start the first phrases | `56j4`: 直, 植, 職. LIME 6: 植, 職, 直 |
| lime-core knows more phrases | `su3cl3`: 擬好 is third |
| A character with a typed first tone also takes its Space | `5 5`: 之 takes two keys |
| The first tone changes the places after the first one | `rup wu0 `: 金天 replaces 金田 |
| The model selects another first phrase | `eji6cj84`: 國畫, in LIME 6 國華 |
| A row with another tone is absent if the tones contradict it | `56j4` has no 豬 |
| A phrase that takes all keys is before the single character | `clwu0` after the pick of 你: 好天 |

### 11.2 The phrases that the model does not have

663 phrases. The keys come from the table of LIME.

| Table | Keys | Place 1 | 1 to 5 | 1 to 10 | In the list |
|---|---|---:|---:|---:|---:|
| `phoneticcomplete` | No tones | 423 | 599 | 642 | 663 |
| `phoneticcomplete` | All tones | 531 | 643 | 659 | 663 |
| `phonetic`, without phrases | No tones | 119 | 242 | 314 | 440 |
| `phonetic`, without phrases | All tones | 258 | 430 | 485 | 561 |

### 11.3 Time and memory

Release build, one PC (x64). Each key uses the results of the earlier keys.

| Table | One key: median, 95%, maximum (ms) | All keys again: median, 95%, maximum (ms) | Memory after the first key and at the end (MB) |
|---|---|---|---|
| `phoneticcomplete`, no tones | 2.12, 4.22, 6.24 | 21.37, 25.77, 27.14 | 2.6 and 16.0 |
| `phoneticcomplete`, all tones | 1.39, 3.68, 5.60 | 20.71, 24.33, 25.46 | 3.2 and 14.8 |
| `phonetic`, no tones | 2.00, 3.78, 5.68 | 21.43, 25.45, 26.70 | 1.9 and 13.7 |
| `cj` | 0.38, 0.82, 1.67 | 6.12, 7.96, 9.82 | 1.9 and 7.9 |

- "All keys again" is a search without the results of the earlier keys. It is necessary only after a change of the table or a pick.
- `lime_ld_end_input` frees the search.
- One search of 快拼 needs 0.64, 4.43, 9.69 ms (median, 95%, maximum) with `phonetic`. With 10,000 learned phrases, it is 0.86, 5.67, 11.60 ms.

### 11.4 SQLite versions

lime-core needs SQLite 3.34. `lime_sqlite_version` and `lime_ld_open` check the version. Android has the copy of lime-core. iOS 16 has 3.39.

| Version | Result of the tests on Linux |
|---|---|
| 3.39.4, 3.35.5, and 3.34.1 | All tests pass. The integrity check of these versions does not find a wrong key order in a damaged supplied file. So `lime_model_renew` makes its own check before the first write. |
| 3.33.0 and older | `lime_related_update` and `lime_model_renew` fail with error 8, because `BEGIN IMMEDIATE` fails if an attached file is read-only. |

## 12. Tests

| File | Content |
|---|---|
| [src/continuous/tests.rs](../src/continuous/tests.rs) | Order, tones, idle keys. The step-by-step search is equal to a new search after random changes. |
| [src/cases.rs](../src/cases.rs) | The [reference cases of LIME](../txt/ld_qp_cases.json), for the other tests |
| [src/ld_ffi/tests/examples.rs](../src/ld_ffi/tests/examples.rs) | More examples of LIME with real files. The files are not in the repository, so [a script](../scripts/evaluate_lime_ld.py) runs this test locally. |
| [src/typing/tests.rs](../src/typing/tests.rs), [src/ld_ffi/tests/session.rs](../src/ld_ffi/tests/session.rs) | Revision, pick, confirm, end of a phrase |
| [src/ld_ffi/tests.rs](../src/ld_ffi/tests.rs), [src/ld_ffi/tests/table.rs](../src/ld_ffi/tests/table.rs) | The callback, the input table, busy and damaged files, cancel, threads |
| [src/learn/tests.rs](../src/learn/tests.rs), [src/learn/tests/exchange.rs](../src/learn/tests/exchange.rs) | The two files of the iPhone, a stop at each step |
| [src/learn/tests/random.rs](../src/learn/tests/random.rs) | Random work with the two files, compared with a simple model |
| [src/learn_ffi/tests.rs](../src/learn_ffi/tests.rs) | Batches and errors in C |
| [src/quick/tests.rs](../src/quick/tests.rs) | The order of 快拼, and a damaged index |

In seven of the 25 learning cases of LIME 6, lime-core learns one more phrase. LIME 6 needs a code for each character. lime-core needs none.
