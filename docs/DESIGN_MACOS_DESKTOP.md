# LIME for macOS on the desktop: what lime-core gives, and when

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.
>
> **Departure:** LIME for macOS has one file from the start. The separate files of the phones, which this plan names, describe `v0.7.0`. This departs from the rule. It goes away in `v0.8.0`, see [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md).

This document is a plan. It has no code. It answers the list of needs of LIME, letters A to N.

- We read lime-core `v0.6.1` and the release branch for `v0.7.0`, and DIME 2.0 at `534b863`. DIME 2.0 is not released.
- Line numbers of lime-core are for `v0.6.1`. Line numbers of DIME are for `534b863`. We read the code of DIME. We did not run it for this plan.
- The sizes are S, M, and L. S is a change in one or two files. M is a new part with its own tests. L is several parts, and a second host must check it.
- A version number in this plan is a target. The owner decides each release.
- [LIME_MACOS_PORT.md](LIME_MACOS_PORT.md) is the older plan. If the two differ, this document is right.

## 1. The answer in short

1. Your statements about A, B, C, I, and L are correct in the main points. Sections 3 to 7 have the corrections.
2. Nothing of this list goes into `v0.7.0`.
3. `v0.8.0` has the base: A, C, H, K, the tables of L, the format of I, the simple functions of N, and the mark for a deleted pair.
4. `v0.9.0` has the desktop session: B, D, J, the search rules of L, and the rest of N.
5. `v0.10.0` has backup and restore for one file: E and F.
6. `v0.11.0` has the 二碼模式 for a user who has an own 大易 table.
7. The table in section 11 shows where we disagree.

## 2. The order of the work

| Step | Work | Needs | Version |
|---|---|---|---|
| 1 | K: the build and the test job for Intel | Nothing | `v0.8.0` |
| 2 | A and H: the Windows-only parts compile on macOS | 1 | `v0.8.0` |
| 3 | I: the format for recorded keys, and the first cases | Nothing | `v0.8.0` |
| 4 | L, first part: names, columns, and the merge | Nothing | `v0.8.0` |
| 5 | C: a LIME database gets the model | 2 | `v0.8.0` |
| 6 | N, first part: block, add with a question, and the mark for a deleted pair | 2 | `v0.8.0` |
| 7 | D and J: search and key rules | 2, 4 | `v0.9.0` |
| 8 | B: the desktop session | 2, 3, 5 | `v0.9.0` |
| 9 | N, second part, and the search rules of L | 7, 8 | `v0.9.0` |
| 10 | F, then E | 5 | `v0.10.0` |
| 11 | 二碼模式 | 8 | `v0.11.0` |

Step 3 comes before step 8 for a reason. The recorded keys must show what DIME does today, before we write the new session.

## 3. A: the desktop parts on macOS

**Your statement was correct for `v0.7.0`.** `src/lib.rs` compiled `model`, `session`, `cj`, `dayi`, `dayi2`, and `table` only for Windows. `selection` compiled on all systems, but its tests ran only on Windows.

**State:** the work of this section, H, and K is on the branch for `v0.8.0`. macOS has no C functions for these parts before B.

**The work**

- Replace `MoveFileW` in `src/model.rs`. This is item H.
- Give the maintenance lock a second form (`src/maintenance.rs`). `lime_model_upgrade` and the import of a table need this lock, so it belongs to A. On macOS, the lock is an advisory lock on an open file. The system releases it when the process ends. The file itself stays, because a second process can wait for it.
- Keep the C functions of `model.h`, `selection.h`, and `session.h` for Windows. They use `wchar_t`, which has 16 bits on Windows and 32 bits on macOS. LIME gets a new header. This is item B.
- Let the tests of `selection`, `model`, `session`, `cj`, `dayi`, `dayi2`, and `table` run on macOS too.
- Open a file for reading and writing also for a reader, with `query_only`. The SQLite library of Apple has a special rule: all connections of one process use the lock of the first reader. If this reader opened the file only for reading, a write of another connection fails at once with the error 10 and does not wait. This is also true on iOS.
- Check that the SQLite of macOS 13 is 3.34 or later. An older one gives `LIME_OLD_SQLITE`.

**Size:** M. **Risk:** low. The calculation does not know the system. Most of the work is in the tests.

## 4. B: the desktop session

