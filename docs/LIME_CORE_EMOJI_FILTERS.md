# Emoji and filters in lime-core

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.
>
> **Departure:** The separate model file, which gives the scores for an import, describes `v0.7.0`. This departs from the rule. It goes away in `v0.8.0`, see [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md).

This document describes two parts of lime-core for LIME 7 and DIME: the emoji, and the fixed filter steps between the typed keys and the output.

- **Finished in lime-core:** the 繁簡 conversion in [lime_text.h](../include/lime_text.h), the emoji in [lime_emoji.h](../include/lime_emoji.h), the change of the merge, and the scores for an import in [lime_files.h](../include/lime_files.h). The [README](../README.md) describes them. The headers have the exact rules.
- **Only a design:** the key filter, and the two functions of `model.h` that count the use of emoji in DIME.
- No host uses the new functions yet.
- [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) describes 連打 and 智慧選字.
- The marks are **decided**, **proposal**, and **open**. In the parts that are only a design, a function or a rule without a mark is a proposal.
- **Host** means LIME on Android, LIME on the iPhone, or DIME.

## Summary

1. **The emoji data is one read-only file of 281 KB.** The host gives its bytes to lime-core. lime-core does not open a file and does not use SQLite for it.
2. **lime-core searches. The host shows.** The search, the nine groups, and the rules for candidates are in lime-core. The panel, the drawing, and the place in the candidate list stay in the host.
3. **The use counts stay in `lime.db`, and they belong to the host.** The host gives the recent emoji to lime-core. In DIME, lime-core has the only connection to `lime.db`, so DIME needs two new functions of the model.
4. **The host answers "can this device show it?" for each emoji.** DIME uses this answer to leave out keycaps and letter flags, because its candidate window draws with one color.
5. **LIME has 207 emoji too few today**, for example ❤️, ☀️, and ✈️. The cause is one line in the script that makes `emoji.db`. The new data has all 1,914.
6. **The filter steps have a fixed order, and they are built in.** There are no modules of other people.
7. **The key filter gives the possible table keys of each typed key**, at most three. It does not give a list of complete codes, because that list grows with each key.
8. **The search, the learning, and the context always use the original text.** Only the output goes through the text filter.
9. **The order of work is 繁簡, emoji, one-to-one keyboards, then 許氏 and 倚天 26.** Section 7 has the steps and the tests. Section 8 has the decisions.

## 1. Emoji data

### 1.1 Content

Each row has the emoji, its group, its Emoji version, and one English and one 繁體中文 name. The word index has the search words of both languages.

| | LIME today (`emoji.db`) | New data ([emoji.bin](../src/emoji/emoji.bin)) |
|---|---:|---:|
| Emoji without skin tones | 1,707 | 1,914 |
| Size | 380,928 bytes | 281,297 bytes with a word index |
| Format | SQLite, copied into `lime.db` | Read-only bytes |

- The file is smaller than the calculation of the first design (460,000 bytes). The search words are only in the word index, and the rows have only the names.
- LIME permits 1 MB of memory in the iPhone keyboard, with the file. The new data fits.
- The data has no skin tones, as today. `emoji-test.txt` has 2,030 more emoji with skin tones. They can come later as a list for each emoji.

### 1.2 The 207 missing emoji

The Unicode file `emoji-test.txt` 17.0 has 1,914 complete emoji without skin tones. LIME has 1,707 of them. The other 207 all contain the character U+FE0F, which asks for the color picture. Examples are ❤️ ☀️ ✈️ ☎️ ✏️ ☁️ ⚠️ ✂️ ♻️ ©️.

**Cause:** the script of LIME looks for the exact code in emojibase. emojibase writes these codes without U+FE0F, so the script finds nothing and skips the row.

**Repair:** compare the codes without U+FE0F. Then all 1,914 emoji have a name and search words in both languages.

**Comparison with LIME:** names, search words, versions, groups, and order are equal

