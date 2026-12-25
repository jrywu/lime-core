# LD and QP in lime-core: plan for discussion

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.
>
> **Departure:** The separate model file and `learning.db` describe `v0.7.0`. This departs from the rule. It goes away in `v0.8.0`, see [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md).

> **Old plan.** [ARCHITECTURE.md](ARCHITECTURE.md) and the design documents that it lists describe the present code.

This document plans LD (連打) and QP (快拼) for lime-core, the shared Rust core of DIME and LIME. It describes what to build, the reason, and the order. It started as a discussion of architecture and feasibility. **The owner approved the start of the engine work on 2026-12-23** (decision 14 in section 12).

- [LD_QP.md](LD_QP.md) records the behavior of LIME today, the platform differences, the bugs, and the reference cases. This document refers to those bugs by number.
- [LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md) defines the behavior and the data of Dayi 二碼模式.
- [LIME_CORE.md](LIME_CORE.md) and the [four-platform plan](LIME_MACOS_PORT.md) describe the core and the common database.
- The marks in this document are **decided** (by the owner), **accepted** (a proposal that the owner accepted), **proposal**, and **open**. "Not measured yet" marks a missing number.
- All measurements ran on one desktop PC on 2026-12-22 with copies of the data. Section 9.6 gives the limits.

## Summary

**Decided by the owner:** the tables of the input methods supply single characters, and one shared language model ranks the phrases. 連打快拼 is a separate mode with one end for the full input. 快拼 is for phonetic only at first. Dayi gets 二碼模式, which is a separate mode. Array keeps its short codes. Section 12 has the full list and the open questions.

**What the measurements show:**

1. **The idea works for LD.** Single characters and the shared model are sufficient. For known phrases, the wanted phrase is in the first five results in 97.8% to 100% of the cases, for phonetic with and without tones, Dayi, and Array.
2. **Phonetic 快拼 works well for three and four characters.** For two characters, the wanted phrase is in the first ten in only 28% to 40% of the cases.
3. **The syllable boundary is a small problem. Characters with the same sound are the large problem.** If all boundaries are known, the share of first places changes from 79.2% to 79.4%.
4. **Phonetic LD without tones needs about one third fewer taps** than an end key for each code: 2.3 and 3.5 taps for each character in sentences.
5. **Dayi 二碼模式 needs 2.2 taps for each character in sentences.** LD with full codes needs 2.8, and full codes with an end key need 3.8. The boundary is always known. The cost is a weaker order for phrases that the model does not contain: 71% in the first five, and 99% with full codes.
6. **Phrases that the model does not contain are the weak point.** Phonetic LD without tones has such a phrase in the first ten in 44% of the cases, and 快拼 cannot find it. One learned use corrects this.
7. **DIME can keep all data in SQLite.** The QP index is one table that is built once. Each process needs about 2 MB for the page cache.

## 1. What LD and QP are

**LD** is continuous input. The user types the codes of several characters without an end key and then picks a result. **QP** is short input. The user types only the first key of each character. QP is for phonetic only at first (decided).

This is one complete example with the phonetic keyboard and the word 你好:

| Step | LD | QP |
|---|---|---|
| Codes of the characters | 你 = `su3` (ㄋㄧˇ), 好 = `cl3` (ㄏㄠˇ) | The same |
| Keys that the user types | `su3cl3`, or `sucl` without tones | `sc`, the first key of each code |
| What the user picks | 你好, or 你 first and then 好 | 你好 |
| What LIME saves today after the picks 你 and 好 | Row `sucl` → 你好 | Row `sc` → 你好 |
| What design B saves | One count for the phrase 你好 in the language model. It serves LD and QP. | The same count |

In LIME today, a user must pick 你 and 好 from the rest of the input one time. After that, `sucl` and `sc` find 你好. In design B, `sucl` finds 你好 at the first use, because the model knows the pair 你 → 好.

### 1.1 One key press, step by step

The user types the codes without an end key. After each key, the core does these steps:

1. **Keep the key.** The core adds the key to the raw keys. It converts nothing.
2. **Cut the keys.** The core finds each piece that ends at the new key. A piece is the code of one character. The piece must start where an earlier piece ended.
3. **Read the characters.** The core reads the characters of each piece from the table of the input method.
4. **Join and rank.** The core joins these characters to the best results for the earlier keys. The language model gives each result a score. The core keeps the best 30.
5. **Add 快拼 results.** This step is for phonetic only. The core reads the QP index with the full input.
6. **Show the list.** Each result has the keys that it uses. The keys stay raw until the user picks.

The two examples use the standard phonetic keyboard without tones. A score nearer to 0 is better.

| Step | 你好 (`su3 cl3`): the user has `suc` and types `l` | 天氣 (`wu0 fu4`): the user has `wu0f` and types `u` |
|---|---|---|
| 1. Raw keys | `sucl` | `wu0fu` |
| 2. Pieces that end at this key | `cl`, after `su` | `fu`, after `wu0`. The earlier keys can also be `wu` and `0`, because `0` (ㄢ) is a syllable. |
| 3. Characters | `cl` in `code3r`: 好, 號, 浩, … | `fu` in `code3r`: 氣, 其, 起, 期, 七, … |
| 4. Earlier results | `su`: 你, 呢, 妳, 擬, … | `wu0`: 天, 田, 甜, 填, … |
| 4. Best score | 你 −2.265 + 好 after 你 −2.308 = −4.573 | The phrase 天氣 −4.073 + bonus 0.75 = −3.323 |
| 6. First results | 你好, 擬好, 呢好, 妳好, 你號 | 天氣, 天啟, 天期, 天其, 天起 |
| 快拼 for the same phrase | `sc`: 你好 is number 104 of 150 before the first use, and first after three uses | `wf`: 天氣 is first of 310 |
| After the pick | Commit 你好. Add one count to the phrase 你好 in the model. | Commit 天氣. Add one count to the phrase 天氣 in the model. |

The examples show the two ways to find a phrase. 天氣 has its own score in the model. 你好 has almost none, so the core finds it through the pair 你 → 好. Section 6 has the details for 你好, the tables that the core reads, and the case in which the user picks 你 first.

## 2. Goal and scope

### 2.1 Two different modes (decided)

DIME gets **連打快拼** as a fourth choice (value 3) in 重碼選字方式. Each input method has its own choice. Only one choice is active, so 連打快拼 never runs together with 智慧選字.

| Subject | 智慧選字 | 連打快拼 |
|---|---|---|
| End key | One for each code | One for the full input |
| Conversion | At once, after each code | When the user picks |
| Boundaries between codes | Known | Unknown. The search must consider each possible boundary. |
| Keys | Converted | Kept until the user picks |
| Change in this plan | None | New |

The end key is the main difference. Both modes share the single-character tables, the language model, and the scores.

Dayi and Array have no 快拼 at first. For them, this mode does LD only.

Dayi also gets 二碼模式 (section 4.6). It is a separate mode. It uses the engine of 智慧選字 and has its own key rules. It is not part of 連打快拼.

### 2.2 Touch keyboards: fewer taps (decided)

On a touch keyboard, users usually do not type an end key for each code. The goal there is a smaller number of taps. So 連打快拼 is the main mode in LIME on touch (**accepted**). An end key or a tone is an optional hint. Section 9.4 compares the modes by taps.

### 2.3 Mode for each platform

**On Android, the keyboard decides the mode (decided).** With a touch keyboard, 連打快拼 is active. With a physical keyboard, the choice of the user is active. **On Windows, there is no automatic change for now (decided).** The choice of the user is active with each keyboard. The user can select 連打快拼 by hand. Section 8.4 gives the reason and the rules for later.

| Platform | Keyboard | Mode |
|---|---|---|
| Windows (DIME) | Physical | The choice of the user in 重碼選字方式 |
| Windows (DIME) | Touch | The choice of the user in 重碼選字方式. No automatic change for now. |
| macOS (LIME) | Physical | 智慧選字 and 連打快拼 are choices |
| Android (LIME) | Touch | 連打快拼 |
| Android (LIME) | Physical keyboard attached | 智慧選字 is a choice |
| iOS (LIME) | Touch only | 連打快拼. iOS does not give physical key input to a third-party keyboard. |

### 2.4 What the core and the host do

| Core | Host |
|---|---|
| Key rules and keyboard maps | Key and touch events |
| Possible splits of the input | Marked text and commit to the application |
| Search and order of the results | Candidate window or candidate bar |
| Session: keys, open phrase, rest of the input | Settings and their storage |
| Learning and its transaction | Threads and the time of each write |
| QP codes and QP search | iOS file access, locks, and synchronization |

**Out of scope:** changes to 智慧選字, English words, emoji, 繁簡轉換, sounds, and new training of the language model.

## 3. Rules for the core

Each rule can be tested. "Fixed in LIME first" means that lime-core copies the rule after LIME fixes the bug. On 2026-12-22, LIME reported local fixes for bugs 1 to 8, 10 to 20, 22, and 23, and for parts of bugs 9 and 21. LIME did not push them, and nobody checked them for this document.

| No. | Rule | Mark |
|---|---|---|
| 1 | The core keeps the typed keys. It converts them to standard keys for the search only. | Same as LIME |
| 2 | A pick uses the keys of the picked text. The rest stays. The core stores this key range with each result. | Fixed in LIME first (bugs 3, 4) |
| 3 | A pick that uses all keys ends the phrase. | Same as LIME |
| 4 | Phonetic: a missing tone matches each tone. A typed tone must match, and it ends the syllable. | Fixed in LIME first (bug 22) |
| 5 | Phonetic: Space is the first tone of the syllable before it only if each earlier syllable has a typed tone or a Space, and the table has a character with this tone. This includes an input of one syllable. The rule is the same at the end of the input and before more keys. Otherwise Space changes nothing in the list, also when more keys follow. One exception: if the syllables before and after the Space would join to one syllable, the Space stays as a boundary between them. The core removes one leading Space from the rest. | Decided (rule of LIME, pull request 276, 2026-12-23). Section 13.10 has the examples. |
| 6 | Tone processing is for phonetic only. `3`, `4`, `6`, and `7` are normal keys in other tables. These tables use `code`. Dayi 二碼模式 uses `code3r`. | Decided |
| 7 | Standard and ETEN keyboards support LD. | Android today. Fixed in LIME first for iOS. |
| 8 | Hsu and ETEN26 have no LD, because one key has two meanings. | Android rule, intended. Open decision for the core. |
| 9 | Hsu and ETEN26: a tone key after the first position gives the tone. | Fixed in LIME first (bug 14) |
| 10 | Backspace removes one typed key and searches again. | Same as LIME |
| 11 | If Backspace removes the last key of the rest, the open phrase ends. Rule 12 applies. | Fixed in LIME first (bug 11) |
| 12 | If the input ends early, two or more picks are one phrase for learning. A single pick is dropped. | Decided for both systems (LIME, 2026-12-24) |
| 13 | A phrase that the core builds at runtime depends on the current keys only. A cache holds no session state. | Fixed in LIME first (bugs 10, 13, 18, 19) |
| 14 | A learned phrase can start a longer phrase. | Fixed in LIME first (bug 23) |
| 15 | Learning uses the code of the picked row. It looks up a code by text only if the pick has none. | Fixed in LIME first (bug 2) |
| 16 | If a character has no row or an empty code, learning saves nothing for this phrase and continues with the next phrase. | Fixed in LIME first (bugs 5, 6, 7, 17) |
| 17 | A repeated phrase adds 1 to its count. Each phrase adds only one count for one use. | Fixed in LIME first (bugs 1, 15) |
| 18 | LD learning takes two to four units and at most four characters. | Same as LIME. Design B can permit eight characters: open decision. |
| 19 | A saved code has standard keys. | Fixed in LIME first (bugs 8, 9) |
| 20 | A pick of a runtime phrase also makes the phrase available for QP. | Open decision. LIME calls it a new feature. In design B it needs no extra row. |
| 21 | Two commits in one input session raise a related pair. A pair with a score over 20 becomes an LD phrase. | Same as LIME. Design B uses the transitions of the model: open decision. |
| 22 | The English word check for a related pair reads the second word. | Android: fixed in LIME first (bug 21). iOS: intended difference. |
| 23 | QP uses the first key of each code. It needs no tone step. It is for phonetic only at first. | Decided |
| 24 | LD uses only pieces that are real syllables. The single-symbol rows (`s` → ㄋ) stay for an input of one piece. | Accepted (section 4.3) |
| 25 | Dayi 二碼模式: each character has two keys, the first and the last key of its code. | Decided (section 4.6) |
| 26 | Dayi 二碼模式: two keys need no end key. A character with a one-key code uses this key and then Space. With no open code, Space adds a blank. | Decided ([LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md), section 2) |
| 27 | Array has no first-and-last-key rule and no QP. LD treats a short code as one more code of the character. | First part decided. Second part proposal (section 4.7). |
| 28 | The order of the results depends only on the keys and the data. With equal scores, the phrase with the best front character is first. Single characters keep the order of the table. Only the rows with the typed tone give this order. The typing speed has no effect. | Same as the LIME fix of 2026-12-23 |
| 29 | A learning batch belongs to one input and to its table. A change to another table ends the open phrase. A changed row in the same table does not end it, because LIME writes the scores of characters during the input. | The first part is the same as the LIME fix of 2026-12-23. The last sentence is from the session (2026-12-24). |
| 30 | Input with tones: a phrase row matches if each of its characters has the typed syllable and tone in the table. The row itself has no tones, so the core checks the characters. | Decided (rules of LIME, 2026-12-23) |
| 31 | The list has this order: at most 3 phrases, at most 5 characters of the first syllable, the other phrases, the other characters, and last the rows that contradict a typed tone. The last group is no exact match. A phrase with more keys is before a phrase with fewer keys. With equal keys, the rows of the table are first, then the phrases that the model knows as a whole, and then the phrases from parts. In each of these groups, the order of the table or the score decides. If the full input is one code, at most 5 characters are before the phrases. | Decided (rules of LIME, 2026-12-23) |
| 32 | A phrase never pushes the characters of the first syllable out of the list. | Decided (rules of LIME, 2026-12-23) |
| 33 | A pick uses exactly the typed keys of its characters, with the tones. | Decided (rules of LIME, 2026-12-23) |
| 34 | A neutral tone (`7`) after the first syllable of a phrase fits each tone. For example, `a8a87` gives 媽媽. | Decided (rules of LIME, 2026-12-23) |
| 35 | An idle tone key belongs to the character before it and changes no result, also when more keys follow. A tone key or Space is idle if no result can end with it: a tone that no character with these keys has. For example, `wu0fu4` and Space keeps 天氣, and a pick uses all seven keys. Rule 41 has the case of several tones. | Proposal, from the review of 2026-12-23 |
| 36 | The first entry of the list is the highlighted result. A Space that changes nothing in the list also keeps the highlight. | Decided (rule of LIME, 2026-12-23) |
| 37 | Session of LIME: the first Space at the end never picks. A second Space commits the highlighted result. | Decided for LIME (2026-12-23). Open for DIME: open question 14. |
| 38 | If the first five characters come from another division of the keys, five characters of each other complete front syllable that ends with a typed tone follow directly. For example, `5j 56` keeps 豬 near the start. | Decided (2026-12-24) |
| 39 | Phonetic: the list has at most five known phrases whose last syllable is unfinished, for example 體育會 for `wu3m4cj`. Without a typed tone, they follow the characters of rules 31 and 38. If a known phrase takes exactly all keys, they follow the other phrases. With a typed tone, the first group of rule 31 can have some of them, and the group still has at most three phrases. (1) If there is a complete phrase, it stays first. They follow it and the known phrases with the same number of keys. (2) If only characters are complete, a phrase from the table or from the learning of the user comes before the characters. A phrase that only the model has follows the first character. If the last key is a typed tone, the last syllable is complete, and none of these phrases are in the list. A Space without an effect keeps them. | Decided for LIME (2026-12-24). DIME does not ask for them yet. |
| 40 | With a typed tone, the first character of the table stays first in its syllable. The characters that start the first group of phrases follow it, in the order of the phrases. For example, `56j4` gives 直, 植, 職. After a use of 職務, it gives 直, 職, 植. Phrases from parts do not count, and also phrases whose first character takes another number of keys. The other characters keep the order of the table. Without a typed tone, or if the full input is one code, nothing changes. | Decided by the owner (2026-12-24): the order stays as built. For example, `56j4` gives 植物, 職務, 直, 植, 職. `5j` has no tone, so it keeps the order of the table: 主, 著, 着, 竹, 住, and then phrases. [LIME_LD_RESULTS.md](LIME_LD_RESULTS.md) has the measurement. |
| 41 | Phonetic, several tones in a row after one syllable: only the last one counts, if the table has a character of the syllable with this tone. `cl63` gives the list of `cl3`, and `cl36` gives the one of `cl6`. A Space directly after the syllable is its first tone and one of these tones, so `cl 3` gives the list of `cl3`. A Space after a tone is no tone. If no character has the last tone, all keys stay as typed, and rule 35 decides: `su37` gives the list of `su3`, and `cl637` gives the one of `cl6`. Each syllable is decided alone. A pick takes all typed keys, and Backspace removes one typed key. The search drops the keys without an effect before it starts, so the list is equal for keys that come one by one and at once. | Decided by the owner (2026-12-24) |

