# LD and QP in lime-core: plan for discussion

This document plans LD (連打) and QP (快拼) for lime-core, the shared Rust core of DIME and LIME. It describes what to build, the reason, and the order. **It is a discussion of architecture and feasibility. The core has no LD or QP code.**

- [LD_QP.md](LD_QP.md) records the behavior of LIME today, the platform differences, the bugs, and the reference cases. This document refers to those bugs by number.
- [LIME_CORE.md](LIME_CORE.md) and the [four-platform plan](DIME_LIME_MACOS_PORT.md) describe the core and the common database.
- The marks in this document are **decided** (by the owner), **proposal**, and **open**.
- All measurements ran on one desktop PC on 2026-12-22 with copies of the data. Section 9.6 gives the limits.

## Summary

1. **The idea works for LD.** An input method table with single characters and the shared language model are sufficient. For known phrases, the wanted phrase is in the first five results in 97.8% to 100% of the cases, for phonetic with and without tones, Dayi, and Array.
2. **QP works well for three and four characters.** For two characters and one key for each character, the wanted phrase is in the first ten in only 28% to 40% of the phonetic cases. Dayi uses two keys for each character of a two-character phrase. That rule gives more than 99%.
3. **The syllable boundary is a small problem. Characters with the same sound are the large problem.** If all boundaries are known, the share of first places changes from 79.2% to 79.4%.
4. **LD without tones needs about one third fewer taps** than an end key for each code: 2.3 and 3.5 taps for each character in sentences.
5. **The design is weak for phrases that the model does not contain.** Phonetic LD without tones then has the phrase in the first ten in 44% of the cases, and QP cannot find it. One learned use corrects this.
6. **DIME can keep all data in SQLite.** The QP index is one table that is built once. Each process needs about 2 MB for the page cache.

Recommendation: use the shared model (design B in section 5) for LD, and keep the phrase rows of existing tables as direct matches. Section 10 gives the reasons and the limits.

## 1. What LD and QP are

**LD** is continuous input. The user types the codes of several characters without an end key and then picks a result. **QP** is short input. The user types only the first key of each character.

This is one complete example with the phonetic keyboard and the word 你好:

| Step | LD | QP |
|---|---|---|
| Codes of the characters | 你 = `su3` (ㄋㄧˇ), 好 = `cl3` (ㄏㄠˇ) | The same |
| Keys that the user types | `su3cl3`, or `sucl` without tones | `sc`, the first key of each code |
| What the user picks | 你好, or 你 first and then 好 | 你好 |
| What LIME saves today after the picks 你 and 好 | Row `sucl` → 你好 | Row `sc` → 你好 |
| What design B saves | One count for the phrase 你好 in the language model. It serves LD and QP. | The same count |

In LIME today, a user must pick 你 and 好 from the rest of the input one time. After that, `sucl` and `sc` find 你好. In design B, `sucl` finds 你好 at the first use, because the model knows the pair 你 → 好.

## 2. Goal and scope

### 2.1 Two different modes (decided)

DIME gets **連打快拼** as a fourth choice (value 3) in 重碼選字方式. Each input method has its own choice. Only one choice is active, so 連打快拼 never runs together with 智慧選字.

| Subject | 智慧選字 | 連打快拼 |
|---|---|---|
| End key | One for each code | One for the full input |
| Conversion | At once, after each code | When the user picks |
| Boundaries between codes | Known | Unknown. The search must consider each possible boundary. |
| Keys | Converted | Kept until the user picks |
| Change in this plan | None. Optional tones in this mode are out of scope. | New |

Both modes share the single-character tables, the language model, and the scores.

### 2.2 Touch keyboards: fewer taps (decided)

On a touch keyboard, users usually do not type an end key for each code. The goal there is a smaller number of taps. So 連打快拼 is the main mode on touch. An end key or a tone is an optional hint. Section 9.4 compares the modes by taps.

### 2.3 Mode for each platform

