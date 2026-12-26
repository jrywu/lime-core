# Dayi 二碼模式 in lime-core

This document defines 二碼模式 for the Dayi input method: the behavior, the data, and the accuracy. DIME has the mode, and [src/dayi2.rs](../src/dayi2.rs) has its key rules. LIME does not have the mode. [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#7-二碼模式) lists the functions of lime-core for it.

## Summary

1. The user types two keys for each character: the first and the last key of its code.
2. The second key converts the character. No end key is necessary.
3. The mode does the same as the product 大易二碼. The owner supplied the rules in section 2 from the public manual of that product. Section 7 has the two functions of the product that DIME does not have.
4. The column `code3r` of the table `dayi` holds the two-key code. DIME fills it when it builds the table.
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

## 2. Behavior

An *open code* is a first key that waits for its second key. The *text* is the converted text that is not sent yet.

### 2.1 Codes

| Input | Result |
|---|---|
| Two keys | The core converts the character at once. All characters whose code has this first and last key are candidates. |
| One key and Space | The core converts a character that has exactly this one-key code. |
| A capital letter without an open code | The letter goes into the text. |
| Another printed key without an open code, for example `!` | The key goes into the text. If there is no text, the application gets the key. |
| Two keys that match no character | A sound. Nothing goes into the text, and the open code is cleared. |

The product also has a setting for the maximum number of keys, from 1 to 4, and a setting that makes Space necessary after each code. DIME has neither, because its full-code mode covers both.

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

Space is different from 智慧選字. In 智慧選字, Space accepts the text when no code is open. In 二碼模式, it adds a blank.

If the text is too long for the line, the core sends the first part.

### 2.3 Candidate list

- The list is always visible by default, as in the product. This is different from 智慧選字 in DIME, where Down opens the list. It shows the candidates at the cursor. The setting 即時選字 controls this, and its default is on. If it is off, Down opens the list and Esc closes it.
- The character at the cursor is the character to the right of the insertion point. At the end of the text, it is the last character. This is different from 智慧選字.
- With an open code, the list stays visible but takes no keys.
- If 即時選字 is off and the list is open, a selection or Esc closes it. Other character keys do nothing.
- One page has ten candidates or fewer. Longer phrases come first. Phrases with the same length are in the order of the supplied model, and characters are in the order of the table. Learning moves no candidate.
- These keys select candidates 1 to 10: `'` `[` `]` `-` `\` `"` `{` `}` `_` `|`.
- If 即時選字 is off and the list is closed, the keys `'` `[` `]` `-` `\` and the others give their punctuation marks (section 2.4).
- Digits are code keys. They select a candidate only on the numeric keypad, or after Down opens a hidden list.
- Down shows the next page. After the last page, it shows the first page. Up shows the previous page. These keys need no Ctrl or Shift, and CapsLock must be off.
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

## 3. Data

### 3.1 The column `code3r`

Each table of an input method has the column `code3r`. LIME reads and writes it only for `phonetic`, for the code without tones. In the table `dayi`, it holds the two-key code. The schema does not change.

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

### 3.2 How the column is filled

[src/dayi.rs](../src/dayi.rs) has one function that calculates the value, because all writes must use the same rule.

- The import in `src/dayi.rs` writes the value for the TTS rows and for the kept rows of the user. DIME creates the rows only there.
- The version of the table contains a rule number. If the number is older, DIME builds the table again. Learned scores stay.
- The index `dayi_idx_code3r` on `dayi(code3r)` is necessary. Without it, each lookup reads the full table. The name follows `phonetic_idx_code3r` in LIME.
- The filled column does not change the full-code mode, because DIME reads `code` there.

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

The mark is first, and the character is in the same list. The single keys give the same marks.

### 3.5 Which table the mode uses

二碼模式 always uses the table `dayi` in `lime.db`, because the mode needs `code3r`. This is also true when the user has a `Dayi.cin`. The full-code mode continues to read the `Dayi.cin` of the user directly. DIME does not copy this file to `lime.db`. So characters that exist only in the `Dayi.cin` of the user are not available in 二碼模式.

DIME builds the table when it is missing or empty, also when the user has a `Dayi.cin`. The installer does not contain the table.

In these cases, DIME cannot use `code3r` directly:

| Case | Reason |
|---|---|
| A process in an AppContainer | DIME does not use the table `dayi` there. It reads the Windows file. |
| The table `dayi` belongs to the user | DIME does not import its rows into this table. |

In these two cases, DIME calculates the two-key codes from the rows that it can read. It keeps them in memory (`lime_dayi2_table` in [model.h](../include/model.h)). The function is the same as in section 3.2, so the results are the same. A row needs 8 bytes. A table with 23,254 rows needs 186 KB, and 448 KB while lime-core makes it. This takes 2.3 ms on a PC.

## 4. The mode in DIME

二碼模式 is a setting of Dayi only. When it is on, DIME hides the options that have no effect, because the mode has its own selection and key rules. The setting is off by default.

The language model, the scores, and the new calculation of the text are the same as for 智慧選字.

## 5. Accuracy

The numbers come from a simulation with the LIME table `dayi` (13,052 characters), the model, and no learning. The sample has 40 sentences with 263 characters, one weather text with 95 characters, and phrases. The list shows 6 results.

| | 二碼模式, Space after a one-key character | 二碼模式 without this Space | Full codes without an end key | Full codes with an end key |
|---|---|---|---|---|
| Right characters in the sentences | 258 | 254 | 258 | 262 |
| Right characters in the weather text | 90 | 69 | 93 | 95 |
| Phrase of the model: first / first five | 97.9 % / 100 % | 97.8 % / 100 % | 99.6 % / 100 % | 100 % / 100 % |
| Phrase that the model does not have: first / first five | 41.2 % / 71.4 % | 40.2 % / 67.6 % | 87.2 % / 99.0 % | 93.0 % / 100 % |
| Keys for each character in the sentences | 2.15 | 2.08 | 2.78 | 3.78 |

- One character alone is first in 90.6 % and in the first five in 99.6 % of the cases. With full codes, the numbers are 99.2 % and 100 %.
- The weak point is names and other phrases that the model does not have.
- The end key costs one key for each character. 二碼模式 removes it and also makes the code shorter.
- The simulation did not use the Windows table and did not learn. The Windows table has more characters for a code, so its numbers can be lower.

## 6. Tests

1. `atlg` gives 你好 without an end key.
2. `a` and Space gives 人. Then `t` starts a new code.
3. `atlg` and Space adds a blank. Enter then sends the text with the blank.
4. Enter with an open code sends nothing.
5. Each code and each single key of section 2.4 gives its mark. A single key selects a candidate if the list uses it.
6. `code3r` is right for each TTS row and NULL for each generated shortcut.
7. The candidate lists of the full-code mode are identical before and after the column is filled.
8. An existing table is built again one time, and learned scores stay.
9. `at` shows 你 one time, and `lg` shows 好 one time.
10. A process in an AppContainer and the table give the same candidates for the same rows. A `Dayi.cin` of the user does not change the candidates of 二碼模式.
11. `[` gives 「 in 二碼模式 with 地址鍵輸入符號 on and off. The full-code mode does not change.
12. `=` and a second key give the same symbol as in the full-code mode.

## 7. Limits

- After a missed key, all later pairs are wrong. The product can repair this with Ctrl+`[`: it removes one key at the start of the affected characters and makes the pairs again. DIME does not have this function.
- On the first page of the list, the product offers codes that are easy to confuse with the typed code. DIME does not have this function.
- Characters that are only in the `Dayi.cin` of the user are not available in the mode (section 3.5).