## 4. How each input method saves keys

The way to save keys is a property of the input method (**decided**):

| Input method | How the user saves keys | Is the boundary between characters known? | Column |
|---|---|---|---|
| Phonetic | Omits the tones, or uses 快拼 | No, without a tone key | `code` or `code3r` |
| Dayi | 二碼模式: the first and the last key of each character | Yes, after each second key | `code3r` |
| Array | 簡碼 (short codes) of the table | No. A short code can also start a longer code. | `code` |
| Others | Nothing new | No | `code` |

The language model is the common part. The search over the boundaries is common to all input methods in LD. 二碼模式 does not need it. Sections 4.2 to 4.5 are for phonetic. Section 4.6 is for Dayi, and section 4.7 is for Array.

### 4.1 One search for all input methods

The LD search is the same for all input methods. An input method supplies one function only: **the characters for one piece of the keys**. Phonetic is the only input method with a tone step inside this function.

| Input method | Piece | Lookup |
|---|---|---|
| Phonetic | Ends with a tone key | Column `code` |
| Phonetic | Has no tone key | Column `code3r`, which holds the code without the tone |
| Phonetic | Ends with Space | Column `code` with the keys before the Space, because the first tone has no stored key |
| All others | Any | Column `code` |

The meaning of the two columns for phonetic is decided. The choice for each piece is accepted.

LIME makes this choice one time for the full input today. In `su3cl3` it removes the tones and then reads the column `code`, so it does not find 你. This is bug 22. A choice for each piece corrects it.

All bundled tables that were read have the column `code3r`. Only `phonetic` and `phoneticcomplete` fill it and have an index for it.

DIME reads its phonetic table from the file `Phone.cin`, which has no toneless column. Today, DIME finds a missing tone only with the wildcard key `?`. It then searches the file one time without the tone and one time with the wildcard. LD needs this lookup several times for each key. So DIME needs a table with `code` and `code3r` in `lime.db`, made from the CIN file. The full Dayi table on the branch `jrywu/dayi-full-table` shows the method: the host supplies the rows and a version, and the store imports them one time.

### 4.2 Mixed tones

The rule is: a missing tone matches each tone, and a typed tone must match. The table shows the place of the wanted phrase. "Model phrases" and "table phrases" are defined in section 9.1. "Unknown phrases" are not in the model.

| Input | Model phrases: first / first 5 | Table phrases: first / first 5 | Unknown phrases: first / first 5 |
|---|---|---|---|
| No tone | 90.8% / 99.8% | 79.2% / 97.8% | 19.8% / 36.2% |
| Tone on the last character only | 93.7% / 99.9% | 84.2% / 98.8% | 25.0% / 42.8% |
| Tone on the first character only | 94.5% / 100% | 85.9% / 98.8% | 23.8% / 41.8% |
| Tones at random, one half | 93.5% / 100% | 85.4% / 98.8% | 24.8% / 44.0% |
| All tones, no key for the first tone | 96.4% / 100% | 90.3% / 99.4% | 33.2% / 51.8% |
| All tones, Space for the first tone | 97.3% / 100% | 92.5% / 99.8% | 36.8% / 63.4% |

Each tone helps. No tone is necessary for a known phrase in the first five results.

### 4.3 Pieces that are not syllables

The phonetic table also maps single symbols to themselves, for example `s` → ㄋ. LD must not use such a row, because it is no syllable. Without tones, the table has 437 different pieces. 423 are real syllables. The other 14 are `1 2 a c d e f q r s v w x z`.

| Measurement, no tones | All rows | Real syllables only |
|---|---|---|
| Splits of `rupwu0wu0fucpcl` (今天天氣很好) | 512 | 8 |
| Median and 95th percentile of splits | 8 and 64 | 4 and 8 |
| Inputs with only one split | 0.9% | 14.7% |
| Time for each key, median and 95th percentile | 1.6 ms and 6.2 ms | 1.2 ms and 4.6 ms |
| Places of the wanted phrases | | No difference |

The ranking does not change, because the model has no words for single symbols. The filter reduces the time by about one quarter. It also keeps symbols out of the results.

### 4.4 True ambiguity

`vu0` is 先 (ㄒㄧㄢ) or 西安 (ㄒㄧ ㄢ). Both have the first tone, so the tone keys do not separate them. 先 is first with −3.16. 西安 is seventh with −4.46.

Many phrases have a second possible split. Few have a second split that is also a known word:

| Input | Readings | With a second split into real syllables | A known word has the same keys and another boundary | That word has a higher score |
|---|---|---|---|---|
| No tones | 147,275 | 127,250 (86.4%) | 567 (0.4%) | 355 |
| All tones, no key for the first tone | 147,275 | 112,856 (76.6%) | 54 | 44 |
| All tones, Space for the first tone | 147,275 | 111,662 (75.8%) | 0 | 0 |

The 567 phrases are the difficult ones. The wanted phrase is first in 15.9%, in the first five in 51.9%, and in the first ten in 69.0% of these cases. Examples are 彼岸 (`1u0`, seventh), 耳栓 (`-gj0`, third), and 補稅 (`1jgjo`, seventh). 456 of the 567 phrases have two characters.

The largest question is how much a known boundary would help. The test gave the search all boundaries:

| No tones | Boundaries unknown | All boundaries known |
|---|---|---|
| Model phrases, first / first 5 | 90.8% / 99.8% | 90.8% / 99.8% |
| Table phrases, first / first 5 | 79.2% / 97.8% | 79.4% / 97.8% |
| Unknown phrases, first / first 5 | 19.8% / 36.2% | 20.0% / 37.4% |

**The model solves almost all boundaries.** The remaining errors are characters and words with the same sound. A tone helps with them. A separator does not.

### 4.5 An explicit boundary

| Choice | Advantage | Conflict |
|---|---|---|
| **Pick from the list** (recommended) | No new key. 0.4% of the phrases need it. The user sees both results. | The user must look at the list. |
| Separator key, for example `'` | `vu'0` gives 西安 first. | On the ETEN keyboard, `'` is ㄘ. A touch keyboard has no free key for it. It is one more tap. It helps only with 567 phrases. |
| Space as the first tone | `vu 0 ` gives 西安 first, and all 567 cases become clear if the user types all tones. | It is no longer a preferred choice. In 連打快拼, Space takes the first result (accepted, section 8.1). Space cannot also be a tone inside the input. |

Space has these functions today:

- **LIME, phonetic:** the first Space after a syllable is the first tone. A second Space, or Space with an empty buffer, picks the marked result.
- **LIME, other input methods:** Space picks the marked result.
- **DIME, phonetic:** Space or Enter converts the syllable. A syllable without a tone key then has the first tone. In a candidate list, Space picks, or it shows the next page if that option is on.

If LIME keeps its rule for the first Space on touch, rule 5 stays. A tone on `4`, `3`, `6`, or `7` keeps its function in each choice.

### 4.6 Dayi: 二碼模式 (decided)

**The rule.** The user types two keys for each character: the first and the last key of its full code. A code with two keys does not change. For example, a character with the code `abcd` has the two-key code `ad`. The mode does the same as the product 大易二碼. [LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md) defines the keys, the candidate list, the punctuation, and the data. This section gives the reason and the measurements.

**The main point is the fixed length.** Each character has two keys, so the core knows the boundary without an end key:

- The core can convert after each second key, with the engine of 智慧選字.
- There is only one way to cut the keys. The mode needs no search over boundaries.

**It must be a mode.** The two-key codes have 1,522 different values with two keys. 1,369 of these values are also full codes in the table. The core cannot know which one the user means. So the user selects 二碼模式, and the core then reads two-key codes only.

**The reason for Space after one key.** 87 characters have a code with one key. They are 6.9% of the text. Without this Space, all positions after the character can move by one key. In the long test text, 72.6% of the characters were then right, and 94.7% with the Space. The Space costs 0.07 keys for each character.

**The result in short.** Section 9.7 has all numbers.

| | Full codes, LD | 二碼模式 |
|---|---|---|
| Keys for each character in text | 2.68 | 2.00 |
| Characters for one code, median / largest | 1 / 10 | 7 / 62 |
| One character alone: first / first 5 | 99.2% / 100% | 90.6% / 99.6% |
| Right characters in 40 sentences | 98.1% | 98.1% |
| Unknown phrases: first / first 5 | 87.2% / 99.0% | 41.2% / 71.4% |

So 二碼模式 is good for text that the model knows. It is weak for names and other unknown phrases. The effect of one learned use is not measured yet.

**Storage.** The two-key code goes into the column `code3r` of the table `dayi`. The owner approved this work, and the worker for the Dayi table does it. The mode itself is still design only. See [LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md), section 3.

### 4.7 Array: short codes (decided: no new rule)

Array saves keys with its short codes (簡碼). It has no design with the first and the last key. So the core adds no such rule and no 快拼 for Array.

There are two types of short codes:

| Type | Example | Where |
|---|---|---|
| Letters only | 的 `t` (full code `lplh`), 我 `lo` (`lox`), 你 `jc` (`kjc`) | In the LIME table `array`, together with the full codes |
| One or two letters and a digit | 到 `a2`, 要 `a0`, 元 `aa2`, 次 `aa7` | In a separate file of DIME, `Array-shortcode.cin` |

The behavior of DIME today is in its document `SMART_ARRAY.md`.

**A short code is also the start of longer codes.** In the LIME table, all 30 codes with one key and 885 of the 910 codes with two keys start a longer code. So the core cannot end a character when it finds a short code. LD treats it like this (**proposal**):

1. A short code is one more code of the character. The core keeps two possibilities: the character ends here, or the code continues.
2. The next keys and the model decide. The search is the same as for the syllables of phonetic.
3. For one character alone, the order of the table stays. A short code then keeps its known place.
4. A digit is no Array root. So a digit after one or two letters always ends the character, and this boundary is known.
5. `w` and a digit, and `hg` and a digit, stay the symbol groups.

The user can mix short and full codes. The core does not ask for a mode.

| Codes that the user types | Taps for each character in sentences | Right characters in 40 sentences | Unknown phrases: first / first 5 |
|---|---|---|---|
| Longest code, end key for each | 4.05 | 263 of 263 | 93.6% / 100% |
| Longest code, LD | 3.05 | 263 of 263 | 85.4% / 98.8% |
| Shortest code without digits, LD | 2.51 | 260 of 263 | 82.0% / 98.2% |
| Shortest code with digits, LD | 2.12 | 260 of 263 | 79.4% / 97.8% |

So LD keeps the advantage of the short codes, and it also removes the end key.

## 5. Data

### 5.1 Two designs

The owner decided for design B. Design A stays here for the comparison.

| | Design A: copy the LIME rows | Design B: shared model (**decided**) |
|---|---|---|
| Input method table | Characters and phrases | Characters. Phrase rows of existing tables stay as direct matches (proposal). |
| Phrases | One set for each input method, with codes | One set for all input methods, in `ngram`, without codes |
| LD | Finds a stored phrase code. Builds other phrases from at most five earlier results. | Divides the keys, reads the characters, and ranks the paths with the model |
| QP | Finds a stored QP row | Finds a row in a derived index |
| Learning | One LD row and one QP row for each input method | One count for the phrase, stored as text without a code (accepted). All input methods use it. |
| Old LIME versions can read it | Yes | They see the characters. They do not see new phrases. |

Facts about the tables of LIME commit `be9fa5ad`:

- `phonetic`, `dayi`, `dayiuni`, `array10`, `cj`, `cj5`, and `pinyin` have no phrases. `array` has three rows with a symbol and a variation selector.
- `phoneticcomplete` has 60,191 phrase rows of 113,772. `dayiunip` has 90,332 of 136,157. `hs` has 147,205 of 190,506.
- The model has 160,997 vocabulary phrases with two or more characters. With the reading rows, it has 230,590 phrases.

### 5.2 Tables that contain phrases

Rules for design B (**proposal**):

1. The core does not change or delete rows of a user's table.
2. If the full input is a code of the table, the rows of the table come first, in the order of the table. This keeps a user's own order, custom phrases, and rows that LIME learned.
3. Results from the model follow. The core removes duplicates.
4. For an input that is longer than one code and has no table row, the results of the model come first.
5. LIME counts for learned rows stay in the table. The core does not copy them to the model, because one use can raise several rows.

### 5.3 What a user would lose without the phrase rows

Rule 2 keeps these phrases. The table shows what the model alone covers.

| Table | Different phrases | In the vocabulary | In the vocabulary or the readings | Not in the model |
|---|---|---|---|---|
| `phoneticcomplete` | 24,372 | 82.7% | 98.6% | 333, for example 衛星通信, 人民法院, 單賣 |
| `dayiunip` | 90,307 | 58.6% | 76.1% | 21,619, for example street names (吉安街), sentences, 科學高中 |
| `hs` | 126,960 | 38.6% | 48.4% | About 65,500, for example law texts |

So the model can replace the phrases of `phoneticcomplete`. It cannot replace the phrases of `dayiunip` and `hs`.

### 5.4 Codes for a phrase

A phrase code depends on the input method.

| Table | Rule in the bundled data |
|---|---|
| `phoneticcomplete` | LD: all codes without tones. QP: the first key of each character. |
| `dayiunip` | Two characters: first and last key of each. Three or four: first key of each. Five: first key of the first four characters. The rule fits 76% to 99% of the rows, depending on the length. |
| `hs` | Two characters: first and last key of each. Other lengths have their own rule. |

These rules are facts about the tables. The core supports QP for phonetic only at first. The phrase rows of `dayiunip` and `hs` stay direct matches, so their users lose nothing. The rule of `dayiunip` for two characters gives the same keys as 二碼模式, if both characters have at least two keys. LIME learns a QP row for phonetic only. For other tables, LIME saves the joined code only.

**Characters with several codes.** Phonetic has 5,571 such characters of 27,527. The derived QP index holds each combination, up to 64 for one phrase. A picked code does not need this rule, because the pick has one code. For a character with several readings, the reading rows of the model (`@su3 cl3` → 你好) identify the right reading for 141,608 phrases.

**Codes without a clear end.** Dayi and Array codes have no end mark. A Dayi phrase of four characters has 220 splits (median) and up to 6,532. The ranking still works, because few splits give a known phrase: 99% first places for known phrases, and 84% to 87% for unknown phrases.

### 5.5 How the core identifies learned QP rows

| Option | Advantage | Disadvantage |
|---|---|---|
| A. No mark, as in LIME today | No schema change | The core cannot clear or rank QP rows separately |
| B. Mark in the unused column `related` of the table | No new column | Import, export, and synchronization must keep it. Old rows have no mark. |
| C. New table for learned rows | Clear origin | Old LIME versions do not see new phrases. The iOS outbox needs one more table. |
| D. One count for the phrase in `ngram`. The core derives the codes. | One row for all input methods. No QP row to identify. | LIME needs the `ngram` table first. |

Design A uses option A. Design B uses option D (**accepted**). The core can estimate the origin of old rows: a phonetic row with `basescore` 0 or empty, two to four characters, and one key for each character.

### 5.6 Writes and transactions

- A key event never writes.
- One finished input makes one learning batch. `Connection::write` writes the full batch in one transaction. An error removes the full batch.
- The host calls the write on one serial worker. A second process waits for the SQLite lock and does not block a key.
- `Model` waits 30 ms for a lock during a normal operation. It waits up to 1 second during learning.
- After a write by another process, `PRAGMA data_version` tells the core to clear its caches.
- Only one process builds a derived table. It uses one transaction. The other processes use LD without QP until the table is ready.

### 5.7 iOS hot and cold databases

- The keyboard writes only to the hot database. Each learned row also gets a `learn_outbox` entry in the same transaction.
- The outbox identifies a row by its text keys. It never uses a row number.
- Design A sends LD rows, QP rows, and pairs. Design B sends counts of `ngram` rows. This needs a new outbox type.
- The derived QP table needs no synchronization. Each database can build it again.
- The settings app owns the cold rows. Learning must not restore a row that the user deleted there.

### 5.8 Cost for DIME

Windows loads the core into each process that uses DIME. So memory in each process is important. The 61 MB layout of the prototype is not acceptable for DIME. The test in this table kept all data in SQLite.