**Your statement is correct, with one correction.** In DIME, the host owns the units, the menu, and the cursor. `SmartBuffer.h` and `SmartSelection.h` have 1,593 lines together. But most of these lines are the old C++ engine, for a build without Rust, and comments. A build with all Rust parts uses about 520 of them. DIME has more session code in `CandidateHandler.cpp` and `KeyHandler.cpp`, and this code also talks to Windows. Rust already makes the decisions: `lime_session_edit`, `lime_graph_build`, and `lime_graph_menu`.

**We agree: lime-core shall own the units, the menu, and the cursor.** The new header has the name `lime_desktop.h`. It is plain C.

| lime-core owns | The host owns |
|---|---|
| The units, their candidates, and the selected candidate | The keys of the system and their translation to a key name |
| The cursor, the marked range, and the phrase boundaries | The marked text in the application |
| The menu, and the order of its rows | The candidate window, its size, and its pages on the screen |
| The graph and the model | The decision if a field is private |
| The learning that waits | The answer if the application took an edit |

**The form of the interface**

- The host opens one session for each document. Several sessions can use one database.
- The host sends an event: a unit with its candidates, a move, a mark, a choice, a delete, or a commit.
- lime-core returns a view: the text, the caret, the marked range, the phrases, the menu, and the text to commit.
- All text is UTF-8 with a length. All positions are UTF-16 units, because both systems use them.
- The view is valid until the next call for this session.
- An edit has two steps, as in DIME today. lime-core gives an action with a number. The host reports if the application took it. Only then does the session change and learn. Windows can refuse an edit. macOS usually does not, but the focus can change in the middle.
- A late answer with an old number has no effect.
- The 二碼模式 of 大易 has other cursor rules. It comes after the first version. The interface has a place for it.

**Can DIME use the same code later without a change for the user?** Yes, but only after a proof. DIME 2.0 does not change. The steps for a later DIME are:

1. Write a test program with both forms: the present buffer of DIME and the new session.
2. Give both the same random events. Compare after each event: text, caret, marked range, menu, highlighted row, and phrase boundaries. Compare the learned rows after each commit. Let the test also refuse edits and send late answers.
3. Run the recorded keys of item I against both forms.
4. Add a build switch in DIME, off by default. DIME did the same for its store, its graph, and its cursor rules, so the method is known.
5. Type the recorded keys with real keys in a virtual machine, with the switch on and off. Compare the text and the time for each key.
6. Turn the switch on in one release. Remove the old code only in the release after it.

A difference in step 2, 3, or 5 stops the change. An intended difference needs a decision of the owner first.

**Size:** L. **Risk:** medium. The largest risk is a small difference in a rare case, for example a refused edit in a full buffer. The random comparison looks for these cases.

## 5. C: one database

**Your statement is correct.** `lime_model_upgrade` refuses a LIME database without a model. The function `add_tables` in `src/common.rs` accepts only the versions 1 to 3 and returns an error for 105.

**The decision of the owner:** there is one unified database, with the same tables for both apps. This is what it means today:

| Point | DIME 2.0 | LIME for macOS |
|---|---|---|
| Version of the tables | `user_version` 105 | The same |
| Model | `ngram` and `metadata` in `lime.db` | The same |
| `cj` | Supplied by DIME. The version in `im` starts with `lime-core-cj-`. | Supplied by LIME, or a table of the user |
| `dayi` | Made from the Windows table on the computer of the user | Not supplied. Only a table that the user has, for example from a phone. |
| `cj`, `cj5`, and `dayi` from a LIME backup | Kept as `lime_cj`, `lime_cj5`, and `lime_dayi`. DIME also takes the scores into its own `cj` and `dayi`. | Never renamed |
| 行列30, 注音, and the 行列 extras | In `.cin` files, not in `lime.db` | In `lime.db` |

**We agree: LIME keeps the names `cj`, `cj5`, and `dayi`.** Opening a database renames nothing today. Only a restore into DIME writes the names with `lime_`. The restore code already has a second target for LIME. It puts these tables back under their own names. On macOS, the restore must always use the target LIME. This is a rule for E and F.

The table `im` shows whose rows a table has. lime-core replaces supplied rows only if this version is one of ours. It never replaces a table of the user. Today this rule exists only for `cj` of DIME. We must make it general, because LIME for macOS supplies more tables.

**The work**