- for the 1,707 rows of the released `emoji.db`, and
- for all 1,914 rows of the new `emoji.db` in [pull request 323](https://github.com/lime-ime/limeime/pull/323) of LIME.

The user sees the change. A search for 飛機 finds ✈️, and a search for 太陽 finds ☀️. The apps of today cannot find them.

### 1.3 Format of the bytes

| Part | Content |
|---|---|
| Head | A fixed mark, the format version, the data version (170 for Emoji 17.0), the total size, the size of each part, and a checksum |
| Rows | In the order of Unicode. Each row has its place in the text part, the group, and the version. |
| Words | All search words, sorted, without case and accents, and with 台 for 臺 and 秘 for 祕. Each word has a list of row numbers. |
| Text | UTF-8 |
| Notice | The copyright lines of Unicode and emojibase |

The header of [build_emoji_data.py](../scripts/build_emoji_data.py) has each field.

Rules:

- All numbers have a fixed size and byte order. The bytes need no alignment.
- `lime_emoji_open` checks the size, the checksum, each place, and each text one time. After that, no call can read outside the data.
- The checksum is FNV-1a with 64 bits. It finds a damaged file. It does not protect against an attack. The file is a part of the installed application, so this is sufficient.
- A larger format version gives `LIME_NEWER`. A new data version with the same format needs no new library.

**Who gives the bytes:**

| Host | Source | Result |
|---|---|---|
| Android | An asset without compression in the APK, mapped into memory | No copy of the file |
| iPhone | A file in the keyboard target, as mapped `NSData` | The app target does not need the file |
| DIME | A resource in `DIME.dll` | No new file for the installer. It also works in an app container. All processes share the pages. |

The bytes must stay valid until `lime_emoji_close`. lime-core does not copy them.

### 1.4 Script and repository

- [scripts/build_emoji_data.py](../scripts/build_emoji_data.py) makes the file from `emoji-test.txt` and from two files of emojibase-data 17.0.0. It checks the SHA-256 of each input. The same input always gives the same bytes.
- It does not use `emoji.db` of LIME.
- It also writes [txt/emoji_rows.txt](../txt/emoji_rows.txt), the same rows as text with all tags. Only the tests use it.
- [tests/test_emoji_data.py](../tests/test_emoji_data.py) reads the bytes with an own reader and compares them with the source files.
- The result is in the public repository, because both licenses permit it. It is not a part of the library.

### 1.5 Licenses (checked on 2026-12-24)

| Source | License | What we must do |
|---|---|---|
| `emoji-test.txt` 17.0, https://unicode.org/Public/17.0.0/emoji/emoji-test.txt | Unicode License v3, https://www.unicode.org/license.txt, "Copyright © 1991-2026 Unicode, Inc." | Put the copyright line and the full text with all copies or into the documentation |
| Names and search words of Unicode CLDR 48, through emojibase | Unicode License v3 | The same |
| emojibase-data 17.0.0, https://github.com/milesj/emojibase | MIT License, "Copyright (c) 2017-2019 Miles Johnson" | Put the copyright line and the full text into all copies |

SHA-256 of the files that were checked:

| File | SHA-256 |
|---|---|
| `emoji-test.txt` | `1d8a944f88d7952f7ef7c5167fef3c67995bcae24543949710231b03a201acda` |
| `emojibase-data-17.0.0.tgz` from the npm registry | `d01d0e2ca4e22cb402679532155342c71e2e871f25c32223c013b8b166ebdf5a` |
| `license.txt` of Unicode | `e7a93b009565cfce55919a381437ac4db883e9da2126fa28b91d12732bc53d96` |
| `LICENSE` in the emojibase package | `5c4e1582dcae9429a5d00ec0a64185c3a711f9757b2308fdf275d90b120f6149` |

- [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) has both full texts. The bytes have a short text part with both copyright lines.
- LIME and DIME must show both texts too. This also applies to the `emoji.db` of today, because it comes from the same sources.
- The Unicode license does not permit the name of Unicode in advertising.

## 2. Emoji functions

The style is the one of [lime_ld.h](../include/lime_ld.h): UTF-8 with a length, a `LimeResult`, and a callback that gets the complete list one time. The functions need no Cargo feature, so the default build of DIME has them.

```c
/* lime_emoji.h */
typedef struct LimeEmoji LimeEmoji;

typedef struct {
    LimeUtf8 emoji, name_en, name_tw;
    int32_t group;      /* 0 to 8, the groups of Unicode without "Component" */
    int32_t version;    /* 170 is Emoji 17.0 */
} LimeEmojiRow;

/* `emoji` and `last_used` (seconds) come from the table emoji_user. */
typedef struct { LimeUtf8 emoji; int64_t last_used; } LimeEmojiUse;

enum { LIME_EMOJI_CANDIDATE = 0, LIME_EMOJI_PANEL = 1 };

typedef void (*LimeEmojiVisit)(void *context, const LimeEmojiRow *rows, size_t count);

/* 1: the device can show the emoji. 0: leave it out. */
typedef int32_t (*LimeEmojiCanShow)(void *context, const LimeEmojiRow *row);

/* The bytes must stay valid until the close. */
LimeResult lime_emoji_open(const uint8_t *data, size_t size, LimeEmoji **session);

/* Ask the host one time for each emoji and keep the answers. Null: show all. See 2.2 for stored answers. */
LimeResult lime_emoji_filter(LimeEmoji *session, LimeEmojiCanShow can_show, void *context);

/* The recent emoji of the user. lime-core copies them. The new list replaces the old one. */
LimeResult lime_emoji_set_used(LimeEmoji *session, const LimeEmojiUse *used, size_t count);

/* `limit` counts only the emoji that the device can show. */
LimeResult lime_emoji_search(LimeEmoji *session, int32_t mode, LimeUtf8 text, size_t limit,
                             LimeEmojiVisit visit, void *context);

/* The recent emoji that the data has and the device can show, with the last use first. */
LimeResult lime_emoji_recent(LimeEmoji *session, size_t limit, LimeEmojiVisit visit, void *context);

/* All emoji of one group, in the order of Unicode. */
LimeResult lime_emoji_group(LimeEmoji *session, int32_t group, LimeEmojiVisit visit, void *context);

LimeResult lime_emoji_close(LimeEmoji *session);
```

| Point | Rule |
|---|---|
| Errors | `LIME_ARGUMENT`: a wrong text, number, or pointer. `LIME_DAMAGED` and `LIME_NEWER`: the bytes. No result is `LIME_OK` with 0 rows. |
| After an error | The host shows no emoji. The search for words continues. |
| Threads | Each thread can call the functions at the same time, except `lime_emoji_close`. The callbacks run in the thread of the caller. |
| Callbacks | They must not throw. They can call the functions of the same session, except `lime_emoji_close`. |
| Memory | The recent emoji and one bit for each emoji (240 bytes), so less than 1,000 bytes after the open. Nothing stays from one search to the next. A search needs less than 150 KB for a moment. |
| Time | On one PC (x64, release build): 0.4 ms for the open, less than 0.008 ms for a search on average, and about 0.2 ms for the slowest search. The target is 5 ms on a phone. **No phone was measured.** |

**Open the session at the first search**, or when the user opens the panel. Do not open it when the keyboard starts. The open reads the whole file, because it checks the checksum and each place one time. One session is sufficient for a process.

Three differences from the proposal of LIME:

- `lime_emoji_open` takes bytes. LIME prefers this too.
- `can_show` gets the complete row. The host can then decide by the version or the group, and it does not need its own list.
- `lime_emoji_recent` gives the page of the recent emoji. A host needs it, because this page must also leave out an emoji that the device cannot show.

### 2.1 Search rules

These are the rules of LIME today, except for the order of the candidates (rule 5), the flags (rule 9), and the characters 臺 and 祕 (rule 10).

1. A search word matches the beginning of a word in the data. Case and accents have no effect. `_` divides words.
2. One search covers both languages.
3. **Panel:** all search words must match.
4. **Candidates:** one matching word is sufficient. One single letter from A to Z finds nothing. A Chinese word also finds the words that start with its first character, so 國中 also finds the emoji of 國 and of 國王.
5. **Order of the candidates (decided by the owner):**
   - The first group has the emoji of the whole typed word, by rule 1.
   - If they are fewer than the limit, the second group follows. It has the emoji of the **first** character of a Chinese word, without the emoji that are already in the list. The other characters of the word do not count.
   - The limit counts both groups together.
   - An English word has no second group. A single character is a whole word, so its search does not change.
6. `AND`, `OR`, and `NOT` are normal words. On the iPhone, they cause an error today.
7. An emoji with and without U+FE0F is the same one in the list of the recent emoji.
8. The order inside each group, and in the panel, is the last use first, then the order of Unicode.
9. **Flags (decided for LIME 7; LIME 6 takes only the list of the other usual names):**
   - **The complete name of a country or region**, for example 日本 or Japan, puts its flag at **place 2** of the candidates, directly behind the first emoji. Case and accents have no effect, and also punctuation around the name and after its first word. So `「日本」` and Timor-Leste work, but `日-本` does not. The other emoji keep their order.
   - The flag has **place 1** if the first emoji is the flag of another country or region, or if no other emoji matches the whole word.
   - An emoji that the user picked before, and that matches the whole word, stays the first one.
   - **國旗** finds only the flags of countries and regions, in the candidates and in the panel. The other flags, for example 🏳️‍⚧️, 🏁, and 🚩, stay with 旗子. This applies only to the complete word. 國中, 國語, and all other words that start with 國 do not change.
   - **Other usual names in Taiwan**, for example 韓國, also find their flag, in the candidates and in the panel. The list is below. The flag is the first candidate, because no other emoji has such a word. Only the complete word counts.
   - A flag that the device cannot show (2.2) gets no place. The other emoji then move up.
10. **臺 and 台 are the same character, and also 祕 and 秘 (decided for LIME 7; LIME 6 does not have this rule).** This applies to the typed text and to the search words of the data. So 臺灣 gives the list of 台灣, and 祕密 gives the list of 秘密. The data of today has only 台 and 秘.

**Example for rule 5:** in released LIME, the search for 飛機 begins with 😘, because 😘 has the word 飛吻. ✈️ is not one of the eight candidates. With the new order, the list begins with the four emoji of 飛機 (🧑‍✈️ ✈️ 🛫 🛬), and 😘 follows. A recent emoji of the second group stays behind the first group.

Rule 5 is the exact rule of LIME 6. LIME has not tested it in its apps yet, so a detail can still change. The function `search` in [src/emoji.rs](../src/emoji.rs) has the complete rule for the two groups. The tests contain the lists that LIME expects:

| Text | The first eight, if nobody used an emoji |
|---|---|
| 愛心 | 💓 ❤️ 🤎 🩶 🤍 🫰 🫶 🥰 |
| 太陽 | 😎 ☀️ 🌞 🕶️ 😳 👵 🧑‍🚀 👨‍🚀 |
| 飛機 | 🧑‍✈️ ✈️ 🛫 🛬 😘 👨‍✈️ 👩‍✈️ 🕊️ |
| 愛的人 | Nothing for the whole word, so the same as 愛 |

A host can give a text with several words. One matching word is then sufficient for the first group.

**Examples for the rules 9 and 10**, if nobody used an emoji:

| Text | LIME 6 today | LIME 7 |
|---|---|---|
| 日本 | 🗾 🏣 🎎 👘 🔰 ➰ ➿ 🎌 | 🗾 🇯🇵 🏣 🎎 👘 🔰 ➰ ➿ |
| Japan | 🍙 🍡 🗾 🏣 🏯 🎋 🎍 🎎 | 🍙 🇯🇵 🍡 🗾 🏣 🏯 🎋 🎍 |
| 美國 | 🇺🇲 🇺🇸 💅 🧜 🧜‍♀️ 💇 🦙 🦋 | 🇺🇸 🇺🇲 💅 🧜 🧜‍♀️ 💇 🦙 🦋 |
| 國旗 | 🫅 🐉 🥘 🏞️ | 🇦🇨 🇦🇩 🇦🇪 🇦🇫 🇦🇬 🇦🇮 🇦🇱 🇦🇲 |
| 臺灣 | Nothing | 🧋 🇹🇼 🕎 |
| 韓國 | Nothing | 🇰🇷 |
| 香港 | 🐒 🪻 🌿 🍄 🍈 🍌 🫚 🍄‍🟫 | 🇭🇰 🐒 🪻 🌿 🍄 🍈 🍌 🫚 |

- **Why place 2:** the first emoji often fits better than the flag. The name of 🗾 is exactly 日本. With place 2, the first emoji is the same one as in LIME 6. The flag of another country does not fit better, so 🇺🇸 comes before 🇺🇲 for 美國.
- **The effect is small.** Of 137,048 words of the LIME tables, 92 get another list than in LIME 6 today:
  - 國旗
  - nine names of the data: 印度, 墨西哥, 愛爾蘭, 日本, 法國, 澳洲, 美國, 義大利, and 荷蘭. For most names, the flag is the first emoji already.
  - seven names of the list below: 俄國, 教廷, 澳門, 賽席爾, 阿聯酋, 韓國, and 香港
  - 58 words with 臺 and 17 words with 祕, for example 臺北, 臺詞, and 祕書. Each has the list of the same word with 台 or 秘.
- **國旗 has the order of the letters**, and a flag that the user picked before comes first. So 🇹🇼 is one of the first eight only after the user picked it one time.
- **DIME** hides the flags of countries. So 國旗 finds nothing there, and only rule 10 finds more emoji.

**The other usual names** are in [txt/emoji_country_names.txt](../txt/emoji_country_names.txt), one name and its flag in each line. LIME measured most of them. The library contains this file, and LIME 6 can read it for its own data.

| Flag | Name in the data | Other names |
|---|---|---|
| 🇹🇼 | 台灣 | 臺灣, 中華民國 |
| 🇰🇷 | 南韓 | 韓國, 大韓民國 |
| 🇭🇰 | 中國香港特別行政區 | 香港 |
| 🇲🇴 | 中國澳門特別行政區 | 澳門 |
| 🇷🇺 | 俄羅斯 | 俄國 |
| 🇦🇺 | 澳洲 | 澳大利亞 |
| 🇵🇪 | 秘魯 | 祕魯 |
| 🇮🇩 | 印尼 | 印度尼西亞 |
| 🇦🇪 | 阿拉伯聯合大公國 | 阿聯, 阿聯酋 |
| 🇻🇦 | 梵蒂岡 | 教廷 |
| 🇪🇺 | 歐盟 | 歐洲聯盟 |
| 🇧🇦 | 波士尼亞與赫塞哥維納 | 波赫 |
| 🇨🇾 | 賽普勒斯 | 塞普勒斯 |
| 🇵🇬 | 巴布亞紐幾內亞 | 巴紐 |
| 🇪🇹 | 衣索比亞 | 衣索匹亞 |
| 🇸🇨 | 塞席爾 | 賽席爾 |

- **Only the complete word counts**, because a search also takes the first character of a word. As normal search words, the names would disturb other words. If the user picked 🇹🇼 before, 402 words with 中 would get another list, and 中午 would begin with 🇹🇼. If the user picked 🇰🇷 before, 1,061 words with 大 would change.
- **Left out**, because the meaning is not clear: 朝鮮 is also the old Korea and the peninsula. 馬其頓 is also a region and an old kingdom.
- 臺灣 and 祕魯 have no effect in the library, because rule 10 finds them already. LIME 6 needs them.

[txt/emoji_flag_cases.txt](../txt/emoji_flag_cases.txt) is the test list with 108 searches for the rules 9 and 10. A separate calculation in Python made it. The tests of a host can use it too.

**Comparison with SQLite.** The tests search the same data with FTS4, as Android does, and with FTS5, as the iPhone does. They compare 40,448 searches with each. These contain the kinds of searches that LIME compared before (38,961).

| Search | Comparison | Result |
|---|---|---|
| Panel (20,267) | The same list as released LIME, with the limit of LIME | No difference |
| Candidates (20,181), step 1 | The same set of emoji as released LIME, without a limit | No difference |
| Candidates (20,181), step 2 | The same list as a separate calculation, with the limit 8 and without a limit. SQLite finds the emoji of the whole words alone, and its other results follow. | No difference |

LIME 6 does not have the rules 9 and 10. So the comparison gives 台 to SQLite for 臺 and 秘 for 祕. For the complete word 國旗, it gives 旗子 and removes 🏳️‍⚧️. The separate calculation adds the flags of the other usual names and moves the flag of a complete name. Other tests compare all 524 names, and more than 10,000 other words.

A local test did the same with 274,096 more searches: all words with one to three characters of the LIME tables. It ran with the released `emoji.db` and with the one of pull request 323. It also found no difference.

**More words for the flags: measured, and left out.** The question was why 日本 does not show 🇯🇵, and if the data needs more search words for LIME 7 and DIME.

- **The country names are search words already.** The name of 🇯🇵 is `旗子：日本`. Each word of all 262 names finds its flag, in Chinese and in English. So the names as more search words change nothing.
- **日本 finds 🇯🇵 at place 9.** Eight other emoji match 日本, and flags are the last ones in the order of Unicode. 🇯🇵 is the only flag whose Chinese name does not show it among the first eight. For 244 of 262 names, the flag is the first one.
- **The word 國旗 for the 262 flags helps the panel.** The panel then finds 262 flags. Without this word and without rule 9, it finds nothing. The data grows by 538 bytes to 281,835 bytes.
- **But it disturbs the candidates.** Of 137,048 words of the LIME tables, 223 get another list, and all of them start with 國. The words 國中, 國語, and 國際 then end with 🇦🇨 🇦🇩 🇦🇪 🇦🇫, because 國 also finds 國旗. If the user picked 🇹🇼 before, 🇹🇼 even becomes the first emoji of 國中. No normal word loses an emoji, if nobody used a flag. Only 國旗 itself changes from 🫅 🐉 🥘 🏞️ to eight flags in the order of their letters.

The benefit for the candidates is small, so the data does not change. Rule 9 shows the flags without these disadvantages (decision 15).

The host chooses the text of the search. LIME takes the typed letters first, and then the first candidate if it has fewer than four characters. The host also chooses the limit, which is 8 for candidates today. It must limit the length of the text, for example to 100 characters, because a user can paste a long text into the search field of the panel. A text of 300 KB can need almost half a second. The text is always the original text before the 繁簡 conversion.

### 2.2 "Can this device show it?"

| Host | Answer (proposal) |
|---|---|
| Android | `Paint.hasGlyph` for the complete emoji |
| iPhone | Core Text gives one glyph for the complete emoji, and the glyph is not the "missing" one |
| DIME | Section 3 |

- The host calls `lime_emoji_filter` one time after the open. It calls it again after a change of the font.
- The host can store the answers, so the next start is faster. LIME should measure the time first.
- **The host must throw the stored answers away after an update of the system.** It must compare the build number of the system. The version of Android is not sufficient, because an update can bring a new font and keep the version.

| Host | Store with the answers, and compare at each start |
|---|---|
| Android | `Build.FINGERPRINT`. It contains the build number. |
| iPhone | `ProcessInfo.operatingSystemVersionString`. It contains the build number. |
| Windows | The build number and the revision |
| All | The data version of the emoji, or the version of the application |

- **Android 12 and later:** Google can also update the emoji font without an update of the system ([Android documentation](https://source.android.com/docs/core/fonts/custom-font-fallback)). The build number then stays the same. So the host also asks again after some days. An old answer hides an emoji that the phone can show now.
- No list has an emoji that the device cannot show. Its count stays.

### 2.3 Use counts

The table `emoji_user` in `lime.db` has the emoji, the last use in seconds, and the number of uses. **It stays there**, for these reasons:

- Nothing moves, so nothing can get lost.
- The backups of today contain it, and LIME 6 reads the same table.

| Host | Who writes |
|---|---|
| LIME | LIME, with its own connection, as today. lime-core never opens `lime.db` of LIME. |
| DIME | lime-core, because `lime_model_open` has the only connection. DIME uses the two functions below, in [src/emoji_use.rs](../src/emoji_use.rs). |

```cpp
// model.h, for DIME only
int lime_model_emoji_use(Model*, Text emoji, long long seconds);             // one more use
typedef void (*EmojiUseVisit)(void* context, Text emoji, long long lastUsed);
int lime_model_emoji_recent(Model*, size_t limit, EmojiUseVisit, void* context); // the last one first
```

In an app container, DIME has only read access to the installed `lime.db`. `lime_model_emoji_use` then writes nothing and returns 0. DIME ignores this result.

**An unknown emoji stays in the table.** lime-core only leaves it out of the lists. Today, both versions of LIME delete such a row when they refresh their data.

**The merge takes all counts.** The merge of a DIME backup into LIME took a count only if `emoji_data` had the emoji. It also failed if `emoji_data` did not exist. Now `merge_use` in [src/merge.rs](../src/merge.rs) does not read `emoji_data`:

- Each row of `emoji_user` in the backup comes, also for an unknown emoji.
- The larger count and the later time stay. The merge never adds two counts, because the same use can be in both files. So a second merge changes nothing.
- If the database has no table `emoji_user`, the merge makes it.

The tests use backups of LIME 6, of DIME 2.0, and of a LIME 7 database without `emoji_data`, in each direction and several times.

**The iPhone needs one change in LIME.** The table `emoji_user` has a reference to `emoji_data`. GRDB opens `lime.db` with foreign keys on (`LimeDB.init` in `LimeDB.swift`). SQLite then refuses a row for an emoji that `emoji_data` does not have. After the deletion of `emoji_data`, it refuses each new row. `recordEmojiUsage` ignores the error, so the first use of ❤️ would be lost without a message. An update of an old row works. A test with SQLite 3.51 showed this.

- **Repair:** set `foreignKeysEnabled = false` in this configuration, before the first new emoji can be picked. LIME for Android does not switch foreign keys on, so it needs no change.
- A table that the merge makes has no such reference.

### 2.4 LIME 6 and backups

| Case | Result |
|---|---|
| LIME 7 restores a backup of LIME 6 | The counts are there at once. LIME 7 ignores `emoji_data` and `emoji_fts`. |
| LIME 6 opens a database of LIME 7 | LIME 6 fills its two tables again if they are old or missing. The counts stay, except for emoji that LIME 6 does not know. |
| First release of LIME 7 | The two old tables stay in `lime.db`, but nothing uses them. A later release deletes them. |

## 3. Emoji in DIME with a one-color window

**Decided by the owner:** DIME gets a list of emoji in one color first, with a setting that is off at first. Letter flags are left out. DIME counts the use of emoji. Color comes later as its own task. Nothing in DIME has changed yet.

The two candidate windows of DIME draw with GDI. GDI draws an emoji in one color. A test outside DIME with the same calls and the same font had these results on one PC:

| Emoji | Picture | Number in the data | DIME shows it (decided) |
|---|---|---:|---|
| Simple, or with U+FE0F | Correct | Most | Yes |
| Several emoji in one picture, for example a family | Correct | 249 | Yes |
| Letter flag, for example 🇹🇼 | The letters `TW` | 262 | **No** |
| Keycap, for example 1️⃣ | Broken | 12 | **No** |
| Skin tone | The tone is not visible | 0 | Not in the data |

So `can_show` of DIME answers 0 in these cases:

1. The emoji starts with a character from U+1F1E6 to U+1F1FF, or it ends with U+E007F (flags of England, Scotland, and Wales).
2. The emoji contains U+20E3 (keycap).
3. The emoji font of this Windows does not have it. An older Windows has fewer emoji.

The other flags, for example 🏁 and 🏴‍☠️, stay. The test used one version of Windows and did not use the window of DIME. So DIME must repeat it.

**How DIME uses the functions:**

| Step | Rule |
|---|---|
| Start | Open the session at the first search, and not when an application loads DIME. One session for each process. |
| Search | Mode `LIME_EMOJI_CANDIDATE`, with the first candidate as the text. Do not search with the typed keys, because they are table keys. |
| Place | After all words, so the pick keys of the words do not change |
| Mark | The candidate has a mark "emoji". It is no word: no learning, no added phrase, no related words, and it closes the context for 智慧選字. |
| Pick | Send the emoji to the application. The 繁簡 conversion does not change it. Then call `lime_model_emoji_use`. |
| Width | The window cuts a text above 13 UTF-16 units. Only the three flags of rule 1 are longer, and DIME does not show them. DIME must still not cut inside a character if it cuts another text. |
| Big5 | If the user limits the output to Big5, DIME does not search for emoji |
| Setting | One switch. It is off at first (decided). |

This work is medium in size, and the windows stay as they are. **Color is a separate, large task:** both windows and the preview in the settings must then draw with DirectWrite and Direct2D. The functions of lime-core do not change for it. DIME then only gives other answers in `can_show`.

## 4. Filters

### 4.1 The fixed steps

```
typed keys -> KEY FILTER -> search + sources -> CANDIDATE FILTER -> pick -> TEXT FILTER -> output
                                                                     |
                                                                     +-> learning, context (original text)
```

| Step | What it does | What it must not do |
|---|---|---|
| Key filter | Gives the possible table keys of each typed key | Ask a table or a file |
| Search with sources | Finds words. Sources: the table, the language model, the learned words, added phrases, related words, and emoji | Convert a text |
| Candidate filter | Leaves out a candidate, or marks it | Change a text, add a candidate, or change the order |
| Pick | Takes the original text and its typed keys | Use the converted text |
| Text filter | Converts the text for the application | Change the number of typed keys or what the user learns |

- The order never changes, and the user cannot add a step. A setting only switches a filter on or off.
- The keys for selection and for the end of the input come before the key filter. They stay in the host.

### 4.2 The rule of the original text

**Search, learning, and context always use the original text.** This has four consequences:

1. A candidate keeps its original text. If a host shows a converted text, it keeps both.
2. A pick gives the original text to the learning and to the context. Only then does the host convert the output.
3. A converted text can have another length. So a host never calculates typed keys or places from the converted text.
4. Learned words have the table keys and not the typed keys. So the user can change the keyboard and keeps all words.

### 4.3 Which functions exist and which are new

| Step | Exists | New |
|---|---|---|
| Key filter | `src/keys.rs`, only inside `lime_ld_*`: 標準, 倚天 41, and tables without digits | `lime_keys_read` for all searches of all hosts. It also has 許氏 and 倚天 26. |
| Search | `lime_ld_open`, `lime_ld_search`, `lime_ld_key`, `lime_ld_results` (LIME). `lime_model_*`, `lime_graph_*`, `lime_session_*` (DIME) | None |
| Source: emoji | `lime_emoji_*` (section 2) | None |
| Candidate filter | `lime_emoji_filter` for emoji | For words, see 4.5. |
| Pick and learning | `lime_ld_pick`, `lime_ld_confirm`, `lime_ld_finish`, `lime_learn_*`, `lime_phrase_*`. `lime_model_learn` and `lime_model_add` for DIME | `lime_model_emoji_use`, `lime_model_emoji_recent` for DIME |
| Text filter | `lime_han_convert`, `lime_han_convert_utf16` | None |

### 4.4 Key filter

```c
/* lime_text.h: no file, no state, each thread. */
enum { LIME_KEYS_STANDARD = 0, LIME_KEYS_ETEN = 1, LIME_KEYS_SYMBOLS = 2, LIME_KEYS_ETEN26 = 3, LIME_KEYS_HSU = 4 };

/* The table keys of one typed key. The first one is the usual one. */
typedef struct { uint8_t count; char keys[3]; } LimeKey;

/* `typed` is the complete input. `screen` is 1 for a screen keyboard and 0 for a hardware keyboard.
 * `keys` gets one entry for each typed key. */
LimeResult lime_keys_read(int32_t keyboard, int32_t screen, LimeUtf8 typed,
                          LimeKey *keys, size_t size, size_t *needed);
```

The numbers 0, 1, and 2 are the numbers of `LIME_LD_KEYS_...`.

**Readings.** On 許氏 and 倚天 26, one typed key has several meanings. A *reading* takes one table key for each typed key. For example, `l` on 許氏 is ㄌ, ㄥ, or ㄦ.

LIME proposed a function that gives the list of all readings. This design gives the choices of each key instead, for three reasons:

- **The list grows too fast.** The table shows it for the letter keys. Eight keys on 許氏 can have 6,561 readings, but only 8 entries of `LimeKey`.
- **The choices do not depend on each other.** The typed keys alone decide the choices at each place. So the readings are all combinations of the entries, and nothing gets lost.
- **LIME also needs the choices for the display**, for example (ㄗ/ㄟ).

| Typed keys | 1 | 2 | 3 | 4 |
|---|---:|---:|---:|---:|
| 倚天 26, average readings | 1.42 | 2.22 | 3.44 | 5.33 |
| 倚天 26, most | 2 | 4 | 8 | 16 |
| 許氏, average readings | 1.50 | 2.45 | 3.98 | 6.46 |
| 許氏, most | 3 | 9 | 27 | 81 |

LIME measured the same maximum for one to three keys.

**Rules:**

1. The first key uses the map "initial". The later keys use the map "later". After a tone key, the map "initial" starts again.
2. One key alone uses "initial" only for `q w d f j k` on 倚天 26, and for `a e s d f j` on 許氏.
3. Then the second meanings follow, until no new key comes.
4. The function always gets the complete input, because the place of a key counts.

**What stays in the search:**

- **The check against the table.** The search builds the readings key by key. It drops a beginning that no code of the table has. LIME does the same today with its list of codes without a result.
- **The rule for tones.** The search uses the column `code3r` if the reading has no tone. It also searches without the tones if a tone is in the middle.

**Typed keys at a pick.** On all five keyboards, one typed key is exactly one table key. So a word takes as many typed keys as its code has table keys. A second list with "typed keys for each syllable" is not necessary. Today, a pick on 許氏 and 倚天 26 takes all typed keys. Step 5 of section 7 repairs this.

### 4.5 Candidate filter

- **Emoji:** `lime_emoji_filter`, section 2.2. It runs before the limit of the list, so the list is still full.
- **Words in LIME:** no filter is necessary now. `lime_ld_results` gives the complete list, so LIME can leave out a word itself later.
- **Words in DIME (Big5):** DIME filters its tables when it loads them. This stays. But 智慧選字 builds a text from the language model, and a filter after that comes too late: the automatic text can already contain a character that DIME should hide. Such a filter needs a callback in `lime_graph_build`. DIME must first check if this happens today. **Open.**

### 4.6 Text filter

| Point | Rule |
|---|---|
| Function | `lime_han_convert` for LIME, `lime_han_convert_utf16` for DIME. DIME replaces the function `GetSCFromTC`, which it calls at three places. |
| Input | The picked text, the automatic text of 智慧選字, and the text of the voice input |
| No input | Picked English words, as on Android today |
| Error | Send the original text |
| Order | 繁簡 first, then full-width characters. Full-width stays in the hosts, because it is small and depends on the keyboard mode. |
| Conversion of words | `lime_han_convert_words` and `lime_han_convert_words_utf16`, from `v0.7.0`. The parameters are the same, so a host changes only the name. [DESIGN_HAN.md](DESIGN_HAN.md#33-words) describes it. |

## 5. The score of a character for an import

LIME gives a score to the rows of an imported table that has none. The old function `getBaseScore` reads the scores from `hanconvertv2.db`. LIME 6 gets a new file with scores of the language model (`scripts/build_hanconvert_text.py`). LIME 7 already opens the language model file, so lime-core calculates the same scores from it ([src/han/scores.rs](../src/han/scores.rs)). **No scores are in the repository or in the library.**

```c
/* lime_files.h, with the Cargo feature "backup", because it reads a database */
typedef struct LimeScores LimeScores;
LimeResult lime_scores_open(LimeUtf8 model, LimeScores **scores);
LimeResult lime_scores_get(const LimeScores *scores, LimeUtf8 character, int32_t *score);
LimeResult lime_scores_close(LimeScores *scores);
```

1. `lime_scores_open` opens the model read-only and reads all words without a context one time. It closes the model before it returns.
2. It calculates one score for each character with the rules R1, R2, and R3 of `scripts/build_hanconvert_text.py`. The partner of R3 comes from the 繁簡 table of the library.
3. It keeps only the scores, about 9,000 numbers. An unknown character has the score 0. A text with several characters gives `LIME_ARGUMENT`.
4. The host opens it at the start of an import and closes it at the end. It gives a phrase the score 1 itself, as today.

- **Result:** with the real model, all 8,720 scores are equal to the file for LIME 6, on x64 and on x86. The library also has scores for 63 characters above U+FFFF. The file cannot have them.
- **Time:** 44 ms on x64 and 66 ms on x86 on one PC (release build). No phone was measured. It runs one time for each import, and not for each row.
- **Name:** LIME proposed `lime_han_frequency` in `lime_text.h`. That header promises no file and no SQLite, so the functions belong to another header.
- **Condition:** the part of LIME that imports a table must have access to the model file. On the iPhone, this is the app. LIME must check this.
- **Other way:** the program that makes the model could also store one table with the scores. The open would be faster, but LIME would need a new model file, and a second program would have the rules. This is only useful if the time on a phone is too long.
- **Test:** the public test uses the artificial model of the repository. The Python script and the library must give equal scores for each character. A local test does the same with the real model and the file for LIME 6.

## 6. What LIME and DIME keep

| Part | Reason |
|---|---|
| Panel, pages, drawing, and the first emoji of an empty recent page | They depend on the platform |
| Keys for selection and for the end of the input | They depend on the keyboard |
| Maps of old hardware keyboards (Milestone, Desire Z, ChaCha, Xperia Pro) | Open decision 10. The old code of LIME stays until then. |
| Punctuation and full-width characters | Small, and different in each host |
| `lime.db` of LIME | On Android, no second SQLite library can open it |

## 7. Steps and tests

Each host step has its own switch, off at first. The old code stays until the new code has run on a real device.

| Step | Work and state in lime-core | Test: old against new |
|---:|---|---|
| **1** | **繁簡.** lime-core: **finished.** Then Android, iPhone, and DIME. | All characters of the old table and all words of the LIME tables. Only the accepted differences are permitted (`txt/han_changes_android.txt` for Android). Also: emoji, a character above U+FFFF, an empty text, voice text. The learning gets the original text. |
| **2a** | **Emoji data: finished.** The script, the file, and both license texts | The same input gives the same bytes. 1,914 rows. The 1,707 old rows are equal to `emoji.db`. |
| **2b** | **Emoji functions**, and the change of the merge (2.3): **finished** | The searches of 2.1. For the comparison with the real `emoji.db`, `can_show` answers 0 for the 207 new emoji. Damaged bytes: each changed byte and each shorter size gives an error and no crash. Several threads, and the memory. |
| **2c** | **Emoji in Android, then in the iPhone, then in DIME** | The same searches through the host. The recent emoji before and after. One pick counts one time. Each case of 2.4 with a real backup. DIME: the window test of section 3 on Windows 10 and 11, and no learning after a pick. |
| **3** | **One-to-one keyboards:** 標準, 倚天 41, 大易, 行列 | Each key alone, and each code of the tables. **Nothing changes**, except the differences that the owner decides (decision 6). |
| **4** | **許氏 and 倚天 26 as readings** | All inputs with one to four keys: the readings are equal to the codes that LIME builds today, without its table check and without its extra codes for the tones. Then for each code of the table `phonetic`: the same candidates in the same order. |
| **5** | **Typed keys at a pick** on 許氏 and 倚天 26 | Only here does the result change: the other typed keys stay. |
| Later | 連打 for 許氏 and 倚天 26, conversion of words, color in DIME, skin tones | Separate decisions |

- The scores of section 5 do not depend on these steps. They are **finished** in lime-core.
- The two functions of `model.h` for the use of emoji (2.3) come with step 2c in DIME.
- LIME and DIME use one common list of test cases: keyboard, typed keys, and expected table keys. DIME has only 標準 and 倚天 41 today, so steps 4 and 5 change nothing in DIME.
- `lime_ld_open` refuses 許氏 and 倚天 26 until the decision about 連打.

**Risks**

| Risk | Answer |
|---|---|
| Keys that LIME handles in two ways on Android and on the iPhone | The owner decides before step 3. The test list then has one expected result. |
| The search with many readings is slow | The search drops a beginning without a result. Measure 許氏 with eight keys on a phone in step 4. |
| A phone asks `can_show` 1,914 times | Do it in a background thread, and store the answers |
| The user picks a new emoji in LIME 7 and goes back to LIME 6 | LIME 6 deletes the count of an emoji that it does not know. The repair of decision 1 prevents this. |

## 8. Decisions

The decisions 2, 3, 4, 5, 11, 14, and 15 are made. All others are open.

| No. | Decision | Who | Decided, or the recommendation for an open decision |
|---:|---|---|---|
| 1 | The 207 missing emoji: only in LIME 7, or also in LIME 6 | Owner | **Also in LIME 6.** It is a small change in the script of LIME. ❤️ is a common emoji. LIME has pull request 323 for it. |
| 2 | Word index in the emoji data | LIME and dime | **Decided: with it.** The search runs for each key. The file has 281 KB with the index, which is within the limit of LIME. |
| 3 | Emoji in DIME with one color | Owner | **Decided: yes, with a setting that is off at first.** Color comes later as its own task. |
| 4 | Letter flags in DIME | Owner | **Decided: leave them out in one color.** The window shows only two letters. Keycaps are left out in each case. |
| 5 | Does DIME count the use of emoji | Owner | **Decided: yes.** The backup already merges `emoji_user`, so LIME and DIME then share the recent emoji. |
| 6 | Shifted keys that differ between Android and the iPhone: 5 keys of 倚天 41, 15 of 許氏 and 倚天 26, 7 of 行列 10 | Owner | **The way of the iPhone** for 許氏, 倚天 26, and 行列 10. For the 5 keys of 倚天 41, look at a printed keyboard first. `src/keys.rs` has the way of Android now. |
| 7 | The iPhone does not count an emoji from the candidate bar, and Android does | Owner | **Count it on both.** The order of the recent emoji changes for iPhone users. |
| 8 | Show 簡 in the candidate list | Owner | **No**, as today. The list shows the original text. |
| 9 | 連打 for 許氏 and 倚天 26 | Owner | **After step 5.** The form of 4.4 already fits a graph. |
| 10 | Maps of old hardware keyboards | Owner | **Not in lime-core.** Ask if a user still has one. |
| 11 | Source of the scores for an import | LIME and dime | **Decided: the model file**, section 5. LIME 6 and LIME 7 then give equal scores. |
| 12 | A filter for words inside 智慧選字 (Big5) | DIME | **Check first** if the automatic text can contain a hidden character. If not, do nothing. |
| 13 | 簡 to 繁 on the iPhone: the shared table or the conversion of Apple | Owner | **Keep Apple's conversion** in this direction until lime-core can convert words. For example, 公里 and 批准 would become wrong with the shared table. |
| 14 | Order of the emoji in the candidate bar | Owner | **Decided: the emoji of the whole word first**, then the ones of its first character (2.1, rule 5). LIME 6 gets the same order. |
| 15 | Flags in LIME 7 and DIME: 日本 for 🇯🇵, and 國旗 | LIME | **Decided: a rule for LIME 7, and no new data** (2.1, rule 9). The flag whose complete name is the typed word has place 2, or place 1 before the flag of another country. The complete word 國旗 finds only the flags of countries and regions. Other usual names, for example 韓國, also find their flag. 臺 and 台 are the same character, and also 祕 and 秘 (rule 10). LIME 6 takes the same list of names, but not the other rules. |

One fault in LIME does not need lime-core: on the iPhone, the table 輕鬆 uses the keyboard setting of 注音. LIME should repair it now.
