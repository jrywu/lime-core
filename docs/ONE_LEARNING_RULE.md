# One rule for learning in DIME and LIME

Date: 2026-12-25. Status: accepted by LIME with six points. This version has the points, and each measured point has its result in section 9. The code is on `jrywu/one-engine-next`: `src/uses.rs` is the common function, and `include/lime_learn.h` has the calls of LIME. The search reads the learned places from the rows `@#table/code`, see section 3.

**1. One meaning.** `userscore` in a row of `ngram` is the number of times that the user decided for this text in this place. A decision is a pick that changes the offered text, or a text that no model and no table knows. It is not the number of times that the user typed the text.

**2. Which actions teach, on every platform**

| Action | Effect |
|---|---|
| Correction in 智慧選字, or a pick in 連打 or 快拼 that is not the first result | +1 for the phrase, for its keys, and for its place after the previous word. The rejected phrases for the same keys lose their count in the rows with keys, as in DIME 2.0 |
| Phrase of two to four characters that no model and no table has: from two or more picks, or built by the engine and taken whole | +1, also if it was the first result and one pick (Space, Enter or tap). From then on it is a known phrase |
| Several picks for a text that is no such phrase, for example with more than four characters | Each pick alone, as one pick: +1 if it was not the first result, or if no source has it |
| Two words, one after the other, that the model does not have as a pair | +1 for the pair at each commit, see section 6 |
| Picked suggestion of a next word that was not the first one | +1 for the pair |
| Pick of the first result (Space or tap) | Nothing. It only confirms the order. Measured, see section 9 |
| Text that goes on without a pick | Nothing. Only 二碼 keeps its separate weak rows (`+`), with at most four uses |
| Single corrected character | One use for the character with its keys. In 注音, the two phrases with its neighbors get the use without keys, and the character alone gets none there. The effect in 注音 and 二碼 is small, see sections 5 and 9 |
| Added phrase | The mark -1 in `customorder`, no count. The phrase gets the score of the model, and at least -2.5. This is a strong place, but not always the first one. The numbers are below |
| Removed phrase or pair | A mark, no count. It learns nothing until the user adds it again |
| Private fields: passwords, incognito and private windows, fields that forbid learning | No write of any kind, also no waiting entry |

**One exception, by decision of the owner of 25 December.** In the lists of the input tables, LIME on Android and iOS keeps the order of LIME 6. There each pick that takes all keys and has a row in the table counts one, also the first result, and also if 啟動選取排序 is off. The count is only in the rows `@#table/code`, so it has no effect on the phrases of 連打 and of the other input methods. On Android, the word counts in the lists of all its codes in the table (`lime_learn_word`). On iOS, it counts only in the list of the picked code (`lime_learn_place`). A pick in 連打 that leaves keys, a related word, English and emoji do not count there. On a desktop, DIME and LIME for macOS never move a candidate of an input table, and they write no such count.

**The score of an added phrase** is measured in `docs/DESIGN_ONE_ENGINE.md`, section 3.1, on `jrywu/one-engine`. The user adds one phrase for each error in new texts. "Known" is a phrase that the model has, but it preferred another one. "Other places" are the characters outside the added phrases.

| | Score | New phrase right in its sentence | Known phrase right in its sentence | Other places, worse / better |
|---|---|---:|---:|---:|
| 智慧選字, 注音 | -1.5, DIME today | 115 of 125 | 64 of 73 | 51 / 25 |
| | **at least -2.5** | 102 of 125 | 63 of 73 | 30 / 23 |
| | at least -6, LIME today | 34 of 125 | 0 of 73 | 2 / 0 |
| 智慧選字, 二碼 | -1.5 | 54 of 57 | 45 of 47 | 50 / 6 |
| | **at least -2.5** | 53 of 57 | 42 of 47 | 36 / 6 |
| | at least -6 | 27 of 57 | 0 of 47 | 3 / 3 |
| 連打 注音 without tones | -1.5 | 45 of 47 | 48 of 49 | 38 / 18 |
| | **at least -2.5** | 44 of 47 | 47 of 49 | 26 / 13 |
| | at least -6 | 20 of 47 | 0 of 49 | 3 / 0 |
| 連打 注音 with tones | -1.5 | 43 of 46 | 29 of 39 | 14 / 15 |
| | **at least -2.5** | 43 of 46 | 29 of 39 | 12 / 15 |
| | at least -6 | 19 of 46 | 0 of 39 | 0 / 7 |