| Platform | Keyboard | Mode |
|---|---|---|
| Windows (DIME) | Physical | 智慧選字 and 連打快拼 are choices |
| macOS (DIME) | Physical | 智慧選字 and 連打快拼 are choices |
| Android (LIME) | Touch | 連打快拼 |
| Android (LIME) | Physical keyboard attached | 智慧選字 is a choice |
| iOS (LIME) | Touch only | 連打快拼 only. iOS does not give physical key input to a third-party keyboard. |

### 2.4 What the core and the host do

| Core | Host |
|---|---|
| Key rules and keyboard maps | Key and touch events |
| Possible splits of the input | Marked text and commit to the application |
| Search and order of the results | Candidate window or candidate bar |
| Session: keys, open phrase, rest of the input | Settings and their storage |
| Learning and its transaction | Threads and the time of each write |
| QP codes and QP search | iOS file access, locks, and synchronization |

**Out of scope:** engine code in this phase, changes to 智慧選字, English words, emoji, 繁簡轉換, sounds, and new training of the language model.

## 3. Rules for the core

Each rule can be tested. "Fixed in LIME first" means that lime-core copies the rule after LIME fixes the bug. On 2026-12-22, LIME reported local fixes for bugs 1 to 8, 10 to 20, 22, and 23, and for parts of bugs 9 and 21. LIME did not push them, and nobody checked them for this document.

| No. | Rule | Mark |
|---|---|---|
| 1 | The core keeps the typed keys. It converts them to standard keys for the search only. | Same as LIME |
| 2 | A pick uses the keys of the picked text. The rest stays. The core stores this key range with each result. | Fixed in LIME first (bugs 3, 4) |
| 3 | A pick that uses all keys ends the phrase. | Same as LIME |
| 4 | Phonetic: a missing tone matches each tone. A typed tone must match, and it ends the syllable. | Fixed in LIME first (bug 22) |
| 5 | Phonetic: Space after a syllable means the first tone. The core removes one leading Space from the rest. | Same as LIME. Section 4.4 discusses its use as a boundary. |
| 6 | Tables other than phonetic use `code` only. `3`, `4`, `6`, and `7` are normal keys there. | Same as LIME |
| 7 | Standard and ETEN keyboards support LD. | Android today. Fixed in LIME first for iOS. |
| 8 | Hsu and ETEN26 have no LD, because one key has two meanings. | Android rule, intended. Open decision for the core. |
| 9 | Hsu and ETEN26: a tone key after the first position gives the tone. | Fixed in LIME first (bug 14) |
| 10 | Backspace removes one typed key and searches again. | Same as LIME |
| 11 | If Backspace removes the last key of the rest, the open phrase ends. | Fixed in LIME first (bug 11) |
| 12 | The end of the input discards an open phrase. | Android rule. iOS keeps the phrase today. Open decision. |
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
| 23 | QP uses the first key of each code. It needs no tone step. | Same as LIME for phonetic. Other tables: open decision (section 5.4). |
| 24 | LD uses only pieces that are real syllables. The single-symbol rows (`s` → ㄋ) stay for an input of one piece. | New proposal (section 4.3) |

## 4. Phonetic: tones and word boundaries

### 4.1 One search for all input methods (proposal)

The LD and QP search is the same for all input methods. An input method supplies one function only: **the characters for one piece of the keys**. Phonetic is the only input method with a tone step inside this function.

| Input method | Piece | Lookup |
|---|---|---|
| Phonetic | Ends with a tone key | Column `code` |
| Phonetic | Has no tone key | Column `code3r`, which holds the code without the tone |
| Phonetic | Ends with Space | Column `code` with the keys before the Space, because the first tone has no stored key |
| All others | Any | Column `code` |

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
| Space as the first tone | `vu 0 ` gives 西安 first, and all 567 cases become clear if the user types all tones. | It is no longer a preferred choice. In 連打快拼, Space must take the first result (proposal, section 8.1). Space cannot also be a tone inside the input. |

Space has these functions today:

