# Emoji

This document describes the emoji in lime-core: the data, the search, and the work that stays in the host. [ARCHITECTURE.md](ARCHITECTURE.md) has the structure of the library.

## 1. Purpose

The user types 飛機 and gets ✈️ among the candidates. LIME also has a panel with groups, a search field, and the recent emoji. lime-core has one search and one set of data for all hosts.

- LIME uses the functions of [lime_emoji.h](../include/lime_emoji.h) with the data file.
- DIME uses the same search with the rows of `lime.db`, and it counts the uses with two functions of [model.h](../include/model.h). [Section 7](#7-emoji-in-dime) describes the differences.

## 2. Who does what

```mermaid
flowchart LR
    subgraph host["Host"]
        file["emoji.bin<br/>in the application"]
        font["Can this device<br/>show it?"]
        used["emoji_user<br/>in lime.db"]
        ui["candidate bar, panel"]
    end
    subgraph core["lime-core"]
        open["lime_emoji_open<br/>checks the data"]
        filter["lime_emoji_filter"]
        recent["lime_emoji_set_used"]
        search["lime_emoji_search<br/>lime_emoji_group<br/>lime_emoji_recent"]
    end
    file -->|bytes| open
    font -->|"yes or no for each emoji"| filter
    used -->|"last uses"| recent
    open --> search
    filter --> search
    recent --> search
    search -->|"complete list"| ui
    ui -->|"a pick: the host writes"| used
```

| lime-core | Host |
|---|---|
| Names, search words, groups, order | The place in the candidate list |
| Search rules | The text of the search and the limit |
| Leaves out what the device cannot show | Knows what the device can show |
| Sorts by the last use | Saves the uses |
| | Panel, drawing, first emoji of an empty recent page |

The functions of `lime_emoji.h` open no file and no database. So they work in each build and each process, also in an app container.

## 3. The data

[src/emoji/emoji.bin](../src/emoji/emoji.bin) has all 1,914 emoji of Unicode Emoji 17.0 without skin tones. Each one has a group, a version, and a name in English and in 繁體中文. An index has the search words of both languages.

| Part of the file | Content |
|---|---|
| Head | The mark `LIMEEMOJ`, the format, the data version, the sizes, a checksum |
| Rows | The emoji in the order of Unicode |
| Words | The search words, sorted, without case and accents, and with 台 for 臺 and 秘 for 祕. Each word has its rows. |
| Text | UTF-8 |
| Notice | The copyright lines |

[scripts/build_emoji_data.py](../scripts/build_emoji_data.py) makes the file, and its header describes each field. It checks the SHA-256 of its sources. The same input always gives the same bytes. The [README](../README.md#emoji) has the commands and the SHA-256 of the result.

- `lime_emoji_open` checks the size, the checksum, and each place and text one time. After that, no function can read outside the data.
- The checksum finds a damaged file. It does not protect against an attack. The file is a part of the installed application, so this is sufficient.
- A newer format gives `LIME_NEWER`. New emoji in the same format need no new library.

### 3.1 Licenses

| Source | Data | License |
|---|---|---|
| Unicode `emoji-test.txt` 17.0 | Emoji, order, groups, versions | Unicode License v3 |
| emojibase-data 17.0.0 | Names and search words, from Unicode CLDR | MIT, and Unicode License v3 |

**An application that contains the file must show both license texts.** They are in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md#emoji-data).

### 3.2 How the host gives the bytes

| Host | Way | Copy in memory |
|---|---|---|
| Android | An asset without compression, mapped with `FileChannel.map` | No |
| iPhone | A file of the keyboard, as mapped `NSData` | No |
| Windows | A resource, with `LockResource` | No |
| DIME | No file. `lime_model_emoji_open` makes the session from the table `emoji_data` of `lime.db`. | Yes, 281 KB |

- The library does not contain the file, because not each program needs it. The bytes must stay valid until `lime_emoji_close`.
- The table `emoji_data` and the file have the same rows. A test compares all rows, words, and places.

## 4. The search

### 4.1 Rules

1. A typed word matches the beginning of a search word. Capital letters and accents have no effect. `_` divides a word. 臺 and 台 are the same character, and also 祕 and 秘.
2. One search covers English and Chinese.
3. **Panel** (`LIME_EMOJI_PANEL`): all typed words must match.
4. **Candidate** (`LIME_EMOJI_CANDIDATE`): one matching word is sufficient. One single letter from A to Z finds nothing.
5. The order is the last use first, and then the order of Unicode. The [flag of a country](#43-flags) can have another place.
6. The limit counts only emoji that the device can show.

### 4.2 The whole word comes first

A Chinese candidate has two groups. The first group has the emoji of the whole word. The second group has the emoji that match only its first character.

```mermaid
flowchart TB
    t["飛機"] --> g1["group 1: words that start with 飛機<br/>🧑‍✈️ ✈️ 🛫 🛬"]
    t --> g2["group 2: words that start with 飛<br/>😘 and others"]
    g1 --> l["list: group 1, then group 2,<br/>up to the limit"]
    g2 --> l
```

- A recent emoji of the second group stays behind the first group.
- A single character is a whole word, so it has one group.
- An English word has no second group.

**Why:** in the released LIME, both groups were mixed in the order of Unicode. 飛機 then began with 😘, because 😘 has the word 飛吻, and ✈️ was not in the first eight. The second group stays, because 國中 must also find the emoji of 國.

### 4.3 Flags

These rules are for LIME 7 and DIME. LIME 6 takes only the list of the other names.

| Typed text | Result |
|---|---|
| The complete name of a country or region, for example 日本 or Japan | Its flag has place 2 of the candidates, directly behind the first emoji: 🗾 🇯🇵 🏣 🎎 |
| The same, but the first emoji is the flag of another country, or no other emoji matches the whole word | The flag has place 1. For 美國, 🇺🇸 comes before 🇺🇲. |
| Another usual name in Taiwan, for example 韓國 or 香港 | The flag is the first candidate. The panel finds it too. |
| 國旗 | Only the flags of countries and regions, in the candidates and in the panel. The other flags stay with 旗子. |

- An emoji that the user picked before, and that matches the whole word, stays the first one.
- Capital letters and accents have no effect. Punctuation around the name and after its first word also has none. So `「日本」` and Timor-Leste work, but `日-本` does not.
- A flag that the device cannot show gets no place. If the device shows no flag of a country, 國旗 finds nothing.
- 國旗 has the order of the letters of the flags, and a recent flag comes first. So 🇹🇼 is one of the first eight only after the user picked it.
- The other usual names are 19 rows in [emoji_country_names.txt](../txt/emoji_country_names.txt). The library contains the file. The rows 臺灣 and 祕魯 have no effect there, because rule 1 finds them already. LIME 6 needs them.
- **Only the complete word counts**, for the names and for 國旗. All other words that start with 國 stay the same.

**Why place 2:** the first emoji often fits better than the flag. The name of 🗾 is exactly 日本.

**Why a list and no search words:** a search also takes the first character of a word. With the names as search words, a user who picked 🇹🇼 before would get another list for 402 words with 中, and 中午 would begin with 🇹🇼. After a pick of 🇰🇷, 1,061 words with 大 would change. With 國旗 as a search word of the 262 flags, 223 of 137,048 words of the LIME tables would get another list, for example 國中 and 國語.

**The effect of the rules for flags is small.** Of these 137,048 words, 92 get another list than in LIME 6: 國旗, nine names of the data, seven names of the list, and 75 words with 臺 or 祕. Examples, if nobody used an emoji:

| Text | LIME 6 | With these rules |
|---|---|---|
| 日本 | 🗾 🏣 🎎 👘 🔰 ➰ ➿ 🎌 | 🗾 🇯🇵 🏣 🎎 👘 🔰 ➰ ➿ |
| 美國 | 🇺🇲 🇺🇸 💅 🧜 | 🇺🇸 🇺🇲 💅 🧜 |
| 國旗 | 🫅 🐉 🥘 🏞️ | 🇦🇨 🇦🇩 🇦🇪 🇦🇫 |
| 臺灣 | Nothing | 🧋 🇹🇼 🕎 |
| 韓國 | Nothing | 🇰🇷 |

### 4.4 Speed and the length of the text

The words are sorted, so a search finds its first word directly. The session stores nothing between two searches. The [README](../README.md#emoji) has the times.

**The host limits the length of the text**, for example to 100 characters. The library has no limit. The time of a search grows with the length, and a user can paste a long text into the search field of the panel. A text of 300 KB can need almost half a second.

### 4.5 Comparison with SQLite

The tests search the same data with FTS4, as LIME 6 on Android does, and with FTS5, as LIME 6 on the iPhone does. They compare 40,448 searches with each. The panel gives the same lists. The candidates have the same emoji, and only their order is different, because of section 4.2 and 4.3. `AND`, `OR`, and `NOT` are normal words here. In the FTS5 search of LIME 6, they cause an error.

## 5. "Can this device show it?"

An older system has a font without the newer emoji. The user would see an empty box. So the host answers one time for each emoji, and lime-core leaves out the others in all lists.

| Host | Possible answer |
|---|---|
| Android | `Paint.hasGlyph` with the complete emoji |
| iPhone | Core Text gives exactly one glyph, and it is not the "missing" one |
| DIME | The emoji font has a glyph for each part |

- Ask in a worker, because `can_show` has 1,914 questions. The host can store the answers for the next start.
- **Throw the stored answers away** after an update of the application and after an update of the system. Compare the build number, and not only the version. On Android, this is `Build.FINGERPRINT`.
- From Android 12, the emoji font can change without a new build number. Ask again after some days.
- An emoji that the device cannot show keeps its use count.

[lime_emoji.h](../include/lime_emoji.h) has the value for each system.

## 6. Use counts

The table `emoji_user` in `lime.db` has the emoji, the time of the last use, and the number of uses. LIME writes it with its own SQL. For DIME, see [section 7](#7-emoji-in-dime). lime-core gets only the last uses with `lime_emoji_set_used`.

LIME 6 can read the same table, and each backup contains it.

LIME on Android counts an emoji from the candidate bar as used. LIME on the iPhone does not count it. Each phone keeps the behavior of LIME 6.

**Backup and other versions**

| Case | Result |
|---|---|
| LIME 7 restores a backup of LIME 6 | The counts are there. The old tables `emoji_data` and `emoji_fts` are ignored. |
| LIME 6 opens a database of LIME 7 | It fills its own tables again. It keeps the counts, but it deletes those of an emoji that it does not know. |
| A merge between LIME and DIME | The larger count and the later time stay. The counts are never added, because the same use can be in both files. A second merge changes nothing. |
| An emoji that the data does not have | It is in no list, but its row stays. |

**The iPhone needs one setting.** `emoji_user` has a reference to `emoji_data`, which does not have the new emoji. If foreign keys are on, SQLite refuses the first use of such an emoji. GRDB has them on, so LIME must set `foreignKeysEnabled = false`. Android has them off.

## 7. Emoji in DIME

- A setting shows emoji after the words of the candidate list. It is off at first. At most eight emoji come, and the selection keys of the words do not change.
- `lime_model_emoji_open` makes the session. It reads the table `emoji_data` one time, so DIME can close the database after it.
- The emoji have the order of Unicode, and a use moves none of them. This is the rule for a [desktop](ARCHITECTURE.md#13-the-order-of-the-candidates). So DIME does not call `lime_emoji_set_used`.
- `lime_model_emoji_use` counts a use in `emoji_user`. After the restore of a backup in LIME, these uses give the order there. [src/emoji_use.rs](../src/emoji_use.rs) has the function. In an app container, DIME can only read `lime.db`, so nothing counts there.
- The candidate window draws an emoji in one color. A flag of a country shows two letters. The list has it, because the application can draw the complete picture.
- An emoji is no word: no learning, no added phrase, and it ends the context for 智慧選字. In the [next words](DESIGN_NEXT_WORD.md), it counts as each other text that the user picked from a list.

## 8. C interface

| Function | Purpose | Thread |
|---|---|---|
| `lime_emoji_open` | Check the data and start a session | Worker |
| `lime_model_emoji_open` (DIME, `model.h`) | Start a session with the rows of `lime.db` | Worker |
| `lime_emoji_filter` | Ask `can_show` for each emoji | Worker |
| `lime_emoji_set_used` | Replace the list of the last uses | Each |
| `lime_emoji_search` | Find emoji for a text | Each |
| `lime_emoji_recent` | The recent emoji | Each |
| `lime_emoji_group` | One of the nine groups, 0 to 8 | Each |
| `lime_emoji_close` | End the session | No other call at the same time |

```c
#include "lime_emoji.h"

/* The host has these functions. */
int32_t font_has(void *context, const LimeEmojiRow *row);      /* 1: the device can show it */
void add_candidate(void *list, LimeUtf8 emoji);                /* copies the text */

static void found(void *context, const LimeEmojiRow *rows, size_t count)
{
    for (size_t i = 0; i < count; i++) add_candidate(context, rows[i].emoji);
}

/* In a worker, at the first search. `data` stays valid until lime_emoji_close. */
LimeEmoji *start(const uint8_t *data, size_t size, const LimeEmojiUse *used, size_t count)
{
    LimeEmoji *session;
    if (lime_emoji_open(data, size, &session).code != LIME_OK) return NULL; /* show no emoji */
    lime_emoji_filter(session, font_has, NULL);
    lime_emoji_set_used(session, used, count);
    return session;
}

/* For the candidate bar. `text` is the original text of the first candidate. The host limits its length. */
void emoji_for(LimeEmoji *session, LimeUtf8 text, void *list)
{
    lime_emoji_search(session, LIME_EMOJI_CANDIDATE, text, 8, found, list);
}
```

## 9. Rules for the host

1. Open the session at the first search or with the panel, and not when the keyboard starts. One session is sufficient for a process.
2. Search with the **original** text of the candidate, and not with the text after the [繁簡 conversion](DESIGN_HAN.md). The search words are 繁體.
3. Limit the length of the text, for example to 100 characters.
4. In DIME, do not search with the typed keys. They are table keys and no English word.
5. Put the emoji after the words, or at a fixed place. The keys for the selection of the words should not change.
6. After a pick: send the emoji and save the use in `emoji_user`. LIME then calls `lime_emoji_set_used` again.
7. Do not delete the row of an unknown emoji.
8. An error or no result means "no emoji". The search for words goes on.

## 10. Reasons

| Choice | Reason | Rejected |
|---|---|---|
| A search without SQLite | No refresh before a search. The result is the same on each system. | A search with FTS, as in LIME 6. FTS4 on Android and FTS5 on the iPhone also differ in special cases, for example the word `NOT`. |
| The uses stay in `emoji_user` | LIME 6 reads the same table | A new table. It would be missing in LIME 6. |
| The host answers `can_show` | Only the host knows the font | A list of versions for each system. A phone can get a new font without a new version. |
| The larger count in a merge | A second restore changes nothing | Add both counts |
| Rules for the flags in the search | No other word changes | More search words, for example 國旗 for each flag. They change the emoji of normal words such as 國中. |

## 11. Limits

- No skin tones. The Unicode list has 2,030 more emoji with them.
- DIME draws the emoji in one color.
- The panel search finds only the beginning of a word, and not its middle.
- Names with an unclear meaning are not in the list of the other names, for example 朝鮮 and 馬其頓.

## 12. Tests

| File | Content |
|---|---|
| [src/emoji/tests.rs](../src/emoji/tests.rs) | Rules, order, the expected lists of LIME, limits, recent emoji, threads, memory. Each changed byte and each cut of the data gives an error. |
| [src/emoji/tests/sqlite.rs](../src/emoji/tests/sqlite.rs) | The same searches with FTS4 and FTS5 of SQLite |
| [src/emoji/tests/flags.rs](../src/emoji/tests/flags.rs), [txt/emoji_flag_cases.txt](../txt/emoji_flag_cases.txt) | The rules for flags, 臺, and 祕, with a list of 108 searches. A host can use the list too. |
| [tests/test_emoji_data.py](../tests/test_emoji_data.py) | The file is equal to a new one from the sources |
| [txt/emoji_rows.txt](../txt/emoji_rows.txt) | The rows as text, for the tests |
| [src/merge/tests.rs](../src/merge/tests.rs) | The use counts in a merge |
