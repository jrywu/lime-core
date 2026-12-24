# One rule for learning in DIME and LIME

Date: 2026-12-25. Status: proposal. Points marked **M** wait for a measurement with the simulated user. No code of this rule exists yet, except the weaker single character on `jrywu/learn-corrections`.

**1. One meaning.** `userscore` in a row of `ngram` is the number of times that the user decided for this text in this place. A decision is a pick that changes the offered text, or a new phrase from parts. It is not the number of times that the user typed the text.

**2. Which actions teach, on every platform**

| Action | Effect |
|---|---|
| Correction in 智慧選字, or a pick in 連打 or 快拼 that is not the first result | +1 for the phrase, for its keys, and for its place after the previous word. The rejected phrases for the same keys lose their count in the rows with keys, as in DIME 2.0 |
| Phrase of two to four characters from two or more picks, unknown until now | +1, also if each pick was the first result |
| Pick of the first result (Space or tap) | Nothing. It only confirms the order **M** |
| Text that goes on without a pick | Nothing. Only 二碼 keeps its separate weak rows (`+`), with at most four uses |
| Single corrected character | A small count for the character. In 注音, also the two phrases with its neighbors |
| Added phrase | A mark in `customorder`, no count |
| Removed phrase or pair | A mark, no count. It learns nothing until the user adds it again |
| Private fields: passwords, incognito and private windows, fields that forbid learning | No write of any kind, also no waiting entry |

**3. One place for each count.** All counts are in `ngram.userscore`: the phrase with an empty context, the phrase for its keys (`@keys`), the word after a word (context = the first word). The order of single characters in a table gets the context `@#table/code`. lime-core already keeps such rows in a backup. `score` in the tables and `related` get no new counts.

At the move, the largest old `score` of a phrase becomes its count, and `related` becomes a pair, as the converter does today. The character scores must follow as `@#table/code` rows. This part is new. It runs one time for each database. The old columns stay unchanged, so an old backup stays readable, but nobody reads them for the order after the move.

**4. One rule for a merge.** For each row, the larger count wins. The same package two times changes nothing. If two devices learned 3 and 2, the result is 3 and not 5. That loses little, because the first uses have most of the effect. A sum would count the same package two times. For added and removed marks, the later decision wins. The waiting entries between the keyboard and the app on iOS are different: they are new uses, have numbers, and each one counts one time. A merge can bring back the count of a rejected phrase. The next correction removes it again.

**5. How the ranking uses the count**
- A phrase gets log10(1 + 30 × count), as today: +1.5 for one use, +1.8 for two, +2.5 for ten. Counts above 10 have no more effect **M**. So an old count of 300 from LIME does not hide new corrections.
- A single character in 注音 and 二碼 gets only 0.3 for each use, up to the same limit. This is measured: wrong characters go from 2,355 to 2,071 in 注音, and from 2,108 to 1,976 in 二碼.
- One accidental pick: if a phrase is first because of its count and the user picks another one, the first phrase loses one count, also in the row with the empty context **M**. So one accident ends with one correction. No time is necessary, and the format stays the same.

**What a user notices**
- DIME 2.0: a corrected single character changes less in other words, and a corrected phrase comes back sooner. All learned data stay valid, because the types of the rows are the same. DIME 2.0 can read the data of the new rule and can write into it.
- LIME 6: learned phrases and pairs stay. The order no longer moves when the user only takes the first result. Phrases with very large counts are easier to replace. A learned phrase works in all input methods.

**Risks.** DIME 2.0 does not take a count away from the row with the empty context, so an accident from DIME 2.0 stays until the new version runs. A LIME 6 that gets a database with the new rows does not know `@#table/code`, so it shows its old order of characters.
