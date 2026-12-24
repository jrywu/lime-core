# LD and QP in LIME: current behavior

> This document describes LIME before lime-core. [DESIGN_LD_QP.md](DESIGN_LD_QP.md) describes 連打 and 快拼 in lime-core.

LD (連打) is continuous input. The user types the codes of several characters without a break and picks candidates from the front. The rest of the code stays in the buffer. LD learning saves the full phrase.

QP (快拼) finds a phrase from the first key of each character. For 你好, the codes `su3` and `cl3` give the QP code `sc`.

This document describes the behavior of LIME today, the differences between the platforms, and the bugs. The [plan for LD and QP in lime-core](LIME_CORE_LD_QP.md) contains the design, the measurements, and the decisions.

- Line numbers refer to LIME commit [`be9fa5ad`](https://github.com/lime-ime/limeime/tree/be9fa5adf4600e74829076775bfd1ed3b8d1eb41). Later LIME work can change them.
- [txt/ld_qp_cases.json](../txt/ld_qp_cases.json) holds 88 reference cases. Names such as `ld-short-rest` in this document are case names.
- **Run** means that the unmodified Android search classes gave the result on this commit. **Read** means that the statement comes from the source code only.
- No iOS code ran for this document. Each iOS statement is **read**.

Short file names in this document:

| Name | File |
|---|---|
| `SearchServer.java`, `LIMEService.java`, `LimeDB.java` | Android, in `LimeStudio/app/src/main/java/org/limeime/` (`LimeDB.java` is in `limedb/`) |
| `SearchServer.swift`, `LimeDB.swift` | iOS, in `LimeIME-iOS/Shared/` |
| `KeyboardViewController.swift` | iOS, in `LimeIME-iOS/LimeKeyboard/` |

## 1. Summary

1. LD works for toneless input on the standard and ETEN phonetic keyboards, and for tables without tones. It does not work after the user types a tone, because the list then lacks the front character (`ld-tones-typed-front-missing`).
2. LD does not work on the Hsu and ETEN26 keyboards. On iOS it also does not work on the ETEN keyboard.
3. LD learning can save wrong codes. For a front character with several readings, it drops the code that the user typed and takes the first row of the character. For the phrase readings of the DIME model with two to four characters and the LIME phonetic table without scores, this gives another LD code for 13.8% and another QP code for 9.1%.
4. On Android, a repeated phrase never gets a higher score from learning. The update uses an empty row id.
5. LD learning and related-phrase learning save QP rows only for `phonetic`. A pick of a runtime phrase saves no QP row. The bundled table `phoneticcomplete` also contains ready LD and QP rows, for example 台灣 with `w9j0` and `wj`. The bundled table `phonetic` contains none.
6. A learned LD or QP row looks like any other row of the table. No column identifies it.

## 2. Behavior today

### 2.1 Input and candidate list

1. The host appends each key to one buffer and asks for candidates for the full buffer.
2. The search converts shifted keys and keyboard variants to standard keys. The stored codes always use standard keys.
3. For `phonetic`, the characters `3`, `4`, `6`, `7`, and space are tones. A search without a tone uses the column `code3r`. A tone at the end of a short code uses the column `code`. If a tone is inside the code, or if a code with a tone has more than four keys, the search removes all tones and then uses the column `code` (`LimeDB.java:2064`). The column `code` contains tones. So this search finds only characters without a tone key. With the bundled `phonetic` table, the list for `su3cl3` contains the runtime phrase 擬好 and ㄋ, but it does not contain 你 (**run** on Android).
4. The first tone has no stored key. For example, the table stores 天 as `wu0`. The key `0` is a final and not a tone.
5. The search finds rows with the full code, rows that start with it, and rows that are equal to one of its first five prefixes. The prefix rows make LD possible, because they supply the front character.
6. The list starts with the typed code. A runtime phrase or an English word can follow. Then the table rows follow.
7. The order of the rows is: exact match, code length at least as long as the input, exact single character with a score, `score`, `basescore`, code length, row id.

A single character with the same code always comes before a QP phrase. A high score does not change this (`query-qp-after-many-picks`). QP can share a code with a real syllable. For example, the QP code of 你我 is `sj`, which is also ㄋㄨ (`query-qp-equals-syllable`).

### 2.2 Split length

`getRealCodeLength` returns the number of keys that a pick consumes (`SearchServer.java:1247`, `SearchServer.swift:166`).

| Condition | Android | iOS |
|---|---|---|
| A dual-code keyboard is active | Full buffer | Not checked |
| Table other than `phonetic` | Length of the row code | Length of the row code |
| `phonetic`, the row code has no tone | Length of the row code | Length of the row code |
| `phonetic`, the user omitted the tone | Length without tones | Length without tones |
| `phonetic`, all other conditions | Full buffer | Full buffer |
| ETEN keyboard | Converts the buffer before the comparison | Compares the typed keys, so it takes the full buffer |
| Result longer than the buffer | Not limited | Limited to the buffer length |

Android calculates with UTF-16 lengths. iOS counts grapheme clusters. Codes are ASCII, so this difference affects words only.

The host then decides if LD continues. It compares the buffer length with the length of the full row code. It does not compare with the consumed length (`LIMEService.java:1931`, `KeyboardViewController.swift:3322`). If the buffer is longer, the host does these steps:

1. It adds the pick to the open LD phrase.
2. It removes the consumed keys.
3. It removes one leading space from the rest.
4. It requests candidates for the rest.

If the buffer is not longer, the pick is the last pick. The host closes the LD phrase, clears the buffer, and reports the pick for scores and related-phrase learning.

### 2.3 Backspace and end of input

- Backspace removes one key and repeats the search. The last key clears the buffer.
- Neither platform closes the open LD phrase when Backspace empties the rest. The next word then joins the old phrase (`ld-backspace-empties-rest`, **run**).
- Android `onFinishInput` discards an open LD phrase and starts learning (`LIMEService.java:671`). iOS `viewWillDisappear` starts learning and does not discard the open phrase (`KeyboardViewController.swift:551`).
- iOS clears the open phrase marker when the user switches the input method. It does not clear the list in the search server (`KeyboardViewController.swift:3559`).

### 2.4 Runtime phrases

The search builds phrases from exact matches while the user types (`SearchServer.java:434`, `SearchServer.swift:368`).

1. A history holds up to five exact matches for each code. An exact phrase of two or more characters restarts the history and keeps the entries that it extends.
2. If the full code has no exact match, the search takes each history entry whose code is a prefix of the input. The rest must have at most `maxCodeLength` keys. The first row for the rest must be an exact match.
3. `maxCodeLength` is 4. For table names that start with `cj` it is 5. It stays 5 after a switch to another table (`SearchServer.java:251`, `SearchServer.swift:122`).
4. The score of an exact match is its `basescore`, limited to 120 through 200, plus 30 for each key per character.
5. The score of the rest is its `basescore`, limited to at most 120, plus the same bonus. The phrase score is the average of both parts.
6. A pair in the table `related` adds 50. The search checks the last 3, 2, and 1 characters of the phrase.
7. The best phrase goes to a stack. The list shows the top of the stack if its average is over 120. If an English word also matches, the average must be over 200.
8. iOS skips an exact match with `basescore` 0. Learned rows have this value, so a learned phrase does not start a longer phrase on iOS. Android raises the value to 120 (`runtime-extends-learned-phrase`).
9. An input of one key clears the history. Backspace removes the entries of the removed key.
10. An English word search starts at five keys. If the word is shown, runtime phrases stop until the next new input.

Because step 5 uses a ceiling of 120 and no floor, a common character for the rest counts the same as a rare one. iOS has a comment that keeps this rule on purpose.

### 2.5 Three learning paths

| Path | Start | Codes that it writes |
|---|---|---|
| 1. Related phrase | Two commits in one input session. Each pair adds 1 to its row in `related`. If the score is over 20, the pair becomes an LD phrase. | LD and QP |
| 2. LD | Two to four picks from one buffer. | LD and QP |
| 3. Runtime phrase | The user picks the runtime phrase. Learning writes each step of its history. | The typed keys. No QP |

Paths 1 and 2 share the function `learnLDPhrase` (`SearchServer.java:1531`, `SearchServer.swift:694`). It runs when the input ends.

- The phrase has two to four units and at most four characters.
- For `phonetic`, the LD code joins the codes without tones. The QP code joins the first keys. Each code must have at least two keys.
- For other tables, one joined code is saved. No QP code is saved.
- A unit gives its own code only if it is an exact match with a row id. Learning looks up a partial match, a related-list word, or a word without an id by its text.
- A unit of two or more characters is always looked up character by character.
- A composing code or an English suggestion ends the phrase without a write.

Path 3 runs inside `getRealCodeLength`. It writes phrases of at most eight characters. It also writes the first character as a separate row, for example `su` → 你 (`runtime-pick-saves-typed-code`).

### 2.6 What is written

| Table | Write |
|---|---|
| IM table, new row | `code`, `word`, `score` = 1. `phonetic` also gets `code3r`. `basescore` is empty on Android and 0 on iOS. |
| IM table, existing row | iOS adds 1 to `score`. Android changes nothing (section 4, bug 1). |
| IM table, score after a pick | Only the last pick of an LD phrase adds 1. Android changes all rows with that word. iOS changes the picked row. |
| `related` | `pword`, `cword`, and `score` + 1 for each pair of commits. Front picks of an LD phrase add no pair. |
| `learn_outbox`, iOS only | One entry for each write, in the same transaction. |

### 2.7 Settings

| Setting | Effect on LD and QP | Default |
|---|---|---|
| `smart_chinese_input` | Runtime phrases | On. The iOS keyboard uses off if the value was never saved (`KeyboardViewController.swift:1467`). |
| `learn_phrase` | All three writes of LD and QP rows | On |
| `candidate_suggestion` | Related-phrase learning, so also path 1 | On |
| `similiar_list` | 0 turns off the prefix search. LD then has no first character on iOS. Android can use the cached list of a shorter code (`query-prefix-search-off`). | 20 |
| `learning_switch` | Order by score. It does not stop learning. | On |
| `phonetic_keyboard_type` | Key conversion and dual codes | Standard |

## 3. Differences between Android and iOS

| Subject | Android | iOS | Cases |
|---|---|---|---|
| Dual codes, search | ETEN26, Hsu, and the physical keyboards Milestone, Desire Z, ChaCha, and Xperia Pro | ETEN26 and Hsu | `qp-hsu-tone-key` |
| Dual codes, LD | A dual code turns LD off on purpose | The flag exists, but the split does not read it. On these keyboards the split still takes the full buffer, because the typed keys do not match the stored code. | `split-dual-code`, `split-hsu`, `split-eten26` |
| ETEN keyboard | LD works | The first pick consumes the full buffer | `split-eten`, `ld-eten-session` |
| Hsu and ETEN26 tone keys | A key after the first position gives the tone | Tone keys always give the consonant | `remap-hsu-nefhwf`, `remap-eten26-nejhzj` |
| Missing row: no table row for a character of a word with two or more characters | Saves an incomplete code | Skips the phrase and continues | `learn-second-word-lookup-fails`, `learn-first-word-lookup-fails` |
| Empty code: the first row of the character has an empty code, for a character of a word with two or more characters | An exception stops the learning thread. Nothing is saved, and later phrases are lost. | Saves an incomplete code and continues | `learn-second-word-empty-code`, `learn-first-word-empty-code` |
| Empty code of a unit with one character | First unit: later phrases are lost. Second unit: skips the phrase and continues. | Skips the phrase and continues | `learn-single-first-empty-code`, `learn-single-second-empty-code` |
| Other bad first unit in an LD phrase | Later phrases are lost | Skips the phrase and continues | `learn-bad-first-unit-skips-rest`, `learn-unknown-first-character-skips-rest` |
| Repeated phrase | Score does not change | Score + 1 | `learn-existing-row` |
| Score after a pick | All rows with the word | The picked row | `score-of-learned-phrase`, `score-of-polyphone` |
| Full buffer consumed by a front pick | The open phrase stays open | No phrase is opened | `ld-tones-typed-joins-next` (Android only) |
| Learned phrase as the start of a runtime phrase | Yes | No, because its `basescore` is 0 | `runtime-extends-learned-phrase` |
| Input ends with an open phrase | Discards it | Keeps it | `ld-finish-before-last-pick` |
| Same input again | Rebuilds the runtime history | A cached list skips the rebuild, so a pick can learn nothing | `runtime-repeated-input` |
| No match | Shows the typed code. It uses the cached list of a shorter code if there is one. | Empty list | `query-no-result`, `query-prefix-search-off` |
| First exact match for the rest | Only the first row counts | The first exact row counts | None |
| English word in the list | Has the type of a runtime phrase | Has its own type | `query-english-word` |
| Multi-character first unit | Looks up only the characters | Looks up the full word first if the unit has no reliable code. If that fails, it skips the phrase. | None |
| Runtime `basescore` | Changes the cached row at each search | Works on a copy | None |
| Threads | New thread for each write. The LD lists have no lock. | One serial queue for paths 1 and 2, with locks. Path 3 uses another queue. | None |
| Automatic commit | Keyboards with `phone` or `computernum` in the name | Array 10 only | None |
| WB, punctuation, and emoji | The host clears the buffer before the split | The host closes the LD phrase after the commit | None |
| Synchronization | None | `learn_outbox` entry for each write | None |

## 4. Suspected bugs

"Run" and "read" have the meaning from the introduction. The last column is the recommended rule. LIME fixes the bugs first, and lime-core then copies the fixed behavior.

| No. | Platform | Location | Problem | Evidence | Recommended rule |
|---|---|---|---|---|---|
| 1 | Android | `LimeDB.java:4627`, `1440` | The lookup of an existing row does not read `_id`. The update runs with `_id = null` and changes no row. A learned phrase stays at score 1 until the user picks it from the list. | Run | Update by code and word |
| 2 | Both | `SearchServer.java:1566`, `SearchServer.swift:708` | A front pick is a partial match if the user omitted the tone. Learning drops its code and takes the first row with that character. 女孩 gets `bjc9` and `bc` instead of `smc9` and `sc`. 台北 gets `u1o` and `u1`. | Run on Android | Use the code of the picked row |
| 3 | Both | `SearchServer.java:1269`, `SearchServer.swift:176` | A pick consumes the full buffer if the user typed the tone. In `su3cl3`, the pick 你 deletes `cl3`. Bug 22 usually hides this fault, because 你 is not in the list. Android shows 你 only from the cached list of a shorter code, when the search finds no row. | Run on Android | Consume the matched keys |
| 4 | Both | `LIMEService.java:1931`, `KeyboardViewController.swift:3322` | The host compares with the full code. In `suc`, the pick 你 (`su3`) deletes `c`. | Run on Android | Compare with the consumed length |
| 5 | Both, different conditions | `SearchServer.java:1639`, `SearchServer.swift:757` | A character of the second word has no usable code. **Missing row:** Android leaves only the inner loop and saves 你好天 as `sucl` and `sc`. iOS saves nothing. **Empty code:** iOS saves 你好天 as `sucl` and `sc`. Android throws an exception, saves nothing, and loses later phrases. | Run on Android, read on iOS | Save nothing for this phrase. Continue with the next phrase. |
| 6 | Both, different conditions | `SearchServer.java:1590`, `SearchServer.swift:726` | The same fault in the first word. **Missing row:** Android saves a code that lacks the first word. iOS saves nothing. **Empty code:** iOS saves a code that lacks the character. Android throws an exception, as in bug 5. | Run on Android, read on iOS | As bug 5 |
| 7 | Android | `SearchServer.java:1558`, `1574`, `1579` | A bad first unit leaves the outer loop. Later phrases are lost. | Run | Continue with the next phrase |
| 8 | Both | `SearchServer.java:1314`, `SearchServer.swift:211` | Path 3 saves the typed keys. On ETEN, ETEN26, and Hsu, they are not standard keys. | Run on Android for ETEN | Save standard keys |
| 9 | Both | Same lines | Path 3 keeps typed tones in `code`. A later search with the same keys does not find the saved row (`runtime-pick-with-tones`). It also saves the intermediate code `su3cl`. | Run on Android | Save the LD code and the QP code |
| 10 | Both | `SearchServer.java:1282`, `SearchServer.swift:191` | The history cleanup after a front pick compares lengths only. In `suclwu0`, the list still offers 你好 after the pick 你. A pick writes 你 again. | Run on Android | Clear the history and search the rest |
| 11 | Both | `LIMEService.java:5207`, `KeyboardViewController.swift:2417` | Backspace can empty the rest while the phrase stays open. The next word joins it. | Run on Android | Close the phrase |
| 12 | Android | `LIMEService.java:1937` | After bug 3, the phrase stays open. The next word joins it. | Run | Fixed with bug 3 |
| 13 | iOS | `SearchServer.swift:235`, `264` | A cached list skips the runtime history. A pick can then learn nothing. | Read | Do not cache session state |
| 14 | iOS | `LimeDB.swift:2656` | Hsu and ETEN26 tone keys become consonants. `nefhwf` gives `suzclz`. Android gives `su3cl3`. | Read | Use the Android rule after an iOS test |
| 15 | Both | `SearchServer.java:1665`, `SearchServer.swift:771` | One-key syllables give equal LD and QP codes, for example 一五 → `uj`. Learning writes the row two times. The iOS score starts at 2. Bug 1 hides this on Android. | Run on Android, read on iOS | Write one time |
| 16 | Both | `SearchServer.java:251`, `SearchServer.swift:122` | The code length 5 of `cj` tables stays active for the next table. | Read | Calculate for each table |
| 17 | Android | `SearchServer.java:1551` to `1557` | The code calls `getCode().equals` before the null check. A null code stops the learning thread. | Read | Check first |
| 18 | Android | `SearchServer.java:487` | Each search raises the `basescore` of the cached row. Later scores can differ. | Read | Do not change cached rows |
| 19 | Android | `SearchServer.java:1203` | The remap cache is read with a key that lacks the table prefix. Old lists can stay in the cache. | Read | One cache key |
| 20 | Android | `SearchServer.java:1448`, `1823` | The LD lists have no lock. Path 1 adds phrases on a worker thread while the user can add picks. | Read | One owner for the session |
| 21 | Both | `SearchServer.java:1490`, `SearchServer.swift:639` | A type check for the second word reads the first word. iOS keeps this on purpose. | Read | Check the second word |
| 22 | Both | `LimeDB.java:2064`, `LimeDB.swift:1229` | After a tone inside the buffer, the search removes the tones and compares with the column `code`, which has tones. The list lacks the front character, so LD cannot start. | Run on Android, read on iOS | Search the front character with its tone |
| 23 | iOS | `SearchServer.swift:404` | A learned phrase has `basescore` 0. The runtime history skips it, so it does not start a longer phrase. | Read | Use the Android rule |

### Intended behavior and open points

On 2026-12-22, LIME reported local fixes for bugs 1 to 8, 10 to 20, 22, and 23, for bug 21 on Android, and for the standard keys in bug 9. The fixes are not pushed, and nobody checked them for this document. The table above and the cases still describe commit `be9fa5ad`. LIME classifies these points differently from the recommended rules:

| Point | Status | Cases |
|---|---|---|
| LD on Hsu and ETEN26 | **Intended** on Android: a dual code turns LD off. The field `proposed` shows LD on these keyboards. This is open for lime-core. | `split-hsu`, `split-eten26`, `ld-hsu-session` |
| Bug 21 on iOS | **Intended.** The check of the first word stays. | None |
| QP rows from path 3 (part of bug 9) | **Open.** LIME calls this a new feature. The field `proposed` shows it. | `runtime-pick-with-tones`, `runtime-pick-eten`, `runtime-repeated-input` |

### More detail

- The incomplete code and the lost phrases are bugs 5, 6, and 7. Both platforms can save an incomplete code. Android does this for a missing row. iOS does this for an empty code. Only Android loses later phrases.
- The bundled tables have no row with a word and an empty code. Such a row can come from a user table or an import.
- On Android, the exception for an empty code ends the learning thread. An application process usually ends after such an exception. Nobody tested this on a device.
- Learned QP rows are normal rows. Learning writes QP rows only for `phonetic`. Path 3 does not write QP rows, and an Android comment records this as open work (`SearchServer.java:1310`).
- iOS has the dual-code search for ETEN26 and Hsu. It lacks the physical keyboards and the LD rule for dual codes.

## 5 to 8. Moved

The design, the QP measurement, the decisions, and the steps are in the [plan for LD and QP in lime-core](LIME_CORE_LD_QP.md).

## 9. Reference cases

| Class | Meaning | Cases |
|---|---|---|
| `same on both` | Both platforms give the same result. | 50 |
| `Android only` | Android has the described behavior. `expect.ios` holds the other result. | 6 |
| `iOS only` | iOS has the described behavior. | 5 |
| `suspected bug` | `bug_on` names the platform: 16 on both, 7 on Android, 4 on iOS. `proposed` holds the recommended result. | 27 |

| Area | Cases |
|---|---|
| `learning` | 25 |
| `session` | 15 |
| `split` | 12 |
| `remap` | 11 |
| `runtime` | 11 |
| `query` | 9 |
| `settings` | 5 |

`verified.android` is `run` for all 88 cases. `verified.ios` is `no` for all cases. The existing LIME tests cover a small part of this behavior. The field `related_tests` names them. Nobody ran those test suites for this work, so they are no evidence here.

Run the comparison with:

```
python scripts/run_ld_qp_reference.py --lime PATH_TO_LIMEIME
```

The script exports the LIME commit with `git archive` into a temporary folder. It compiles the unmodified Android classes `SearchServer` and `LimeDB` with small stand-ins for the Android framework, and it uses a real SQLite database. Two limits apply:

- The host rules of `commitTyped`, Backspace, and `onFinishInput` are a short copy in `scripts/ld_qp_reference/Harness.java`.
- The script waits for each worker thread. It does not find timing faults.