With -6, a phrase that the model knows does not move at all. Many new phrases of the test are parts of a sentence and no real words, so the errors in other places are too high for a real user. 倉頡 is not measured, and 行列 had too few errors for a result. In 智慧選字 the mark belongs to the keys of the phrase, and in 連打 to its text.

**3. One place for each count.** All counts are in `ngram.userscore`: the phrase with an empty context, the phrase for its keys (`@keys`), the word after a word (context = the first word). The place of a row in the list of one table gets the context `@#table/code`, always with the full name of the table, for example `@#cj/ab`. DIME uses one letter there (`@#c/ab`) for the corrections in 智慧選字, and a row with this letter changes its result. lime-core already keeps such rows in a backup. `ngram_schema` stays 3, see `DESIGN_ONE_DATABASE.md`, section 1.1. `score` in the tables and `related` get no new counts.

A phrase in a table thus has two counts with different meanings. The count with the empty context is for 連打, 快拼, 智慧選字 and the next words, and all input methods share it. The count `@#table/code` is only for the list of this code in normal typing. A pick in normal typing adds one to both. With only one count, the lists of a LIME 6 user would change at the move: a phrase with 40 uses in 倉頡 would go up in the list of 注音, where its score is 0.

At the move, the largest old `score` of a phrase becomes its count, and `related` becomes a pair, as the converter does today. Each `score` also becomes the row `@#table/code` of its table, for characters and for phrases. So each list keeps exactly the old numbers, also the large ones. A merge does the same for the scores of a package from DIME 2.0. This part is new. It runs one time for each database. The old columns stay unchanged, so an old backup stays readable, but nobody reads them for the order after the move.

Only `score` moves. `basescore` is supplied and never becomes a count. The move must not change an order: the list of each code has the same characters in the same order before and after it, and learned phrases of the same keys and learned pairs of the same first word keep their order. A test with a used database of LIME 6 must compare all lists. In DIME, a choice does not change the order of the characters in 行列 and 注音, as today.

**4. One rule for a merge.** For each row, the larger count wins. The same package two times changes nothing. If two devices learned 3 and 2, the result is 3 and not 5. That loses little, because the first uses have most of the effect. A sum would count the same package two times. For added and removed marks, the later decision wins. The waiting entries between the keyboard and the app on iOS are different: they are new uses, have numbers, and each one counts one time. A merge can bring back the count of a rejected phrase. The next correction removes it again.

**5. How the ranking uses the count**
- A phrase gets log10(1 + 30 × count), as today: +1.5 for one use, +1.8 for two, +2.5 for ten. There is no limit for the count. A limit of 10 made 連打 worse, see section 9.
- A large old count, for example 300 from LIME 6, can hide new corrections. So a phrase that was first and that the user did not want keeps half of its count, rounded down. A count of one becomes zero. This rule is for the pick in 連打. Section 9 has the measurement. The exchange between the two files on iOS never lowers a count, so there the larger count can come back from the app.
- The text before the input can bring another result to the first place. The learning compares with the order without this text, because the text must not make another phrase weaker. The table has the three cases. F is the first result without the text, and T is the first result that the user sees.

| Pick | Uses of the pick | Uses of F | Uses of T |
|---|---|---|---|
| T | No change, because the user only confirms the order. A phrase that nobody knows gets one use, as in each list. | No change, also if F is another result | See the pick |
| F, and T is another result | One more | See the pick | No change |
| Another result | One more | Half, rounded down, as without a text | No change, if T is not F |

