# Next words

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.
>
> **Departure:** `lime_next_open` opens a separate model file and `learning.db` in `v0.7.0`. This departs from the rule. It goes away in `v0.8.0`, see [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md).

This document describes the list of texts that can follow a committed text: 相關字詞 in LIME and 提示聯想字詞 in DIME. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library. The headers [lime_next.h](../include/lime_next.h) and [model.h](../include/model.h) have the exact rules for a host.

## 1. Purpose and state

The user commits 中華, and the list offers 民國. Today, LIME has a table for this purpose, `related` in `lime.db`. The language model has better data for the same purpose. It has the words with their probability, and it has pairs of words. So the model can replace the supplied rows of the table.

| Part | State |
|---|---|
| The list for LIME (`lime_next.h`) | Released in `v0.7.0` |
| The list for DIME (`lime_model_next` in `model.h`) | In DIME 2.0, with its own pairs, its own order, and its own learning since `v0.8.2` (section 6) |
| Use in LIME 7 | Not built. LIME does not call these functions yet. |
| Removal of the supplied rows of `related` from LIME | Open decision of the owner |
| A mark for a deleted pair | Design for `v0.8.0` (section 10) |

## 2. Two kinds of results

| Kind | Meaning | Example after 中華 |
|---|---|---|
| Completion | The committed text is the start of a longer word. The result is the rest of this word. | 民國, from the word 中華民國 |
| Next word | The committed text is a complete word. The result is the word that often follows. | 電信, from the pair 中華 and 電信 |

The difference is important in three places:

- **The order.** The two kinds have different scores. A completion has the score of a word, and a next word has the score of a pair. Section 4 brings them to one scale.
- **The learning.** A pick of a completion makes one word. A pick of a next word makes a pair. Section 6 has the rules.
- **The end of the word.** After one character, the user is often inside a word. After a word of two or more characters, the word is often complete.

A result can be of both kinds, for example 民國 after 中華. The list then shows it one time, with both marks.

## 3. Who does what

```mermaid
flowchart LR
    subgraph host["Host"]
        text["text before<br/>the cursor"]
        own["own pairs<br/>of the user"]
        ui["list, pick,<br/>learning of pairs"]
    end
    subgraph core["lime-core"]
        find["for each end<br/>of the text"]
        order["order, one time each,<br/>no removed phrase"]
    end
    model["language model"] --> find
    learning["learned words,<br/>added and removed phrases"] --> find
    text --> find
    own --> order
    find --> order
    order --> ui
```

| lime-core | Host |
|---|---|
| Reads the model and the learned words | Reads the text before the cursor, only in a field that permits it |
| Decides the order and the limit | Decides when the list opens and closes |
| Leaves out duplicates and removed phrases | Gives its own pairs, if it has some |
| Writes nothing and keeps no text | Learns the pick |

lime-core never opens the live `lime.db` of LIME, because another SQLite library has it open. So LIME gives the pairs that it learned itself.

## 4. The order

**The text.** The host gives the text before the cursor and the number of characters in the last commit. lime-core takes the Chinese characters at the end of the text, at most eight. If the text does not end with a Chinese character, exactly the last commit is the first text, for example 3C or LINE. The list then has only the pairs of the user, because the model has no word after it. Without the length of the last commit, the list is empty. The search uses each end of this text: 中華民國, 華民國, 民國, and 國. The longest one comes first, because it knows most.

**Three groups.** The groups come in this order. After a selected word, some completions come after all groups (see "After a word").

| Group | Content | Order in the group |
|---|---|---|
| 1. Learned | Words and pairs with a use of the user. Own pairs of the host with a use. | The longer end of the text, then the number of uses, then the model |
| 2. Of the user | Own pairs of the host without a use. The phrases of `Phrase.cin` in DIME. Phrases that the user added. | The longer end of the text, then the own pairs in the order of the host, then the order of `Phrase.cin`, then the added phrases |
| 3. Of the model | Completions and next words | The longer end of the text, then the rule below |

**The rule for group 3.** The model has the logarithm of a probability for each word and for each pair. For one end of the text, for example 電:

- `all` is the sum of the probabilities of 電 and of all words that start with 電.
- A completion has the value: probability of the word / `all`.
- `complete` is the probability of 電 as a word / `all`. It says how often 電 is a complete word.
- A next word has the value: `complete` × probability of the pair.

The larger value comes first. So the list after 電 starts with completions, because 電 is seldom a complete word. The list after 的 starts with next words. The rule has no constant that somebody must tune.