- Add the model to a LIME database: create `ngram` and `metadata`, and write `ngram_data` 0. Then the present renewal copies the supplied rows in short transactions. It can stop and continue at each point. This step changes no table of the user.
- Keep `score` and `basescore` in the rows of LIME.
- Convert the learned phrases of old LIME tables into `ngram` of the same file. Today `lime_convert_files` needs two different files, because the phones have a separate learning file.
- Make the renewal of supplied tables general.
- The tool for the supplied file exists: `scripts/build_common_seed.py`. It takes the model, the keyboards, and the table `cj`. It needs an option for more tables. LIME makes the files with the rows. The rows do not go into the lime-core repository.

**The order of the rows is decided.** Both apps have the same tables in the order of DIME. The order after a selection is a rule of each table, as in DIME:

| Table | The list after a selection of the user |
|---|---|
| `cj`, `cj5` | The selected rows come first. `score` has the selections. Then the other rows follow in the order of the table. |
| `array`, `array40`, the other 行列 tables, `phonetic`, `phonetic_symbol` | The order of the table. A selection moves no row, and lime-core does not read `score`. |

智慧選字 always uses the order of the table. The order of a table is `basescore`, the largest value first, and then `_id`.

The scores of a phone stay in the rows. They can change the first candidate of 倉頡 on the Mac. They change nothing in 行列 and 注音.

**A supplied table that the user removed.** An update must not bring it back. `metadata` gets the key `removed_tables` with the names of these tables, with a comma between two names.

- The function that removes a supplied table deletes its rows and writes its name in one transaction.
- The renewal of the supplied tables leaves out each table with this mark.
- The mark goes away when the user installs the table again, or when a restore brings a table with rows.
- The mark belongs to one computer. A merge does not copy it.
- Today, only `cj` has a renewal, and it does nothing if `cj` has no rows. So the mark is necessary from the first general renewal.

**Later, for the owner:** DIME can read the 行列 and 注音 tables from `lime.db` too, and it can use the `cj` of a LIME user without the second copy. Then the names with `lime_` can go away. This changes what a DIME user sees, so it is not a part of this plan.

**Size:** M. **Risk:** medium, because it changes the only database of a user. The tests must stop the process at each step and open the file again, as the present tests of the upgrade do.

## 6. I: the file format for recorded keys

**Your statement is correct.** No common format exists. lime-core has [ld_qp_cases.json](../txt/ld_qp_cases.json) for 連打 and 快拼 on the phones. DIME has a text file with a name, the keys, and the expected text (`scripts/CangjieTyping.cs`).

We propose one JSON file. It is UTF-8. Its folder is `txt/desktop_keys/` in lime-core.

```json
{
  "format": 1,
  "name": "array-shortcode",
  "tables": { "array": [["ab", 1, "甲"], ["ab", 2, "乙"]] },
  "model": "none",
  "cases": [
    {
      "id": "pick-second",
      "method": "array",
      "options": { "selection": "smart", "scope": "ext_a", "learning": true },
      "phrases": [],
      "steps": [
        { "keys": ["a", "b", "space"], "expect": { "open": "甲", "caret": 1, "committed": "" } },
        { "keys": ["down", "2", "enter"], "expect": { "open": "", "caret": 0, "committed": "乙" } }
      ]
    }
  ]
}
```

This example shows the form only. The rules:

- `keys` has names of keys. A letter, a digit, or a sign means the key with this sign on a US keyboard. Other names are `space`, `enter`, `escape`, `backspace`, `delete`, `tab`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, and `pagedown`. A modifier comes first, for example `shift+left`. There are no key codes of a system, because Windows and macOS have different ones.
- `committed` is the text of this step that went to the application. `caret` counts UTF-16 units.
- `expect` can also have `list`, `highlight`, `marked`, and `learned`. A field that is missing is not checked. So DIME can check only the text at the start, and more later.
- `tables` has rows with code, position, and word. It can also have the SHA-256 of a published table instead of rows.
- `model` is `none`, or the name of the artificial test model in `txt/`.
- `options` has the common names of item F. An unknown option is an error, so no program ignores a setting silently.
- Each case starts without learning. `phrases` has the phrases that the user added before.
- `host` can name one system for a case that only one system has. Each use of it needs a reason in the field `note`.
- A case has made-up text or public text. It never has the typing of a real user, and never rows that we cannot publish.