If the search for F did not end before the pick, no phrase loses uses.
- A single character in 注音 and 二碼 gets only 0.3 for each use, up to the same limit. After the word before it, the character has the score -1.0 for one use, and -0.1 in DIME 2.0. 行列 and 倉頡 keep the rule of DIME 2.0. Section 9 has the measurement and the reason.
- In the lists of the input tables, LIME on Android and iOS counts as LIME 6, see the exception in section 2. In the list of exactly the typed code, the characters with a count or a supplied number come first. Then the larger count, the larger supplied number, and the number of the row decide. Without the setting 選字排序, and on a desktop, only the number of the row decides.
- After one accidental pick, one correction is enough. In normal typing this needs no rule of its own: the accident and the usual text have one use each, and then the supplied order decides. 連打 needs the rule above. A phrase that the model does not have gets the score -6, and this is more than the score of a rare phrase of the model. Without the rule, the accidental phrase then stays first. Section 9 has the numbers.
- In 智慧選字 the rejected phrases for the same keys lose their count in the rows with keys, as in DIME 2.0. One correction is not always enough there. If the accident is a single character and the correction is a phrase with other keys, the row of the character stays. This is the same as in DIME 2.0, and it is open for a later version.

**6. Pairs of two words.** The pair has one row in `ngram`: the first word is the context. An unknown pair gets +1 at each commit, and a pair that the model has gets +1 only for a decision. There is no second place and no waiting entry. After more than 20 uses, as today, a pair of at most four characters also gets the row of a phrase with one use, one time.

The count at each commit stores words that the user only typed. So these conditions apply:

- **DIME:** this part belongs to the switch for pairs. The switch is off in DIME until the owner decides. DIME 2.0 does not store such pairs. If the switch comes to DIME, the README must say what DIME stores: two words that the user typed one after the other, and how often.
- **Content:** a text that the user picked from a list counts, whatever its characters are: OK, 3C, 1234 from a table, %, or an emoji. The owner decided this on 26 December 2026. A text of punctuation and spaces only is no word, so it starts and ends no pair. Punctuation has only the marks that divide or enclose the words of a text, in half width, full width, and vertical form. Each other sign counts, for example %, ＋, °, ※, or $. After 3C店, the first text is 店. After OK or an emoji, it is the complete last commit. A new line or a change of the field ends the pair.
- **Duty of the host:** it gives only texts that come from its lists. It never gives a text that the user typed letter by letter, and nothing from a password field or another private field. lime-core cannot see the difference.
- **Number:** there is no limit, and no pair leaves the file. Section 12 has the measured times.

智慧選字 takes each used pair as a strong correction, as in DIME 2.0. So a pair that the user only typed in LIME, and that comes to DIME with a backup, has this effect too. The harm is small, see section 9. A weaker score for all pairs without keys was in a test version. It is not in the rule, because 行列 writes such a pair for a selection with a 簡碼. This is a real correction, and the two kinds look the same in the data. If DIME stores typed pairs one day, they need a mark of their own.

**7. The switches of the user are parameters of the call.** 啟動選取排序 off: no count for the order of characters. LIME on Android and iOS is the exception: its picks count with the switch on and off, and the switch changes only the sort, as in LIME 6. So LIME does not set `LIME_LEARN_NO_ORDER` there, and it opens the session with `sort` 0. 自動學習新詞 off: the program makes no new phrase itself. A text from several picks, a result that lime-core built, and a joined pair count only if the table, the model or the words of the user have the text. Each other picked result counts with the switch on and off. A learned phrase stays known when its count goes down to 0. 啟動自建關聯字 off: no new pairs. The marks of added and removed phrases do not depend on the switches.

**8. Condition.** A proposal becomes a rule only if it is not worse than today for 注音, 倉頡 and 行列, in 連打 and in normal typing. One case is a test: the user takes the first character many times and one time the second one by accident. After one correction, the first character is first again. The same test exists for phrases. `src/uses/tests.rs` has the test for normal typing, and `src/ld/user.rs` has the test for 連打.

**9. Measurements.** The programs are the real searches of lime-core with the model of DIME 2.0 and development texts. A simulated user picks each phrase in 連打 (22,487 phrases), or corrects each error in 智慧選字 (36,061 characters).