**After a word.** If the last commit has two or more characters, the user has selected a word. The rule then depends on the end of the text:

| End of the text | Example after the commit 今天 | Rule |
|---|---|---|
| Longer than the commit | 我今天 | The groups and the rule above |
| Equal to the commit | 今天 | The same groups. In group 3, the next words come before the completions. |
| Shorter than the commit | 天 | The next words stay in their groups. In group 3, only the value of the pair counts. The completions come after all other results, in the order of their groups. |

The last row has a reason. The user finished the word 今天, so 天 seldom starts another word. Without this row, each word with 天 that the user used before, for example 天氣 and 天空, comes before the words after 今天. For the same reason, a use of 天氣 gives the next word 氣 no better place there. The kind of the result still shows the use. A host that does not know the last commit gives 0, and the rule above counts for all ends.

**Equal values.** The order is then: the better score, and then the text. So the same input always gives the same list.

**How we found the rule.** A script compared nine orders with three private test texts: news, a localization of software, and sentences. It counted how often the next text of the author was in the first 1, 5, and 10 results. The texts are not public, so this document has only the result:

| Case | Best order |
|---|---|
| The user commits single characters | The rule above, in all three texts. Next words first was the worst order, and completions first was in the middle. |
| The user commits a word of two or more characters | Next words first. The rule above was in the second place. |
| Text before the cursor, or only the last commit | The text was better in all three texts. After single characters, the difference was large. |
| Shorter ends of the text after the longest one | They helped a little, and they did no damage. |

These texts had no learning file. Another simulation had a user who already wrote 60,000 characters. It used three public texts of offices in Taiwan, with 806 to 932 commits of words in each. The table shows how often the next text of the author was in the first 5 results. Each cell has the three texts in the same order:

| Learning | Completions of shorter ends in their groups | Completions of shorter ends last |
|---|---|---|
| None | 15.8 %, 11.0 %, 17.9 % | 16.4 %, 11.4 %, 19.3 % |
| Words | 7.2 %, 6.5 %, 9.4 % | 14.1 %, 11.3 %, 19.3 % |
| Words and pairs | 21.5 %, 16.3 %, 22.3 % | 22.3 %, 17.4 %, 23.4 % |

The first 10 results were better in all nine cases too. The first result was equal or better in eight cases. In one case it was 0.1 percentage points lower.

A fixed weight for the next words (0.1, 0.3, 1, or 3) was never clearly better than the rule.

## 5. Removed phrases, duplicates, and limits