- **LIME, phonetic:** the first Space after a syllable is the first tone. A second Space, or Space with an empty buffer, picks the marked result.
- **LIME, other input methods:** Space picks the marked result.
- **DIME, phonetic:** Space or Enter converts the syllable. A syllable without a tone key then has the first tone. In a candidate list, Space picks, or it shows the next page if that option is on.

If LIME keeps its rule for the first Space on touch, rule 5 stays. A tone on `4`, `3`, `6`, or `7` keeps its function in each choice.

## 5. Data

### 5.1 Two designs

| | Design A: copy the LIME rows | Design B: shared model (main candidate, **proposal**) |
|---|---|---|
| Input method table | Characters and phrases | Characters. Phrase rows of existing tables stay as direct matches. |
| Phrases | One set for each input method, with codes | One set for all input methods, in `ngram`, without codes |
| LD | Finds a stored phrase code. Builds other phrases from at most five earlier results. | Divides the keys, reads the characters, and ranks the paths with the model |
| QP | Finds a stored QP row | Finds a row in a derived index |
| Learning | One LD row and one QP row for each input method | One count for the phrase. All input methods use it. |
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

The core needs the QP rule as a property of the input method. LIME learns a QP row for phonetic only. For other tables, LIME saves the joined code only.

**Characters with several codes.** Phonetic has 5,571 such characters of 27,527. The derived QP index holds each combination, up to 64 for one phrase. A picked code does not need this rule, because the pick has one code. For a character with several readings, the reading rows of the model (`@su3 cl3` → 你好) identify the right reading for 141,608 phrases.

**Codes without a clear end.** Dayi and Array codes have no end mark. A Dayi phrase of four characters has 220 splits (median) and up to 6,532. The ranking still works, because few splits give a known phrase: 99% first places for known phrases, and 84% to 87% for unknown phrases.

### 5.5 How the core identifies learned QP rows

| Option | Advantage | Disadvantage |
|---|---|---|
| A. No mark, as in LIME today | No schema change | The core cannot clear or rank QP rows separately |
| B. Mark in the unused column `related` of the table | No new column | Import, export, and synchronization must keep it. Old rows have no mark. |
| C. New table for learned rows | Clear origin | Old LIME versions do not see new phrases. The iOS outbox needs one more table. |
| D. One count for the phrase in `ngram`. The core derives the codes. | One row for all input methods. No QP row to identify. | LIME needs the `ngram` table first. |

Design A uses option A. Design B uses option D. The core can estimate the origin of old rows: a phonetic row with `basescore` 0 or empty, two to four characters, and one key for each character.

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

This section shows design B with real rows. Scores are logarithms to base 10. A higher score is better.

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

## 7. Modules, state, and C interface (proposal)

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

The mode of section 2.1 is decided. These details are **proposals**:

- 滿碼自動上字 and 打字時同步組字 are grey in this mode, because the mode always shows results and never ends at one code.
- Space takes the first result.
- Digits are phonetic keys. They cannot pick while the user types. A step such as the Down key must come first.
- The limit for the input length must be longer than one code.
- 快拼 has its own switch.
- Phonetic comes first. Dayi, Array, and the generic input method follow.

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

QP, model phrases and table phrases:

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

One tap is one code key, one end key, one pick, or one step to more results. A further part of the candidate bar costs one swipe. The expanded list shows 40 results and costs one tap. If QP does not find the phrase, the user clears the input with one tap and uses LD without tones. The number of visible results is an assumption: 4, 6, or 10. The test used each second phrase of the groups, and 40 short everyday sentences (263 characters) that were written for it.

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

**Recommendation (proposal):**

1. Use design B for LD on all input methods. In the first five results it is better than LIME today, with one exception. For the phrases of `phoneticcomplete` it is 1.4 points lower.
2. Keep phrase rows of a table as direct matches. Do not remove them from `dayiunip` and `hs`.
3. Show QP for three or more characters from the model. For phonetic QP with two characters, show learned phrases first and limit the rest.
4. Add completion of unfinished phrases. It saves about two taps for each known phrase, and the user learns no second code.
5. Give the phrases with only −7.5 a real base score, and give each phrase a row with an empty context. This is a change in the model builder of DIME.