| Rule | 連打 注音 without tones, first result is right | 連打 倉頡 | 連打 行列 | 智慧選字 注音, wrong characters | 二碼 | 行列 |
|---|---:|---:|---:|---:|---:|---:|
| No learning | 84.43 % | 99.14 % | 97.86 % | 1,208 | 886 | 92 |
| Each pick or sent phrase counts | 87.42 % | 99.18 % | 97.89 % | 1,087 | 922 | 75 |
| **The first result teaches nothing** | **87.74 %** | 99.18 % | 97.89 % | **1,037** | **858** | **71** |
| The first result teaches nothing, and a wrong first phrase loses one count | 87.68 % | 99.18 % | 97.89 % | 1,034 | 858 | 71 |
| Both, and a limit of 10 | 87.61 % | 99.18 % | 97.89 % | not measured | not measured | not measured |

In 倉頡, 智慧選字 has only 4 wrong characters with each rule except one. If each sent phrase counts, it has 5.

Old data of LIME: the first half of the texts was the old learning, and each pick counted 20 times. Then the second half has 88.36 % if each pick counts, 88.43 % if the first result teaches nothing and a wrong first phrase loses one count, and only 87.10 % with a limit of 10 in addition. The limit makes old phrases equal, and then the wrong one can win.

**A rejected first phrase in 連打.** Each column is the share of phrases where the first result is right. "Accidents" means that each tenth correction takes a wrong phrase. "Large old counts" means that each old pick counted 100 times.

| Rule for the rejected phrase | 注音 | 注音, accidents | 注音, large old counts | 倉頡 | 行列 |
|---|---:|---:|---:|---:|---:|
| No rule | 87.74 % | 87.41 % | 88.44 % | 99.18 % | 97.89 % |
| Half, and one stays one | not measured | 87.43 % | 88.54 % | not measured | not measured |
| **Half, rounded down** | 87.67 % | **87.48 %** | 88.53 % | 99.18 % | 97.89 % |

The next table has the lists where one accidental pick changed the first result. It shows how many of them one correction repairs.

| Rule for the rejected phrase | 連打 注音 | 連打 倉頡 | 連打 行列 |
|---|---:|---:|---:|
| No rule | 84.5 % | 70.2 % | 70.6 % |
| **Half, rounded down** | **100 %** | **100 %** | **100 %** |

The rule costs 0.07 points in 注音 without accidents, and it stays better than the count of each pick (87.42 %). In 智慧選字, one correction repairs 87 % of the lists in 注音 (2,313 of 2,664), 91 % in 二碼, 96 % in 倉頡 and 95 % in 行列.

**One corrected character in 智慧選字.** The commit `acf6160` gave this correction a small effect in 注音 and 二碼. DIME 2.0 (`73eed23`) has the full effect. Both rules were measured again on 26 December with the model of DIME 2.0. The texts have 109,019 characters: stories of citizens, news of four agencies, and sentences of Tatoeba. No model and no earlier decision about the learning used them.

In the first test, each error of a line with one error is one case, and each case starts without learning. The user corrects this one character one time, and then three times. After that, the program converts three groups again: the corrected line, other lines where the same keys have the same character (at most 20), and other lines where the same keys have another character (at most 20). The numbers are wrong characters at these keys. The last two columns are the wrong characters in all lines of the texts with these keys, for each case.

| | Lines | No learning | DIME 2.0, one | Small, one | DIME 2.0, three | Small, three |
|---|---:|---:|---:|---:|---:|---:|
| 注音, 1,973 cases: the corrected line | 1,973 | 1,973 | **291** | 443 | 240 | **164** |
| The same character in other lines | 30,550 | 10,404 | **5,175** | 8,726 | **3,973** | 5,559 |
| Another character in other lines | 35,622 | 5,979 | 10,317 | **6,081** | 15,040 | **8,628** |
| All wrong characters of all lines, for each case | | 206.7 | 221.2 | **199.9** | 251.2 | **209.1** |
| 二碼, 1,678 cases: the corrected line | 1,678 | 1,678 | **54** | 168 | **30** | 61 |
| The same character in other lines | 23,952 | 6,593 | **3,233** | 4,797 | **887** | 3,889 |
| Another character in other lines | 28,175 | 2,886 | 5,127 | **3,282** | 13,230 | **4,107** |
| All wrong characters of all lines, for each case | | 120.7 | 123.0 | **119.0** | 181.6 | **121.3** |

