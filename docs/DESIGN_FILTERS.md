# Filters for keys, candidates, and text

This document describes the fixed steps between a typed key and the output, and how to add a filter. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library.

## 1. Purpose and state

A **filter** changes the data between two steps and knows nothing about the search. A pre-filter works on the typed keys. A post-filter works on the candidates or on the text for the application.

| Filter | Kind | State |
|---|---|---|
| Key maps for 標準, 倚天 41, and tables without digits, **only inside 連打** (`src/keys.rs`) | Key | Released in `v0.4.0` |
| Key filter for all searches: 標準, 倚天, 許氏, 倚天 26, 大易, 行列 | Key | **Designed, not built** |
| "Can this device show the emoji?" (`lime_emoji_filter`) | Candidate | Finished on the branch `jrywu/lime-text`, not in a tag. Under review. It comes after v0.5.0. |
| Blocked phrases in 連打 | Candidate, inside the search | Released in `v0.4.0` |
| Blocked phrases in 智慧選字 | Candidate, inside the graph | On the branch `jrywu/lime7-quick`, after v0.5.0 |
| A filter for words, for example Big5 in DIME | Candidate | Open decision. DIME has its own filter for its tables. |
| 繁簡 (`lime_han_convert`) | Text | Finished on the branch `jrywu/lime-text`, not in a tag. Under review. It comes after v0.5.0. |
| Full-width characters | Text | Stays in the hosts |

No host uses one of the new functions yet.

## 2. The fixed steps

```mermaid
flowchart LR
    typed["typed keys"] --> kf["KEY FILTER"]
    kf --> search["search<br/>+ sources"]
    search --> cf["CANDIDATE FILTER"]
    cf --> pick["pick"]
    pick -->|"original text"| learn["learning, context"]
    pick --> tf["TEXT FILTER"]
    tf --> out["output"]
```

| Step | Does | Must not |
|---|---|---|
| Key filter | Gives the table key of each typed key | Read a table or a file |
| Search | Finds words. The sources are the tables, the model, the learned and added phrases, related words, and emoji. | Convert a text |
| Candidate filter | Leaves out a candidate, or marks it | Change a text, add a candidate, change the order |
| Pick | Takes the original text and its typed keys | Use the converted text |
| Text filter | Changes the text for the application | Change the keys or the learned text |

- **The order never changes.** A setting switches a filter on or off. It cannot move it.
- The keys for the selection and for the end of the input come before the key filter. They stay in the host.
- Emoji and related words are **sources** and not filters, because they add candidates.