- **Removed phrases.** The user can remove a phrase ([DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#6-forced-learning-and-blocked-phrases)). A result stays out if it is a removed phrase itself. It also stays out if it makes a removed phrase together with an end of the text. For example, the user removed 天氣. After 今天, the list does not show 氣. This counts for all groups, also for the own pairs. An end of the text here has at most eight characters.
- A phrase that only starts with a removed phrase stays. It is another phrase.
- A single character is no phrase, so the mark never hides it alone.
- **Duplicates.** The same text comes one time, at its best place. It keeps the kinds of the same end of the text.
- **Content.** The list shows each text that the user used or added, with each character and each meaning. Examples are 🌞, OK, or a comma after 今天, and OK after 卡拉 if the user learned 卡拉OK. The owner decided on 26 December 2026 that no word is screened or filtered at the user runtime. Before `v0.8.3`, a learned completion had only Chinese characters, and a next word was not only punctuation. Only internal data stays out: the corrections of 智慧選字 and the other rows with a reserved sign, the marks for the start and the end of a sentence in the model, and wrong rows with a control character. A pair or a phrase that the user deleted stays away.
- **Limits.** The host asks for 1 to 1,000 results. An own pair has 1 to 64 characters, and a call has at most 10,000 pairs.
- **No model rows.** If the model does not know the text, the shorter ends give results. After most characters, there is at least one.

## 6. Interface

**LIME.** `lime_next_open` opens `lime.db`. One handle is enough for all tables, because the list does not depend on the table. It does not need a session of `lime_ld.h`, so 許氏 and 倚天 26 can use it too.

```c
LimeResult lime_next_open(LimeUtf8 model, LimeUtf8 learning, LimeNext **next);
LimeResult lime_next_words(LimeNext *next, LimeUtf8 text, int32_t last, const LimeNextPair *pairs, size_t count,
                           int32_t limit, LimeNextVisit visit, void *context);
void lime_next_close(LimeNext *next);
```

**DIME.** `lime_model_next` uses the open model. One database has the model and the learning, so there is no other handle. DIME gives its own pairs, for example from `Phrase.cin`, in `own`.

```cpp
int lime_model_next(Model*, Text text, int last, const NextPair* own, size_t count, int limit, NextVisit, void* context);
int lime_model_next_typed(Model*, Text before, Text word, int generation);
int lime_model_next_picked(Model*, Text before, int characters, Text word, int kind, int generation);
```

Each result has:

| Field | Content |
|---|---|
| `text` | The text to commit |
| `before` | The number of committed characters that this result continues, 1 to 8 |
| `kind` | Bits: learned, of the user, completion, next word |

**After a pick**, `before` and `kind` tell the host what to learn. In this example, the text before the cursor is 我在中華:

| Pick | `before` | `kind` | The host learns |
|---|---|---|---|
| 民國 | 2 | Completion | One word: 中華民國 |
| 電信 | 2 | Next word | A pair: 中華 and 電信 |

DIME calls `lime_model_next_picked`, except for the first result. For a word from the list of an input method, directly after another text, it calls `lime_model_next_picked` with `kind` 0 and the number of characters in the last commit. Without this number, `lime_model_next_typed` does the same, but it counts nothing after a text without a Chinese character at its end, for example OK. LIME writes the pair into `related`, as today. If the score of the pair is more than 20, LIME also calls `lime_learn_phrase`. A list that the user closes changes nothing.

**With the 繁簡 conversion.** The model has 繁體 words. So the host gives the original text, before the conversion for the application. It learns the original text of a pick, and it converts only the output ([DESIGN_HAN.md](DESIGN_HAN.md)). If the application gives back a 簡體 text before the cursor, the host uses its own last commits.

**Steps for LIME**

1. Open the handle in the worker of the search. Close it before a restore or before another model.
2. After a commit, read the own pairs: the rows of `related` whose `pword` is the committed text or its last character. Take only the rows with a use, or the rows that the user added. The supplied rows are not necessary.
3. Call `lime_next_words` with the text before the cursor.
4. Show the list. The first page and the complete list can be two calls with a different limit. The second list starts with the first one.

If the model does not exist, LIME can keep its present search in `related`.

## 7. Time and memory

- The function reads the rows for at most eight ends of the text, with the primary key of `ngram`. It keeps no rows after the call.
- The handle has two connections. The cache of SQLite is the largest part of the memory.

One PC gave these values with the model of DIME and 9,022 calls for 15 results (x64, release build). No learning file was open. No phone was measured.

| | Value |
|---|---|
| Open | 1.4 ms, with the file in the memory of the system. The first open needed 2 to 18 ms. |
| One call, middle | 0.11 ms |
| One call, 95 % | 0.45 ms |
| Longest call | 1.83 ms |
| Memory of the open handle | 3.9 MB |

## 8. Comparison with the table of LIME

[scripts/evaluate_next_words.py](../scripts/evaluate_next_words.py) calls the C functions and the statement of LIME for `related`, without learned pairs. It used the three private texts of section 4. The places were others, but the texts are the same that decided the rule. So the differences can be a little smaller for other texts.

| Case | Result |
|---|---|
| The user commits single characters, and LIME gives only the last commit | lime-core was better in all three texts, for the first result, the first 5, and the first 10 |
| The same, and LIME gives the text before the cursor | lime-core was much better. In each text, its first 5 results had the correct text at least 1.4 times as often. |
| The user commits a word of two or more characters | The table of LIME knows only single characters, so it nearly never had the next text. lime-core had it much more often in all three texts. |
| No result | Seldom with both, and more seldom with lime-core |

So the supplied rows of `related` are not necessary with this function. The learned pairs and the added pairs of the user stay in `related`.

## 9. Reasons

| Choice | Reason | Rejected |
|---|---|---|
| Sum of the probabilities | It has no constant, and it was the best order after single characters | Fixed weights. All completions first. |
| Next words first after a word | The host knows that the user selected a word | The same rule for all commits |
| The text before the cursor | Single commits often make a word together: 中 and 華 | Only the last commit, as in LIME today |
| An own handle for LIME | The list works without 連打 and in each table | A function of the session in `lime_ld.h` |
| The host gives its own pairs | lime-core must not open the live `lime.db` | A copy of the pairs in the learning file |
| No new table and no new column in `v0.7.0` | Files of all versions work | An index for completions. The primary key is fast enough. |
| The function writes nothing | The user can close the list without an effect | Learning in the same call |

## 10. The deleted and the added pairs (`v0.8.0`)

[src/pairs.rs](../src/pairs.rs) has the rules, and [lime_pairs.h](../include/lime_pairs.h) has the interface for LIME.

**Purpose.** The user deletes 電信 after 中華 from the list. The pair can come from the model, and lime-core cannot delete a row of the model. So `lime.db` needs a mark for the pair, as it has one for a removed phrase.

**Who reads the mark.** Only the next words: `lime_next_words` and `lime_model_next`. 連打 and 智慧選字 do not read it, so the conversion of the keys does not change.

### 10.1 The table

```sql
CREATE TABLE pair_decision(first TEXT NOT NULL, second TEXT NOT NULL, removed INTEGER NOT NULL, time INTEGER NOT NULL,
    PRIMARY KEY(first, second)) WITHOUT ROWID;
```

| Column | Content |
|---|---|
| `first` | The committed text before the pick: 1 to 8 Chinese characters, or a commit of 1 to 64 characters without a Chinese character at the end |
| `second` | The text of the result: 1 to 64 characters |
| `removed` | 1: the user deleted the pair. 0: the user allowed it again, or added it. |
| `time` | The time of this decision, in seconds since 1 January 2020 (UTC), as in `phrase_time` |

- A pair has one row with its last decision. The row with 0 is necessary: without it, an old backup would delete the pair again.
- The first decision makes the table. A file without a decision does not change.
- The table is in `lime.db`, next to `phrase_time`, in all products.
- If the last decision has the same second or a time in the future, the next decision gets the next second after it. `phrase_time` has the same rule.
- The table has texts of the user. A reset of the learning deletes its rows.

A mark in `ngram` was the other choice. The versions up to `v0.7.0` read the pairs of `ngram` for the conversion, and they do not show a row with an unknown mark. Then a deleted pair would lose its score in 連打 and 智慧選字.

### 10.2 The effect in the list

The host deletes the result that it shows. `first` is the last `before` characters of the committed text, and `second` is `text`.

- A deleted pair has an effect if `first` is an end of the committed text. Then its second text stays out for this end and for all shorter ends. Otherwise the same text would come back at once from a shorter end.
- A longer end can still give the text. Example: the user deleted 人 after 的. After 我的, the list can show 人 with `before` 2, if the model has this pair. The user can delete it there too.
- The mark counts for all kinds: a next word, a completion, a learned pair, and an own pair of the host. It does not change the phrase. 中華民國 stays in the conversion, also if the user deleted 民國 after 中華.
- To remove a phrase from the conversion, the host uses the mark for a removed phrase, as today.

**An added pair.** A row with `removed` 0 shows that the user wants the pair. If the pair has no use, the list shows it after the pairs with uses, as an own pair (`LIME_NEXT_OWN`).

### 10.3 How a pair comes back

| Action of the user | Result |
|---|---|
| Commits the first text and then the second text again | Nothing. The pair stays away, and the use does not count. A use in the waiting entries of the keyboard of iOS does not count in the app either. |
| Adds the pair by hand | The row gets `removed` 0 and the present time. The learned uses from before count again. The function also writes the row if none exists. |
| Uses the undo after a deletion | The same as adding by hand |

The owner decided this rule on 23 December 2026 for phrases: a removed text stays away until the user adds it again. The pairs have the same rule.

For a pair without a row, a pick writes nothing here. So the table has only pairs that the user deleted or added.

### 10.4 Functions

| Function | Effect |
|---|---|
| `lime_pair_remove(database, first, second, options, generation)` | Writes `removed` 1 with the present time |
| `lime_pair_allow(database, first, second, options, generation)` | Writes `removed` 0. Without `LIME_PAIR_ADDED`, it changes only a deleted pair. With this option, it always writes the row. |
| `lime_pair_clear(database, options, generation)` | Empties the list: removes the uses of all pairs and the added pairs. A deleted pair stays away, and nothing else is blocked. |
| `lime_pair_list(database, visit, context)` | Lists all pairs that the user used, added, or deleted |
| `lime_learn_pair(batch, first, second)` | Adds one use to a batch of the learning. Each text of a list counts, but a text of punctuation only makes no new pair. The use of a deleted pair has no effect. |

- The rules for the file, the wait, and `generation` are the same as in `lime_phrases.h`.
- `lime_model_next` in `model.h` reads the same table. DIME has no function to change it, because DIME has no action for the deletion.
- The words that `lime_model_next_typed` counts have the contexts `@>` and one or two characters, or the complete last commit without a Chinese character at its end. `lime_pair_clear` removes them too, because they are pairs of the user. The rows with other signs, for example the corrections of 智慧選字, stay.

**The move from LIME 6.** The conversion moves the uses of `related` into `ngram`. A user can also have pairs without a use: the user added them, or moved a supplied pair up. The conversion compares the table with the known supplied tables and finds these pairs. Each of them gets a row with `removed` 0 and the time 0, so each later decision wins. The report has their number as "own-pairs".

**Pairs that the user deleted in LIME 6.** The model can have such a pair, so the conversion writes a deletion with the time 0. It does this only if the list of the file is certain:

- All supplied rows come from one released list. A file that LIME 6 updated to a later list has the deleted pairs again, so it says nothing.
- Each missing pair left one gap in `_id`, and each other row of the range is in the list. A list of an unknown version does not pass this check.

The library has only the places of the supplied pairs, without their text. `lime_core` keeps the places of the deleted pairs in the key `lime_deleted`. The text comes from the model, at the conversion and after each `lime_model_renew`. A pair that the model does not have cannot appear, so it needs no row. A reset of the learning also removes these places.

### 10.5 Merge, backup, and restore

**Merge of two files.** For each pair:

| Target | Package | Result |
|---|---|---|
| No row | A row | The row of the package, with its time |
| A row | No row | The row of the target |
| Two rows | | The later time wins, for `removed` and `time` together. With equal times, the deletion wins. |

- A time that is not a number or that is not larger than 0 counts as older than each other time. A time over the limit of `phrase_time` becomes the limit.
- The merge of `related` comes after this step. It does not add a pair of the package that is deleted now. The rows of the target stay. The mark hides them, and their uses count again when the pair comes back.
- A learned pair without a row in `pair_decision` is no decision. If the package has a deletion of it, the pair is deleted, until the user adds it.

**Backup.** The table is a part of `lime.db`, so each backup has it without a new file in the package. **Restore** without a merge replaces the file, and with it the table.

**iOS.** The keyboard and the app have one `lime.db` each. `lime_learn_transfer` and `lime_learn_take` merge the two tables with the rule above, in both directions. Each row has its own time, so no entry in `learn_waiting` and no revision is necessary, and a repeated transfer changes nothing. After a reset or a restore, the keyboard first takes the new generation and deletes its rows up to the time of the reset. Then an old deletion does not come back.

### 10.6 Older versions

| Version | Behavior |
|---|---|
| Up to `v0.7.0`, the file | They open and write a file with this table. They keep it and do not read it. |
| Up to `v0.7.0`, the list | They show the deleted pair again. |
| Up to `v0.7.0`, a merge | They leave the table of the package out. The table of the target stays. |
| Up to `v0.7.0`, a reset | The rows stay in the file. The next reset with a later version deletes them. |
| `v0.8.0`, a file or a package without the table | No pair is deleted. |

The version of the tables does not change, so no old app refuses the file.

### 10.7 Tests

- Each row of the tables in 10.3, 10.5, and 10.6, with files that the released versions made
- The list with a deleted pair for each kind of result, for the same end, a shorter end, and a longer end
- 連打 and 智慧選字 give the same results with and without the table
- A stop of the process at each step of the merge and the transfer
- Random decisions in two files, with merges in both directions: both files have the same rows at the end, if no two times are equal

## 11. Open points

- **卡拉-OK.** The user learned the phrase 卡拉-OK. After 卡拉, the list shows -OK as a completion. If the user picks it, nothing counts. The reason is the sign at its start: `ngram` uses a text that starts with `@`, `~`, `*`, `+`, or `-` for internal data, and `uses::picked` refuses each such text. For a completion, only the complete phrase goes into the file, so the refusal is not necessary there. A next word with such a sign at its start would need another form in the file. The owner decided to keep the rule for now, because it protects the internal rows.
- **Texts with a reserved start.** A text that starts with `@`, `~`, `*`, `+`, `-`, or `!#e/` starts and ends no pair, for example +1 or @a. The reason is the same: `ngram` uses these starts for internal rows. The full-width signs ＋, ＊, and ＠ count. After `^^`, `$$`, or a text that starts with `^#`, no pair starts, because these are the marks for the start and the end of a sentence.