The two rules give the same results in 行列 (343 cases) and in 倉頡 (28 cases), because the small effect is only for 注音 and 二碼. The 95 percent range of the difference in the sum is below 0 for both methods and for one and three corrections.

In the second test, the user types all texts in their order and corrects each error. Wrong characters of 109,019, with the 95 percent range of the difference:

| | No learning | DIME 2.0 | Small effect | Difference |
|---|---:|---:|---:|---:|
| 注音, only single characters | 5,476 | 6,641 | **4,143** | -2,851 to -2,183 |
| 注音, also phrases | 5,476 | 4,848 | **3,972** | -1,014 to -747 |
| 二碼, only single characters | 4,346 | 4,970 | **3,414** | -1,777 to -1,357 |
| 二碼, also phrases | 4,346 | 3,953 | **3,516** | -534 to -348 |
| 行列, only single characters / also phrases | 434 | 281 / 259 | 281 / 259 | 0 |
| 倉頡, only single characters / also phrases | 32 | 34 / 27 | 34 / 27 | 0 |

**Decision: the small effect stays.** With the rule of DIME 2.0, a user who corrects single characters has more errors than a user without learning. With the small effect, the errors go down in both methods. The cost is that a correction needs more time: the same line is wrong again in 22 % of the cases after one correction in 注音, and with the rule of DIME 2.0 in 15 %. In 二碼 it is 10 % and 3 %. After three corrections, 注音 is better with the small effect (8 % and 12 %), and 二碼 is not (4 % and 2 %).

Three corrections of one character are also bad in 行列 and 倉頡 in the first test: 31.3 and not 18.1 wrong characters for each case in 行列, and 4.3 and not 1.8 in 倉頡. A small effect there is not measured, so it is open.

The tests `one_corrected_character_in_other_texts` and `a_user_corrects_the_text` in `src/selection/user.rs` repeat the measurement.

**Typed pairs in 智慧選字.** The user types all texts, and each pair without a place in the model gets a count. Wrong characters of 36,061:

| | 注音 | 二碼 | 行列 |
|---|---:|---:|---:|
| No typed pairs | 1,037 | 858 | 71 |
| **Typed pairs as strong corrections, as in DIME 2.0** | 1,046 | 848 | 70 |
| Typed pairs with a bonus on their usual score, not in the rule | 1,035 | 855 | 71 |

The simulated user of 行列 has no 簡碼, so the numbers do not show the loss of these corrections.

One text is an exception. In everyday sentences (Tatoeba), 連打 注音 has 85.87 % with the final rule and 86.52 % if each pick counts. News and technical texts gain more than this loss.

**What a user notices**
- DIME: a corrected single character in 注音 and 二碼 changes less in other words, so some characters need a second correction. A corrected phrase comes back sooner. DIME 2.0 keeps the old rule (`73eed23`). The rule is the same for LIME where LIME uses 智慧選字. 連打, 快拼 and the lists of the tables do not change. All learned data stay valid, because the types of the rows are the same. DIME 2.0 can read the data of the new rule and can write into it.
- LIME 6: the lists look the same after the move. Learned phrases and pairs stay. In 連打, the order no longer moves when the user only takes the first result. The lists of the input tables keep the rule of LIME 6. Phrases with very large counts are easier to replace. A learned phrase works in all input methods.

**Risks.** DIME 2.0 does not take a count away from the row with the empty context, so an accident from DIME 2.0 stays until the new version runs. A LIME 6 that gets a database with the new rows does not know `@#table/code`, so it shows its old order of characters.