**The rule of the original text:** search, learning, and context use the original text and the table keys. So a user can change the keyboard or the 繁簡 setting and keeps all learned words. [DESIGN_HAN.md](DESIGN_HAN.md#2-the-rule-of-the-original-text) has the reasons for the text.

## 3. The key maps that exist

[src/keys.rs](../src/keys.rs) has three maps. **One typed key always gives exactly one table key**, and a letter becomes lowercase.

| `Keyboard` in Rust | Constant in [lime_ld.h](../include/lime_ld.h) | Map |
|---|---|---|
| `Standard` | `LIME_LD_KEYS_STANDARD` | Shifted digits and shifted symbols become the key without Shift, for example `#` to `3` and `<` to `,` |
| `Eten` | `LIME_LD_KEYS_ETEN` | The keys of 倚天 41 become the keys of 標準 |
| `Symbols` | `LIME_LD_KEYS_SYMBOLS` | Only the shifted symbols. For 行列, where a shifted digit has another use. |

What this module really does:

- It works **only inside `lime_ld_search` and `lime_ld_results`**. The host gives the typed keys and the number of the keyboard in `LimeLdOptions`. No C function gives the mapped keys to the host.
- `LIME_LD_KEYS_STANDARD` is also correct for 大易 and for each other table that uses the digit row.
- The number of keys does not change. So the `keys` and `cuts` of a result count typed keys, and the host needs no map for a pick.
- 許氏 and 倚天 26 are not here, because one key has several meanings there. `lime_ld_open` has no number for them.
- The maps are those of LIME for Android. The iPhone handles five keys of 倚天 41 in another way today.

```c
#include "lime_ld.h"

/* The host gives typed keys. The map is an option of the session. */
LimeResult open_eten(LimeUtf8 model, LimeUtf8 learning, LimeLdRead read, void *table, LimeLd **session)
{
    LimeLdOptions options = {0};
    options.model = model;
    options.learning = learning;
    options.phonetic = 1;
    options.keyboard = LIME_LD_KEYS_ETEN;
    options.build = 1;
    options.longest_code = 4;     /* the host reads these two numbers from its table */
    options.longest_code3r = 3;
    options.read = read;
    options.context = table;
    return lime_ld_open(&options, session);
}
```

All other searches of LIME and DIME have their own key maps in the host.

## 4. The key filter (designed)

**Nothing of this section exists in the code.** [Section 4.4 of LIME_CORE_EMOJI_FILTERS.md](LIME_CORE_EMOJI_FILTERS.md#44-key-filter) has the proposed function and its exact rules. This section explains the idea.

### 4.1 The keyboards

| Keyboard | Meanings of one typed key | Depends on the place of the key |
|---|---|---|
| 標準, 大易, 行列 | 1 | No |
| 倚天 (41 keys) | 1 | No |
| 倚天 26 | 1 or 2 | Yes |
| 許氏 | 1 to 3 | Yes |

On 許氏, `l` is ㄌ, ㄥ, or ㄦ. The keyboard has fewer keys than 注音 has symbols, so only the complete syllable shows the meaning.

### 4.2 The result

The filter gets the complete input and gives **the possible table keys of each typed key**, at most three, with the usual one first. It has no state and reads no table.

```mermaid
flowchart LR
    subgraph typed["typed on 許氏"]
        k1["key 1"]
        k2["key 2"]
    end
    subgraph result["result of the filter"]
        a["1 to 3 table keys"]
        b["1 to 3 table keys"]
    end
    k1 --> a
    k2 --> b
    a --> s["search: tries the combinations<br/>and drops a beginning<br/>that no code has"]
    b --> s
```

- **The search checks the table**, and not the filter. So the filter stays a pure function that a small list of cases can test.
- **The rule for tones stays in the search**, because only a complete reading shows if a key is a tone.
- The host also needs the possible keys for the display, for example (ㄗ/ㄟ).
- One typed key is still exactly one table key in each reading. So a pick can take the keys of its code and leave the rest. Today, a pick on these two keyboards takes all typed keys.

### 4.3 Rejected

| Way | Why not |
|---|---|
| A list of all readings | It grows with each key. Eight keys on 許氏 can have 6,561 readings. |
| One syllable by the rules of 注音, as in KeyKey | It cannot search while the syllable is still open, and the results of LIME would change |
| The filter asks the table | Then it needs a database, and it gives other results for each table |
| Modules of the user | A module could break the order of the steps, and it would see each typed key |

### 4.4 Order of the work

1. The keyboards with one meaning: 標準, 倚天, 大易, 行列. The results must not change.
2. 許氏 and 倚天 26. The candidates and their order must not change.
3. The typed keys of a pick on 許氏 and 倚天 26. Only here does the result change.
4. 連打 for these two keyboards, if the owner decides for it.

## 5. The candidate filters

**Emoji.** `lime_emoji_filter` asks the host for each emoji and keeps the answers. [DESIGN_EMOJI.md](DESIGN_EMOJI.md#5-can-this-device-show-it) describes it.

**Blocked phrases.** The 連打 search leaves out a phrase that the user removed. This is a part of the search and not a separate step, because the search must also not build the phrase from its parts. 智慧選字 does the same for whole words in its graph (branch `jrywu/lime7-quick`). [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#6-forced-learning-and-blocked-phrases) describes it.

**A filter must run before the limit of a list.** Otherwise a list for eight emoji shows only five if the device cannot show three of them.

**Words.** `lime_ld_results` gives the complete list, so LIME can leave out a word itself. 智慧選字 is different: it builds a text, and a filter after it comes too late. Such a filter must be inside the graph. It is not built, and DIME must first check if it is necessary.

## 6. The text filters

| Order | Filter | Where |
|---:|---|---|
| 1 | 繁簡 | `lime_han_convert`, `lime_han_convert_utf16` |
| 2 | Full-width characters | The host |

- The filters run for the picked text, for the automatic text, and for the text of the voice input. They do not run for picked English words.
- After an error, the host sends the original text.
- A text filter can change the length. The host never calculates typed keys from the new text.

[DESIGN_HAN.md](DESIGN_HAN.md#4-c-interface) has an example.

## 7. How to add a filter

1. **Find its step.** If it adds a candidate, it is a source and not a filter. If it needs a table or a file of the user, it belongs to the search.
2. **Write a pure function.** The same input gives the same output. No state, no file, no lock. An answer that only the host knows comes by a callback, as in `lime_emoji_filter`.
3. **Keep the rule of the original text.** A new filter must not change what is learned.
4. **Give it a fixed place** in the diagram of section 2, and write down the order if the step has several filters.
5. **An error changes nothing.** The host goes on with the input of the filter.
6. **Add the C function** to `lime_text.h` if it needs no file. Add new constants at the end of their list.
7. **Make one list of test cases** for all hosts: input, setting, expected output. Compare with the old code of each host, and list each difference that is wanted.
8. **Give it a switch in the host** that is off at first. The old code stays until the new one has run on a real device.

**Example: a new keyboard with one meaning for each key.** Add a map and a value of `Keyboard` in `src/keys.rs`, a constant after `LIME_LD_KEYS_SYMBOLS` in `lime_ld.h`, and the number in `src/ld_ffi.rs`. The test `each_key_gives_one_key` must have the new map. A keyboard with several meanings for a key cannot use this module.

## 8. Open decisions

These decisions belong to the owner, except where the table says something else. [The complete list](LIME_CORE_EMOJI_FILTERS.md#8-decisions) has the recommendations.

| Question | Number in the list |
|---|---:|
| The shifted keys that Android and the iPhone handle in different ways | 6 |
| Show 簡體 in the candidate list | 8 |
| 連打 for 許氏 and 倚天 26 | 9 |
| The maps of old hardware keyboards | 10 |
| A filter for words inside 智慧選字 (DIME checks it first) | 12 |
| 簡 to 繁 on the iPhone | 13 |

## 9. Limits

- Until the key filter exists, each host has its own maps for all searches except 連打, and they can differ.
- A key map cannot see if a key came from the screen or from a hardware keyboard. The design has a parameter for it.

## 10. Tests

| Filter | Tests |
|---|---|
| Key maps | In [src/keys.rs](../src/keys.rs): each key gives one key, and examples. In [src/ld_ffi/tests.rs](../src/ld_ffi/tests.rs): `the_keyboard_changes_the_typed_keys`. |
| Emoji | [DESIGN_EMOJI.md](DESIGN_EMOJI.md#12-tests) |
| Blocked phrases | In [src/ld_ffi/tests.rs](../src/ld_ffi/tests.rs): `a_removed_phrase_does_not_come_back` |
| 繁簡 | [DESIGN_HAN.md](DESIGN_HAN.md#9-tests) |
| Key filter | [Designed steps](LIME_CORE_EMOJI_FILTERS.md#7-steps-and-tests), not built |