**How DIME uses it.** A script changes the file into the text file of the present typing tests. The test types the keys with real key events in a virtual machine and compares the result. The same file runs in lime-core without a window, as soon as B, D, and J exist. To write a case, the test program of DIME types the keys and saves what DIME did. A person then checks the case. A recorded result is only the present behavior. It can be an error.

**Size:** M. S for the format and its reader, and M for the two programs of DIME. **Risk:** low.

## 7. L: the 行列 tables

**Your row counts are correct.** We counted the `.cin` files of DIME: 49,417, 4,985, 29,948, 14,738, 9,300, 394, and 60,368 rows. Two facts are important:

- `array_shortcode` has 930 codes with 10 places each. 5,969 of the 9,300 places are empty. The `.cin` file has the sign `⎔` (U+2394) there. The place decides the selection key, so an empty place must stay.
- `array40` has 8 rows that repeat a code and a word. So the pair of code and word cannot be a unique key.

**One set of names and columns for both apps**

| Table | `.cin` file of DIME | Rows | Use |
|---|---|---:|---|
| `array` | `Array.cin` | 32,851 | 行列30. The present LIME table, with the present columns. Both apps must use the same version of the source. |
| `array_ext_b` | `Array-Ext-B.cin` | 49,417 | Extension B |
| `array_ext_cd` | `Array-Ext-CD.cin` | 4,985 | Extensions C and D |
| `array_ext_ej` | `Array-Ext-EF.cin` | 29,948 | Extensions E to J |
| `array40` | `Array40.cin` | 14,738 | 行列40 |
| `array_shortcode` | `Array-shortcode.cin` | 9,300 | 簡碼 |
| `array_special` | `Array-special.cin` | 394 | 特別碼 |
| `array_phrase` | `Array-Phrase.cin` | 60,368 | 行列詞庫 |

**注音標點.** The table `phonetic_symbol` has the 1,141 rows of `bpmf-punctuations.cin`. It has the columns of the 行列 extras below.

**`array40` is a table of an input method.** It gets the normal columns of a LIME table: `code`, `code3r`, `word`, `related`, `score`, and `basescore`. Its 8 repeated rows stay.

The other six 行列 tables and `phonetic_symbol` have these columns:

```sql
CREATE TABLE array_ext_b(_id INTEGER PRIMARY KEY AUTOINCREMENT, code text, position integer, word text);
CREATE UNIQUE INDEX array_ext_b_idx_code ON array_ext_b(code, position);
CREATE INDEX array_ext_b_idx_word ON array_ext_b(word);
```

- The rows are in the order of the `.cin` file, so `_id` gives this order.
- `position` starts at 1 for each code and counts the rows of this code. The search uses `position`, because a merge or an export can change `_id`.
- `code` is in lowercase, as in the files.
- An empty place of 簡碼 is a row with the word `⎔`, as in the file. The search gives it as an empty place, and the user cannot select it.
- These tables have no score. They belong to the supplier. The user cannot edit them.
- The tables of the extensions keep the order of the rows. In `array_shortcode`, no row ever moves, because the place is the selection key.
- Each table has rows in `im`: `version`, `source`, and `amount`. The version starts with `lime-core-array-`, or with `lime-core-phonetic-symbol-`, and has a hash of the rows.
- `im` also has the rows `selkey`, `endkey`, `imkeys`, and `imkeynames` for each input method. These are the names that LIME uses today. 行列40 needs them: it has the ten selection keys `'[]-="{}_`, its own end keys, and 55 names of keys. 注音 has the end keys `3467`. The row `endkey` has the value of `%endkey` in the `.cin` file. The row `limeendkey` of the phones is another setting.
- **These tables are only for the desktop.** The released phone apps accept only a fixed list of table names, and no new name is in it.
- The phones show each code of `im` as an input method. So the `im` rows of these tables must not go into a database of a phone. Today a merge of `array_shortcode` and `array_special` copies the `im` rows too. In `v0.8.0`, the host tells if the target is a desktop. For a phone, a merge leaves out these tables and their `im` rows.
- The file `Array-Ext-EF.cin` keeps its name in DIME. Its content is E to J.

**The change in lime-core.** `EXTRA` in `src/common.rs` has two of the names today: `array_shortcode` with `position`, and `array_special` without it. The other five and `phonetic_symbol` are unknown, so a merge leaves them out. `array_special` gets `position`, and each value is 1. A database can already have the old form of `array_special` from an earlier merge. The new version must accept this form and add the column. Today such a difference makes the merge of this table fail.