**10. The calls of a host program.** `include/lime_learn.h` and `include/lime_phrases.h` have all rules of the calls. The host collects the uses of one input in a batch, and `lime_learn_apply` writes the batch in one transaction. The switches of section 7 are the parameter `options` of the batch. In a private field, the host makes no batch and writes nothing.

| Action of the user | 連打 and 快拼, with a session | Normal typing, with the list of the host |
|---|---|---|
| Takes the first result | `lime_ld_finish` after each input. The library sees that this pick teaches nothing | No call for a phrase. LIME on Android and iOS counts the row, see below |
| Takes another result | `lime_ld_finish`. The library adds the use of a phrase. For a row of the table also `lime_learn_place`, see below | `lime_learn_batch`, then `lime_learn_place` with the table, the code and the text. For a phrase also `lime_learn_phrase` |
| Rejects the first result | No call of its own. `lime_ld_finish` finds the first result for the same keys, and `lime_learn_apply` halves its count | No call. The new place of the picked text is enough |
| Types a phrase that no source has | `lime_ld_finish`. It counts from the first time | `lime_learn_phrase` when the count of its pair is more than 20, as today |
| Adds an own phrase in the settings | `lime_phrase_add`. It writes the mark, and no count | The same call |
| Removes a phrase | `lime_phrase_block`. `lime_phrase_remove` is only the undo of an addition | The same calls |
| Commits two words, one after the other | `lime_learn_pair` | `lime_learn_pair` |

After these calls, `lime_learn_apply` writes the batch, and `lime_learn_free` frees it.

**What "the first result" means in 連打.** The list has results that take a different number of keys. There are two questions:
- Does the phrase get a use? `lime_ld_finish` answers this. It compares with the first result of the complete list, and only for one pick that takes all keys (`src/typing.rs`, `pick` and `teaches`). The rejected phrase is the first result that takes all keys.
- Does the row go up in the list of its code? The host answers this. LIME on Android calls `lime_learn_word`, and LIME on iOS calls `lime_learn_place`, for each pick that takes all keys and has a row in the table. This is the exception of section 2, so the first result counts too. DIME and LIME for macOS make no call. The search of 連打 reads these places too (`src/ld/table.rs`), so they are not only for normal typing.

**The lists and `lime_learn_place` must come in the same version of the host.** Today the list reads `score` in the table, and LIME writes `score`. In the new version, the list reads the rows `@#table/code`, and LIME writes them with `lime_learn_place`.
- If only the list changes, a new pick has no effect until the next `lime_learning_update`.
- If only the call changes, the list does not show the new pick.

The move itself needs no new call. `lime_convert_files` and `lime_learning_update` write the rows from the old scores. DIME copies the numbers of its table `cj` one time at the upgrade, see `src/cj.rs`. No other list of DIME uses such numbers.

A reset of the learning keeps the rows `@#table/code`, because they are also the old order of LIME 6. It removes the phrases that the user added or removed, in each table. A phrase in a table without a short prefix looks like a place at its start: `@#cj5/ab #cj5/cd`. The second key with the prefix of the table shows that it is a phrase, and a mark in `customorder` is always a decision about a phrase. `uses::place` and `IS_PLACE` are the one test for this.

**Delete the learned rows of one table.** `lime_learning_forget_table` deletes the rows `@#table/code` of one table. The phrases with their keys in this table stay. The name must be a table of LIME, and another name gives `LIME_ARGUMENT`. LIME calls it if the user removes an input method without its learned words, or imports a table with 還原已學習記錄 off. If the user keeps the learned words, LIME does not call it, and the rows stay while the table is away.
- The common counts of phrases, the rows with keys, the pairs and all other tables stay.
- `lime_core` gets a marker for the table with the time of the deletion. On iOS, the file with the smaller marker deletes its rows and its waiting uses of this table. So the larger count of the other file does not come back. This is the way of the reset, for one table.
- A use after the deletion counts from zero, and the exchange keeps it. A use in the keyboard before it knows the deletion is lost, as after a reset.
- A package or a restored backup can bring its rows back, also from DIME 2.0. The user starts both on purpose, so the marker has no effect on them.
- DIME does not call this function. Each upgrade in DIME copies the old column `score` of `cj` into `@#cj/code` again, if it is larger. So the function is not sufficient for DIME as it is.
- `include/lime_learn.h` has the statements for a deletion in the transaction of an import.

