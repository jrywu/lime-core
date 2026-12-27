#ifndef LIME_LEARN_H
#define LIME_LEARN_H
#include "lime_ld.h"

/* The learning for LIME on Android and iOS. lime-core writes the phrases of the user in the table
 * `ngram` of lime.db. LIME writes the scores of the characters and the related pairs in its tables of the same file. lime_learn_place and lime_learn_word are
 * the common way for the order of the lists. LIME uses them when the search of lime-core reads its rows. The library contains these functions only with
 * the Cargo features "backup" and "continuous". This header is plain C.
 *
 * Rules for each function that has a path:
 * - The path is the one of the live lime.db. lime_ld.h has the rules for the connections of LIME. Sessions can be open, and
 *   their next search sees the change. No function here changes or deletes a supplied row of the model.
 * - Call it in a worker. Each transaction is short. LIME_DATABASE_BUSY comes after about 0.1 seconds, and up to 0.5
 *   seconds on Windows, if another connection writes. Nothing changed then, and a second call is safe.
 * - A stop of the process at any time is safe. The next call continues.
 * - LIME_NO_DATABASE: a file does not exist. The function does not make it. LIME_SQLITE with the code 1: the file has no table
 *   `ngram`. Call lime_convert_files or lime_model_renew first.
 *
 * The words of this library for a text, for all its headers:
 * - A Chinese character is U+3400 to U+4DBF, U+4E00 to U+9FFF, each character of the planes 2 and 3 (U+20000 to U+3FFFF), U+F900
 *   to U+FAFF, U+3007, and each character for private use (U+E000 to U+F8FF and U+F0000 to U+10FFFD), because the table "phonetic"
 *   has such characters. 注音 signs, radicals, marks, letters, digits, and emoji are no Chinese characters.
 * - A length is a number of code points. It is no number of bytes or of UTF-16 units.
 * - A phrase that a pick can teach has 2 to 8 characters, at least one Chinese character, and no control character. So 3C店 is one.
 *   It must not start with a sign that `ngram` uses for other data: @ ~ * + -
 * - A joined phrase has 2 to 4 Chinese characters and no other one. The program makes such a phrase itself, from several picks or
 *   inputs. */