**The rules for the search**, as DIME has them:

| 字集查詢範圍 | Tables, in this order |
|---|---|
| Big5 | `array`, with the Big5 filter |
| Unicode, Extension A | `array` |
| Extensions A and B | `array`, `array_ext_b` |
| Extensions A to D | `array`, `array_ext_b`, `array_ext_cd` |
| Extensions A to J | `array`, `array_ext_b`, `array_ext_cd`, `array_ext_ej` |
| 行列40, Big5 | `array40` only |

- 簡碼: with one or two keys and without a wildcard, the list shows `array_shortcode` during typing. 行列40 has no 簡碼.
- 特別碼: `array_special` answers two questions. Is this code of two keys the 特別碼 of this word? Which 特別碼 does this word have, for the hint and for the option that requires it? 行列40 has none.
- The key `'` ends a code of the 行列詞庫 and searches `array_phrase`. It has no effect with 行列40 and in the four-code mode.

**The order for `*` and `?`.** DIME sorts the results of a wildcard search with `TCFreq.cin`, for all tables except 倉頡. This file has 6,729 characters with a count. Its source and its license are unknown, so LIME must not get it, and DIME needs a replacement too.

- The replacement is the language model of DIME (CC BY 4.0). The table `ngram` is in the same `lime.db`, so no new file is necessary. The order is the base score of the character, without a context. For equal characters and for characters without a score, the order of the table counts.
- 倉頡 needs no change. The `basescore` of `cj` already comes from the model.
- The uses of the user do not count, as today.
- The model has a score for all of the first 1,000 characters of `TCFreq.cin`, and for 5,461 of all 6,729. The other ones are rare.
- The new search is a function of lime-core: `v0.9.0`, with D. DIME can then remove `TCFreq.cin`. The order of some results changes, so the owner must see a comparison first.