**11. The user corrects a record.** LIME lets the user change the code or the word of a record, or the texts of a pair. `lime_learning_move` moves the uses from the old texts to the new ones. This is a decision of the user, so it is not a use. No function sets a count to a number that the user gives. The format stays: `ngram_schema` is 3, and a marker is a row of `lime_core`, as for the deletion of one table. The rule of section 4 stays too: only a marker lowers a count in the exchange between the two files, and in a merge the larger count wins.

| Case | Result |
|---|---|
| A place in the list of a code | The new place gets the uses of both places, and the old place has none |
| The word changed, and no source has the old word | The uses of the phrase move too, so 連打 does not offer the wrong word any more. A source is the model or an input table |
| A pair | The new pair gets the uses of both pairs and is an added pair. The old pair is a removed pair, also if the model has it |
| The old `score` in the corrected row | It becomes the base of the new row. `lime_learning_update` then counts only a larger score |
| Uses that wait in the keyboard | They belong to the new row. Each move has a key of its own in `lime_core`: `lime_moved/` with the time, and as value the old and the new texts. The keyboard follows the moves that it does not know, in the order of their times, with the next transfer or copy. It gives its waiting uses of the old row the texts of the new row. Its waiting uses of the new row stay. A use that the app has already counts one time. A use of the old place or phrase after that stays there. The old pair is deleted, so a use of it does not count. Its deletion comes with the move |
| Many corrections, or a long history of them | The keyboard follows all of them in one transaction, and it reads the old scores of the tables one time for all. After a restore or a reset, it takes the counts from the copy, and only the uses that wait follow the moves |
| Two corrections, also there and back | The app keeps each move, so the uses arrive at the last row |
| A deleted pair, a removed phrase, or an empty list of pairs after it | The deletion wins, and the moved uses do not count |
| The texts of the moves after an empty list of the pairs | The keys of all moves of pairs leave the app, the keyboard, and the next package. A move after the empty list stays. A transfer does not bring the old keys back to the app, and an older copy does not bring them back to the keyboard. Only a deleted pair keeps its texts in `pair_decision`, so that it stays away. The old pair of a correction is such a pair |
| A deleted pair that the user brought back before the empty list | The empty list also removes the decision that brought it back. So the keyboard then forgets each older decision that the app does not have. A decision in the keyboard that the app did not get yet stays. `learning_pairs_since` in `lime_core` has the time of the first one |
| A correction after an empty list, and then an older copy | The time of the empty list is later than each earlier move and decision, and each later one gets a later time, also if the clock went back. So the keyboard keeps a later correction that a transfer brought, also if the copy does not have it |
| A deleted pair that the keyboard used before it followed the deletion and the empty list | The app does not count these uses. The keyboard reads the decisions first, so it does not count them either |
| A file from before `v0.8.4`, or a correction with an older version | The file has no key for the move. The keyboard takes the number of the marker and deletes its waiting uses of these rows, as before |
| The second file on iOS | The later marker wins in both directions. An older copy says nothing about these rows. For a place or a phrase, the marker shows this. For a pair, it is the key of the move that the copy does not have. An older file of the app gets the numbers again from the keyboard |
| Undo | The same call with the old and the new texts exchanged. The uses that the new row had before go with the others |
| Deletion of the table after it, or before it | The later one wins |
| Merge with an older backup | The larger count wins, also here. The backup can bring back the old row, because the user starts the merge |
| Restore of an older backup in LIME | All numbers are the ones of the backup |
| Package from after the change | `lime_package_write` writes the count of a moved place into `score` of the package, at least 1. The other rows of the same code get their present count, so their order stays the same. So DIME 2.0 shows the same order and keeps the word |
| Reset of the learning | The places stay, as in section 10, and so do their markers and moves. The phrases and the pairs lose their uses, their markers, and their moves |

