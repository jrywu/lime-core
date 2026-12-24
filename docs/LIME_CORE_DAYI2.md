# Dayi 二碼模式 in lime-core

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.

> The rules below are valid, and the mode is built in lime-core. [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#7-二碼模式) lists its functions.

This document defines 二碼模式 for the Dayi input method. It describes the behavior, the data, and the work that was necessary. DIME 2.0 has the mode, and [src/dayi2.rs](../src/dayi2.rs) has its key rules. LIME does not have the mode.

**Not built:** the repair after a missed key (section 2.5), the codes that are easy to confuse (section 2.3), and the parts for LIME.

- [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) describes LD (連打) and QP (快拼). It also contains the measurements of 二碼模式.
- The marks are **decided** (by the owner), **proposal**, and **open**.

## Summary

1. The user types two keys for each character: the first and the last key of its code.
2. The second key converts the character. No end key is necessary.
3. The mode must do the same as the product 大易二碼 (**decided**). The rules in section 2 are in the public manual of that product. The owner supplied this information. The manual was not available for this document.
4. The column `code3r` of the table `dayi` holds the two-key code (**decided**). DIME fills it when it builds the table.
5. The mode uses the language model and the scoring of 智慧選字. It has its own key rules. 智慧選字 and 連打 do not change.

## 1. Example

| Character | Full code | Two-key code |
|---|---|---|
| 人 | `a` | `a` |
| 你 | `ant`, `at` | `at` |
| 好 | `lbg`, `lg` | `lg` |

The user types `atlg` for 你好:

| Key | Open code | Text |
|---|---|---|
| `a` | `a` | |
| `t` | | 你 |
| `l` | `l` | 你 |
| `g` | | 你好 |

Then Enter sends 你好 to the application.

## 2. Behavior (decided)

An *open code* is a first key that waits for its second key. The *text* is the converted text that is not sent yet.

### 2.1 Codes

| Input | Result |
|---|---|
| Two keys | The core converts the character at once. All characters whose code has this first and last key are candidates. |
| One key and Space | The core converts a character that has exactly this one-key code. |
| A capital letter without an open code | The letter goes into the text. |
| Another printed key without an open code, for example `!` | The key goes into the text. If there is no text, the application gets the key. |
| Two keys that match no character | A sound. Nothing goes into the text, and the open code is cleared. |

The product also has a setting for the maximum number of keys, from 1 to 4. The default is 2. A second setting, 以空白確定字根結束, makes Space necessary after each code. Its default is off. It is **open** whether DIME needs these two settings, because DIME already has the full-code mode.

### 2.2 Editing keys

| Key | With an open code | Without an open code |
|---|---|---|
| Space | Completes a one-key character | Adds a blank to the text. If there is no text, the application gets the key. |
| Enter | Has no effect except a sound | Sends all text |
| Esc | Clears the open code. The text stays. | The text stays. |
| Backspace | Deletes the open key | Deletes the character before the cursor |
| Delete | Has no effect except a sound | Deletes the character at the cursor |
| Left, Right, Home, End | Has no effect except a sound | Moves the cursor |
| Up, Down | Has no effect except a sound | Changes the page of the list |
| A key that cannot complete the code, for example `[`, `!`, or a capital letter | Has no effect except a sound. After `=`, the second key follows the symbol table. | See sections 2.1 and 2.4 |
| Tab | No effect on the code | Sets or removes a phrase boundary before the cursor |
| Ctrl+`[` | | Repairs the text after a missed key (section 2.5, not built) |

Space is different from 智慧選字. In 智慧選字, Space accepts the text when no code is open. In 二碼模式, it adds a blank.

If the text is too long for the line, the core sends the first part.

### 2.3 Candidate list

- The list is always visible by default, as in the product. This is different from 智慧選字 in DIME, where Down opens the list. It shows the candidates at the cursor. The setting 即時選字 controls this, and its default is on. If it is off, Down opens the list and Esc closes it.
- The character at the cursor is the character to the right of the insertion point. At the end of the text, it is the last character. This is different from 智慧選字.
- With an open code, the list stays visible but takes no keys.
- If 即時選字 is off and the list is open, a selection or Esc closes it. Other character keys do nothing.
- One page has ten candidates or fewer. Longer phrases come first. Phrases with the same length are in the order of their score.
- These keys select candidates 1 to 10: `'` `[` `]` `-` `\` `"` `{` `}` `_` `|`.
- If 即時選字 is off and the list is closed, the keys `'` `[` `]` `-` `\` and the others give their punctuation marks (section 2.4).
- Digits are code keys. They select a candidate only on the numeric keypad, or after Down opens a hidden list.
- Down shows the next page. After the last page, it shows the first page. Up shows the previous page. These keys need no Ctrl or Shift, and CapsLock must be off. On the first page, Up offers codes that are easy to confuse with the typed code (not built).
- A selected candidate stays fixed when the core calculates the text again.
- A selection does not move the insertion point.
- A selected phrase of two or more characters gets a phrase boundary on each side, if it does not start the text.
- Each change of the text or the insertion point shows the first page.
- A selection teaches the core at once. Enter also teaches the core each part of the text that has no selected candidate.

### 2.4 Punctuation

Most punctuation marks in this list have a two-key code that ends in `m`. The first key is a symbol key or a letter key. Ten marks also have one single key.

| Mark | Code | Single key |
|---|---|---|
| ， | `,m` | `'` |
| 「 | `rm` | `[` |
| 」 | `tm` | `]` |
| 。 | `.m` | `-` |
| ： | `=:` | `\` |
| 、 | `mm` | `"` |
| （ | `wm` | `{` |
| ） | `em` | `}` |
| ？ | `jm` | `_` |
| ； | `dm` | `\|` |

The single keys are also the selection keys. The candidate list uses the key first. The key gives a mark only if the list does not use it. So the two-key code is the safe input while text is present.

`=` and a second key give a symbol. This input also has two keys and needs no end key.

DIME uses `'` `[` `]` `-` `\` and the backquote in the full-code mode for the address characters 號 路 街 鄉 鎮 巷, or for other punctuation if 地址鍵輸入符號 is on. For example, `[` can give 。 there, and it gives 「 in 二碼模式. In 二碼模式, the keys of this section replace both uses, and 地址鍵輸入符號 has no effect.

### 2.5 Repair after a missed key

**Not built.** This section describes the product.

If the user misses one key, all later pairs are wrong. Ctrl+`[` removes one key at the start of the affected characters and makes the pairs again from the other keys. The product can also give an alarm for a missed key. The default is off.

## 3. Data

### 3.1 The column `code3r`

Each IM table of LIME has the column `code3r`. LIME uses it only for `phonetic`, for the code without tones. In the table `dayi`, it holds the two-key code. The schema does not change.

| Row in `dayi` | Value of `code3r` |
|---|---|
| Code with one key | The same key |
| Code with two keys | The same code |
| Code with three or more keys | The first key and the last key |
| Generated shortcut (`ABCD → ABD`) | NULL. Its two-key code is the same as in the row of the full code. A value here would give each of these characters two times. |
| Row of the user with one character | Calculated from `code` in the same way |
| Row with more than one character | NULL. Its code is not the code of one character. |

The value depends only on `code`, so the core can always calculate it again.

**Duplicates.** NULL for the shortcuts is not sufficient. A character can have more than one full code with the same first and last key. 你 has `ant` and `at`, and both give `at`. The Windows table has 1,497 such pairs of character and two-key code. So the lookup must return each character one time, at the position of its first row.

### 3.2 Work to fill the column

[src/dayi.rs](../src/dayi.rs) does the work 1, 2, 3, 4, and 7. LIME has not done the work 5 and 6.

| No. | Work | Reason |
|---|---|---|
| 1 | One function in the core calculates the value. | All writes must use the same rule. |
| 2 | The import in `src/dayi.rs` writes the value for the TTS rows and for the kept rows of the user. | This is the only place where DIME creates the rows. |
| 3 | Increase the rule number in the version of the table. | DIME then builds existing tables again. Learned scores stay. |
| 4 | Add the index `dayi_idx_code3r` on `dayi(code3r)`. | Without it, each lookup reads the full table. The name follows `phonetic_idx_code3r` in LIME. |
| 5 | LIME fills the column after an import, an edit, a learned row, and an iOS restore. | LIME writes `code3r` only for `phonetic` today. |
| 6 | LIME reads `code3r` for `dayi` only in 二碼模式. | LIME reads it only for `phonetic` today. |
| 7 | The lookup removes duplicate characters. | See section 3.1. |

The filled column does not change the full-code mode. DIME reads `code` there, and LIME does not use `code3r` for `dayi` today.

### 3.3 Number of candidates

| | LIME table `dayi` | Windows TTS table |
|---|---|---|
| Rows | 18,638 | 23,254 |
| Different two-key codes, with the one-key codes | 1,562 | 1,603 |
| Largest number of characters for one code | 62 | 93 |

The Windows table contains more rare characters. So the order of the candidates is important.

### 3.4 Punctuation is not in the tables

The mapping rows of the two tables contain no punctuation for the codes that end in `m`. The Windows file has other punctuation with codes that start with `=`, in its section `[Symbol]`. DIME keeps this section in the file, and 二碼模式 reads it from there. Rows in `dayi` would also change the full-code mode. So `src/dayi2.rs` keeps these marks in a fixed list for 二碼模式.

Four codes also belong to a character in the Windows table:

| Code | Mark | Character |
|---|---|---|
| `,m` | ， | 犻 |
| `.m` | 。 | 旆 |
| `mm` | 、 | 霈 |
| `jm` | ？ | 肺 |

The mark is first, and the character is in the same list (**decided**). The single keys give the same marks.

### 3.5 Which table the mode uses

二碼模式 always uses the table `dayi` in `lime.db`, because the mode needs `code3r` (**decided**). This is also true when the user has a `Dayi.cin`. The full-code mode continues to read the `Dayi.cin` of the user directly. DIME does not copy this file to `lime.db`. So characters that exist only in the `Dayi.cin` of the user are not available in 二碼模式.

DIME builds the table when it is missing or empty, also when the user has a `Dayi.cin` (**decided**). The installer does not contain the table.

In these cases, DIME cannot use `code3r` directly:

| Case | Reason |
|---|---|
| A process in an AppContainer | DIME does not use the table `dayi` there. It reads the Windows file. |
| The table `dayi` belongs to the user | DIME does not import its rows into this table. |

In these two cases, DIME calculates the two-key codes from the rows that it can read. It keeps them in memory (`lime_dayi2_table` in [model.h](../include/model.h)). The function is the same as in section 3.2, so the results are the same. The memory and the load time are not measured yet.

## 4. The mode in DIME and LIME

**DIME.** 二碼模式 is a setting of Dayi only. When it is on, DIME hides the options that have no effect, because the mode has its own selection and key rules. The setting is off by default.

**LIME on touch.** The second key converts, so the user does not need an end key. The key rules for a physical keyboard apply only on Android with a physical keyboard. **Open:** which rules of section 2.2 are useful on touch.

**The core** has these parts:

| Part | State |
|---|---|
| Language model, scoring, and recalculation of the text | The same as for 智慧選字 |
| Lookup by `code3r` | `src/dayi.rs`, and `src/dayi2.rs` for rows in memory |
| Key rules of section 2 | `src/dayi2.rs` |
| Repair after a missed key | Not built |

## 5. Accuracy

The numbers come from the measurements in [LIME_CORE_LD_QP.md, section 9.7](LIME_CORE_LD_QP.md#97-dayi-二碼模式-and-array-short-codes). They use the LIME table and no learning.

| | 二碼模式 | Full codes without an end key |
|---|---|---|
| Right characters in 40 sentences | 98.1% | 98.1% |
| One character alone: first / first five | 90.6% / 99.6% | 99.2% / 100% |
| Phrase that the model does not contain: first / first five | 41.2% / 71.4% | 87.2% / 99.0% |

The weak point is names and other phrases that the model does not contain. The effect of learning and the result with the Windows table are not measured yet.

## 6. Tests

1. `atlg` gives 你好 without an end key.
2. `a` and Space gives 人. Then `t` starts a new code.
3. `atlg` and Space adds a blank. Enter then sends the text with the blank.
4. Enter with an open code sends nothing.
5. Each code and each single key of section 2.4 gives its mark. A single key selects a candidate if the list uses it.
6. Ctrl+`[` repairs a text with one missed key. This part is not built, so it has no test.
7. `code3r` is right for each TTS row and NULL for each generated shortcut.
8. The candidate lists of the full-code mode are identical before and after the column is filled.
9. An existing table is built again one time, and learned scores stay.
10. `at` shows 你 one time, and `lg` shows 好 one time.
11. A process in an AppContainer and the table give the same candidates for the same rows. A `Dayi.cin` of the user does not change the candidates of 二碼模式.
12. `[` gives 「 in 二碼模式 with 地址鍵輸入符號 on and off. The full-code mode does not change.
13. `=` and a second key give the same symbol as in the full-code mode.

## 7. Open questions

| No. | Question | Recommendation |
|---|---|---|
| 1 | Does DIME need the settings for the maximum number of keys and for Space after each code? | No. The full-code mode covers them. |
| 2 | Which is first for `,m`, `.m`, `mm`, and `jm`: the mark or the character? | Decided: the mark. |
| 3 | Which behavior does LIME need on touch? | Conversion after the second key, and one tap to select. |
| 4 | Does the product learn from text that the user accepts without a selection? | Decided: yes, when Enter sends the text (section 2.3). |