| Data | Place | Measured |
|---|---|---|
| Characters of the input method | SQLite table | 2.0 MB for `phonetic` |
| Model | SQLite table `ngram` | 16.2 MB on disk, one file for the user |
| QP index | **SQLite table, built once** | 4.4 MB on disk with phrase numbers. 0.08 ms for the first ten rows. |
| Phrases for LD | SQLite, read by first character as the selection graph does today | Phonetic: median 1,540 rows for each new start position, 2.3 ms to 3.5 ms in Python. Dayi and Array: about 500 rows, 0.8 ms. |
| SQLite page cache | Memory of each process | 2.2 MB, with a limit of 2,000 KiB |
| Best paths, transitions, and rows of the current input | Memory of the session. Free it when the input ends. | Less than 4.1 MB, which includes Python data. A Rust session needs less. |

- **The QP index must be a table.** An index in memory costs 3.8 MB to 5.6 MB and about 0.2 s in each process. A table is built one time for each pair of table version and model version.
- **LD needs no derived table.** A table with the LD codes of all phrases was faster to search, but it is large. Together with the QP rows, it added 25 MB for phonetic, 31 MB for Array, and 57 MB for Dayi.
- **One change in the model file is necessary.** 69,593 phrases have only a reading row. 你好 is one of them. LD for Dayi or Array cannot find them by the first character. The model builder must give each phrase a row with an empty context. A table with all phrases takes 5.8 MB.
- A process that does not use 連打快拼 needs none of this data.

## 6. Query flow for one key

This section gives the details behind section 1.1, with real rows. Scores are logarithms to base 10. A higher score is better.

```mermaid
flowchart TD
  K[Key press] --> S[Session: add key, convert to standard keys]
  S --> P[For each start position: possible pieces that end at this key]
  P --> C[(Input method table: characters of each piece)]
  C --> W[(ngram: phrases and transitions)]
  W --> R[Rank the paths. Keep the best 30 for each position.]
  S --> Q[(quick: QP rows for the full input)]
  R --> L[One list: table rows, LD results, QP results]
  Q --> L
  L --> H[Host shows the list]
  H --> A[User picks]
  A --> E[Edit plan: text to commit and the rest of the keys]
  A --> B[Learning batch on the worker]
  B --> D[(ngram: add one count)]
```

### 6.1 LD: the key `l` after `suc`

The session has the keys `suc`. It keeps the best paths for the end positions 1, 2, and 3. The user now types `l`.

1. **Make the pieces that end at this key.** They are `l`, `cl`, `ucl`, and `sucl`. Only a piece whose start position has a path can continue. `su` is a syllable, and `s` and `suc` are not complete. So only `cl` after `su`, and `sucl` from the start, remain.
2. **Read the characters.** Table `phonetic`, column `code3r`, key `cl`. The result includes 好 (`cl3`), 號 (`cl4`), and 浩 (`cl4`). `sucl` is no syllable. The characters for `su` are in memory from the second key: 你, 呢, 妳, 擬, and others.
3. **Read the model.** Table `ngram`:

   | Read | Key | Result |
   |---|---|---|
   | Single character | context empty, word 好 | −2.509 |
   | Transitions from 你 | context 你 (209 rows) and `~你` (73 rows) | 好: −2.308 |
   | Phrases from the start position | phrases that start with 你, 呢, 妳, 擬, and others | 擬好: −6.102 |
   | Phrases that have only a reading row | today context `@su3 cl3`, later the row of section 5.8 | 你好: −7.5, 妳好: −7.5 |

   The rows for 你 stay in memory until the input ends.
4. **Calculate the scores.** For each path, the core takes the better of two values: the transition score, or the single score with a penalty. For phonetic, the prototype gives each phrase a bonus of 0.75. The selection graph gives this bonus only to a phrase with a reading row.

   | Result | Calculation | Score |
   |---|---|---|
   | 你好 as a pair | 你 −2.265 + transition −2.308 | **−4.573** |
   | 你好 as a phrase | −7.5 + 0.75 | −6.75 |
   | 擬好 | −6.102 + 0.75 | −5.352 |
   | 呢好 | −3.013 + penalty −0.005 + 好 −2.509 | −5.527 |
   | 妳好 | 妳 −3.168 + penalty −0.149 + 好 −2.509 | −5.825 |

   妳 → 好 also has a transition, but it gives −5.870, so the core takes the other value.
5. **Make the list.** 你好, 擬好, 呢好, 妳好, 你號. The results for the front follow: 你, 呢, 妳. Each result has its key range. 你好 has keys 1 to 4. 你 has keys 1 and 2.
6. **Keep** the best 30 paths for position 4.

你好 has no row with an empty context. LD finds it only through the transition 你 → 好. LIME today shows 呢好 for `sucl` with the table `phonetic`, and 你好 is not in the list.

### 6.2 What happens after a pick

| Pick | Edit plan | Write on the worker |
|---|---|---|
| 你好 (keys 1 to 4) | Commit 你好. No key remains. | `ngram` (empty context, 你好): `userscore` + 1 |
| 你 (keys 1 and 2) | Commit 你. The rest is `cl`. The phrase stays open. | Nothing yet |
| Then 好 | Commit 好. The phrase is complete. | The same row for 你好, + 1, and the transition 你 → 好, + 1 |

No LD row and no QP row goes into the table `phonetic`. The formula of the selection graph gives a new phrase the base −6 and adds log10(1 + 30 × uses). So 你好 has −4.51 after one use, −4.22 after two uses, and −4.04 after three uses.

This base applies only if the phrase has no base score. With the base −7.5, 你好 would have −6.01 after one use. So the change in section 5.8 needs a real base score for these phrases, or the formula needs a lower limit.

### 6.3 QP: the keys `sc`

1. **Read the QP index.** Table `quick`, input method phonetic, key `sc`, first ten rows. The index holds 150 phrases for `sc`. The rows are in the order of their base score: 女孩 −4.12, 南韓 −4.28, 農會 −4.33, 男孩 −4.34, 南海 −4.54.
2. **Read the learned phrases.** The core reads the phrases with a count and compares their codes. There are few of them. They keep their score with the count.
3. **Combine.** Before the first use, 你好 is in position 104 of 150, because it has only −7.5. After one use it is fifth. After two uses it is second. After three uses it is first.
4. **Place in the list.** If `sc` is also a syllable or a table row, those rows come first. Then the LD results follow, and then QP.
5. **Pick.** The write is the same as in section 6.2. The index does not change.

With the pair score (section 9.3), 你好 is in position 7 of 150 before the first use.

## 7. Modules, state, and C interface (first proposal)

**The code is different from this proposal of 2026-12-22.** The section stays as a record. The present state is:

- [lime_ld.h](../include/lime_ld.h) and [lime_learn.h](../include/lime_learn.h) have the C interface. The text is UTF-8. The host gives the rows of its table with a callback, and lime-core opens the model and the learning file by their paths.
- The modules are `src/keys.rs`, `src/codes.rs`, `src/continuous.rs`, `src/ld.rs`, `src/typing.rs`, `src/quick.rs`, and `src/learn.rs`. `src/ld_ffi.rs` and `src/learn_ffi.rs` have the C functions. There is no `continuous_ffi.rs`.
- `src/table.rs` is only for the tests and the measurements on Windows.
- `scripts/build_quick_index.py` makes the index of 快拼 in the model file. The library has no function `lime_quick_build`.
- Section 15 describes the session, the learning, and 快拼.

| Module | Content | Reuse |
|---|---|---|
| `src/keys.rs` | Shifted keys, keyboard maps, and tones. No state. | New |
| `src/table.rs` | Characters for one piece, direct matches, reverse lookup | `src/sqlite.rs`, and the statements of `src/dayi.rs` |
| `src/continuous.rs` | LD session: keys, paths, open phrase, learning batch | Score functions of `src/selection.rs`, rows of `src/model.rs` |
| `src/quick.rs` | QP rule, QP index, QP search | `Model` and `Connection::write` |
| `src/continuous_ffi.rs` | C interface | `Text` and the panic boundary of `src/model_ffi.rs` |

`selection::Graph` takes one complete unit at a time, so it needs known boundaries. LD needs a graph over key positions. It can share the score functions and the model rows. 智慧選字 keeps its graph without a change.

| State | Owner | End of life |
|---|---|---|
| Typed keys and their map to standard keys | Session | Commit, cancel, or last Backspace |
| Best paths for each position, with key ranges | Session | Change of the keys before that position |
| Transitions of the last words | Session | End of the input |
| Open phrase, with the code of each picked character | Session | Last pick, cancel, Backspace to empty, table change, end of input |
| Learning batch | Session, then worker | After the transaction |
| QP index | Database | New table version or model version |

The names are provisional. Text uses the existing type `Text` with UTF-16 units.

```c
Session* lime_ld_open(Model*, Text table, const LdOptions*);
void     lime_ld_close(Session*);

// Input. Each call returns a new revision.
int lime_ld_key(Session*, Text key, uint64_t* revision);
int lime_ld_backspace(Session*, uint64_t* revision);
int lime_ld_cancel(Session*);

// Results. The visitor gets word, code, kind, and the typed key range.
int lime_ld_candidates(Session*, uint64_t revision, size_t first, size_t count,
                       LdVisitor, void* context);

// A pick returns the text to commit and the rest of the keys.
int lime_ld_pick(Session*, uint64_t revision, size_t index, LdEdit*);
int lime_ld_confirm(Session*, uint64_t action, int applied);

// End of the input. The batch does not depend on the session.
LearnBatch* lime_ld_finish(Session*);
int  lime_learn_apply(Model*, const LearnBatch*);
void lime_learn_free(LearnBatch*);

// QP index. The host calls this on a worker.
int lime_quick_build(Model*, Text table, Text table_version);
```

`lime_ld_pick` rejects an old revision. `lime_ld_confirm` keeps the learning only after the host applied the edit. The core does not read settings. `LdOptions` holds the keyboard type, the QP switch, the learning switches, and the limits.

## 8. Use in DIME and LIME

### 8.1 DIME

The mode of section 2.1 is decided. The first, second, and last points are **accepted**. The others are **proposals**:

- 滿碼自動上字 and 打字時同步組字 are hidden in this mode, because the mode always shows results and never ends at one code.
- Space takes the first result.
- Digits are phonetic keys. They cannot pick while the user types. A step such as the Down key must come first.
- The limit for the input length must be longer than one code.
- 快拼 has its own switch, for phonetic only.
- Build phonetic first. Dayi follows, and then Array and the generic input method.

二碼模式 has its own key rules. These points do not apply to it. In 二碼模式, Space with no open code adds a blank.

The store of DIME already has the model, the transitions, and the reading rows. It needs the table with `code3r` (section 4.1) and the QP table (section 5.8). A Dayi pick must not write into the managed rows of the full Dayi table.

### 8.2 LIME

LIME uses the session instead of the search code in both `SearchServer` classes. LIME needs these things first:

1. A SQLite provider for Android and iOS. `src/sqlite.rs` works only on Windows today.
2. The table `ngram` in `lime.db`. The v105 database has no model.
3. The outbox type of section 5.7 on iOS.

The size changes like this: `phonetic` (2.0 MB) and the model (16.2 MB) replace `phoneticcomplete` (7.4 MB). As compressed files, they are 0.6 MB, 6.1 MB, and 3.1 MB. A model with only phrases and readings takes 9.5 MB, but 你好 then loses its transition.

### 8.3 The reference cases with design B

| Area | Cases | With design B |
|---|---|---|
| `remap` | 11 | No change |
| `split` | 12 | The key ranges apply. The function `getRealCodeLength` goes away. |
| `session` | 15 | The steps apply. The written rows change. |
| `learning` | 25 | The rules for which phrase to learn apply. The rows change to counts in `ngram`. |
| `runtime` | 11 | The search replaces the runtime phrase. A case can only ask that a result is in the list. |
| `query`, `settings` | 14 | The table rows keep their order for a direct match. The order of other results changes. |

So design B needs a second expected result for the writes and for the order. The cases remain the comparison for design A.

### 8.4 DIME with the Windows touch keyboard

**Decided: DIME does not change the mode automatically on Windows touch for now** (choice 3 below). The user can select 連打快拼 by hand in 重碼選字方式. The rest of this section is for later. It applies only when a usable touch keyboard exists.