#ifdef __cplusplus
extern "C" {
#endif

typedef struct LimeLearnBatch LimeLearnBatch; /* The uses of some inputs. It needs no session. */

/* The switches of the user, in the parameter `options`. Add the values. 0: all switches are on. The library keeps no switch, so
 * the host gives them for each batch. A switch that is off removes nothing. */
/* 自動學習新詞 = off: the program makes no new phrase itself. A joined phrase, and a result with only LIME_LD_BUILT, count only if the
 * table, the model, or the words of the user have the text. Each other result that the user picks counts as before. */
#define LIME_LEARN_KNOWN_ONLY 1
#define LIME_LEARN_NO_PAIRS   2 /* 啟動自建關聯字 = off: lime_learn_pair has no effect. */
/* lime_learn_place and lime_learn_word have no effect. LIME on Android and iOS does not set it, because in LIME 6 the switch 啟動選取排序
 * changes only the sort. Use `sort` of LimeLdTable for the switch. */
#define LIME_LEARN_NO_ORDER   4

/* Take the phrases that ended in the typing session: two or more picks of one input, or one pick for all keys. The function never
 * waits for a search, so the thread of the keyboard can call it. Call it after each input, and before lime_ld_close.
 * One pick for all keys counts if it is a phrase that a pick can teach. Two or more picks count together if they are a joined phrase.
 * If they do not count together, each of these picks counts alone, with the rules of one pick.
 * One pick for all keys that is the first result of the list teaches nothing if the table, the model, or the learning has the
 * phrase. The user only confirmed the order. An unknown phrase that lime-core built counts, also as the first result. With
 * LIME_LEARN_KNOWN_ONLY it does not count.
 * If the user did not take the first result for the same keys, the batch also halves the count of this first result, rounded down.
 * On iOS, lime_learn_transfer brings this to the app: its count gets the half too, one time.
 * With a text of lime_ld_before, it is the first result without this text, see lime_ld_before in lime_ld.h.
 * - `options` has the switches of the user.
 * - `dropped` gets the number of phrases that the session lost, because more than 64 waited. It can be null.
 * - Free each batch with lime_learn_free. `batch` is null after an error.
 * - The session has the phrases of complete picks only. A key or a Backspace between lime_ld_pick and lime_ld_confirm gives
 *   LIME_ARGUMENT, and the session does not have it. LIME keeps this key and gives it again after lime_ld_confirm. */
LimeResult lime_ld_finish(LimeLd *session, int32_t options, LimeLearnBatch **batch, size_t *dropped);

/* Make an empty batch without a session, for 許氏, 倚天 26, and the tables without 連打. Then use lime_learn_phrase,
 * lime_learn_apply, and lime_learn_free as for another batch. It only reads the generation of `database`.
 * - `options` has the switches of the user. The library does not know if the table has a phrase.
 * - Make the batch when the input ends, and write it soon. Do not keep one for later inputs: a restore or a reset makes it
 *   old. */
LimeResult lime_learn_batch(LimeUtf8 database, int32_t options, LimeLearnBatch **batch);

/* Add one use of a phrase that the session does not know. Do not call it for the phrases of one input of a session, because the
 * session counts them.
 * - `picked` 1: the user picked this text as one result of a list that LIME itself shows: a table without 連打, 許氏, 倚天 26, or the
 *   next words. It counts if it is a phrase that a pick can teach, with and without LIME_LEARN_KNOWN_ONLY. For a next word with
 *   LIME_NEXT_COMPLETION, `phrase` is the complete word: the last `before` characters of the text and the result. For
 *   LIME_NEXT_FOLLOWING, call lime_learn_pair.
 * - `picked` 0: LIME joined the text itself. LIME calls it when the score of its related pair is more than 20, also if LIME itself
 *   cannot save the phrase, because a code is missing. The learning needs no code. It counts if it is a joined phrase. With
 *   LIME_LEARN_KNOWN_ONLY, the model or the words of the user must have it.
 * - Another text has no effect, and the result is LIME_OK. So LIME needs no rule of its own for the text.
 * - LIME_ARGUMENT: the text is no correct UTF-8, `picked` has another value, or the batch is in the file already.
 * Do not call it for the first result of a list if a source has the text: the user only confirmed the order. */
LimeResult lime_learn_phrase(LimeLearnBatch *batch, LimeUtf8 phrase, int32_t picked);

/* Add one use of a pair: the user committed `second` after `first`. lime_pairs.h has the rules for the two texts.
 * - The duty of the host: both texts are texts that the user picked from a list of LIME. Never give a text that the user typed letter
 *   by letter, and nothing from a password field or from another private field. The library cannot see the difference.
 * - Each such text counts, for example OK, 3C, 1234, %, or an emoji. A text of punctuation and spaces only is no word, so it starts and
 *   ends no new pair. A sign such as %, ＋, or ° is no punctuation. A pair that the file has already, or that the user added, counts with
 *   each text.
 * - The use of a pair that the user deleted has no effect. The number of pairs has no limit.
 * - LIME_ARGUMENT: a text that the file cannot keep, see lime_pairs.h, or the batch is in the file already. */
LimeResult lime_learn_pair(LimeLearnBatch *batch, LimeUtf8 first, LimeUtf8 second);

/* Add one use of a row in the list of its code. The order of the list in normal typing uses it. The host decides which picks count.
 * LIME on Android and iOS keeps the order of LIME 6: it calls this function for each pick that takes all keys, also for the first
 * result, and also if 啟動選取排序 is off. DIME and LIME for macOS never move a candidate and do not call it. For a phrase,
 * lime_ld_finish or lime_learn_phrase counts the phrase itself, with its own rule.
 * - `table` is the full name of a table of LIME, for example "cj". Another name gives LIME_ARGUMENT. `code` and `word` are the
 *   texts of the row in the table. If the user typed no tone, `code` of the result has no tone either. Then LIME takes the code from
 *   its row, because a place with another code has no effect.
 * - A session shows the count only with `sort` 1 in LimeLdTable. With `sort` 0, the order stays fixed.
 * - LIME_ARGUMENT: a wrong text, or the batch is in the file already. */
LimeResult lime_learn_place(LimeLearnBatch *batch, LimeUtf8 table, LimeUtf8 code, LimeUtf8 word);

/* Add one use of a word in the lists of all its codes in this table, as LIME 6 on Android. `code` is the code of the row that the
 * user picked, and n is its count. Each row of the table with this word gets the count max(own count, n) + 1. lime_learn_apply reads n
 * and the rows and writes the counts in its transaction.
 * - The limit is 1,000,000. Without a row with this word, nothing changes.
 * - Use this function or lime_learn_place for one pick, and never both.
 * - LIME_ARGUMENT as for lime_learn_place. */
LimeResult lime_learn_word(LimeLearnBatch *batch, LimeUtf8 table, LimeUtf8 code, LimeUtf8 word);

/* Write the batch in one transaction. A phrase that the user removed stays removed.
 * - `waiting` 1 is for the keyboard of iOS: each use also waits for the file of the app. Android and the app use 0.
 * - After an error, nothing of the batch is in the file. The batch stays valid for another try, except after LIME_OUTDATED.
 * - A second call after LIME_OK has no effect, so no use counts two times.
 * - LIME_OUTDATED: a restore or a reset came after these inputs. The batch has no effect. Free it, and do not try it again.
 *   The next batch is valid without another step if it is from lime_learn_batch, or if the session made a search
 *   (lime_ld_search or lime_ld_results) or got lime_ld_end_input after the restore. Each of them reads the new generation.
 *   So a host that uses a session without a search calls lime_ld_end_input after each input. */
LimeResult lime_learn_apply(LimeUtf8 database, LimeLearnBatch *batch, int32_t waiting);

/* Null has no effect. */
void lime_learn_free(LimeLearnBatch *batch);

/* On iOS, the app and the keyboard have one lime.db each, with the same tables. The keyboard writes only its own file. These
 * functions exchange the learning in `ngram`. They read only rows with data of the user. The rows of the model stay as they are.
 *
 * Bring at most 500 waiting changes of the keyboard to the file of the app, or fewer if the texts are long. Each text goes whole. `more` gets 1 if more wait: call it again. The decisions of
 * the user about pairs come first, also at most 500 in one call.
 * - LIME holds its lock for the two files (keyboard.flush.lock) during the call, because the app can replace its file.
 * - Each change counts one time, also after a stop and after a restore of the phone. The app keeps the numbers of the last 2,000 runs of
 *   the keyboards, and for the older runs one time for each keyboard. In one very rare case, a use is lost: an old file of the keyboard
 *   comes back beside a newer file of the app, and the app does not have the number of its run any more. No use counts two times.
 * - An added or removed phrase keeps the time of the change. The later decision counts, also if the user made the other one in the other
 *   program and this program did not see it. If the app has the later one, lime_learn_take brings it to the keyboard. With equal
 *   times, the removal counts.
 * - The first calls for an unknown app bring all learned phrases, 500 in each call.
 * - After a restore or a reset of the app, the older changes of the keyboard are dropped. Call lime_learn_take then. Until it
 *   is complete, this function sends nothing, `more` is 0, and the new changes wait. Otherwise the removed phrases would
 *   come back.
 * - If the app has a new file, because the old one was damaged, the keyboard keeps its phrases and sends all of them. An older
 *   file of the app, for example on a restored phone, also gets all of them again. No use counts two times.
 * - The paths must be different. */
LimeResult lime_learn_transfer(LimeUtf8 keyboard, LimeUtf8 app, int32_t *more);

/* Merge at most 500 rows of a copy of the file of the app into the file of the keyboard, or fewer if the texts are long. `more` gets 1 if more are left:
 * call it again with the same copy.
 * - The app writes a complete copy under a new name, for example with VACUUM INTO, and renames it. The keyboard needs only the
 *   right to read it. lime-core opens the copy with immutable=1, so nobody can change it during the calls.
 * - A phrase that the user learns or changes between two calls stays.
 * - A phrase that the copy does not have stays. Only a removal by the user removes a phrase. But after a restore or a reset
 *   of the app, the keyboard gets exactly the phrases of the app and its own new changes.
 * - A copy that is older than the last complete one of the same file changes nothing. If the app went back to an older state of its file,
 *   for example on a restored phone, its copies count again after a lime_learn_transfer.
 * - A copy from before a restore or a reset, or from a file that the app lost, changes nothing. If the app has a new file
 *   after an earlier restore or reset, the keyboard takes its copies only after a lime_learn_transfer.
 * - The first call for a copy brings all decisions about pairs. 10,000 of them need less than 0.1 seconds on a PC.
 * - A copy from before a rejection (see lime_ld_finish) does not bring the larger count back.
 * - If the keyboard has this copy already, the function changes nothing. Each change of the learning in the app writes a new state
 *   into the file, in the same transaction. The function compares this state, the size, and the time of the last write. It does not read the complete file. */
LimeResult lime_learn_take(LimeUtf8 snapshot, LimeUtf8 keyboard, int32_t *more);

/* Erase all learning of the user:
 * - the uses of the phrases, and the phrases that the user added or removed
 * - the imported lists of phrases
 * - the uses of the pairs, and the decisions about pairs: added and deleted
 * - the counts of the rows in the tables, see lime_learn_place and lime_learn_word. The lists with `sort` 1 then have the supplied order
 *   again.
 * - the corrections of 智慧選字
 * The rows of the model stay. The input tables do not change, so a row that the user added there stays, with its score. LIME itself
 * decides what happens to its tables. lime_convert_files and lime_learning_update count only a larger score from now on.
 * lime_pair_clear in lime_pairs.h empties only the list of the pairs.
 * On iOS, call it for the file of the app. The keyboard follows with the next lime_learn_take and then erases the same, also its counts of
 * the rows in the tables. Older batches and waiting changes have no effect after it.
 * One limit: the reset uses the clock of the phone. If the clock was wrong at a reset or a restore, and the app then got a new
 * file, a reset before the next lime_learn_transfer can have no effect in the keyboard. The keyboard then sends its phrases
 * again. A second reset after the transfer works. */
LimeResult lime_learning_reset(LimeUtf8 database);

/* Delete the learned places of one table: the rows of `ngram` with the context `@#table/code`, see lime_learn_place. Call it if the
 * user removes an input method without its learned words, or imports a table with the switch 還原已學習記錄 off. If the user
 * keeps the learned words, do not call it: the rows stay, also while the table is away.
 * - `table` is the full name of a table of LIME, for example "array". The rows of "array10" stay. Another name gives LIME_ARGUMENT.
 * - The phrases that the user added or removed with their keys in this table stay. They have the context `@#cj5/ab #cj5/cd`. The correction
 *   of one character in 智慧選字 stays too. It has the context `@#cj5/ab #cj5/`.
 * - The counts of the phrases, the pairs, the corrections of 智慧選字, and the rows of all other tables stay. The
 *   function does not change the table itself. If it or its copy `array_user` still has old scores, lime_learning_update counts only a larger score from now
 *   on. So empty both first if the user can import the table with its scores later.
 * - Later uses count from zero. Write or free the older batches first, because a batch does not know the deletion.
 * - On iOS, call it for the file of the app. The keyboard follows with the next lime_learn_transfer or lime_learn_take, and its
 *   uses from before that call have no effect, also if they are later than the deletion, because a waiting use has no time. No copy
 *   and no waiting use brings the rows back. If the app gets a new or an older file without lime_learning_restored, it deletes
 *   its rows of this table at the next lime_learn_transfer, also places that the user learned in this file.
 * - A merge of a package and a restore can bring the rows back, also from DIME 2.0. The user starts them on purpose.
 * - A package has the old scores of the table and the information that they do not count. A merge on another device takes both. If
 *   that device then imports the same table with smaller scores, those scores do not count either. Other scores count. To take
 *   them, empty the table and its copy there, call this function there, and then import the table.
 * - lime_learn_transfer gives LIME_DATABASE_BUSY if the deletion comes during its work. The next call continues.
 *
 * This function opens the file, so inside a transaction of LIME it gives LIME_DATABASE_BUSY. If the import of a table and the
 * deletion must be one transaction, LIME runs these statements in it. Here the table is `array`. `0` is the character after `/`.
 * The condition with `instr` keeps the phrases with their keys, and a mark in `customorder` is a decision about a phrase.
 *   CREATE TABLE IF NOT EXISTS lime_core(key TEXT PRIMARY KEY, value TEXT);
 *   DELETE FROM ngram WHERE context>='@#array/' AND context<'@#array0' AND instr(context,' #array/')=0 AND customorder IS NULL;
 *   UPDATE ngram SET userscore=0 WHERE context>='@#array/' AND context<'@#array0' AND instr(context,' #array/')=0;
 *   DELETE FROM lime_core WHERE key='lime_forgotten_scores/array' OR key>='lime_place/@#array/' AND key<'lime_place/@#array0';
 *   INSERT OR REPLACE INTO lime_core(key,value) VALUES('lime_forgotten/array',
 *     max(coalesce((SELECT CAST(value AS INTEGER)+1 FROM lime_core WHERE key='lime_forgotten/array'),1),
 *     CAST(strftime('%s','now') AS INTEGER)-1577836800));
 * The old rows of the table and of its copy `array_user` must leave in the same transaction, and the new rows have no `score`.
 * Otherwise lime_learning_update takes their scores. */
LimeResult lime_learning_forget_table(LimeUtf8 database, LimeUtf8 table);

/* The user corrected a record: move the uses of the old texts to the new ones.
 * - `table` empty: `old_first` and `old_second` are the two texts of a pair, with the rules of lime_pairs.h. `table` is a name such as
 *   "cj": the first text is the code and the second one is the word of the row, as for lime_learn_place.
 * - All changes are in one transaction. The new row gets the uses of the old row and its own uses together, at most 1,000,000.
 * - A pair: the old pair is then deleted as after lime_pair_remove, also a pair of the model, because the user replaced it. The new
 *   pair is added as after lime_pair_allow with LIME_PAIR_ADDED.
 * - A row of a table: the place in the list of the code moves. If the word changed, and neither the model nor an input table has the
 *   old word any more, the uses of the phrase move too. Otherwise the old word would stay in 連打. A mark of lime_phrases.h stays.
 *   Before the end of the first lime_model_renew, the supplied file has the model. If this file is missing or not readable, the origin of
 *   the word is not known: the result is LIME_SQLITE, for example with the code 14, and nothing moves. Call lime_model_renew, and then
 *   call this function again.
 * - lime-core does not change the row of the input table or of `related`. LIME changes it first and then calls this function. After an
 *   error, nothing moved, and the same call is safe again. An old `score` in the corrected row does not count again.
 * - Equal old and new texts change nothing.
 * - `generation` is the number from lime_phrase_generation when LIME read the record, or -1 for each generation.
 * - No function of this library sets a count to a number that the user gives.
 * - On iOS, call it for the file of the app. The keyboard follows with the next lime_learn_transfer or lime_learn_take. The uses of the
 *   old texts that wait in the keyboard then belong to the new texts, also after more corrections of the same record, and each use counts
 *   one time. A use of the old place or phrase after that stays there, and a use of the old pair has no effect. The time for this work
 *   depends very little on the number of corrections, and a restore does not repeat the old corrections.
 *   A later deletion of the table, of the pair, or of the phrase wins, and so do lime_pair_clear, a reset, and a restore.
 *   Without Full Access, the uses count in the keyboard only, until a lime_learn_transfer. No older copy brings the old uses back.
 *   lime_learn_transfer gives LIME_DATABASE_BUSY if the correction comes during its work. The next call continues.
 * - A merge of an older backup can bring back the old row with its count in the backup. A restore gives all counts of the backup.
 * - Errors: LIME_ARGUMENT for a wrong text or table, LIME_OUTDATED after a restore or a reset with an older `generation`, and
 *   LIME_DATABASE_BUSY as for the other functions here. */
LimeResult lime_learning_move(LimeUtf8 database, LimeUtf8 table, LimeUtf8 old_first, LimeUtf8 old_second,
                              LimeUtf8 new_first, LimeUtf8 new_second, int32_t generation);

/* Restore: call it for the restored copy of lime.db, before the copy replaces the live file. Older batches and
 * waiting changes have no effect then. `live` is the present file. Without this call, changes from
 * before the restore come back. The import of a table, a conversion, and a merge do not need it.
 * - `live` can be missing or damaged. If it is there but nobody can read it now, for example because another program has a lock, the
 *   result is the error, and the copy does not change. Then do not replace the live file, and try again.
 * - The function reads the generation of `live`, see lime_phrase_generation, and gives the copy a larger one. LIME_SQLITE with the code 18:
 *   no larger number exists. Only a damaged number in the file can cause this. A reset gives the same error. */
LimeResult lime_learning_restored(LimeUtf8 copy, LimeUtf8 live);

/* Only for iOS: make the first file of the keyboard, or a new one for a damaged file, from a complete copy of the file of the app.
 * - `database` is a private copy, for example from VACUUM INTO. No other connection has it open. Call the function before the copy
 *   replaces the file of the keyboard.
 * - The keyboard then has all tables, the model, and the learning of the app, with a name of its own. No change waits. The next
 *   lime_learn_transfer sends the new changes, and lime_learn_take brings the later changes of the app.
 * - If the old file of the keyboard can be read, call lime_learn_transfer for it first. Changes that wait there are lost otherwise.
 * - A second call changes nothing. Without this call, the keyboard has the name of the app, and changes can get lost.
 * - A copy of the file of the keyboard for the app needs lime_learning_restored. */
LimeResult lime_learning_adopt(LimeUtf8 database);

#ifdef __cplusplus
}
#endif
#endif