**The licenses.** The source of 行列30, its extras, and the 行列詞庫 is [gontera/array30](https://github.com/gontera/array30). The text there permits the 行列詞庫 free of charge for the development of 行列 input method software. The source of 行列40 is another repository, [gontera/array40](https://github.com/gontera/array40). It permits copies, and changed versions that name the source. The app and the supplied `lime.db` must name both sources and this condition. `array_phrase` serves only the key `'` of 行列. It never goes into `ngram`, `related`, the next words, or another input method. A test must check that no import reads it.

**Size:** S for the names and the merge, M for the search. **Risk:** low for the tables. Medium for the rules, because many options work together. The cases of item I must have each row of the table above.

## 8. N: edit the learned words in the list

### 8.1 Your four statements

| Statement | Answer |
|---|---|
| 1. The desktop has no block of a phrase | **Correct.** `model.h` has add, remove, state, and list. The block exists only for the learning file of the phones: `lime_phrase_block` in `lime_phrases.h`. The graph and the menu already obey a block. |
| 2. The list does not show where a row comes from | **Correct.** The menu gives the text, the start, the candidates, and a score. The data exists: a supplied row has a base score, a learned row has uses, and an added row has a mark. |
| 3. DIME refuses to add a phrase that was removed before | **Correct.** `SmartSelection.h` line 482 returns without a change, and the user hears a warning sound. The function `lime_model_phrase_add` of lime-core has another rule: it adds the phrase and returns the old state. |
| 4. There is no switch "no learning" | **Correct for a setting.** DIME has only `learningBlocked`, for example for a password field. It stops learning and adding. |

### 8.2 The functions

1. **Block.** A new function for the desktop, with the same rules as on the phones. The next words have their own mark for a deleted pair of two words. It comes in the same version ([DESIGN_NEXT_WORD.md](DESIGN_NEXT_WORD.md#10-a-mark-for-a-deleted-pair-v080)). It writes the time of the decision, so a merge can compare two decisions. After it, the session makes the open text again. If the removed phrase was a choice of the user in the open text, the session first releases these units.
2. **Origin of a row.** Each row of the menu gets bits: from the table, supplied by the model, learned, and added. One row can have several bits, for example a supplied word that the user also uses. "Learned by itself" is not exact: DIME learns from a choice of the user, and it does not count a suggestion that the user only accepts.
3. **Add with a question.** One function with an option. Without a yes, it writes nothing if the phrase was removed before, and it returns the state "removed". With a yes, it adds. The check and the write are one transaction.
4. **No learning.** The session has two values. With the setting "no learning", learning and adding stop, and the block works. In a private field, all three stop, because a block also writes the text into the file.

Three limits that the window must respect:

- A blocked phrase can stay on the screen. The same characters can still win one by one, because each of them is a normal choice. So "convert again" does not promise another text. The window must show that the phrase is removed.
- A block is for a phrase of 2 to 8 Chinese characters. A single character cannot be blocked. For such a row, the window can only remove the uses. This is a new function, and it can come later.
- A block of a learned word also stops it for all other input methods, because the mark is for the text.

### 8.3 The keys

This is what DIME does today:

| Input | DIME today | Conflict |
|---|---|---|
| Right click on the list | Nothing. The window takes the message and has no action for it. The open text stays. | None |
| Right click outside the list | The text ends, and the application gets the click. | None. This stays. |
| Click on a row, or a selection key | Selects the row at once. | The meaning changes during the editing. |
| Ctrl+E with open text | DIME does not use it. The open text ends first, and then the application gets the key. | See below. |
| Backspace, list hidden | Deletes the unit at the cursor. | None, if the editing needs an open list. |
| Backspace, list open | Closes the list. The text stays. The 二碼模式 has its own rules. | The meaning changes during the editing. |
| `x` | A code key in 注音, 行列, 大易, and 倉頡. With an open list, it takes the selected row and starts a new code. | The editing must take all letter keys. |
| Shift+← and Shift+→ | Mark characters, only while the list is hidden. Enter adds them. | The list and a marked range are not on the screen together. |

Ctrl+E has a use in many programs: centered text in Word, Flash Fill in Excel, and the search in several browsers and in File Explorer. In a terminal and in most text fields of macOS, it moves to the end of the line.

**Our proposal**

- Right click on the list starts and ends the editing. We agree.
- Ctrl+E starts it only while the candidate list is open on the screen. In all other cases, the application gets the key as today. Then no program loses its Ctrl+E during normal typing.
- During the editing, a click or a selection key only marks a row. The window must look different, for example with a line of text at the top. Otherwise a user thinks that the selection does not work.
- Delete removes the marked learned or added word. We propose Delete and the button `x` in the window. We advise against Backspace and the letter `x` as keys. Users press Backspace to close the list, and they often hold it down. This would remove a word by mistake. If LIME keeps Backspace, it must ignore repeated key events and need a marked row.
- After a removal, the row stays in the list with a button "undo" until the editing ends. This needs a new function, because today only an add takes a removal back.
- A row from the table or from the supplied model has no `x`. A block of a supplied phrase is possible, but it needs its own words in the window.
- The button "add" adds the marked row, if it has 2 to 8 characters and each of them has a code. This is the same function as Shift+arrow and Enter. It has a separate mark, because the list and the marked range are not open together.
- With a marked range of 2 to 8 characters in the open text, the button adds this text, also if no list has it. Each character needs a code. It is the same function, so a removed phrase needs the question here too.
- Escape, Ctrl+E, a right click, or the end of the text ends the editing.
- A game or another program that draws its own list has no editing. DIME gives it no window.

**Can DIME use the same rules and keys?** Yes, after 2.0. The rules are in lime-core, so both apps have the same ones. DIME needs the action for the right click, the key Ctrl+E for an open list, and the drawing of the marks in its two windows. The keys go through the text service of Windows. DIME must take Ctrl+E already in the test of the key, or the open text ends. These parts need tests in a virtual machine with real programs. The owner decides if DIME gets this feature.

**Size:** S for the functions 1 and 3, S for 4, and M for 2 with the session. **Risk:** low in lime-core. Medium in the window, because a mistake removes a word of the user. The undo makes this risk smaller.

## 9. The other items

**D, search in every table.** Correct. lime-core searches `cj` and `dayi` for DIME, and all tables only inside 連打. The desktop needs exact, wildcard, and reverse search with the order of section 5. First come 行列30, 注音, and 倉頡. The other tables follow with the same code. `code3r` for the 二碼模式 exists for `dayi`. Size M. Version `v0.9.0`.

**E, backup server on macOS.** The places that you name are correct. We disagree with the way. `dbserver` writes the package of DIME, with the settings files of DIME. LIME needs its own package, and the functions of `lime_files.h` already write and merge it for the phones. So we do not port `dbserver` completely. We take three parts of it: the safety backup before a restore, the check of a package before the first change, and the copy into a live database through SQLite. Size M. Version `v0.10.0`, after F.

**F, one package for all apps.** Correct. `lime_package_write` and `lime_merge_files` need a separate learning file, and LIME for macOS has one file. They get a form for one file. The common names for settings are a list in a document. Both apps read and write it, and each app keeps a name that it does not know. The format of item I uses the same names, so the list starts in `v0.8.0`. Size M. Version `v0.10.0`.

**G, import and export of one table.** We agree that it can wait. No version yet.

**H, first copy of the database.** Correct. On macOS, `renamex_np` with `RENAME_EXCL` does this: it fails if the name exists. Two processes can start together, and one complete file wins. Size S. Version `v0.8.0`, with A.

**J, rules for the keys.** Correct. [DESIGN_FILTERS.md](DESIGN_FILTERS.md) already has the design of one key filter for 標準, 倚天, 許氏, 倚天 26, 大易, and 行列. The marks of 注音 are not in it yet, so we add them. The cases of item I come first. Size M. Version `v0.9.0`.

**K, Intel and macOS 13.** Correct. GitHub has Intel computers with macOS 15 and 26 today. It has none with macOS 13. So lime-core can build for macOS 13 and run its tests on Intel. A test on macOS 13 itself needs a computer or a virtual machine of the LIME project. Size S. Version `v0.8.0`, first step.

**二碼模式.** It comes after the first desktop session, in `v0.11.0`. It is a mode of 大易, and it needs the rows of a 大易 table. DIME does not ship this table: it makes it from the Windows table on the computer of the user. So LIME for macOS has no 大易, and the mode can only work with a 大易 table that the user has. The code exists (`src/dayi2.rs`) and runs its tests on macOS. The owner decides if LIME for macOS offers it.

**M, names of the Tatoeba contributors.** Correct. DIME has the list in `docs/TATOEBA_CONTRIBUTORS.txt`. It belongs to one version of the model. The list goes with each model file that LIME gets. It needs no code. It comes with C.

## 10. What we need from LIME

1. Confirm the names and columns of section 7 before LIME makes the files.
2. Say if Backspace is necessary for the editing in section 8.
3. Say if all desktop input goes through one process on macOS. If the settings app also writes to `lime.db`, it must do this through lime-core or the SQLite of the system. A second copy of SQLite in the same process can break the locks of a file.
4. Test on macOS 13.
5. Say if an own 大易 table of the user is a goal for LIME macOS. Without it, the 二碼模式 has no use there.

## 11. All answers

| Letter | Answer | Version | Where we disagree |
|---|---|---|---|
| A | Correct. The maintenance lock is also in the way. | `v0.8.0` | No |
| B | Yes, lime-core owns the units, the menu, and the cursor | `v0.9.0` | Only the number: about 520 of the 1,593 lines are in use with Rust. DIME changes later, after a comparison. |
| C | Yes. `cj`, `cj5`, and `dayi` keep their names. | `v0.8.0` | No. The order is the order of DIME (section 5). |
| D | Correct | `v0.9.0` | No |
| E | Correct about the code | `v0.10.0` | Yes. Use the package functions of LIME, and do not port all of `dbserver`. |
| F | Correct | `v0.10.0`. The names of the settings start in `v0.8.0`. | No |
| G | Can wait | Open | No |
| H | Correct | `v0.8.0` | No |
| I | Yes, one JSON format for both apps | `v0.8.0` | No |
| J | Correct. A design exists. | `v0.9.0` | No |
| K | Correct | `v0.8.0` | GitHub cannot test macOS 13. |
| L | Yes, the same names and columns in both apps: seven tables for 行列, and `phonetic_symbol`. `array40` has the columns of a LIME table. | Tables `v0.8.0`, search `v0.9.0` | Yes. 簡碼 needs its empty places. 行列40 has another source and license. |
| M | Correct | With C, `v0.8.0` | No |
| N | Correct. The four functions are possible. | Block and add `v0.8.0`, the rest `v0.9.0` | Yes. Ctrl+E only with an open list, Delete and not Backspace, and no block in a private field. |