**Main limit: newer Windows versions ignore the touch layout of DIME.** DIME still supplies a layout: the classic Dayi layout for Dayi, the optimized phonetic layout for phonetic, and the default layout for the others (`CDIME::GetLayout`). [DIME issue 75](https://github.com/jrywu/DIME/issues/75) says that this worked in the Windows 10 time and does not work now. In [issue 358 of the Windows samples](https://github.com/microsoft/Windows-classic-samples/issues/358), another developer reports the same. It worked before version 1703. From version 1709, the touch keyboard shows only the English layout, and Windows does not ask the input method for its layout. Microsoft closed the issue without a fix. The results are:

- The user sees English keys without the phonetic or Dayi names.
- Phonetic and Dayi also use the digit row and symbol keys. The default touch layout has them on another page. Each change of the page costs taps. So the tap numbers of section 9.4 do not apply to Windows touch.
- 快拼 has the same problem. In phonetic, `1` (ㄅ), `2` (ㄉ), `5` (ㄓ), `8` (ㄚ), `9` (ㄞ), and `0` (ㄢ) can be first keys.

| Choice | What the user gets | Work and risk |
|---|---|---|
| 1. Keep the Windows touch keyboard | The user selects the full layout with a digit row, if the Windows version has one. The keys have no phonetic or Dayi names. | Least work |
| 2. A touch keyboard of DIME. It is a possible later project and is not decided. | Phonetic and Dayi keys with their names | Most work. It needs its own window, and tests in Store apps, protected fields, and elevated programs. |
| **3. No automatic change on Windows for now (decided)** | The choice of the user in 重碼選字方式 | None now |

**Later, test these two points first.** All other touch work depends on them:

1. Does the touch keyboard send its keys to DIME at all in current Windows 11?
2. Can DIME see that the touch keyboard is open? DIME has no code for this today.

| Windows function | What the documentation says | State |
|---|---|---|
| [`IFrameworkInputPane`](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nn-shobjidl_core-iframeworkinputpane) | It reports when the input pane opens and closes, and where it is. | Not tested in an input method |
| [`GetCurrentInputMessageSource`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getcurrentinputmessagesource) | It reports the source of a message. Input from a program with UIAccess has the same value as input from hardware. So it is no safe way to recognize the touch keyboard. | Not tested in an input method |

**Rules for later (accepted by the owner).** They apply only when a usable touch keyboard exists:

- Use the open touch keyboard as the signal, if the tests above permit it. Test `IFrameworkInputPane` first, in desktop apps, Store apps, and a process in an AppContainer.
- Change the mode only when there is no unfinished input. If text or keys are open, finish or accept them first. The core must not guess.
- If the user types on a physical keyboard while the touch keyboard is open, use the mode of the physical keyboard for the next input.
- The change is temporary. It does not write the saved setting.
- The candidate window needs larger rows for a finger, a tap to select, and a place that the touch keyboard does not cover.
- A setting can turn off the automatic change. Its initial value is **open**. The recommendation is on.

**A Store app needs its own data path.** In an AppContainer, DIME cannot open the personal `lime.db`. It uses the read-only model of the installation there, and it reads the Dayi table from the file. So 連打快拼 needs the tables and the QP index in a form that this process can read, or it must work without them.

## 9. Measurements

### 9.1 Method

The scripts are in [scripts/ld_qp_prototype](../scripts/ld_qp_prototype/). They are measurement code and not engine code.

| Group | Content |
|---|---|
| Model phrases | 1,000 phrases of two, three, and four characters, at even distances in the 10,000 (two) and 3,000 (three, four) most frequent vocabulary phrases |
| Table phrases | 1,000 phrases that are in `phoneticcomplete` and in `dayiunip`. Two of them are not in the model. |
| Unknown phrases | 500 phrases of these tables that the model does not contain |
| Unscored phrases | 500 table phrases of two characters that have only the lowest reading score, as 你好 has |

### 9.2 LD and QP, and LIME today

LD, place of the wanted phrase:

| Input | Group | First | First 5 | First 10 |
|---|---|---|---|---|
| Phonetic, exact tones | Model / table / unknown | 97.3% / 92.5% / 36.8% | 100% / 99.8% / 65.0% | 100% / 100% / 73.4% |
| Phonetic, no tones | Model / table / unknown | 90.8% / 79.2% / 19.8% | 99.8% / 97.8% / 36.2% | 100% / 99.5% / 44.0% |
| Dayi | Model / table / unknown | 99.6% / 99.4% / 87.2% | 100% / 100% / 99.0% | 100% / 100% / 99.8% |
| Array | Model / table / unknown | 99.8% / 99.0% / 84.2% | 100% / 100% / 98.6% | 100% / 100% / 99.8% |

After one learned use, 95% to 100% of all groups are first.

If one input has two phrases, the full text is first in 90.6% (phonetic with tones), 68.6% (phonetic without tones), 98.4% (Dayi), and 99.6% (Array). The front phrase is in the first five in more than 99%.

QP, model phrases and table phrases. The Dayi rows are for information, because QP is for phonetic only at first:

| Rule | Length | First | First 5 | First 10 |
|---|---|---|---|---|
| Phonetic, first key | 2 | 5.6% / 3.0% | 22.4% / 17.6% | 39.8% / 28.2% |
| Phonetic, first key | 3 | 77.2% / 54.0% | 99.6% / 87.2% | 100% / 94.8% |
| Phonetic, first key | 4 | 95.6% / 88.0% | 100% / 99.6% | 100% / 99.6% |
| Dayi, rule of `dayiunip` | 2 | 97.6% / 91.6% | 100% / 99.6% | 100% / 99.6% |
| Dayi, rule of `dayiunip` | 3 | 86.0% / 70.0% | 100% / 96.0% | 100% / 99.6% |
| Dayi, rule of `dayiunip` | 4 | 97.2% / 90.0% | 99.6% / 99.2% | 99.6% / 99.2% |

LIME today on each fourth phrase of the same sample, with the unmodified Android classes and no learned rows. Each cell gives first / first 5:

| Table | Input | Model phrases | Table phrases | Unknown phrases |
|---|---|---|---|---|
| `phonetic` | LD without tones | 2.0% / 2.0% | 3.6% / 3.6% | 1.6% / 1.6% |
| `phoneticcomplete` | LD without tones | 55.4% / 64.5% | 85.1% / 99.2% | 8.8% / 9.6% |
| `phoneticcomplete` | QP, all lengths | 17.1% / 24.3% | 47.0% / 56.2% | 0.8% / 0.8% |
| `dayi` | LD | 74.5% / 74.5% | 77.5% / 77.5% | 72.0% / 72.0% |
| `dayiunip` | QP | 66.9% / 80.9% | 76.7% / 95.2% | 73.6% / 89.6% |

- With the table `phonetic`, LIME rarely offers the full phrase. The user picks from the front.
- For the phrases of `phoneticcomplete`, LIME today and design B are almost equal: 99.2% and 97.8% in the first five. For other phrases of the model, design B is better: 99.8% and 64.5%.
- For Dayi, design B is better for LD. For the unknown phrases of `dayiunip`, the table is better for QP. This is the reason for rule 2 in section 5.2.

### 9.3 Two-character QP with the pair score

The pair score is "first character + transition", as in LD. The variants are: **0** phrase score only, **1** the better score for known phrases, **2** as 1, but with pairs that are no known phrase, such as 她去.

| Phonetic, `first / first 10 / first 20` | Variant 0 | Variant 1 | Variant 2 |
|---|---|---|---|
| Model phrases | 5.6% / 39.8% / 68.0% | 5.0% / 35.0% / 63.0% | 4.6% / 31.2% / 57.2% |
| Table phrases | 3.0% / 28.2% / 42.4% | 2.8% / 28.8% / 43.8% | 2.8% / 27.4% / 40.0% |
| Unscored phrases | 0.2% / 0.6% / 1.6% | 4.0% / 25.0% / 36.0% | 3.8% / 21.8% / 32.8% |

- **Gain:** the pair score helps phrases without their own score. 你好 moves from 104 to 7 of 150 (variant 1), or to 8 of 268 (variant 2).
- **Noise:** other phrases move down. Of 500 model phrases, 336 lose places with variant 1, and 25 leave the first ten. With variant 2, 402 lose places and 43 leave. One of nine places in the first ten then holds no known phrase.
- For `wf`, 天氣 stays first. With variant 2, 她去 and 他去 take places 3 and 4.
- Variant 2 adds 72,387 pairs to 121,716 known two-character phrases. Only 29,537 known phrases have a transition.

**Result:** do not use variant 2. Variant 1 is a repair for missing base scores. A better repair is a real base score for the phrases that have only −7.5.

### 9.4 Taps on a touch keyboard

One tap is one code key, one end key, one pick, or one step to more results. A further part of the candidate bar costs one swipe. The expanded list shows 40 results and costs one tap. If QP does not find the phrase, the user clears the input with one tap and uses LD without tones. The test assumes a touch keyboard with all keys of the input method on one page. So the numbers do not apply to the Windows touch keyboard (section 8.4). The number of visible results is an assumption: 4, 6, or 10. The test used each second phrase of the groups, and 40 short everyday sentences (263 characters) that were written for it.

Phonetic, average taps for each character, 6 visible results (4 and 10 visible in parentheses):

| Method | Model phrases | Table phrases | Unknown phrases | Sentences |
|---|---|---|---|---|
| One character at a time, no tone | 3.42 (3.54, 3.31) | 3.52 (3.62, 3.40) | 3.55 (3.66, 3.41) | 3.28 (3.32, 3.25) |
| End key for each code | 3.52 (3.52, 3.52) | 3.58 (3.58, 3.58) | 3.86 (3.90, 3.83) | 3.47 (3.48, 3.47) |
| LD with tones | 3.29 (3.29, 3.29) | 3.36 (3.36, 3.36) | 3.69 (3.72, 3.63) | 3.22 (3.23, 3.22) |
| **LD without tones** | **2.52** (2.52, 2.52) | **2.58** (2.59, 2.58) | **3.21** (3.26, 3.15) | **2.34** (2.35, 2.33) |
| QP for each word | 1.51 (1.52, 1.49) | 1.69 (1.70, 1.67) | 4.58 (4.63, 4.51) | 2.24 (2.27, 2.22) |
| QP after one learned use | 1.36 (1.37, 1.36) | 1.41 (1.43, 1.41) | 1.47 (1.50, 1.41) | 2.15 (2.16, 2.15) |

Dayi with 6 visible results: 4.13 with an end key for each code, 3.13 with LD, and 1.71 with QP for known phrases. For sentences, the values are 3.78, 2.78, and 2.87.

- LD without tones is better than an end key for each code in each group. The number of visible results has little effect.
- QP saves the most for a known phrase. In sentences, QP is almost equal to LD, because the user picks after each word.
- QP costs the most if the phrase is unknown. The user must then type again.

**Completion.** The core can show a phrase before the user types all its keys. LD without tones, 6 visible results (4 and 10 in parentheses):

| Completion | Group | Visible before the last key | Saved taps for each phrase | Taps for each character |
|---|---|---|---|---|
| Only the last code is unfinished | Model | 85.2% (81.0%, 86.6%) | 1.12 (1.07, 1.15) | 2.11 |
| | Table | 77.8% (72.4%, 81.4%) | 1.06 (0.97, 1.11) | 2.20 |
| Any unfinished phrase | Model | 91.0% (86.2%, 93.2%) | 2.35 (2.15, 2.58) | 1.66 |
| | Table | 79.6% (74.6%, 83.0%) | 1.75 (1.58, 1.92) | 1.95 |
| | Unknown | 18.0% (14.0%, 21.6%) | 0.22 (0.18, 0.26) | 3.13 |
| Any unfinished phrase, after one learned use | Model | 99.4% (99.0%, 99.4%) | 3.76 (3.63, 3.97) | 1.15 |

The last row is a best case, because only the wanted phrase has a count. Completion of a known phrase brings LD close to QP. The user does not need to learn a second code for this.

**Pair score in taps.** Two-character QP with 6 visible results needs 1.90 taps for each character with the phrase score and 1.92 with the pair score for model phrases. For table phrases, the values are 2.37 and 2.30. The effect is small in both directions, because most of the cost is the step to the expanded list.

### 9.5 QP codes for the built-in phrases

[scripts/measure_qp_codes.py](../scripts/measure_qp_codes.py) counted the QP codes of all phrases with a reading. The model has 147,275 reading rows for 141,608 phrases. A pair is one phrase with one QP code.

| Phrase length | Pairs | QP codes | Pairs that share a code | Median group | Largest group | Pairs in the first 10 of their code |
|---|---|---|---|---|---|---|
| All | 142,281 | 40,770 | 79.3% | 1 | 485 | 51.5% |
| 2 | 74,337 | 914 | 99.9% | 58 | 485 | 9.9% |
| 3 | 34,667 | 11,004 | 88.3% | 2 | 33 | 94.2% |
| 4 | 29,884 | 25,511 | 26.1% | 1 | 27 | 99.8% |
| 5 to 8 | 3,393 | 3,341 | 3.0% | 1 | 3 | 100% |

- Two keys can give only 914 codes for 74,337 pairs. No order can put all of them in the first ten.
- 69,912 pairs have the same base score of −7.5. Their order is almost random. In this count, 你好 is in position 77 of 92 for `sc`. The index of section 6.3 has 150 phrases for `sc`, because it also includes phrases without a reading.
- 133 QP codes are also a syllable without a tone. They affect 3,963 pairs (2.8%).
- LD codes without tones are much clearer: 105,799 codes, and 39.6% of the pairs share a code.

### 9.6 Time, memory, and limits

| Measurement | Value | Kind |
|---|---|---|
| LD, time for each key, phonetic without tones, real syllables | Median 1.2 ms, 95th percentile 4.6 ms | Measured on the PC, Rust, data in memory |
| LD, Dayi and Array | Median 0.4 ms to 0.9 ms, 95th percentile 0.9 ms to 2.0 ms | Measured on the PC |
| LD with all data in SQLite | Phonetic: median 1.6 ms to 2.2 ms, 95th percentile 8 ms to 14 ms. 22 lookups for each key (median). This test used the table with LD codes. | Measured on the PC, Python |
| QP lookup in SQLite | 0.08 ms | Measured on the PC, Python |
| LD on a phone | 5 ms to 10 ms (median), 20 ms to 40 ms (95th percentile) | **Estimate**: four to eight times the PC time |
| Memory on a phone | 2 MB page cache and less than 4 MB for the session | **Estimate** from the PC |

- Other programs ran on the PC, so the times are not exact. They changed by up to one half between runs.
- The search calculates each input again from the start. An engine that keeps the paths needs less time.
- The groups do not represent real text. A frequent phrase and a rare phrase count the same.
- The scores and the model phrases come from the same model. This favors design B in the group "model phrases". The table phrases and the unknown phrases are the fairer groups.
- 231 of 3,000 readings are uncertain. Most of them are in the group "unknown phrases".
- The 40 sentences are few and simple.
- Nobody tested a phone or iOS.

### 9.7 Dayi 二碼模式 and Array short codes

The sample and the count of taps are the same as in sections 9.1 and 9.4, with 6 visible results. The weather text is one passage with 95 characters in 9 parts. Dayi uses the first full code of each character in the table `dayi` (13,052 characters).

Place of the phrase, first / first 5:

| Method | Model phrases | Table phrases | Unknown phrases |
|---|---|---|---|
| Dayi, full codes, end key for each | 100% / 100% | 99.8% / 100% | 93.0% / 100% |
| Dayi, full codes, LD | 99.6% / 100% | 99.4% / 100% | 87.2% / 99.0% |
| **Dayi 二碼模式**, Space after a one-key character | 97.9% / 100% | 95.7% / 99.9% | 41.2% / 71.4% |
| Dayi 二碼模式, no Space after a one-key character | 97.8% / 100% | 95.5% / 99.9% | 40.2% / 67.6% |
| Array, longest code, end key for each | 100% / 100% | 99.7% / 100% | 93.6% / 100% |
| Array, longest code, LD | 99.9% / 100% | 99.7% / 100% | 85.4% / 98.8% |
| Array, shortest code without digits, LD | 99.8% / 100% | 98.9% / 100% | 82.0% / 98.2% |
| Array, shortest code with digits, LD | 99.8% / 100% | 98.6% / 100% | 79.4% / 97.8% |

Full sentences and taps:

| Method | Sentences: full text first | Sentences: right characters | Weather text: right characters | Taps for each character: model phrases | Taps: unknown phrases | Taps: sentences |
|---|---|---|---|---|---|---|
| Dayi, full codes, end key for each | 97.5% | 262 of 263 | 95 of 95 | 4.09 | 4.19 | 3.78 |
| Dayi, full codes, LD | 95.0% | 258 of 263 | 93 of 95 | 3.09 | 3.19 | 2.78 |
| **Dayi 二碼模式**, Space after a one-key character | 87.5% | 258 of 263 | 90 of 95 | 2.36 | 2.58 | 2.15 |
| Dayi 二碼模式, no Space after a one-key character | 85.0% | 254 of 263 | 69 of 95 | 2.27 | 2.50 | 2.08 |
| Array, longest code, LD | 100% | 263 of 263 | 93 of 95 | 3.35 | 3.41 | 3.05 |
| Array, shortest code without digits, LD | 95.0% | 260 of 263 | 91 of 95 | 3.00 | 3.07 | 2.51 |
| Array, shortest code with digits, LD | 95.0% | 260 of 263 | 91 of 95 | 2.57 | 2.64 | 2.12 |
| Phonetic, no tones, LD | 67.5% | 246 of 263 | 68 of 95 | 2.52 | 3.21 | 2.34 |

- The table `dayi` has 1,562 two-key codes for 13,052 characters. The largest group is `ux` with 62 characters.
- The end key costs one tap for each character. 二碼模式 removes it and also shortens the code.
- Not measured yet: 二碼模式 with the engine of 智慧選字 and its conversion after each second key, 二碼模式 after one learned use, the index size of `code3r` for `dayi`, and 二碼模式 with the full Dayi table of DIME.

## 10. Comparison and recommendation

| Subject | Design A: LIME rows | Design B: shared model |
|---|---|---|
| Known phrase, no learning | Only with a prebuilt table | Yes, for each input method |
| Learned phrase | One input method | All input methods |
| Unknown phrase, LD | From the front, or from the table | Dayi and Array: good. Phonetic without tones: weak until the first use. |
| Phrases of `dayiunip` and `hs` | Complete | Only with rule 2 of section 5.2 |
| Two-character QP, phonetic | Learned phrases only, short list | Long list, weak order |
| Comparison with LIME | Direct, with the reference cases | New expected results are necessary |
| Database | No change to v105 | `ngram` and the QP table |
| Work that DIME can use | Little | Most of it |

The owner decided for design B. **Recommendations for the details (proposal):**

1. Use LD with the shared model on all input methods. In the first five results it is better than LIME today, with one exception. For the phrases of `phoneticcomplete` it is 1.4 points lower.
2. Keep phrase rows of a table as direct matches. Do not remove them from `dayiunip` and `hs`.
3. For phonetic, show QP for three or more characters from the model. For two characters, show learned phrases first and limit the rest.
4. Add completion of unfinished phrases. It saves about two taps for each known phrase, and the user learns no second code.
5. Give the phrases with only −7.5 a real base score, and give each phrase a row with an empty context. This is a change in the model builder of DIME.

**Where the idea does not work well:** phonetic LD without tones for names and other unknown phrases, phonetic QP with two characters, Dayi 二碼模式 for unknown phrases, and tables whose own phrases are the reason to use them.

## 11. Steps

The owner approved the start of the engine work (decision 14). Phonetic comes first. Each step is one branch with its own test. One part is already approved: the Dayi table gets its values in `code3r`. The worker for the Dayi table does it.

| Step | Content | Test | Depends on | Waits for the LIME fixes |
|---|---|---|---|---|
| 1 | LD_QP.md, the cases, the prototype, and this document | 88 cases on Android | | No |
| 2 | Decision of the owner for the shared model: done. The open questions of section 12 remain. | | 1 | No |
| 3 | Case reader for the Rust tests. `keys.rs` for the standard and ETEN keyboards. | Area `remap` | 1 | No. The Hsu and ETEN26 tone keys wait for bug 14. |
| 4 | Model builder: a base score and an empty-context row for each phrase | Prototype again, and the DIME evaluation script for 智慧選字 | 2 | No |
| 5 | Table with `code` and `code3r`. Characters for one piece. Direct matches. | New cases for each piece, area `query` | 2, the full Dayi branch | Bug 22 for the final cases |
| 6 | LD search over key positions, read only | Phrase list of the prototype, key delay, memory | 4, 5 | No |
| 7 | LD session: keys, Backspace, pick, rest | Area `session`, area `split` | 6 | Yes: bugs 3, 4, 10, 11 |
| 8 | Learning batch, one transaction | Area `learning`. Stop the process inside a transaction. Two processes at the same time. | 7 | Yes: bugs 1, 2, 5 to 7, 15 |
| 9 | QP table and QP search | Place of a fixed phrase list, build time, two processes | 5, 8 | No |
| 10 | 連打快拼 in DIME for phonetic | DIME test suite, 智慧選字 unchanged | 7 to 9 | Yes, through step 7 |
| 11 | LD for Dayi, and then for Array with short codes | New cases for short codes and for a CIN file | 5, 7, 8 | Yes, through step 7 |
| 12 | Dayi 二碼模式, with the engine of 智慧選字 | The tests of LIME_CORE_DAYI2.md, section 6 | The values in `code3r` | No |
| 13 | SQLite provider for Android and iOS. `ngram` in the LIME database. | The same cases on each platform | 6 | No |
| 14 | LIME Android behind a switch | LIME tests, count of taps | 8, 9, 13 | Yes |
| 15 | LIME iOS with the outbox | Hot and cold tests, with and without Full Access. The cases must run on iOS first. | 14 | Yes |

### Later: Windows touch keyboard

These steps are not in the current order. They start only after a new decision of the owner.

| Step | Content | Test | Depends on |
|---|---|---|---|
| L1 | Tests only: do the keys of the touch keyboard arrive in DIME, and can DIME see that it is open? | Windows 11, in a desktop app, a Store app, and an AppContainer | 10 |
| L2 | A usable touch keyboard: choice 1 or choice 2 of section 8.4 | The tests of the selected choice | L1 |
| L3 | Automatic change to 連打快拼 on Windows touch, with the rules of section 8.4 | Open and close the touch keyboard during input. A physical key while it is open. A private field. The saved setting does not change. | L2 |

## 12. Decisions

### Decided by the owner

Decisions 1 to 13 are from 2026-12-22. Decisions 14 and 15 are from 2026-12-23.

| No. | Decision |
|---|---|
| 1 | The tables of the input methods supply single characters. The shared language model ranks the phrases for LD and QP. |
| 2 | The end key is the main difference between the modes. 智慧選字 has one end key for each code and converts at once. 連打快拼 has one end for the full input and keeps the keys raw until the user picks. |
| 3 | In DIME, 連打快拼 is a fourth choice (value 3) in 重碼選字方式. 智慧選字 does not change. |
| 4 | On touch, the goal is fewer taps. Users usually type no end key for each code. |
| 5 | Android can offer 智慧選字 when a physical keyboard is attached. iOS has touch input only. |
| 6 | Tone processing is for phonetic only. `code` holds the tones, and `code3r` holds the code without tones. |
| 7 | Dayi gets 二碼模式: the first and the last key of each character. It does the same as the product 大易二碼. It is a separate mode with the engine of 智慧選字 and its own key rules. The storage is `code3r`. |
| 8 | 快拼 is for phonetic only at first. |
| 9 | Array keeps its short codes. It gets no first-and-last-key rule. |
| 10 | LIME fixes its bugs first. lime-core then copies the fixed behavior. |
| 11 | **Replaced by decision 14.** For LD, QP, and 二碼模式, this phase was design and measurement only, without engine code. The values in `code3r` of the Dayi table were approved work. |
| 12 | On Android, the keyboard decides the mode: 連打快拼 with a touch keyboard, and the choice of the user with a physical keyboard. |
| 13 | On Windows, DIME does not change to 連打快拼 automatically on touch for now. The user can select 連打快拼 by hand in 重碼選字方式. This replaces the earlier decision for an automatic change. A touch keyboard of DIME is not decided. |
| 14 | The engine work for LD and QP starts. There is one LD engine for all input methods. Phonetic is first, and QP is only for phonetic. Dayi, Array, and Cangjie (倉頡, new in DIME) need only LD. They come later on the same engine. So the common part contains no rule of phonetic. |
| 15 | The candidate list has a fixed order for LD: at most 3 phrases, at most 5 characters of the first syllable, the other phrases, the other characters, and last the rows that contradict a typed tone. LIME uses the same order. |

### Proposals that the owner accepted

| No. | Proposal | Reason | Section |
|---|---|---|---|
| 1 | 連打快拼 is the main mode in LIME on touch. | It needs fewer taps than an end key for each code. | 2.2, 9.4 |
| 2 | The core selects `code` or `code3r` for each piece, and not for the full input. | A user can type some tones and omit others. | 4.1 |
| 3 | In phonetic, a piece must be a real syllable. | The results stay the same, and the search is faster. | 4.3 |
| 4 | A learned phrase is stored as text, without a code. | One use helps all input methods, LD, and QP. | 5.5, 6.2 |
| 5 | 滿碼自動上字 and 打字時同步組字 are hidden in 連打快拼. Space takes the first result. | The mode has no end at one code. | 8.1 |
| 6 | Build phonetic first. | It has the most difficult search, and it tests all parts. | 11 |
| 7 | For later: on Windows touch, the mode changes only when no input is unfinished. A physical key returns to the normal mode for the next input. | The core never guesses, and no input is lost. | 8.4 |
| 8 | For later: the automatic change does not write the saved setting. A setting can turn off the change. | The choice of the user stays. | 8.4 |
| 9 | For later: on Windows touch, the candidate window has larger rows, selection by tap, and a place that the touch keyboard does not cover. | The user selects with a finger. | 8.4 |

### Open questions

| No. | Question | Recommendation |
|---|---|---|
| 1 | What can a user do in 二碼模式 for a character that is far down in the list? | Show more results first. A key that switches to the full code for one character is possible later. |
| 2 | How does 二碼模式 work with a Dayi CIN file of the user? | DIME reads this file directly (decided). It calculates the two-key codes in memory (proposal in LIME_CORE_DAYI2.md, section 3.5). |
| 3 | What is the name of the fourth choice for Dayi and Array, which have no 快拼? | 連打 |
| 4 | Do phrase rows of existing tables stay as direct matches? | Yes. The model does not contain many phrases of `dayiunip` and `hs`. |
| 5 | Which phrases does 快拼 show? | Learned phrases first, then built-in phrases of three or more characters. Two characters only after a real base score. |
| 6 | Can the model builder of DIME give each phrase a real base score and an empty-context row? | Yes. Without this, 你好 has only the lowest score. |
| 7 | Does the core complete unfinished phrases? | Yes, after step 6. It saves about two taps for each known phrase. |
| 8 | Which platform is first? | Core tests on Windows, then phonetic LD in DIME, which needs no mobile SQLite provider. LIME Android follows. |
| 9 | Must a new LIME database stay readable for old LIME versions? | Yes for the characters and the old rows. New phrases are not visible there. |
| 10 | Must LD work on Hsu and ETEN26? | No, as on Android. The user can use the standard or ETEN keyboard. |
| 11 | Which row gets the score of a character with several readings: all rows (Android) or the picked row (iOS)? | The picked row |
| 12 | Are the physical keyboard maps of old phones still necessary? | Leave them in the host until a user needs them |
| 13 | **Closed (2026-12-23).** If the full input is one code, at most five characters are before the phrases. For `vu0`, 西安 is sixth. LIME agrees. | Rule 31 |
| 14 | **Closed for the search and for LIME (2026-12-23):** rules 5, 36, and 37. **Open for DIME:** does the first Space at the end pick the first result, or does DIME also need a second Space? | None. Accepted proposal 5 says that Space takes the first result in DIME. If this stays, the user types the first tone of one syllable in another way, or the first Space after one syllable stays a tone. |

### Open questions for later: Windows touch keyboard

| No. | Question | Recommendation |
|---|---|---|
| L1 | Is choice 1 or choice 2 of section 8.4 usable? | Decide after step L1. |
| L2 | What does Dayi do on Windows touch if 二碼模式 is on? | Open. 二碼模式 also needs no end key. |
| L3 | Is the automatic change on Windows touch on by default? | On |
| L4 | Do the Windows touch layouts send all keys that Array and the generic input method need? | Test it with step L1. |

## 13. Result of steps 3 to 6

This section records the first part of the engine work (2026-12-23). It has no session, no learning, no QP, and no C interface. The Cargo feature `continuous` contains it. A build without this feature has the same size as a build without this work (`lime_core.dll`, x64: 381,952 bytes at the start, and 408,576 bytes after the merge of 61b4f85).

### 13.1 Modules

| Module | Content | Depends on |
|---|---|---|
| [src/keys.rs](../src/keys.rs) | Key maps for the standard keyboard, the ETEN keyboard, and tables without digits | Nothing |
| [src/codes.rs](../src/codes.rs) | The characters for one piece and the rows for the full keys. `Phonetic` has the rules for tones. `Plain` is for all other tables. | Nothing |
| [src/continuous.rs](../src/continuous.rs) | The search and the list. It has no rule of an input method. | `codes.rs` and the score of `selection.rs` |
| [src/table.rs](../src/table.rs) | The LIME v105 tables and the version of the data | `sqlite.rs`. Windows only. |
| [src/entry.rs](../src/entry.rs) | The row of the model. It moved from `model.rs` without a change. | Nothing |

The first three modules and the score compile for Android and iOS. Their tests also ran on Linux.

The search keeps the results for each position and adds only the new key. A test compares this with a new search for 400 random changes of the input. A write to the data starts the search again.

### 13.2 The change of the model builder

The file [txt/ld_qp/build_phrase_db_scores.patch](../txt/ld_qp/build_phrase_db_scores.patch) contains the change for `scripts/build_phrase_db.py` of DIME. It is a proposal. Nobody applied it to DIME.

- Each phrase with only a reading row gets a row with an empty context. This adds 69,593 rows. The file grows from 16.2 MB to 18.1 MB.
- 34,937 of these phrases get a score from the counts of McBopomofo (`phrase.occ`, the same commit that the builder already uses). A linear fit over 67,212 shared phrases changes a count to a score. The correlation is 0.82.
- The other 34,656 phrases have the count 0. They keep −7.5. The lower limit also gives −7.5 to 11,191 phrases with a small count. So 45,847 of the new rows have −7.5.
- The score has a deduction of 0.5. The development part of the evaluation script selected this value from 0, 0.5, 1, and 1.5. With no deduction, the test part lost 5 characters.

智慧選字 and 二碼模式, right characters before and after the change:

| Test | Before | After |
|---|---|---|
| `evaluate_phonetic.py`, development part (5,700 characters) | 4,747 | 4,755 |
| `evaluate_phonetic.py`, test part (5,343 characters) | 4,395 | 4,395 |
| 智慧選字, phonetic: model / table / unknown phrases / sentences | 2,726 / 2,680 / 912 / 251 | 2,727 / 2,686 / 913 / 250 |
| 智慧選字, Dayi: the same groups | 2,746 / 2,745 / 1,337 / 262 | 2,748 / 2,748 / 1,338 / 263 |
| 二碼模式, Dayi: the same groups | 2,721 / 2,677 / 952 / 258 | 2,725 / 2,700 / 953 / 259 |
| 智慧選字, Array: model / table / unknown phrases | 2,748 / 2,741 / 1,330 | 2,748 / 2,743 / 1,331 |

The phonetic sentences lose one character of 263. All other groups are equal or better in right characters. In the group of unknown phonetic phrases, 183 of 500 phrases are completely right after the change, and 184 before.

For LD without tones, the prototype has these first places with the old and the new model: 90.8% and 89.4% for model phrases, 79.2% and 80.5% for table phrases, and 19.8% and 19.6% for unknown phrases. For 快拼, 你好 moves from position 104 to 32 of 150. Two-character QP does not improve in general: 28.2% and 28.4% of the table phrases are in the first ten.

**Effect on learned phrases.** A learned phrase without a base score starts at −6. With one use, it has −4.51. The patch gives such a phrase a base score, and −7.5 then gives −6.01 with one use. The review measured this effect. In the same mode, it is small. If only the shared count of a phrase exists, for example from another input method, phonetic 智慧選字 gives 1,100 of 1,122 phrases before the patch and 1,001 after it.

**Proposal: a learned phrase has a base score of −6.5 or more.** Section 13.11 has the measurement. The scoring did not change.

**Existing profiles do not get the new rows.** The patch keeps the version 3, and the present upgrade reads only the versions 1 and 2. Section 14 proposes a step for this.

### 13.3 Comparison with the prototype

Both programs used the new model. The first result is the same for 15,185 of 15,200 inputs, and the first ten results are the same for 14,624. Each cell gives first / first 5 / first 10.

| Input | Group | Prototype | Engine |
|---|---|---|---|
| Phonetic, no tones | Model | 89.4% / 99.9% / 100% | 89.4% / 99.9% / 100% |
| | Table | 80.5% / 98.2% / 99.3% | 80.5% / 98.2% / 99.3% |
| | Unknown | 19.6% / 36.4% / 44.4% | 19.6% / 36.2% / 44.4% |
| Phonetic, all tones | Model | 96.2% / 100% / 100% | 96.1% / 100% / 100% |
| | Table | 90.8% / 99.5% / 100% | 90.7% / 99.5% / 100% |
| | Unknown | 32.6% / 52.0% / 63.2% | 32.6% / 52.0% / 63.2% |
| | Sentences (40) | 70.0% / 90.0% / 92.5% | 77.5% / 97.5% / 100% |
| Dayi, full codes | Unknown | 87.2% / 99.0% / 99.8% | 87.0% / 99.0% / 99.8% |
| Array, full codes | Unknown | 84.4% / 98.6% / 99.8% | 84.4% / 98.6% / 99.8% |

The differences have two causes:

1. **The neutral tone (rule 34).** The prototype did not find 什麼 for `gk6ai7`. The engine finds it, so sentences with tones are better. A few phrases lose the first place, because more phrases fit: 完了 and 甲種 are now second.
2. **Equal scores.** The prototype has no fixed order for them. The engine uses the front character and then the text (rule 28).

### 13.4 The list and the examples of LIME

These are the first five results. A number of keys follows each text.

| Keys | LIME expects | Engine, `phoneticcomplete` | Engine, `phonetic` |
|---|---|---|---|
| `56j4` | 植物 職務 植 職 直 | 植物4 職務4 拓務4 直2 值2 | The same as `phoneticcomplete` |
| `su3cl3` | 你好 妳好 你 妳 擬 | 你好6 妳好6 擬好6 你3 妳3 | 你好6 擬好6 妳好6 你3 妳3 |
| `sucl` | 你好 妳好 你 妳 呢 | 你好4 妳好4 擬好4 你2 呢2 | 你好4 擬好4 妳好4 你2 呢2 |

- The correct phrase is first in each case. The model always fills three places, and LIME has only two matching rows. For these examples, the list of LIME is better, because 擬好 and 拓務 are rare. For phrases that the table does not contain, the third place of the engine is useful.
- LIME puts the front characters of the phrases first (植 職, 你 妳). The engine keeps the order of the table, so a character keeps its place. A test with the front characters first changed the taps by 0.01 or less for each character.
- The LIME tables contain simplified characters with the same score as the traditional ones. So `56` shows 執 and 执. The engine does not filter them.
- After `56j4w`, 植物 leaves `w`. After `56j4`, 植 leaves `j4`.

**Cost of the order 3 and 5.** The table has the values after the change of section 13.10. The comparison uses a second list that starts with ten phrases. The taps for each character differ by 0.03 or less. But a wanted phrase in place 4 to 10 moves down by five places:

| Phonetic, no tones | Order 3 and 5: first / 5 / 10 | Order 10 and 5: first / 5 / 10 |
|---|---|---|
| Model phrases | 89.3% / 98.9% / 99.9% | 89.3% / 99.7% / 100% |
| Table phrases | 82.2% / 96.2% / 98.4% | 82.2% / 98.2% / 99.8% |
| Unknown phrases | 17.4% / 29.0% / 34.8% | 17.4% / 34.6% / 43.8% |

Rule 31 agrees with rule 28. The order uses only the keys, the table, and the model.

### 13.5 Time and memory

Release build, one desktop PC, all data in SQLite, one snapshot for each key. The time includes the list. Other programs ran at the same time, and the maximum changed from 8 ms to 104 ms between runs.

| Input | Each key: median / 95th percentile | Memory of one input: median / largest | SQLite calls and rows for each key |
|---|---|---|---|
| Phonetic, no tones | 1.7 ms / 5.2 ms | 1.3 MB / 4.9 MB | 300 and 2,185 |
| Phonetic, tones at random | 1.6 ms / 7.2 ms | 1.2 MB / 5.0 MB | 248 and 1,798 |
| Phonetic, all tones | 0.8 ms / 4.2 ms | 1.1 MB / 5.0 MB | 206 and 1,480 |
| Dayi, full codes | 0.4 ms / 1.1 ms | 0.7 MB / 2.8 MB | 16 and 817 |
| Array, full codes | 0.4 ms / 1.6 ms | 0.9 MB / 2.9 MB | 17 and 1,126 |

- The first key after the start takes 0.4 ms to 2.1 ms.
- A search for the full input from the start takes 10 ms (median) and 23 ms (95th percentile) for phonetic without tones. A session must keep the search object.
- The largest input needs 5 MB. This is more than the estimate of 4.1 MB in section 5.8.
- The process grows by up to 8 MB in total. This includes the page cache of SQLite and freed memory that the process keeps.
- SQLite needs 60% to 70% of the time. Most calls for phonetic read the score of one character. One statement that joins the table and the model can replace them, if a phone needs it. Nobody measured a phone.

### 13.6 Choices in this part

| Subject | Choice | Can it change later? |
|---|---|---|
| Phrase rows of a table (open question 4) | They stay as direct matches, also for the front part of a longer input. They are before the results of the model with the same keys. | Yes |
| Base score (open question 6) | The patch of section 13.2 | Yes, before the release of the model |
| Completion (open question 7) | Not in this part. An unfinished code gives the results for the complete codes before it. | Yes |
| Hsu and ETEN26 (open question 10) | No LD | Yes |
| Physical keyboards of old phones (open question 12) | The maps stay in the host | Yes |
| The full input is one code | Its characters are before the phrases, so a single character keeps its place. For `vu0`, 西安 is sixth. LIME agrees. | Yes |
| Neutral tone | It fits only inside a phrase of the model or of the table. A character alone needs its exact tone. | Yes |
| End of a result | A result never ends before a tone key. For `su3cl3`, 呢 (`su6`) is only in the last group. | Yes |
| Idle tone key | It belongs to the character before it (rule 35) | Yes |
| Length of the input | The search uses the first 200 keys. The keys after them stay as an unfinished code. | Yes |
| Bonus of 0.75 for phonetic phrases | Each phrase gets it, as in the prototype | Yes |
| Learned rows of 智慧選字 | LD reads the counts of phrases and pairs. It ignores the corrections for one reading (`@`). | Yes |

### 13.7 What the next part needs

1. **The table for DIME.** DIME has no `phonetic` table in `lime.db`. An import from the CIN file must fill `code` and `code3r`. This part only reads such a table.
2. **The table `dayi` of DIME.** It has generated shortcut rows after the native rows. LD must exclude them before Dayi uses it.
3. **Session.** Each result has its number of keys and the keys of each character. The session can calculate the rest from them. It must remove one leading Space from the rest (rule 5). A tone key before the first syllable has no effect. The keys of the first character then include it.
4. **Learning.** The score of a phrase grows without a limit: 100 uses add 3.5. A score above 0 then favors more and shorter words. LD needs an upper limit, because it also selects the boundaries. A repeated pair needs the same limit.
5. **QP.** The new scores do not solve two-character QP. So the recommendation of open question 5 stays: learned phrases first, and then phrases of three or more characters.
6. **Mobile.** `table.rs` needs the SQLite provider of step 13. The search does not.

### 13.8 Repeat the measurements

[scripts/evaluate_ld_core.py](../scripts/evaluate_ld_core.py) makes the test databases in `%TEMP%`, runs the measurements, and deletes the databases. It needs the LIME repository and a copy of a model.

### 13.9 Changes after the review

The review of commit 0632239 had three medium and six low findings.

| No. | Finding | Result |
|---|---|---|
| 1 | Merge with 二碼模式, build for Android and iOS | `TWO_KEY` and `FORGET_ANY` are in `entry.rs`. `cargo check` with all features passes for both platforms. |
| 2 | One more tone key removes the correct phrases | Corrected with rule 35 |
| 3 | Existing profiles do not get the new rows | Proposal in section 14 |
| 4 | Exponential time for a long row of a table | Corrected. The comparison keeps the parts without a result. |
| 5 | No limit for the length of the input | Corrected. The limit is 200 keys. |
| 6 | The tests do not name the omitted cases | See the table below |
| 7 | The order differs from decision 15 for one code | No change. LIME agrees, and rule 31 contains it. |
| 8 | 〇 and three forms of 龜 cannot be in a phrase | Corrected. A row with two or more keys is a syllable. |
| 9 | Numbers of the patch, the option `--before`, and a negative count | Corrected. The lower limit for learned phrases is a proposal (section 13.11). |

**One more tone key.** This paragraph and the table show the state before rule 41. A test adds each of the keys `3`, `4`, `6`, `7`, and Space to each input of the reference cases, at the end and after each tone. In 335 inputs, the key is idle and the list is the same. In 30 inputs, a character has the typed tone, and each phrase with this tone stays. Some inputs occur in several cases.

With the complete model and one quarter of the phonetic inputs of section 13.3, the result is:

| The input ends with | Inputs | Result of one more tone key |
|---|---|---|
| A tone or Space | 1,423, with five keys each | The list is the same in all 7,115 tests. |
| No tone (form without tones) | 635 | `3`, `4`, `6`, and `7` are typed tones. Rule 4 then removes the phrases with another tone. Section 13.10 has the result for Space. |

**Reference cases in the tests:**

| Area | Used | Cases | Omitted |
|---|---:|---:|---|
| `remap` | 2 | 11 | Nine cases for Hsu and ETEN26 |
| `split` | 8 | 12 | Two for Hsu and ETEN26, one for dual codes of a physical keyboard, one for a function that does not exist here |
| `query` | 5 | 9 | Two for Hsu and ETEN26, two for the English dictionary |
| `runtime` | 10 | 11 | One for a related pair. Five of the used cases stop at the first pick. |
| `settings` | 0 | 5 | They need the session. |
| `session` | 0 | 15 | They need the session. |
| `learning` | 0 | 25 | They need learning. |

The test for one more tone key also uses the inputs of `settings`, `session`, and `learning`.

The tests compare only the relative order of the results of LIME. Two differences thus pass:

- `runtime-two-paths` (`abc`): LIME starts with 甲丙. The engine starts with 乙丁, which LIME does not show.
- `runtime-pick-with-tones`: LIME also shows ㄋ. The engine does not show it, because a single symbol starts no longer input (rule 24).

### 13.10 Space, and known phrases first

LIME answered the open questions 13 and 14 on 2026-12-23. The engine follows the rule for Space of pull request 276. The final commit of that pull request is not known yet.

| Keys | First results | Reason |
|---|---|---|
| `vu0` | 現 现 見 见 先 西安 | One syllable, no tone |
| `vu0` and Space | 先 仙 鮮 鲜 纖 西安 | One syllable: the first tone |
| `sucl` and Space | 你好 擬好 妳好, as without Space | Several syllables without tones: no change |
| `su3cl` and Space | 你蒿 妳蒿 擬蒿 | The earlier syllable has a tone: the first tone |
| `5 ul4` | 只要 祇要 之樂 | No syllable is before `5`: the first tone |
| `sucl a8` | The list of `sucla8`, with 你好 at the start | `su` has no tone: no change |
| `su3cl a8` | Phrases with 你蒿 at the start | `su` has a tone: the first tone |
| `suvu 0` | 你西安, and no phrase with 先 for `vu0` | `su` has no tone, but `vu` and `0` would join to `vu0`: a boundary |

- If no character has the first tone, the list stays as it is (rule 35).
- The result uses the Space, so a pick leaves no Space.
- The next key does not change the function of the Space. If the Space changed nothing when the user typed it, the list after the next key is the list without the Space. The only exception is a boundary.
- A Space directly after a typed tone never changes the list, also if no character of the syllable has this tone. `2u7 ` gives the list of `2u7`.
- For a phrase from parts, one character with the first tone in the last syllable is enough.
- A boundary is no tone. The syllable before it can have any tone.
- The part for phonetic decides about the Space from the keys up to the Space. The common search drops the idle key for all later keys and finds the boundaries.
- The keys `3`, `4`, `6`, and `7` follow the same rule if they are idle. A later tone key then goes to the same syllable. If a character has the later tone, rule 41 decides.
- LIME compared its frozen code with commit c94aea0 on 2026-12-23. The rule for the end was the same. The rule before more keys was different, and the engine now follows LIME there.

**First place with one more Space.** The test used one quarter of the inputs. Each cell gives first / first 5 / first 10.

| Input | Inputs | Without Space | With Space, before | With Space, now |
|---|---:|---|---|---|
| No tones | 635 | 73.5% / 83.6% / 86.5% | 18.9% / 21.9% / 22.4% | 73.7% / 83.6% / 86.3% |
| Random tones, no tone at the end | 367 | 74.1% / 82.8% / 84.7% | 28.3% / 32.4% / 33.2% | 65.1% / 72.2% / 73.6% |
| All tones, the last syllable has the first tone without a key | 115 | 73.9% / 81.7% / 83.5% | 76.5% / 86.1% / 89.6% | 74.8% / 83.5% / 86.1% |
| A tone or Space at the end | 1,423 | | The same list | The same list |

The second row keeps a cost. If the user types each earlier tone and omits only the last one, Space is a first tone and can remove the wanted phrase.

**First place with one Space between two syllables.** Commit c94aea0 always used this Space as a first tone. The test puts one Space at each border between two syllables, in one quarter of the inputs. It uses the test `between` of the evaluation.

| Input | Before the Space | Tests | Without Space | With Space, before | With Space, now | The same list, before and now |
|---|---|---:|---|---|---|---:|
| No tones | A later syllable, an earlier tone is missing | 514 | 85.6% / 88.9% / 92.0% | 28.8% / 30.4% / 30.7% | 85.6% / 88.9% / 92.0% | 44 and 511 |
| Random tones | A later syllable, an earlier tone is missing | 249 | 82.7% / 88.0% / 89.2% | 38.2% / 41.0% / 41.8% | 82.7% / 88.0% / 89.2% | 24 and 248 |
| All tones | A later syllable, an earlier tone is missing | 47 | 80.9% / 85.1% / 87.2% | 83.0% / 91.5% / 93.6% | 80.9% / 85.1% / 87.2% | 8 and 47 |
| No tones | The first syllable, no tone | 635 | 73.5% / 83.6% / 86.5% | 25.8% / 28.2% / 28.7% | No change | 18 and 18 |
| Random tones | The first syllable, no tone | 409 | 74.1% / 83.4% / 85.3% | 37.2% / 40.6% / 41.8% | No change | 9 and 9 |
| Random tones | A later syllable, all earlier tones | 85 | 90.6% / 94.1% / 95.3% | 44.7% / 45.9% / 45.9% | No change | 9 and 9 |
| All forms | A tone or Space | 2,400 | | The same list | The same list | 2,400 and 2,400 |

- In 806 of 810 tests with a missing earlier tone, the list is now the same as without the Space. Before, it was the same in 76 tests. The other four have a boundary, for example between `2u` and `0`. In each of them, the first two results stay.
- The third row loses. There the user typed all tones, and the wanted syllable has the first tone without a key. The engine cannot know this, because an earlier syllable also has no key for its first tone.
- A Space after the first syllable without a tone keeps its cost. It is a first tone there in the rule of LIME.
- The results without such a Space, the results of section 13.3, and the SQLite calls for each key do not change.

**Two faults of LIME.** Tests check both:

1. *A phrase from parts comes before a phrase that the model knows as a whole, for example 工開賽 before 公開賽.* The full model gives 公開賽 first for `ej/d9n94`. But the engine had this fault for other phrases: without tones, in 19 of 1,000 table phrases and 4 of 1,000 model phrases. Now all known phrases with the same keys come first. Without tones, the first place changes like this: table phrases 80.2% to 82.2%, model phrases 88.9% to 89.3%, and unknown phrases 19.6% to 17.4%. The unknown phrases lose, because a rare known phrase can now be before them.
2. *The highlight leaves the phrase after a Space.* The first entry stays the same if the Space changes nothing.

The function `results` still gives the order of the scores. A session must take the first entry of `candidates`.

### 13.11 Measurement: a lower limit for learned phrases

**Proposal: the base score of a learned phrase is −6.5 or more. This is not in the code.** A test build has a switch for the measurement. The part `learned` of the script runs it.

The rule: if a phrase of two or more characters has uses or is a phrase of the user, its base score is the larger one of the supplied score and the limit. A learned phrase without a supplied score keeps −6. Without learning, the rule has no effect.

**Data.** The user selects each of 1,800 phrases one time: 300 new phrases with −7.5, 300 new phrases with a score, 300 old phrases below −6, 300 old phrases with −6 or more, 300 phrases with a better phrase of the same sound, and 300 with a better phrase of the same two-key code. These texts are not learned: 1,800 other phrases, which include the 600 better phrases, and the UD texts (11,268 characters). All tests use the real learning functions.

Learned in **another** input method (Dayi for phonetic, and phonetic for Dayi and Array). UD gives right characters of the development part and the test part.

| Mode | Text | Old model | Patch, no limit | −7 | **−6.5** | −6 | −5.5 | −5 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 智慧選字, phonetic | Learned, 1,800 | 1,668 | 1,566 | 1,606 | **1,657** | 1,713 | 1,755 | 1,780 |
| | Better phrase of the same sound, 300 | 97 | 159 | 142 | **107** | 67 | 36 | 15 |
| | Other phrases, 1,500 | 1,335 | 1,365 | 1,365 | **1,365** | 1,364 | 1,364 | 1,363 |
| | UD | 4,761 + 4,448 | 4,776 + 4,449 | 4,776 + 4,449 | **4,776 + 4,449** | 4,774 + 4,448 | 4,773 + 4,449 | 4,758 + 4,443 |
| 二碼模式, Dayi | Learned, 1,800 | 1,748 | 1,691 | 1,727 | **1,751** | 1,776 | 1,789 | 1,794 |
| | Better phrase of the same code, 300 | 32 | 65 | 44 | **28** | 13 | 5 | 2 |
| | Other phrases, 1,500 | 1,150 | 1,357 | 1,357 | **1,357** | 1,357 | 1,357 | 1,357 |
| | UD | 4,974 + 4,766 | 4,991 + 4,774 | 4,991 + 4,774 | **4,991 + 4,774** | 4,985 + 4,774 | 4,980 + 4,769 | 4,978 + 4,768 |
| 智慧選字, Dayi | Learned, 1,800 | 1,798 | 1,797 | 1,799 | **1,799** | 1,800 | 1,800 | 1,800 |
| 智慧選字, Array | Learned, 1,800 | 1,798 | 1,799 | 1,799 | **1,799** | 1,800 | 1,800 | 1,800 |

- For 智慧選字 with Dayi and Array, the UD texts do not change with any limit. One other phrase of 1,800 changes at −6.3.
- Learned in the **same** input method, the limit has almost no effect. Phonetic has 1,799 of 1,800 and 二碼模式 has 1,789 of 1,800 with each limit. The rows with the keys decide there.
- With −6.5, 智慧選字 for phonetic has 11 of 1,800 learned phrases less than today, and 二碼模式 has 3 more. The group with a better phrase of the same sound has 14 less, and the other groups together have 3 more.
- −6.4 gives 1,669 learned phrases for phonetic, but one other phrase becomes wrong. The first UD character becomes wrong at −6.3.
- **Three selections of each phrase:** the old model has 1,725 (phonetic) and 1,779 (二碼模式), and −6.5 has 1,727 and 1,780. Compared with no limit, −6.5 then costs 2 of 11,268 characters of UD in phonetic and 3 in 二碼模式. The result stays better than the old model.
- 連打 uses the same function `score`. The effect of a limit on it is not measured.

## 14. One step for new supplied rows (first proposal)

**[src/renew.rs](../src/renew.rs) does this work, but in another way than this proposal.** The section stays as a record. The present state is:

- `lime_model_upgrade` of [model.h](../include/model.h) does the step for DIME, and `lime_model_renew` of [lime_files.h](../include/lime_files.h) does it for LIME.
- The step compares `ngram_data`, as in section 14.2. It never changes `userscore` and `customorder`.
- It has many short transactions, and not one write transaction as in section 14.4. After a stop, the database is usable with old and new scores, and the next call continues.
- `related` has a list of the supplied pairs in `lime_related_base`. It replaces the number `related_rows` of section 14.5.
- `lime_model_renew` does not change the index of 快拼. Do not use it for a model with this index.

### 14.1 Problem

Three changes give DIME new supplied rows:

1. The scores and the 69,593 new rows of section 13.2
2. The common database, with the tables of LIME
3. A model without UD Chinese-GSD, if the owner decides this. It removes rows and changes scores.

The present upgrade compares only `user_version`. It never removes a row, and it does not run again for a profile with the version 3 or 105. So a profile that gets the common database first would never get a later model.

### 14.2 Numbers

| Number | Meaning | When it changes |
|---|---|---|
| `user_version` | The tables of LIME. It stays 105. | A LIME table gets another form. |
| `ngram_schema` in `metadata` | The form of `ngram` and `metadata`. | Never. [DIME 2.0 refuses a larger number](DESIGN_ONE_DATABASE.md#11-the-version-numbers-a-fixed-limit). |
| **`ngram_data` in `metadata` (new)** | The supplied rows of `ngram` and `related`. A whole number. A missing key means 0. | Each release with another model. The first patched model has 1. |

- A new model must not change `user_version`, because LIME for iOS refuses a number above 105.
- A new model must not change `ngram_schema`, because `is_common` accepts only 3. The form of the table is also the same.
- The script `build_common_seed.py` writes `ngram_data`. It gets the number as an argument, so that nobody forgets it. The seed also needs a check: if the rows differ from the last release, the number must be higher.
- `cj` and other supplied tables keep their own version in `im`.

### 14.3 Which rows belong to the user

The table `ngram` shows this without a new column:

| Row | Meaning |
|---|---|
| `basescore` has a value | The row is supplied. |
| `basescore` is NULL | The row is only from the user. |
| `userscore` is not 0, or `customorder` has a value | The user also uses the row. The step never changes these two columns. |

Learning and phrases of the user never write `basescore` (read in `model.rs`). The converter and the merge must keep this rule.

### 14.4 The step

One function replaces the present upgrade for the versions 1 and 2, and the upgrade to the common database. It runs on a worker, never for a key.

1. Take the maintenance lock. Open the installed seed. Stop if the seed is no common database.
2. Compare `ngram_data`. If the number of the profile is equal or higher, skip steps 3 and 4. An older program thus never puts old rows into a new profile.
3. **Read, without a write transaction.** Put these rows into temporary tables:
   - New or changed: the rows of the seed that are absent in the profile or have another `basescore`
   - Absent: the rows of the profile with a `basescore` that the seed does not have
4. **Start the write transaction.** Check the numbers again. Then change `ngram`:
   - Add the new rows, and set `basescore` for the changed rows.
   - For each absent row, set `basescore` to NULL. Then delete it if `userscore` is 0 and `customorder` is NULL.
5. Create the missing tables of LIME, as `change` does now.
6. Change `related` if `ngram_data` changed (section 14.5).
7. Write `ngram_schema`, `ngram_data`, and `user_version`, in this order. Commit.

A failure at any place keeps the old database, and the next start tries again. A second run changes nothing. The generation number stays, because all learning is still valid. The caches of other processes see the change through `data_version`.

The versions 1, 2, 3, and 105 use the same path, because step 3 compares rows and not versions. So the order "first the model, then 105" of section 7.4 is no longer a special case.

**A new model without UD Chinese-GSD** needs no more code. The absent rows leave the profile, and a word that the user learned stays without a supplied score. This is also necessary for the license: no supplied row of the old source stays.

### 14.5 `related`

The rows of `related` come from the same model. DIME does not use them, but a restore can bring learned pairs of LIME.

The merge identifies the supplied pairs by `_id` from 1 to `related_rows`. New rows at the end of the table would look like pairs of the user. So the step must number the table again:

1. Keep the pairs of the user in a temporary table: `score` above 0, or `_id` above the old `related_rows`.
2. Empty the table. Copy the pairs of the seed with the numbers 1 to N.
3. For a pair that is in both, take the `score` of the user. Add the other pairs of the user after N.
4. Write N to `related_rows`.

### 14.6 Restore, LIME, and old programs

| Case | Result |
|---|---|
| A DIME backup with an older `ngram_data` | The restore copies it. The step runs after it, as after an update of the program. |
| A DIME backup with a higher `ngram_data` | The rows stay. The step does nothing. |
| A LIME backup | The merge takes learning only and keeps `basescore` of the target. It needs no step. |
| LIME with a separate `model.db` | The application package replaces the file. `learning.db` has no `basescore`, so LIME needs no step. |
| An old DIME with a new profile | It works, because the form of the tables is the same. |
| A Store app before the step | It reads the installed seed or the old profile, as today. |

### 14.7 Measurement of the statements

The test used SQL statements on temporary copies: a v3 profile of 16.2 MB with 8,150 generated rows of a user, and the patched model. It used Python with SQLite 3.51.2 on one PC, while other programs ran. It did not test `related`, the tables of LIME, or a stop of the process.

| Case | Changed rows | Read | Write | Rows of the user |
|---|---:|---:|---:|---|
| The patched model | 94,897 added or changed | 0.94 to 0.98 s | 0.23 to 0.24 s | All kept |
| One in five rows with a context absent | 89,889 added or changed, 68,052 absent | 0.91 to 0.97 s | 0.90 to 1.00 s | All kept |

After each run, all supplied rows were equal to the seed, and no old supplied row remained.

- One statement for all rows, without step 3, held the write lock for about 3 seconds. Learning waits only 1 second for the lock (`busy_timeout`), so it would fail. The separate read phase corrects this.
- The second case is near the limit of 1 second. If the real model without UD Chinese-GSD needs more, the learning must try again after the step.

### 14.8 Order of the work

1. The owner decides about UD Chinese-GSD and the patch. One model with both changes needs only one step and one evaluation.
2. `jrywu/common-db` gets `ngram_data` and this step **before** the first release with 105. Without it, the first profiles with 105 have no path to a new model.
3. The C++ model of DIME opens the same file. It must not run its own upgrade at the same time, or it must call the function of the core.

Necessary tests: profiles with the versions 1, 2, 3, and 105, each with learning; a stop at each step; two processes at the same time; a second run; a seed with a lower number; a row that is supplied and learned and that the new seed does not have; and a merge of `related` after the step.

## 15. The parts for LIME: session, learning, and 快拼

Section 7 has the first proposal. This section replaces it for LIME. All three parts are built.

### 15.1 Part 1: the typing session

`src/typing.rs` has the state, and [lime_ld.h](../include/lime_ld.h) describes the functions.

| Function | Effect |
|---|---|
| `lime_ld_key`, `lime_ld_backspace` | They change the keys and give a new revision. They never wait for a search. |
| `lime_ld_results` | It searches for the keys that have no pick, and gives the list and its revision. |
| `lime_ld_pick`, `lime_ld_confirm` | A pick has an effect only after LIME committed the text. |
| `lime_ld_end_input` | It ends the input and the open phrase. |

- An old list gets `LIME_OUTDATED`. A new key, another pick, and `lime_ld_table_changed` make a list old.
- `LONGEST_LEARNED` is the limit of four characters. `EARLY_PICKS` is the number of picks that an early end keeps (rule 12).
- The session keeps the last 64 ended phrases in memory for part 2. It writes nothing.
- 12 of the 15 session cases of LIME run in the tests. Hsu has no 連打. One case tests only learning. One case needs the loss of keys that Android had.

### 15.2 Part 2: learning

`src/learn.rs` has the learning, and [lime_learn.h](../include/lime_learn.h) describes the functions. LIME reviewed this design on 2026-12-24. The text has its answers.

**What lime-core learns.** lime-core writes only `learning.db`. LIME writes the scores of characters and the related pairs in `lime.db`.

| Event | Write to `learning.db` |
|---|---|
| Two or more picks in one input, two to four characters | The phrase: uses + 1 |
| One pick of a phrase that takes all keys | The phrase: uses + 1 |
| Two separate inputs, and the score of the related pair in LIME is more than 20 | The joined text as a phrase: uses + 1. LIME calls `lime_learn_phrase`, also if it cannot save the phrase itself because a code is missing. |

- LIME makes the first call at the score of 21. Each later commit of the pair makes one more call, as today.
- LIME calls `lime_learn_phrase` only for separate inputs. The session already counts the phrases of one input. The header says this.
- `lime_learn_phrase` has the parameter `picked` since version 0.8.2. A picked text has two to eight characters and at least one Chinese character. A text that LIME joined has two to four Chinese characters. Another text has no effect.
- A phrase has no code. The search and 快拼 get the codes from the characters. So the phrase is found in one input, with and without tones, and with its short code, also if the model does not know the pair.
- A learned pair alone is not enough. Its score after one use is about -4.5, and a common second word has a better score without the pair.
- A blocked phrase (-2) stays blocked. A use never unblocks it. The search does not build a blocked text from its parts.
- The option "only known" is for 自動學習新詞 = off. Then a phrase counts only if the table, the model, or the learning file has it. A new text is dropped.
- The search and 快拼 find learned phrases with up to eight characters, because a user can add longer ones. The automatic learning keeps the limit of four.
- The present model puts 陳醫師, 我們公司, and 王小明 first without learning, for keys without tones. The tests use these three and 板橋高中 with a model that does not have the pairs.
- LIME also writes its present rows for Hsu, ETEN26, and the tables without 連打 in lime-core. `lime_learning_update` takes the larger number of uses, so no use counts two times.

**Functions**

```c
/* Take the ended phrases of the session. It never waits, and it can run in the thread of the keyboard.
 * `known_only` 1: drop new texts. `dropped`: the number of phrases that the session lost, because more than 64 waited. */
LimeResult lime_ld_finish(LimeLd *session, int32_t known_only, LimeLearnBatch **batch, size_t *dropped);
/* Make an empty batch without a session: 許氏, 倚天 26, and the tables without 連打. */
LimeResult lime_learn_batch(LimeUtf8 learning, LimeUtf8 model, int32_t known_only, LimeLearnBatch **batch);
/* Add a phrase from separate inputs. */
LimeResult lime_learn_phrase(LimeLearnBatch *batch, LimeUtf8 text);
/* Write the batch in one transaction. Call it in a worker. `waiting` 1: also keep the entries for the other file.
 * LIME_DATABASE_BUSY comes soon, and the batch stays valid for another try. */
LimeResult lime_learn_apply(LimeUtf8 learning, LimeLearnBatch *batch, int32_t waiting);
void       lime_learn_free(LimeLearnBatch *batch);
/* iOS: bring at most 500 waiting entries of the keyboard to the file of the app. `more` 1: call it again. */
LimeResult lime_learn_transfer(LimeUtf8 keyboard, LimeUtf8 app, int32_t *more);
/* iOS: merge a snapshot of the file of the app into the file of the keyboard. It has the same limit. */
LimeResult lime_learn_take(LimeUtf8 snapshot, LimeUtf8 keyboard, int32_t *more);
/* Remove all learning from the live file. */
LimeResult lime_learning_reset(LimeUtf8 learning);
/* Restore: prepare the copy before it replaces the live file. */
LimeResult lime_learning_restored(LimeUtf8 copy, LimeUtf8 live);
/* In lime_phrases.h: a removal by the user that stays. The options LIME_PHRASE_KEYBOARD and LIME_PHRASE_APP of this function
 * and of lime_phrase_add tell which file of iOS it is. */
LimeResult lime_phrase_block(LimeUtf8 learning, LimeUtf8 table, const LimeUnit *units, size_t count,
                             int32_t options, int32_t generation, int32_t *before);
```

- `lime_ld_close` returns the number of phrases that nobody took. LIME calls `lime_ld_finish` before it.
- After an error, nothing of the batch is in the file. A batch that is in the file has no effect in a second call.
- A batch has the generation of its file. `lime_ld_results`, `lime_ld_search`, and `lime_ld_end_input` read it for the session, and `lime_learn_batch` reads it for its batch. So the next batch after `LIME_OUTDATED` is valid.

**When a batch is old.** Only a restore and a reset change the generation. Then the batch and the waiting entries from before are dropped. The import of a table, `lime_convert_files`, and `lime_learning_update` keep the generation, the waiting entries, the name, and the counter. `lime_learning_reset` and `lime_learning_restored` make the new generation. It is larger than the generation of both files.

### 15.3 iOS: two learning files

The keyboard writes to its own `learning.db`. The app has another one. The keyboard never replaces its file by the file of the app.

**Data in `learning.db`**

| Place | Content |
|---|---|
| `lime_core`, key `learning_name` | The random name of this file. A new file, a restored copy, and a file after a reset get a new name. |
| `lime_core`, key `learning_counter` | The number of the last entry. It grows in the same transaction as the entry, so it does not start again if all entries are gone. |
| `lime_core`, key `learning_revision` | App only: the last revision |
| `lime_core`, key `learning_sent` | Keyboard only, during a transfer: the last number that it sends |
| `lime_core`, key `learning_joined` | Keyboard only: the number of entries after the last join |
| `lime_core`, keys `learning_taking*`, `learning_taken` | Keyboard only: the place in the present merge, and the hash of the last complete copy |
| `lime_core`, key `learning_app` | Keyboard only: the generation and the revision of the app that the keyboard saw last |
| `lime_core`, keys `learning_app_name`, `learning_app_lost` | Keyboard only: the name of the file of the app with this revision, and the name of the last file that the app lost |
| `lime_core`, key `learning_done` | Keyboard only: the run and the number of the last entry that the app confirmed |
| `learn_decided` | Keyboard only: each phrase that the user added or removed in the keyboard and that the app has already, with the revision of the app after it. A complete take of a newer copy removes the row. |
| `learn_waiting` | Keyboard only: number, run, kind, phrase, uses, and the generation and the revision of the app |
| `learn_taken` | App only: for each run, the last number that the app has, and the order of the runs |
| `learn_changed` | App only: each phrase that the user added or removed in the app, with its revision. The revision is a counter that grows with each such change. |
| `phrase_time` | Both files: the time of the last addition or removal of each phrase. All products have this table. |
| `learn_files` | App only: for each keyboard, the place of the first transfer, or that it is complete |

The other tables are only for this exchange. An older version of lime-core and `DIME.dll` ignore them. They are made only in the files of LIME on iOS, at the first use. So the files and the behavior of DIME do not change.

**A run.** Each process of the keyboard makes a random number at its start. The run is this number together with the name of the file. A new file starts its numbers at 1 again, so it needs another run, also in the same process. Each entry has its run, and the app stores the last number for each run. This replaces the rule that compares the counter with the number of the app (question 4a of LIME). That rule has a gap. Example: the app knows 120, and a phone is restored to 100. The keyboard then learns 25 new phrases before the first transfer. Its counter is 125, so the comparison sees no problem, and the app skips the new entries 101 to 120. With runs, the new entries are from another run, and the app takes all of them. The old entries up to 100 are from a known run, and the app skips the ones that it has.

**The limit of the runs.** The app keeps the 2,000 runs that sent entries last. If it does not know the run of an entry, it counts the entry. So an entry that waited for a long time is never lost. The cost is a double count in one rare case: the app has an entry, the keyboard still has it too, and 2,000 other runs sent entries between. This needs an old copy of the file of the keyboard, for example a restored phone. In normal use, the keyboard removes its entries in the same call.

A second rare case is also a restored phone. The restored file has more than 10,000 entries that the app has already, and the user types before the first transfer. The join gives these old uses the present run, so the app counts them again.

**Kinds of entries**

| Kind | Effect in the file of the app |
|---|---|
| Use | Uses + the number of the entry. A blocked phrase stays blocked, and nothing is added. |
| Add | The phrase gets the mark of the user, and it is not blocked. |
| Remove | The phrase is blocked. Its number of uses stays in the row. |

- "Add" and "remove" have the revision of the app that the keyboard saw last. If `learn_changed` has a later revision for this phrase, the change in the app is newer, and the entry has no effect.
- "Use" needs no revision. Thus a phrase that the user removed in the app stays blocked when an older use arrives.

**The time of a change.** A backup needs the time of each decision, because the newer decision wins in a merge. The keyboard writes the time into its own `phrase_time` in the same transaction as the entry. The entry itself has no time. The transfer reads the time of its phrase from the table. If more than one change of a phrase waits, all of them get the time of the last one, and only the last one decides.

- If the app has the other decision from a backup, and this decision has a later time, the entry has no effect. The next take brings the decision of the app to the keyboard. A merge changes no revision, so only the times show this case.
- For a change of the user in the app, the rule with the revision decides, as before.
- A new file or an older file of the app gets each mark with its time. A mark with a later time also replaces the other decision in this file. If this decision is a change of the user in the app, the function replaces it only if both times are known.
- A phrase can have the keys of more than one table. The file of the app then gets all of these marks.
- A take brings each mark with its time.
- After a take of a reset or of a restore, a phrase without a mark has no time in the keyboard.

This table needs no new column, so the other versions of lime-core can use the files:

| Version | Effect of `phrase_time` in the file of the keyboard |
|---|---|
| `v0.4.0`, `v0.5.0` | They ignore the table in both files. A change by them has no new time. |
| `v0.6.0`, `v0.6.1` | They read and write the table only in the file of the app. A change gets the time of the transfer. |
| `v0.4.0` to `v0.6.1`, a reset | If the keyboard with such a version takes the reset, the texts of the table stay in the file of the keyboard. The next reset with a later version removes them. This occurs only if the user installs an older app over a newer one. |
| Later versions | An entry of an earlier version has no time. The app then keeps the time that it has, or it has no time for this phrase. |

A new column in `learn_waiting` was the other choice. The old versions name the columns in each statement, so they could work with it. But each existing file would need an `ALTER TABLE`, and the join of `v0.4.0` to `v0.6.1` would lose the times.

**Transfer: keyboard to app**

1. LIME holds its lock `keyboard.flush.lock`. The write lock of SQLite is not enough, because the app can replace its file.
2. One read transaction in the file of the keyboard gives at most 500 entries, in the order of their numbers. The function reads them one by one.
3. One write transaction in the file of the app adds the entries that `learn_taken` does not have, and saves the last number of each run.
4. After this commit, another transaction removes these entries from the file of the keyboard.

| Stop | Result of the next transfer |
|---|---|
| Before the commit of step 3 | The app has nothing. All entries come again. |
| After step 3, before the commit of step 4 | The app knows the numbers. It adds nothing, and step 4 removes the entries. |
| After step 4 | Nothing is left. |

If the generation of the app is not the one in the entry, a restore or a reset came later. The app adds nothing, and the keyboard drops the entry.

**The generation.** A restore and a reset make a generation that is larger than the one of both files and not smaller than the number of seconds since 2020. A new file has the generation 0. So a smaller generation always shows a new file, and a reset of a new file never gives the number of an earlier reset.

**A transfer during a take.** After a restore or a reset, a take has several parts, and the keyboard still has old rows between them. A transfer would send these rows, and the removed words would come back. So a transfer sends nothing before this take is complete. The new entries wait. The keyboard can finish the take with the same copy or with a newer one.

**A new file of the app.** LIME makes a new file if the old one is damaged. The new file has a smaller generation, or the same generation and another name. The keyboard then keeps its learning, sends all rows, and gives its waiting uses to the new file. The rows have the last state of each phrase, so the waiting additions and removals go. A later change in the lost file can have replaced them already. The revisions of the lost file have no meaning for the new file, so the times decide between the row and a change in the new file. If one of the two times is not known, the change in the new file stays. The last copy of the lost file can still be there. The keyboard ignores it, also with a larger generation. One limit stays: a keyboard that can never transfer, because it has no Full Access, does not take the copies of a new file with a smaller generation. For such a keyboard, they look like old copies.

A lost file can also come back, for example on a restored phone. It is then the present file, and its copies count again. The file can know the keyboard already, so the keyboard takes a new name. All rows then come again. The larger number of uses counts.

**A wrong clock.** The generation comes from the clock, so one reset can have no effect in the keyboard. This occurs only if a new file of the app and a wrong clock come together. An example has these steps:

1. A restore or a reset occurs while the clock is too late. The keyboard follows it.
2. The clock is correct again, and the app gets a new file.
3. The user resets this file before the first transfer.

The new generation is then smaller than the one that the keyboard knows. The keyboard sees a new file and sends its words again. A clock that is too early in step 3 has the same result. A second reset after the transfer works.

**An older file of the app.** The two files of a restored phone can be from different moments. If the app does not have the entry in `learning_done`, it lost entries. It then forgets the keyboard, and all rows come again. The larger number of uses counts. The keyboard also takes the smaller revision of the app.

**The first transfer to an unknown file.** If the app does not know the name of the keyboard, the function sends all learned rows, 500 in each transaction, in the order of the text. The app saves the last text, so a stop does not start the work again. The app takes the larger number of its uses and of the uses of the row. The row is sent without the uses that still wait, and these entries come later as usual. So no use counts two times.

**Take: app to keyboard**

- The app writes a complete copy of its learning file under a new name, and then it renames the copy. The keyboard opens it with `immutable=1`. The keyboard can read this folder without Full Access.
- For each phrase, the keyboard takes the larger one of two numbers: its own uses, and the uses of the snapshot plus the waiting entries that the snapshot does not have. `learn_taken` in the snapshot shows which ones these are.
- A phrase that the user learns during the merge stays. The merge changes the file of the keyboard only in short transactions of 500 rows, and it calculates each row from the present state.
- A missing phrase is no removal. Only a mark removes. A mark of the app is not used if the keyboard has a waiting "add" or "remove" for this phrase that the app will accept. It is also not used if `learn_decided` has a larger revision for this phrase than the copy, because the copy is then older than the change. The marks of other phrases in this copy still count.
- The keyboard saves the revision of the copy already in the first part. A change of the user between two parts is then later than the copy.
- If the snapshot has another generation, a restore or a reset came first. The keyboard then removes its learned rows and all waiting entries of the old generation, and takes the snapshot. The first transaction saves the new generation, the place, and the mode `reset`. After a stop, the next call continues at this place. A newer copy starts again at its first row and keeps the mode. An entry that the user learns during this work has the new generation and stays.
- Both functions work beside an open session. The next search sees the change.

**10,000 waiting entries.** Without Full Access, the entries wait. If there are more than 10,000, `lime_learn_apply` joins the uses of each phrase in one transaction. With many different phrases, the list stays long. The next join then comes only when the list is two times as long as after the last join.

- The joined entry gets a new, higher number and the present run. Its sum has only entries of one generation.
- Uses from before a removal or an addition of the same phrase are not joined with uses after it. The order of these entries stays.
- A transfer can be complete in the app while step 4 is missing. The join would then give old uses a new number, and the app would count them again. So a transfer first writes the mark `learning_sent` with the last number into the file of the keyboard, in its own transaction. The join leaves out all entries up to this number. The next transfer removes the mark together with the entries.
- If all entries up to the mark stay for a long time, the join still works for the later entries.

**Memory.** Each function reads the rows one by one. The limit for the test is 10,000 rows without a list of all rows in memory.

**Two processes.** Two keyboards on an iPad have different runs. The counter and the entry are in one write transaction, so two keyboards on an iPad never use the same number. If iOS stops one process during a write, the other one gets `LIME_DATABASE_BUSY` after 0.1 seconds and keeps its batch.

### 15.4 Tests for part 2

- A stop before and after each commit of a transfer, of a take, and of a join
- Two keyboard processes that write at the same time
- A phrase that the user learns during a merge
- A removal in the keyboard or in the app, with an older and a newer use
- A removal in the keyboard, and a later add in the app
- A restored phone: the app has 120, and the keyboard is at 100. Also with 25 new entries before the first transfer.
- A joined list of 10,000 entries, also after a transfer without step 4. One phrase with 10,000 entries needs less than one second.
- Each finding of the review of 2026-12-24
- Random work with the two files, compared with a simple model (`src/learn/tests/random.rs`). It has uses, additions, removals, transfers, copies, takes, stops, resets, restores, new files, and restored phones. The normal test has 12 sequences with fixed start values. The environment variables `LIME_LEARN_SEQUENCES` and `LIME_LEARN_START` give a long run.
- An old version that opens the new file and writes to it
- A busy file: the result comes soon, and the second try counts one time
- The memory with 10,000 rows
- The 25 learning cases of LIME, and the four examples of separate inputs
- An entry of a run that the app forgot
- The file functions, which must keep the entries, the name, the counter, and the generation

All of these are in `src/learn/tests.rs`, `src/learn_ffi/tests.rs`, and `src/lime_files/tests.rs`. The library of version 0.3.0 also ran one time with a file that has the new tables. It kept them.

In seven of the 25 cases, lime-core learns one more phrase than LIME. LIME needs a code for each character, and the table of these cases does not have it. The learning file needs no code. The cases are `learn-second-word-lookup-fails`, `learn-second-word-empty-code`, `learn-first-word-lookup-fails`, `learn-first-word-empty-code`, `learn-single-second-empty-code`, `learn-single-first-empty-code`, and `learn-unknown-first-character-skips-rest`.

### 15.5 Part 3: 快拼 for the phonetic table

`src/quick.rs` has the rules, and [lime_ld.h](../include/lime_ld.h) describes the option `quick` and the function `lime_ld_quick`.

**Rule.** Each key is the first key of one character. The input has two to eight keys. The results that take all keys come before the results that take fewer keys. An exception follows below. The order of the results for all keys is:

1. The first character of this code.
2. At most three learned phrases, in the order of their score.
3. The other characters of this code.
4. The other learned phrases.
5. The rows of the table with exactly the typed code, and the phrases of the model, in one list in the order of the model. The list has all phrases of the model with this code. A row that the model does not have comes last. The phrases of the model include phrases with two characters.

- A row that the user picked before is a learned phrase.
- A blocked phrase is in no group, also if the table has it.
- For `wf`, 天氣 is first. The table `phoneticcomplete` alone would give 特區 first.
- If the keys also have results of 連打, for example `5j`, these results come before number 4.
- A Space without an effect does not change the list. A Space that is the first tone ends 快拼, for example `5j` and Space.
- The same rule applies to the other tones. A tone that a character has ends 快拼. A tone that no character has is without an effect, so `wf4` gives the phrases of `wf`. In the same way, `cl637` keeps the list of `cl6`.
- A consonant alone is no syllable. The table of DIME has 17 rare characters with such a code, for example 㧍 for `1` and 啐 for `f7`. They stay in the list of this one key. They are no part of a longer input, so `gf` gives 事情 first and not 是啐.
- An unfinished phrase of rule 39 follows the phrases, together with the results that take fewer keys. For example, `gru01` gives 時間 before 時間表. In the exception below, it keeps its place.

**Exception: the keys can also be the start of 連打.** For `suc`, the user perhaps types 你好 and wants 你 first. With the strict order, all phrases with these initials would come before 你. The measurement in [LIME_LD_RESULTS.md](LIME_LD_RESULTS.md) shows that no front character would then be in the first eight results.

- The exception applies if 連打 has a result that takes fewer keys, and one of these conditions is true:
  - The first syllable has two or more keys, for example in `suc` and `sucl`.
  - All keys are complete codes, for example in `5u`.
- The first ten results then stay in the places that they have without 快拼. The rows of the table with the short code have places there too. The best phrases of 快拼 take these places.
- The learned phrases of number 2 also come before the ten results. A row of the table that is a phrase and takes fewer keys leaves the ten places, for example 農業 for `suc`.
- If no condition is true, for example in `5c`, the best character of the first key comes after the first three phrases. This is the rule of LIME for 連打.
- LIME agreed to both rules (2026-12-24). The numbers ten and three are the constants `OPENING` and `BEFORE_FIRST_KEY` in `src/quick.rs`. A test with a real keyboard can change them.

**Data.** The table that DIME and LIME share has only characters. So the file of the model also has an index: for each short code, the phrases in the order of their score, and for each character, its first keys. The phone builds nothing.

- The index and the model are one file, so LIME cannot install a wrong pair. `lime_model_renew` does not change the index, so do not use it for a model with an index.
- The rows of one code are next to each other in the file. One search then reads only a few pages.
- `scripts/build_quick_index.py` makes the file. Its inputs are the model and the table `phonetic` of LIME. The table gives the first keys of the characters.
- The table `quick` has one row for each code, with all its phrases in the order of the model. The table `quick_keys` has the first keys of each character. The key `quick` in `metadata` has the version of this form.
- With the model `36a4ebf5`, the index has 46,502 codes, 258,496 pairs, and 27,527 characters. The file grows from 19,255,296 to 21,274,624 bytes (2.0 MB). Section 5.8 estimated 4.4 MB with one row for each pair.
- A character can have several first keys. The index then has each combination, 64 at most. If the model has a reading of the phrase, and the reading has another code, the score of the phrase is 0.5 lower for this code. So 大氣 (ㄉㄞˋ or ㄉㄚˋ) stays behind the usual phrases of another code.
- The score of a phrase is the better one of two: the score of the phrase as one word, and the best score of the phrase as joined words. The second one is the score of the first word plus the scores of the pairs. The texts of the model divide some usual phrases nearly always, so 不是 has only a low score as one word. The order of 連打 does not change.
- A model without the index works. `lime_ld_quick` then gives `LIME_LD_QUICK_NO_INDEX`, and the list is the same as without 快拼. LIME can use its own search for 快拼 in this case.
- A damaged index does not stop 連打. The open reads each table of the index one time. If this fails, the state is `LIME_LD_QUICK_NO_INDEX`. If a later search finds a damaged page, this code has no phrases of the model.
- DIME does not get the index. `scripts/build_common_seed.py` refuses a model with it.
- On iOS, the model has a cache of 512 KB and no memory map.
- The learned phrases use the first keys of their characters, so a new phrase is available at once.
- One limit: 56 of the 258,496 pairs never become learned phrases for their code. Their code comes from a reading that the model has and the table does not have. For example, after a pick of 主耶穌 for `5uj`, the learning file has the use, but the phrase keeps its place in the list. All these phrases are rare.
- Since version 0.8.2, a pick teaches each phrase of the list, with two to eight characters. A text from several picks has at most four.
- Hsu and ETEN26 have no 快拼 in lime-core at first. LIME keeps its present search for them.

**Measurement of the short codes with two characters.** `phoneticcomplete` has 22,714 different rows of this kind for 811 codes, so one code has 28 phrases on average. The model `36a4ebf5` finds 22,081 of them (97.2%). The place is the place among the phrases of the model, without the results before them. The second column has the plain scores. The third one has the lower score for another reading. The fourth one also has the score as joined words, and the index uses it.

| Place | Rows, plain score | Rows, other reading lower | Rows, index | Share, index |
|---|---:|---:|---:|---:|
| 1 | 671 | 715 | 704 | 3.1% |
| 1 to 3 | 1,793 | 1,939 | 1,904 | 8.4% |
| 1 to 5 | 2,830 | 3,026 | 2,989 | 13.2% |
| 1 to 10 | 5,052 | 5,343 | 5,320 | 23.4% |
| 1 to 20 | 8,608 | 8,901 | 8,963 | 39.5% |
| 1 to 50 | 14,812 | 14,919 | 15,186 | 66.9% |
| 1 to 100 | 18,816 | 18,815 | 19,004 | 83.7% |
| Not found | 633 | 631 | 631 | 2.8% |

- This table counts each phrase one time, also the rare ones. The joined words take some first places from it, because phrases such as 不是 come first now. In real texts, the usual phrases count more often. There, the joined words are better: with 900 phrases of the model from real texts, the complete list has the wanted phrase in the first ten 517 times (before: 510), and first 248 times (before: 218). In the first ten, 23 are new and 16 are lost. The lost ones go from the places 8 to 10 to the places 11 to 14, for example 新竹 for `v5` from 10 to 11.
- Examples of the place among the phrases of the model: 不是 for `1g` from 352 to 1, 很好 for `cc` from 365 to 1, and 不起 for `1f` from 118 to 14. 表示 for `1g` goes from 1 to 2.
- The file has the same size, because the index has the same phrases.
- **The length of the list.** The first version had at most 100 phrases of the model. With the table and the model of DIME, 77,740 of the 259,477 pairs were behind this place, so the user could not reach them with initials. Now the list has all of them. The program asks for a part with `lime_ld_limit`, for example 50, and for more results with the same keys. The first 100 results are the same as before.

| Phrases of the model in the list | Pairs after place 100 that the user can reach | Time for the last key, at most 50 results: median, 95%, largest | The same for the complete list |
|---|---:|---|---|
| 100 | 649 of 77,740 | 0.26, 5.87, and 12.16 ms | 0.23, 8.38, and 13.03 ms |
| 200 | 37,740 | 0.20, 5.15, and 9.36 ms | 0.27, 8.18, and 14.45 ms |
| 400 | 69,174 | 0.26, 5.42, and 13.83 ms | 0.29, 7.84, and 10.96 ms |
| All | 77,740 | 0.23, 5.26, and 10.65 ms | 0.28, 7.70, and 14.11 ms |

- This measurement used the 481 codes with more than 100 phrases and 300 other codes on a PC. The differences between the lines are errors of the measurement. A phone needs its own measurement. The longest complete list has 1,968 results (before: 1,584).
- In a long list, the results that take fewer keys come after all phrases. The best character of the first key keeps its place after the first three phrases.
- The low share in the first places comes from the code. With 811 codes, at most 811 rows can be first, and at most 4,055 can be in the first five.
- 天氣 is first for `wf`. 提前 and 提起 follow.
- The model has more phrases for each code than the table. The median of the 811 codes is 137 phrases. The index has 993 codes with two keys. Their median is 90 phrases, and the largest code is `rr` with 914. The median place of a row is 30. A user finds a rare phrase faster with 連打.
- The rows that are not found are mostly joined words, for example 該區, 還想, and 聽我.
- One learned use moves a phrase to the learned phrases near the start. This corrects the place for the phrases of the user.

### 15.6 Later work, and open questions

**Later: 復原.** LIME will have a button that takes back "remember this word" and "remove this word". It needs the old state of the phrase: blocked or not, and the number of uses. `lime_phrase_add` replaces the mark -2, and no function brings it back today. So a later version needs a function that gives this state and one that restores it. The waiting list then needs a kind for "restore". The table `learn_waiting` has a kind for each entry, so this needs no new table.

**Later, for version 0.8.0: two decisions without a transfer between them.** An example has these steps:

1. The user removes a phrase in the app. The keyboard makes no transfer and no take.
2. The user adds the same phrase in the keyboard later.
3. The next transfer refuses the addition, because the app has a later revision than the one that the keyboard saw. The next take then removes the phrase in the keyboard too.

The rule with the revision is from the time before `phrase_time`. The times can now decide such a case: if both sides have a time, the later decision wins. Without a time, the rule with the revision stays. This changes a decided rule, so it needs these points first:

- The decision in the app gets a new revision, or another keyboard file does not see that it changed.
- Tests with two versions show the result if only one side has the new rule.
- A test shows the result of a wrong clock. Today a wrong clock has an effect only on the merge of a backup and on a new or older file of the app.

**Later: a phrase without codes.** `lime_phrase_add` needs the codes of the phrase, and part 2 saves only the text. One common rule is necessary before LIME builds the button.

| No. | Question | Owner |
|---|---|---|
| 1 | Closed: several tone keys in a row. The last one counts (rule 41). | Owner, 2026-12-24 |
| 2 | Can the keyboard of iOS read the model in the bundle of the app? One copy of the file is then enough. | LIME, with a test |
| 3 | Closed: rule 40. The order stays as built. | Owner, 2026-12-24 |
