# 智慧選字 and 智慧組詞

This document describes how lime-core selects characters and phrases with the language model, and how it learns from the user. [ARCHITECTURE.md](ARCHITECTURE.md) has the rules of the owner and the structure of the library. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md) has the rule for each count, with its measurements.

## 1. Purpose

One code of an input method often has several characters. 智慧選字 uses the text before, the frequency of the words, and the earlier choices of the user to select the correct one.

| Name for the user | Product | What it does |
|---|---|---|
| 智慧選字 | DIME | The user types complete codes. lime-core converts the whole text again after each code. The user can correct each character before the text goes to the application. |
| 智慧組詞 | LIME | An option of 連打: lime-core also joins known words to a new phrase |
| Forced learning (加入詞庫) | DIME, LIME | The user adds a phrase |
| Blocked phrase | LIME | The user removes a phrase, and it stays away. See [section 6](#6-forced-learning-and-blocked-phrases). |

- LIME does not use the graph of this document for a composition. It uses the same search and the same scores inside [連打](DESIGN_LD_QP.md). [DESIGN_ONE_ENGINE.md](DESIGN_ONE_ENGINE.md) describes the common search.
- The C functions of `model.h`, `selection.h`, and `session.h` exist only in a Windows build. The Rust code compiles for each system.
- DIME has two other modes, 手動選字 and 聯想預選. DIME does them itself. Its document [重碼選字方式與共用詞庫設計](https://github.com/jrywu/DIME/blob/master/docs/SMART_SELECTION.md) (Chinese) describes the modes for the user. [PHRASE_SOURCES.md](https://github.com/jrywu/DIME/blob/master/docs/PHRASE_SOURCES.md) (Chinese) describes the sources of the words.

## 2. The data

All words, pairs, readings, and choices are rows of one table, `ngram`. The key is `context` and `word` together.

| Column | Content | Owner |
|---|---|---|
| `context` | What comes before the word, see below | |
| `word` | The text | |
| `basescore` | The probability as a logarithm (base 10). NULL: no supplied row, only the user has it. | The supplier |
| `userscore` | The number of uses by the user, at most 1,000,000 | The user |
| `customorder` | With an empty context: the import order of `Phrase.cin`. With an `@` context: a mark of the user. | The user |

**The contexts**

| `context` | Meaning of the row | Example |
|---|---|---|
| Empty | A word | 天氣 |
| A word | The next word after it | 發展, then 人工智慧 |
| `~` and a character | The next character after it, from a second source | `~天`, then 氣 |
| `@` and keys | A word with this reading, or a choice of the user for these keys | `@wu0 fu4`, 天氣 |
| A word, and `@`, keys, `:`, word as the `word` | A choice for these keys after this word | |
| `*`, `+`, `!` and keys | Choices of 二碼模式, [section 7](#7-二碼模式) | |
| `^^` and `$$` | How often a word starts or ends a sentence, if the model has such rows | |
| `@#`, a table, `/`, and a code | The uses of a word in the list of this code | `@#cj/a`, 日 |
| The same, a space, and the prefix of the table again | The correction of one character in 智慧選字, in a table whose prefix is its full name | `@#cj5/ab #cj5/`, 曰 |

The keys of each table start with a prefix, for example `#d/` for 大易. 注音 has none. Without the prefixes, a choice in one input method would change another one with the same keys. The [README](../README.md#phrases-of-the-user) has the list.

**The marks in `customorder`** (only with an `@` context)

| Mark | Meaning | Function |
|---|---|---|
| -1, or a positive number from an old trial version | Added by the user | `lime_model_phrase_add`, `lime_phrase_add` |
| -2 | Blocked by the user | `lime_phrase_block` |
| -3 | Added, but a newer choice for the same keys replaced it in 二碼模式 | Written by the learning |

## 3. One key press in DIME

```mermaid
sequenceDiagram
    actor User
    participant DIME
    participant Core as lime-core
    participant DB as lime.db

    User->>DIME: completes a code
    DIME->>DIME: read the candidates from its table
    DIME->>Core: lime_session_edit (Insert)
    DIME->>Core: lime_session_recalculate (graph, units, text before)
    Core->>DB: read words, pairs, readings
    Core-->>DIME: number of layers
    DIME->>Core: lime_graph_apply
    Core-->>DIME: selected candidate of each unit, ends of phrases
    DIME->>User: show the text in the application, not yet final
    opt the user corrects
        User->>DIME: opens the list at the cursor
        DIME->>Core: lime_graph_menu
        Core-->>DIME: phrases and characters
        User->>DIME: selects an entry
        DIME->>Core: lime_session_edit (Choose)
        Note over Core: the units are locked
        DIME->>Core: lime_session_recalculate
    end
    User->>DIME: accepts the text
    DIME->>DIME: write the text into the application
    DIME->>Core: lime_graph_learning, then lime_model_learn
    Core->>DB: one transaction
```

- A **unit** is one code with its candidates. Its candidates come from the host, so a table of the user works too.
- The host keeps the units. `lime_session_edit` gets a private copy and returns the change.
- The host checks if it can read the text before the composition. It gives an empty text for a password field.
- The length of the composition is a setting of the host. If the text is too long, the host asks `lime_graph_first` for the length of the first phrase and sends this part.

## 4. The graph

`Graph` in [src/selection.rs](../src/selection.rs) has one **layer** for each unit. A layer has all **paths** that end at this unit. A path is one word, its score, and the best path before it. The first design comes from the Manjusri framework of Yahoo! KeyKey (see [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)).

```mermaid
flowchart LR
    B["text before<br/>up to 8 characters"] --> L1
    subgraph L1["layer 1"]
        a["今"]
        b["金"]
    end
    subgraph L2["layer 2"]
        c["天"]
        d["今天"]
    end
    subgraph L3["layer 3"]
        e["氣"]
        f["天氣"]
    end
    a --> c
    a --> f
    b --> c
    b --> f
    B --> d
    c --> e
    d --> e
```

### 4.1 Build

1. The last characters before the composition, at most eight Chinese ones, make the first layers. They are fixed.
2. Each new unit adds one layer. The earlier layers stay. So a new key does only the work for one unit.
3. For each candidate with one character, the graph adds a path.
4. For each word of the model that ends here, the graph adds a path. A word has at most eight characters. Each of its characters must be a candidate of its unit.
5. For the keys of the last one to eight units, the graph adds the readings and the choices of the user.
6. A change in the middle (`resetGraph`) starts the graph again.

A locked unit has only the selected candidate. A phrase boundary of the user stops all words that would cross it.

The `Model` keeps the rows that the graph read, because the next key needs most of them again. They use about 2 MB, and at most about 5 MB. A change of the data clears them.

### 4.2 Score

The best path has the largest sum. The numbers are logarithms, so a sum is a product of probabilities.

| Case | Value |
|---|---|
| A word | `basescore` + log10(1 + 30 × uses) |
| A word that only the user has | -6 in place of `basescore` |
| A character that the model does not have | -10 |
| A word after another word | The larger one of the pair and of the word alone. The word alone gets the backoff of the word before. |
| Backoff | log10 of the probability that no known pair takes, at least 0.001 |
| A pair that the user taught | -0.1 / uses |
| A word with the supplied reading of these keys | + 0.75 |
| A phrase that the user selected for these keys | -0.6 / uses |
| One character that the user selected for these keys, in 注音 and 二碼 | `basescore` + the smaller one of 0.3 × uses and log10(1 + 30 × uses) |
| The same character after the word that was before it | -1.0 / uses |
| One character that the user selected for these keys, in 行列 and 倉頡 | -2.5 / uses |
| The same character after the word that was before it | -0.1 / uses, as each pair that the user taught |
| A phrase that the user added for these keys | The score of the model, and at least -2.5 |
| In 二碼模式, a text that the user sent without a selection | The score of the model + log10(1 + uses), with at most 4 uses |

- **Rare readings.** The host can give the share of each reading of a character. The share is a deduction, and a choice of the user removes it. [DESIGN_ONE_ENGINE.md](DESIGN_ONE_ENGINE.md#31-the-share-of-a-reading) has the rule. The [spoken tones of 一 and 不](DESIGN_ONE_ENGINE.md#32-the-spoken-tones-of-一-and-不) have no deduction.
- **A corrected character in 注音 and 二碼** has a small effect, because many characters have the same reading. The text around the character decides. One accidental choice then changes little.
- **Equal scores** keep the order of the table, because the first path stays.
- **No evidence, no change.** If no word of several characters and no pair ends at a unit, and the user never selected the character, the first candidate of the table stays. So a user who knows the order of a table is not surprised.

**Why a use has the factor 30:** one correction of a phrase must be visible at once, but a wrong one must not win for ever. The logarithm makes each further use smaller.

### 4.3 The menu

`lime_graph_menu` gives the list at the cursor: the phrases that contain this unit, and then all candidates of the unit. Longer phrases come first. The field `phonetic` of `Buffer` selects one of two orders:

| | With 4 in `phonetic`: a fixed order | Without 4 |
|---|---|---|
| Phrases of the same length | The order of the supplied model | The order of their score with the learning |
| Characters | The order of the table | The order of the table. In 二碼模式, the scores give the order, and a punctuation mark stays in front. |
| A phrase that only the user has | At the end, after the characters | With the other phrases |

DIME uses the fixed order, so no candidate of a list ever moves. The learning changes only the selected text.

The menu needs a graph without the locked choices, so it makes a new one. In 二碼模式, `lime_graph_current_menu` takes the graph of the text if that is possible. If it returns 0, call `lime_graph_menu`.

## 5. Learning

### 5.1 What is saved, and when

| Event | DIME | LIME |
|---|---|---|
| The user moves in a list, types, or cancels | Nothing | Nothing |
| The user corrects a phrase and accepts the text | The phrase, its keys, and the pair with the word before | |
| The user accepts the text without a correction | Nothing. In 二碼模式, a weaker record. | |
| Several picks in one input of 連打 | | The phrase: one use |
| The user selects a character from a list of 倉頡 | One use for this row, for a phone that gets the backup. The list does not move. | The phones count each table |
| The user adds a phrase | The mark -1, and one use if the host asks for it | The same |
| The user removes a phrase | The mark goes away | The mark -2 |
| The score of a character, a related pair | | LIME for the phones counts them as LIME 6. See [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md#2-which-actions-teach). |

LIME has [its own learning functions](DESIGN_LD_QP.md#5-learning).

### 5.2 DIME: one transaction

1. `lime_graph_learning` with the kind 0 gives the corrected phrases without keys. All input methods share them.
2. The kind 1 gives the choices for the keys, and the pairs with the word before.
3. `lime_model_learn` writes all of them in one transaction. The first `wordCount` pairs are those of step 1.

A new choice for the same keys sets the uses of the other words with these keys to 0. So one correction is sufficient, also after many uses of the old word.

In 二碼模式, the function deletes the earlier choices for the same keys if they have other characters. The row of an added phrase stays, with the mark -3.

The write can wait one second for another process. A read waits only 30 milliseconds. So the host learns in a worker, and it gives the `generation` that it saw at the start of the composition. After a restore, the number is different, and the function writes nothing.

### 5.3 智慧組詞 in LIME

The field `build` of `LimeLdOptions` is this setting.

- **0:** the list has only phrases that the table, the model, or the learning has.
- **1:** lime-core also joins words with the same scores as in section 4. The list has at most ten such results for all keys, after the known phrases. They have the source `LIME_LD_BUILT`. A pick can teach the phrase.

## 6. Forced learning and blocked phrases

**Add.** The user marks two to eight characters of the text and adds them as a phrase. Each character has its key. A punctuation mark is not permitted.

- The phrase gets the mark -1. The model does not need to know it.
- In 智慧選字, the mark counts for these keys. In 連打, it counts for the text, whatever the keys are.
- The added phrase has a strong place, but not always the first one. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md#2-which-actions-teach) has the measurement.
- With `LIME_PHRASE_COUNT_USE` or `PhraseOption::CountUse`, the text also gets one use.
- The function returns the state before. For an undo, call the remove function only if this state was "none".

**Block (LIME only).** `lime_phrase_block` writes the mark -2.

- The 連打 search does not give the text, for all keys. It also does not build it from its parts. The blocked text can still be the start of a longer phrase.
- 智慧選字 does not give it either, in the text and in the menu. The user can still get the same characters one by one.
- The learning never counts a use of it.
- Only `lime_phrase_add` brings it back. No function restores the state before the removal, so the earlier number of uses is lost.
- `lime_phrase_state` gives `LIME_PHRASE_BLOCKED` for it. `LIME_PHRASE_RESERVED` is a second name of the same number.
- A single character is never hidden, because the table has it.

**The marks in a merge between LIME and DIME.** The marks go in both directions. If the two sides have different decisions about one phrase, the newer decision wins.

- The table `phrase_time` has the time of the last decision about each phrase: an addition or a removal. A decision without a time comes from an earlier version and counts as older. If both sides have no time or the same time, the removal wins.
- A decision in the same second as the last one, or after a time in the future, gets the next second after it. Thus a backup from a computer with a wrong clock wins one time at most.
- On the iPhone, both files have the times. A change of the keyboard goes to the app with its own time, and a new file of the app gets the times of the keyboard. After a reset, the times go away in both files.
- DIME has no function that writes the mark -2. It can get the mark only with a merge.

## 7. 二碼模式

The user types the first and the last key of a 大易 code, and the second key converts at once. [LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md) has the rules for the user. The parts in lime-core are:

| Part | Function |
|---|---|
| The characters of a two-key code, from the column `code3r` | `lime_model_dayi2_rows`, or `lime_dayi2_table_rows` for rows in memory |
| The meaning of each key | `lime_dayi2_key`. It has no state. The host gives the state and does the action. |
| The punctuation mark of a code | `lime_dayi2_mark` |

Differences in the graph (bit 8 of `Input::kind`):

- One code has many characters, so their order in the table says little. The score selects the text. The menu of DIME keeps the order of the table.
- A selection teaches at once, and not at the end (kind 2 of `lime_graph_learning`).
- Text that the user sends without a selection teaches a little (kind 3, the context `+`).
- The choices have their own contexts, so they do not change the other modes. If the user selected each character of a phrase, all modes share it.

## 8. Example

The host has at least one unit in `inputs`, and `before` has the text before the composition. The model is open.

```cpp
#include "selection.h"
using namespace LimeStore;

struct Unit { unsigned selected; int end; };

static void applied(void* context, size_t position, unsigned selected, int end)
{
    Unit* units = static_cast<Unit*>(context);
    units[position].selected = selected;
    units[position].end = end;
}

// Returns false if the text must stay as the table gives it.
bool Convert(Model* model, Graph* graph, const Input* inputs, size_t count, Text before, State& state, Unit* units)
{
    Buffer buffer = {inputs, count, before, count - 1, 1 /* phonetic */};
    Source source = {model, nullptr, nullptr, nullptr};
    if (!lime_session_recalculate(graph, source, buffer, &state)) return false;
    return lime_graph_apply(graph, units, applied) != 0;
}
```

Keep the `Graph` and the `State` for the next key of the same composition. Release the graph with `lime_graph_free` and start a new one after a change in the middle.

## 9. Rules for the host

1. Keep the `Model` open during a composition. Use one thread at a time for one `Model` and its graphs.
2. An app container opens the installed file with `readOnly`. Then nothing can be learned.
3. Do not read the text before a password field, and do not learn there. The library cannot see the field.
4. Learn only after the application has the text. `lime_session_begin` gives a number for each edit, and `lime_session_finish` accepts it one time. So a repeated message does not teach two times.
5. After an error, use the order of the table. `lime_model_valid` tells if the model can still be used.
6. Give the original text to the learning, and not the text after the [繁簡 conversion](DESIGN_HAN.md).
7. Positions of the application are UTF-16 code units. Positions of the graph are units. Use the operations `Caret` and `Trailing` of `lime_session_edit` to convert them.

## 10. Differences between DIME and LIME

| | 智慧選字 in DIME | 連打 with 智慧組詞 in LIME |
|---|---|---|
| End of a code | The user ends each code | lime-core finds the ends |
| Text before the input | Up to eight characters count | Up to eight characters count, if the app gives them |
| Result | One text, corrected in place | A list, and the user picks from the front |
| Data | `lime.db` | `lime.db` |
| Learns | Corrections | Picks that are not the first result. New phrases of two to four characters. |
| Choices for keys | Yes | No, only for the text |
| Blocked phrases | A phrase that came with a merge is not offered | Yes |

## 11. Reasons

| Choice | Reason | Rejected |
|---|---|---|
| Words as the key of the learning, and not places in a list | A new table changes the places. All input methods share the words. | Number of the candidate |
| A complete new calculation of the best path after each unit | A later character can correct an earlier one, for example 金 to 今 | A decision for each character at once |
| Learn only after a correction | Each automatic text would make the errors of the model stronger | Learn each text |
| The user data in other columns than the supplied data | A new model replaces only `basescore` | Two tables, with a join in each search |
| Reads and learning use the `generation` | A list or a waiting write from before a restore cannot damage the restored data | A lock over the complete composition |

## 12. Limits

- The model does not know a new name. The first input needs a correction or an added phrase.
- A word has at most eight characters.
- The numbers of section 4.2 are constants in the code. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md#9-measurements) has the measurements.
- A learned score has no upper limit except the 1,000,000 uses.

## 13. Tests

| File | Content |
|---|---|
| [src/selection/tests.rs](../src/selection/tests.rs) | Paths, scores, readings, menu, learning, 二碼模式 |
| [src/session.rs](../src/session.rs) | The edits and the cursor |
| [src/model/tests.rs](../src/model/tests.rs) | The store, the first copy, old versions, locks |
| [src/phrases/tests.rs](../src/phrases/tests.rs), [src/phrases_ffi/tests.rs](../src/phrases_ffi/tests.rs) | Added and blocked phrases |
| [src/dayi2/tests.rs](../src/dayi2/tests.rs) | The keys of 二碼模式 |

The graph tests run on Windows, Linux, macOS, Android, and the simulator of iOS. DIME has more tests with its real model.