**Where the idea does not work well:** phonetic LD without tones for names and other unknown phrases, phonetic QP with two characters, and tables whose own phrases are the reason to use them.

## 11. Steps

These steps apply only after the owner approves the design. Each step is one branch with its own test.

| Step | Content | Test | Depends on | Waits for the LIME fixes |
|---|---|---|---|---|
| 1 | LD_QP.md, the cases, the prototype, and this document | 88 cases on Android | | No |
| 2 | Decision of the owner on design A or B | | 1 | No |
| 3 | Case reader for the Rust tests. `keys.rs` for the standard and ETEN keyboards. | Area `remap` | 1 | No. The Hsu and ETEN26 tone keys wait for bug 14. |
| 4 | Model builder: a base score and an empty-context row for each phrase | Prototype again, and the DIME evaluation script for 智慧選字 | 2 | No |
| 5 | Table with `code` and `code3r`. Characters for one piece. Direct matches. | New cases for each piece, area `query` | 2, the full Dayi branch | Bug 22 for the final cases |
| 6 | LD search over key positions, read only | Phrase list of the prototype, key delay, memory | 4, 5 | No |
| 7 | LD session: keys, Backspace, pick, rest | Area `session`, area `split` | 6 | Yes: bugs 3, 4, 10, 11 |
| 8 | Learning batch, one transaction | Area `learning`. Stop the process inside a transaction. Two processes at the same time. | 7 | Yes: bugs 1, 2, 5 to 7, 15 |
| 9 | QP table and QP search | Place of a fixed phrase list, build time, two processes | 5, 8 | No |
| 10 | 連打快拼 in DIME for phonetic, then for the other input methods | DIME test suite, 智慧選字 unchanged | 7 to 9 | Yes, through step 7 |
| 11 | SQLite provider for Android and iOS. `ngram` in the LIME database. | The same cases on each platform | 6 | No |
| 12 | LIME Android behind a switch | LIME tests, count of taps | 8, 9, 11 | Yes |
| 13 | LIME iOS with the outbox | Hot and cold tests, with and without Full Access. The cases must run on iOS first. | 12 | Yes |

If the owner selects design A, steps 4, 6, and 9 change: `table.rs` then writes the LIME rows, and the runtime phrases of LD_QP.md section 2.4 replace the new search.

## 12. Decisions

### Decided by the owner

| Date | Decision |
|---|---|
| 2026-12-22 | LIME fixes its bugs first. lime-core then copies the fixed behavior. |
| 2026-12-22 | 連打快拼 is a fourth choice in 重碼選字方式, for each input method. It never runs together with 智慧選字. 智慧選字 does not change. |
| 2026-12-22 | On touch keyboards, the goal is fewer taps, and 連打快拼 is the main mode. |
| 2026-12-22 | The modes for each platform in section 2.3 |
| 2026-12-22 | This phase is discussion only. |

### Not decided

| No. | Question | Recommendation |
|---|---|---|
| 1 | Design A or design B | B, with phrase rows as direct matches |
| 2 | Order of the platforms | Core tests on Windows, then LIME Android, then QP in DIME. The decision for 連打快拼 in DIME can change this: phonetic LD in DIME needs no mobile SQLite provider. |
| 3 | QP content | Learned phrases first, then built-in phrases of three or more characters. Two characters only after a real base score, except where the QP rule uses two keys for each character. |
| 4 | The details for DIME in section 8.1 | As in that section |
| 5 | Must a new LIME database stay readable for old LIME versions? | Yes for the characters and the old rows. New phrases are not visible there. |
| 6 | Must LD work on Hsu and ETEN26? | No, as on Android. The user can use the standard or ETEN keyboard. |
| 7 | Score of a character with several readings: all rows (Android) or the picked row (iOS)? | The picked row |
| 8 | Must QP exist for Dayi and other tables? | Yes, with a QP rule for each input method |
| 9 | Are the physical keyboard maps of old phones still necessary? | Leave them in the host until a user needs them |
| 10 | Completion of unfinished phrases | Yes, after step 6 |