**12. Many pairs.** A test version kept only 20,000 pairs that are not in the model. The number was a choice without a measurement. The owner decided that there is no limit if the speed is good.

The table `ngram` has its rows in the order of the context and the word. A search reads only the rows of one context, so the number of the other pairs has almost no effect. No new index is necessary.

The test `how_fast_are_many_pairs` measures a copy of the common `lime.db` (603,371 rows of the model) on a PC. The words have the frequency of a real text, so some words have many pairs. Each new pair has one use. Times are in ms, and three numbers are the median, the value that 95 % do not exceed, and the largest one.

| | 0 pairs | 20,000 | 100,000 | 500,000 |
|---|---:|---:|---:|---:|
| Pairs after the word with the most pairs (的) | 0 | 816 | 3,420 | 12,670 |
| Size of the file, MB | 40.3 | 41.3 | 42.7 | 51.0 |
| 智慧選字, each character | 0.5 / 1.9 / 2.7 | 0.5 / 1.6 / 2.8 | 0.6 / 2.6 / 5.5 | 0.8 / 5.2 / 11.3 |
| 連打, each key | 2.1 / 6.6 / 10.5 | 2.1 / 6.3 / 10.2 | 2.7 / 8.3 / 21.6 | 2.7 / 8.4 / 36.0 |
| Next words, with the time to open the file | 1.7 / 2.2 / 4.8 | 1.7 / 2.2 / 6.2 | 1.7 / 2.3 / 6.5 | 1.6 / 2.4 / 10.3 |
| Next words after 的 | 3.8 | 4.1 | 4.8 | 9.8 |
| Save one use | 5.6 / 6.5 / 13.9 | 5.4 / 6.3 / 8.7 | 5.7 / 6.7 / 8.9 | 5.3 / 6.6 / 7.5 |
| `lime_learn_transfer`, one use | 12 | 11 | 11 | 13 |
| `lime_learn_transfer`, all pairs to a new app | 77 | 409 | 1,426 | 7,149 |
| `lime_learn_take`, all pairs changed | 45 | 381 | 1,253 | 6,345 |
| The longest part of this `lime_learn_take` | 45 | 34 | 34 | 127 |
| `lime_pair_list` | 49 | 86 | 114 | 310 |
| `lime_pair_clear` | 211 | 301 | 363 | 907 |

- The largest times of 連打 are from other work on the PC. In a second run, two measurements without pairs had 21.9 and 20.0 ms, and two with 100,000 pairs had 22.8 and 17.4 ms.
- `lime_learn_take` reads all learned rows of each new copy, so its time grows with the number of pairs. It works in parts of 500 rows with a transaction for each part. The keyboard can save a use between two parts, and a stopped `lime_learn_take` continues at the same place. So call it in a worker, as before.
- `lime_pair_list` gives the complete list in one call. The app must be ready for a long list.

**A short measurement on a phone.** A phone is slower than this PC. LIME can measure it with a test build:
1. Copy `lime.db` to a test file. Never use the live file, because the statements add wrong pairs.
2. Measure the calls of step 4 with this file.
3. Add about 96,000 pairs with these statements. With `%2` in place of `%10`, there are about five times as many.

```sql
CREATE TEMP TABLE w AS SELECT word FROM ngram WHERE context='' AND basescore IS NOT NULL
  AND length(word)<=4 AND word>='一' ORDER BY basescore DESC LIMIT 1000;
INSERT OR IGNORE INTO ngram(context,word,userscore)
  SELECT a.word,b.word,1 FROM w AS a,w AS b WHERE (a.rowid+b.rowid)%10=0;
```

4. Measure each call 50 times, and write down the median and the largest time: `lime_ld_search` for the keys `su3cl3`, key by key; `lime_next_words` after 的 and after 今天; `lime_learn_batch`, `lime_learn_pair` and `lime_learn_apply` for one pair. On iOS, also measure `lime_learn_transfer` and `lime_learn_take` one time until `more` is 0, and the longest single call.
5. Compare the two results. The number of pairs is no problem if a search is less than 5 ms slower and if no key waits for `lime_learn_apply`.
6. Delete the test file.
