# Key maps and text conversion

This document describes the fixed steps between a typed key and the output, and how to add a keyboard or a text conversion. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library.

## 1. Purpose

**The rule of the owner:** at user runtime, no word is screened or filtered. Only two changes are allowed:

1. The mapping of the keyboard keys before the search.
2. The conversion of the text for the application after the pick, for example 繁簡.

A **filter** in this document is one of these two changes. It knows nothing about the search.

| Filter | Kind | Where |
|---|---|---|
| Key maps of six keyboards | Key | [src/keys.rs](../src/keys.rs), inside 連打 and 快拼. All other searches have the key maps of the host. |
| 繁簡 | Text | `lime_han_convert_words` and the other functions of [lime_text.h](../include/lime_text.h) |
| Full-width characters | Text | The host |

**There is no filter for candidates, and nobody can add one.** lime-core screens no word while a user types. Only the user can remove a word. Section 5 has the two cases where a list leaves out a row. [ARCHITECTURE.md](ARCHITECTURE.md#12-the-user-decides-which-words-exist) has the rule.

## 2. The fixed steps

```mermaid
flowchart LR
    typed["typed keys"] --> kf["KEY FILTER"]
    kf --> search["search<br/>+ sources"]
    search --> pick["pick"]
    pick -->|"original text"| learn["learning, context"]
    pick --> tf["TEXT FILTER"]
    tf --> out["output"]
```

| Step | Does | Must not |
|---|---|---|
| Key filter | Gives the table key of each typed key | Read a table or a file |
| Search | Finds words. The sources are the tables, the model, the learned and added phrases, related words, and emoji. | Convert a text, or leave out a word because of its content |
| Pick | Takes the original text and its typed keys | Use the converted text |
| Text filter | Changes the text for the application | Change the keys or the learned text |

- **The order of the steps never changes.** A setting selects the keyboard or the 繁簡 conversion. It cannot move a step, and no setting leaves out a word.
- The keys for the selection and for the end of the input come before the key filter. They stay in the host.
- The candidate list shows the original text, also if the output is 簡體.
- Emoji and related words are **sources** and not filters, because they add candidates.

**The rule of the original text:** search, learning, and context use the original text and the table keys. So a user can change the keyboard or the 繁簡 setting and keeps all learned words. [DESIGN_HAN.md](DESIGN_HAN.md#2-the-rule-of-the-original-text) has the reasons for the text.

## 3. The keyboards

[src/keys.rs](../src/keys.rs) has six keyboards. The host gives the typed keys and the number of the keyboard to the session of [lime_ld.h](../include/lime_ld.h). A letter becomes lowercase.

| `Keyboard` in Rust | Constant | Map |
|---|---|---|
| `Standard` | `LIME_LD_KEYS_STANDARD` | 標準, 大易, and each other table with the digit row. Shifted digits and shifted symbols become the key without Shift, for example `#` to `3` and `<` to `,`. |
| `Eten` | `LIME_LD_KEYS_ETEN` | The keys of 倚天 41 become the keys of 標準 |
| `Symbols` | `LIME_LD_KEYS_SYMBOLS` | Only the shifted symbols. For 行列, where a shifted digit has another use. |
| `Plain` | `LIME_LD_KEYS_PLAIN` | No key changes. For the other tables, and for an external keyboard. |
| `Hsu` | `LIME_LD_KEYS_HSU` | 許氏. One key has one to three meanings. |
| `Eten26` | `LIME_LD_KEYS_ETEN26` | 倚天 26. One key has one or two meanings. |

- The number of keys does not change. So the `keys` and `cuts` of a result count typed keys, and the host needs no map for a pick.
- **Android and the iPhone give some shifted keys a different meaning:** 5 keys of 倚天 41, 15 keys of 許氏 and 倚天 26, and 7 keys of 行列 10. Each phone keeps the keys of LIME 6. `keys.rs` has the maps of LIME for Android.
- lime-core has no maps for old hardware keyboards, for example of the Milestone or the Desire Z.

```c
#include "lime_ld.h"

/* The host gives typed keys. The map is an option of the session. */
LimeResult open_eten(LimeUtf8 database, LimeLdRead read, void *table, LimeLd **session)
{
    LimeLdOptions options = {0};
    options.database = database;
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

## 4. Keyboards with several meanings for one key

On 許氏, `l` is ㄌ, ㄥ, or ㄦ. The keyboard has fewer keys than 注音 has symbols, so only the complete syllable shows the meaning.

- `Keyboard::meanings` gives the possible table keys of one typed key. The usual one is the first. It has no state and reads no table.
- [src/codes.rs](../src/codes.rs) tries the combinations key by key and drops a beginning that no code of the table has. So the search checks the table, and the map stays a pure function.
- The rule for tones is in the search, because only a complete reading shows if a key is a tone.
- One typed key is exactly one table key in each reading. So a pick can take the keys of its code and leave the rest. `code` of a result has the reading.

| Rejected | Why |
|---|---|
| A list of all readings before the search | It grows with each key. Eight keys on 許氏 can have 6,561 readings. |
| One syllable by the rules of 注音, as in KeyKey | It cannot search while the syllable is not complete |
| The map asks the table | Then it needs a database, and it gives other results for each table |
| Modules of the user | A module could break the order of the steps, and it would see each typed key |

## 5. Rows that a list leaves out

The search leaves out a row in two cases. Neither case looks at the meaning of a word. This is the complete list, and a new case is not allowed.

**Emoji that the device cannot draw.** `lime_emoji_filter` in [src/emoji.rs](../src/emoji.rs) asks the host for each emoji and keeps the answers. Without this step, the user sees an empty box. It never sees a word. [DESIGN_EMOJI.md](DESIGN_EMOJI.md#5-can-this-device-show-it) describes it.

**Phrases and pairs that the user removed.** The 連打 search leaves out a phrase that the user removed. This is a part of the search, because the search must also not build the phrase from its parts. 智慧選字 does the same for whole words in its graph, and 聯想字 does it for its list, also for a pair that the user deleted. The user decides each such text and can take the decision back. [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#6-forced-learning-and-blocked-phrases) describes it.

**聯想字 has no gap.** It learns and lists each text, also with a reserved start, for example @home, with a line break, and with each length. It refuses only a text that the file cannot keep, for example one with a NUL, and the host gets an error for it. [DESIGN_NEXT_WORD_ANY_TEXT.md](DESIGN_NEXT_WORD_ANY_TEXT.md) has the form in the file.

**Both cases run before the limit of a list.** Otherwise a list for eight emoji shows only five if the device cannot show three of them.

## 6. The text filters

| Order | Filter | Where |
|---:|---|---|
| 1 | 繁簡 | `lime_han_convert_words`, `lime_han_convert_words_utf16` (with words), or `lime_han_convert`, `lime_han_convert_utf16` (single characters) |
| 2 | Full-width characters | The host |

- The filters run for the picked text, for the automatic text, and for the text of the voice input. They do not run for picked English words.
- After an error, the host sends the original text.
- A text filter can change the length. The host never calculates typed keys from the new text.

[DESIGN_HAN.md](DESIGN_HAN.md#4-c-interface) has an example.

## 7. How to add a keyboard or a text conversion

1. **Find its step.** It maps typed keys before the search, or it converts the text after the pick. Nothing else can be added here. If it adds a candidate, it is a source.
2. **Write a pure function.** The same input gives the same output. No state, no file, no lock.
3. **Keep the rule of the original text.** The addition must not change what is found or learned.
4. **Give it a fixed place** in the diagram of section 2, and write down the order if the step has several conversions.
5. **An error changes nothing.** The host goes on with the input of the function.
6. **Add the C function** to `lime_text.h` if it needs no file. Add new constants at the end of their list.
7. **Make one list of test cases** for all hosts: input, setting, expected output. Compare with the old code of each host, and list each difference that is wanted.

**Example: a new keyboard with one meaning for each key.** Add a map and a value of `Keyboard` in `src/keys.rs`, a constant after `LIME_LD_KEYS_ETEN26` in `lime_ld.h`, and the number in `src/ld_ffi.rs`. The test `each_key_gives_one_key` must have the new map. A keyboard with several meanings for a key also needs a list like `HSU`.

## 8. Limits

- Only 連打 and 快拼 use the key maps of lime-core. Each host has its own maps for the other searches.
- A key map cannot see if a key came from the screen or from a hardware keyboard. The host selects `LIME_LD_KEYS_PLAIN` for a hardware keyboard that gives the table keys.

## 9. Tests

| Filter | Tests |
|---|---|
| Key maps | In [src/keys.rs](../src/keys.rs): each key gives one key, and examples. In [src/ld_ffi/tests.rs](../src/ld_ffi/tests.rs): `the_keyboard_changes_the_typed_keys`. In [src/continuous/tests.rs](../src/continuous/tests.rs): the readings of 許氏 and 倚天 26. |
| Emoji | [DESIGN_EMOJI.md](DESIGN_EMOJI.md#12-tests) |
| Phrases that the user removed | In [src/ld_ffi/tests.rs](../src/ld_ffi/tests.rs): `a_removed_phrase_does_not_come_back` |
| 繁簡 | [DESIGN_HAN.md](DESIGN_HAN.md#9-tests) |
