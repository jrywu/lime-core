#ifndef LIME_LD_H
#define LIME_LD_H
#include "lime_files.h"

/* The 連打 search for LIME on Android and iOS: the user types the codes of several characters without an end key, and the
 * language model ranks the results. The library contains these functions only with the Cargo features "backup" and
 * "continuous". This header is plain C. These functions write no file.
 * lime_learn.h has the learning.
 *
 * One file: lime.db has the tables of the input methods, the language model, and the learning. The model is in the column
 * `basescore` of the table `ngram`, and the learning is in `userscore` and `customorder` of the same table.
 * - lime-core and LIME can have the file open at the same time. All connections of one process MUST use the same copy of
 *   SQLite. Two copies in one process damage the file, also in the mode WAL. On Apple systems, both use the SQLite of the
 *   system. On Android, lime-core contains SQLite, and LIME must use this one for each access to lime.db. The classes of
 *   android.database.sqlite are not permitted for lime.db, also not to read or to copy it.
 * - The journal modes DELETE and WAL are both correct. lime-core does not change the mode of the live file.
 * - A session keeps the file open and has no lock between two calls. Close each session before you replace or delete the file.
 *   Another connection can write at each time. In the mode DELETE, a write waits until a search ends its read, and a search
 *   waits up to 0.1 seconds for a write. Then the result is LIME_DATABASE_BUSY. Search again.
 * - iOS ends a process that has a lock on a file of a shared folder when the process stops in the background. So let each call
 *   end before. lime_ld_cancel makes a search short. In a folder without write access, a session can only read.
 *   The file must then be in the mode DELETE, or SQLite must have left its files `-wal` and `-shm` beside it. Otherwise SQLite
 *   cannot read a file in the mode WAL, and each call gives LIME_SQLITE. An app that writes in the mode WAL keeps the file open
 *   or keeps these two files, as the SQLite of Apple systems does.
 * - A session of lime_ld_open gets the rows of the input method from the callback below. A session of lime_ld_open_table reads the
 *   table itself.
 *
 * Threads:
 * - A session can be used in each thread, but one call at a time does the work. A second search of another thread waits
 *   for the first one. Call lime_ld_cancel before it, so that it does not wait long.
 * - Do not search in the thread of the user interface.
 * - lime_ld_cancel and lime_ld_table_changed never wait. All threads can call them at each time before the close.
 * - No call can run at the same time as lime_ld_close, or after it. */

#ifdef __cplusplus
extern "C" {
#endif

/* The version of the SQLite library, for example 3051002. Call this function when LIME starts. LIME_OLD_SQLITE: the
 * version is older than 3.34, and lime-core cannot work. lime_ld_open makes the same check. `version` can be null. */
LimeResult lime_sqlite_version(int32_t *version);

typedef struct LimeLd LimeLd;             /* One session, for one table */
typedef struct LimeLdAnswer LimeLdAnswer; /* The rows of one request */

/* The column of a request. Only the table "phonetic" uses code3r, the code without the tone keys 3, 4, 6, 7, and space.
 * LIME_LD_CODES_NEAR is a request for a table without tones. `codes` then has one code, the complete typed keys, and `asked` of
 * each row is 0. The rows are those whose code starts with the keys and is longer, and those whose code is a start of the keys
 * and is shorter (LIME uses at most the first 5 keys). Their order is the order for the user, as LIME has it: first the longer
 * codes, then "score DESC, basescore DESC, length(code) DESC, _id". Give at most the number of rows that the list can show, for
 * example 210. No row is correct too, for example if the setting for unfinished codes is off.
 * LIME_LD_CODES_READINGS is a request of the keyboards HSU and ETEN26. The rows are the same as for LIME_LD_CODE3R, but all of them are one
 * list in the order of the table, for example "score DESC, basescore DESC, _id", and not one list for each code.
 * LIME_LD_CODES_BEGUN is a request for a table without tones. `codes` has one code, and `asked` of each row is 0. The rows are ALL single
 * characters whose code starts with these keys and is longer, in any order. Never leave some out: the model decides later which ones the
 * user sees. One key can have thousands of characters.
 * lime-core sends the last three numbers only if the host asks for them: LIME_LD_CODES_NEAR with `near_codes` 1 or 2 of LimeLdOptions,
 * LIME_LD_CODES_BEGUN with `near_codes` 2, and
 * LIME_LD_CODES_READINGS with these two keyboards. A later number will also need such a choice. So a callback can return LIME_LD_READ_ERROR for
 * each number that it does not know, and this always shows a real fault. */
enum { LIME_LD_CODE = 0, LIME_LD_CODE3R = 1, LIME_LD_CODES_NEAR = 2, LIME_LD_CODES_READINGS = 3, LIME_LD_CODES_BEGUN = 4 };

/* The answer of the callback. LIME_LD_READ_OK is also correct if there is no row. */
enum { LIME_LD_READ_OK = 0, LIME_LD_READ_BUSY = 1, LIME_LD_READ_ERROR = 2 };

/* The callback: give all rows whose `column` is exactly equal to one of the `count` codes, for example with
 * "WHERE code3r IN (?, ?, ?)". LIME_LD_CODES_NEAR has another rule, see above. Give each row to lime_ld_rows.
 * - It runs only in the thread that calls lime_ld_search, before that function returns.
 * - It must not call lime_ld_search, lime_ld_end_input, or lime_ld_close for the same session. The result of the first
 *   two is LIME_ARGUMENT, and a close there also closes nothing. The other functions of this header are permitted.
 * - It must not wait for a thread that waits for this session.
 * - The rows of one code stay in the order in which you give them. This is the order of equal results for the user, so
 *   use the order of LIME, for example "score DESC, basescore DESC, _id". Rows of different codes can be mixed.
 * - lime-core keeps the rows, and it does not ask again for the same code before lime_ld_table_changed. Most searches ask
 *   one time for all new codes, or not at all. A second request in one search is possible, for example after a space.
 *   One new key needs at most the longest code of one character + 2 codes. For the table "phonetic", it can also need the
 *   syllables that start with the last one or two keys, with and without the keys before them. So one key can need 70 codes. A search for more new keys, for example the
 *   first search for a long text, asks for the codes of all keys together. Then `count` can be larger than the number of
 *   variables that SQLite permits (999 before 3.32), so use several statements.
 * - It must not wait for the database. During a backup, a restore, an import, or an export, LIME can wait for up to 5
 *   seconds. The callback must return LIME_LD_READ_BUSY at once in this case. The next search asks again for the rows.
 * - It returns LIME_LD_READ_BUSY if the database is not available now, and LIME_LD_READ_ERROR or another number for an
 *   error. lime-core then stores nothing of this request, and the search has no result. Never return LIME_LD_READ_OK
 *   for an incomplete answer.
 * - `codes` is valid until the callback returns.
 * - It must not throw. Kotlin and Java: the C code of LIME must clear a waiting exception and return an error.
 * An index on the column is important for the time. */
typedef int32_t (*LimeLdRead)(void *context, int32_t column, const LimeUtf8 *codes, size_t count,
                              LimeLdAnswer *answer);

/* One row. `asked` is the place of its code in `codes`. `code` is the value of the column `code`, with the tones, also in a
 * request for code3r. A row without a word has no effect. `used` is not 0 if the user selected the row before, for example
 * score > 0. */
typedef struct { size_t asked; LimeUtf8 code, word; int32_t used; } LimeLdRow;

/* Add one or more rows. Call it only in the callback. There is no limit for the number of calls and rows. lime-core copies
 * the texts before it returns, so the memory stays with LIME. LIME_ARGUMENT: a text is no correct UTF-8, or `asked` is too
 * large. The search then ends with LIME_HOST, also if the callback returns LIME_LD_READ_OK. */
LimeResult lime_ld_rows(LimeLdAnswer *answer, const LimeLdRow *rows, size_t count);

/* The keyboard gives the table key for a typed key. SYMBOLS is for a table without digits, for example "array". A shifted
 * digit then stays the same. PLAIN has no map, only the letters become small. It is for each table whose keyboard has no shifted
 * keys for the keys of the table, for example 倉頡 and 自建, and for an external keyboard.
 * HSU (許氏) and ETEN26 (倚天 26 keys) are only for the table "phonetic". One key has two or three meanings there. The syllable tells which one is
 * right, so the list has the characters of each possible syllable, and a phrase shows which one the user wants. `code` of a result has the
 * reading. These keyboards have no 快拼. */
enum { LIME_LD_KEYS_STANDARD = 0, LIME_LD_KEYS_ETEN = 1, LIME_LD_KEYS_SYMBOLS = 2, LIME_LD_KEYS_PLAIN = 3,
       LIME_LD_KEYS_HSU = 4, LIME_LD_KEYS_ETEN26 = 5 };

/* The structures of this header can get new fields at their end in a new version. LIME MUST compile with the header of the same
 * version as the library, and compare the two numbers of lime_version.h when it starts. Set all fields that you do not use to 0,
 * for example with `LimeLdOptions options = {0};`. Changes in version 0.8.0:
 * - LimeLdOptions has the field `database` in place of `model` and `learning`, and the new field `near_codes`.
 * - LimeLdResult has the new field `code`, so each result is longer.
 * - lime_ld_open_table and LimeLdTable are new.
 * After version 0.8.7: no structure and no function changed. A list has predictions with an unfinished last code, see LIME_LD_UNFINISHED.
 * - `cuts` of a prediction can have fewer numbers than the text has characters, and `code` can be longer than `keys`.
 * - A list without a limit has more results, see lime_ld_limit.
 * - LimeLdOptions: `near_codes` has the new value 2.
 * - The order of a list of 連打 changed, see "The known phrases" before LimeLdResult.
 * - A text from parts with an unknown step is not in a list, so a list can be shorter.
 * - LIME_LD_LOOSE: a text from parts for digit keys that only punctuation or spaces join, for example 乙：風. Do not write it by default.
 * Changes in version 0.8.7: no structure and no function changed.
 * - lime_learning_reset also erases the counts of the rows in the tables.
 * - A rejection in the keyboard of iOS reaches the app, and the later decision about a phrase counts, see lime_learn_transfer.
 * - lime_learning_restored and lime_model_renew give an error in cases that they accepted before, see there.
 * - lime_package_write checks the package before publication. On Android before version 11, an empty file reserves the output name.
 *   A stop can leave that file. If another process replaces it after the check, the rename can overwrite the replacement.
 *   Use a path that other programs leave alone. See lime_files.h.
 * - lime_package_write and lime_merge_files delete a file in an old private folder only if its name has the mark of lime-core.txt.
 * - lime_learn_take ignores a copy that is older than the last complete one of the same file.
 * - lime_learning_move gives an error if it needs the supplied file and cannot read it.
 * - lime_pair_remove and lime_pair_allow accept each pair of lime_pair_list.
 * Changes in version 0.8.6: no structure and no function changed. Each lime.db gets one form, see lime_convert_files. While
 * lime_model_renew brings the first model, the sessions use the model of the supplied file, see "The first start" below.
 * Changes in version 0.8.5: no structure and no function changed. A sign such as % or ° counts in the pairs, and only punctuation and
 * spaces do not. After lime_learning_move, no older copy of the app brings an old pair back, and the keyboard follows many corrections fast.
 * lime_pair_clear also deletes the texts of the corrections of pairs.
 * Changes in version 0.8.4: no structure and no function changed. lime_learn_pair counts each text that the user picked, also OK, 3C, or
 * an emoji, and the host has a duty there. After lime_learning_move, the uses that wait in the keyboard of iOS move too.
 * lime_model_next_picked for DIME has the new kind 0.
 * Changes in version 0.8.3: no structure and no function changed. The next words also show learned texts with letters or signs, see
 * lime_next.h, and lime_pair_clear also deletes the typed pairs of DIME.
 * Changes in version 0.8.2: the structures stay the same. lime_learn.h, lime_pairs.h, and lime_phrases.h have new rules for the texts
 * that a user can teach, and lime_learn_phrase has the parameter `picked`. lime_learn_word is new. With `sort` 1, a session of
 * lime_ld_open_table puts the characters before the phrases in the list of exactly the typed code.
 * Changes in version 0.8.1:
 * - lime_ld_before is new. Without a call, each list stays as it was.
 * - A call of lime_ld_close in the callback of lime_ld_results is safe now. Before, it could read freed memory. */
typedef struct {
    LimeUtf8 database;       /* The path of lime.db */
    int32_t phonetic;        /* 1 for the table "phonetic" (tones, code3r), 0 for each other table */
    int32_t keyboard;        /* LIME_LD_KEYS_... */
    int32_t build;           /* 1: also join words to new phrases (LIME_LD_BUILT), the setting 智慧組詞. 0: only known phrases */
    int32_t longest_code;    /* The number of keys of the longest code of ONE character: SELECT max(length(code)) ... WHERE */
    int32_t longest_code3r;  /* length(word)=1. The search uses code3r for phonetic and code for the others. 1 to 64. */
    LimeLdRead read;
    void *context;           /* For the callback. It can select the table and the connection of LIME. */
    int32_t quick;           /* 1: also 快拼, see lime_ld_quick. Only for the table "phonetic". 0: the list has only 連打. */
    int32_t near_codes;      /* 1: the callback knows LIME_LD_CODES_NEAR, and the list has these rows. 2: it knows LIME_LD_CODES_BEGUN
                              * too, and the list has the predictions of a table without tones for a started code. 0: lime-core sends neither. */
} LimeLdOptions;

/* Open a session. Another table, another keyboard, or another file needs a new session. `session` is null after an
 * error. LIME_SQLITE with the SQLite code 14: the file does not exist. LIME_OTHER_SCHEMA: its table `ngram` has
 * another form. A session works at once with a file of LIME 6, also without `ngram`, and while lime_model_renew adds the model.
 *
 * The first start after an update from LIME 6
 * The live file has no model yet, and lime_model_renew needs some time to bring it. From the start of this call, each session and
 * each handle of lime_next.h reads the model from the supplied file and the data of the user from the live file. The lists, 快拼, and
 * the next words are then the same as after the work. An open session follows in its next search, also in another process. A pick goes
 * into the live file, and the next search has it. Only the state of lime_ld_quick stays, see there.
 *
 * The order of the calls is the same on Android and iOS. Do them in a worker, one after the other:
 *   1. Put the supplied file in its last place.
 *   2. Correct the column code3r of the table "phonetic" if this is short. If it is long, do it after step 4.
 *   3. Call lime_convert_files. On iOS with the exchange, lime_learning_update does it.
 *   4. Call lime_model_renew_with and LIME_RENEW_WITHOUT_RELATED. All platforms need this option, because the result without it is another
 *      table `related`.
 *   5. On iOS with the exchange, call lime_learning_update.
 *   6. After LIME_OK of step 4, LIME can delete the supplied file if it does not need it again. An open session closes it in its next
 *      search. Until then, Windows does not delete it. LIME does not delete a file in the bundle.
 * The keyboard can open its session before, during, or after these steps. After an error or a stop, start again with step 3.
 *
 * Conditions for the supplied file from step 4 until LIME_OK:
 *   - It is a normal file with a path, not a part of an APK, and it has the journal mode DELETE.
 *   - It stays at its place, and no program changes it. lime-core only reads it and makes no other file beside it. LIME writes a newer
 *     supplied file under another name and then renames it. Never write over the old file: an open session would read pages of two models.
 *   - Each process that searches can read it with the same path. The file and its folder need no write permission. On iOS, the app and
 *     the keyboard are two processes with different folders. Two places are possible: the container of the app group, or the lime.db in
 *     the bundle of the app (LimeIME.app/lime.db), if the keyboard extension can read it there. Always give the path in the bundle of
 *     the app, also in the keyboard.
 *   - An update of the app can change the path of its bundle. So start again with step 3 at the next start of LIME if step 4 did not
 *     return LIME_OK. Until step 4, the lists have no phrase of the model.
 * If a process cannot open the file, or if the file is missing, damaged, or has another version of the model, the search gives no error.
 * Until the first model is complete, the list then has the rows of the table and the learning, no phrase of the model, and no
 * joined phrase (LIME_LD_BUILT). The same is true before the start of step 4.
 *
 * lime-core keeps the path of the supplied file in lime.db during the work and removes it at the end. It can contain the name of a
 * user. No package has it, and lime_learning_restored and lime_merge_files remove it. LIME MUST NOT write lime.db itself into a backup or a
 * log. */
LimeResult lime_ld_open(const LimeLdOptions *options, LimeLd **session);

/* The options of lime_ld_open_table. The fields with the same names as in LimeLdOptions have the same meaning. */
typedef struct {
    LimeUtf8 database;       /* The path of lime.db, with the model, the learning, and the input tables */
    LimeUtf8 table;          /* The name of the input table: array, array10, cj, cj4, cj5, custom, dayi, ecj, ez, hs, phonetic,
                              * pinyin, scj, tricode, wb, or imtable2 to imtable10. The desktop programs also have array40. */
    int32_t keyboard;        /* LIME_LD_KEYS_... */
    int32_t build;           /* 1: also join words to new phrases */
    int32_t quick;           /* 1: also 快拼. Only for the table "phonetic". */
    int32_t sort;            /* The setting 選字排序. 0: table order for exact codes. 1: the order of LIME 6, "score DESC, basescore DESC,
                              * _id". In the rows of exactly the typed code, the characters with a score or a basescore come first. The
                              * score is the count of lime_learn_place. */
    int32_t near_codes;      /* 1: also the rows of LIME_LD_CODES_NEAR, for a table without tones. 0: without them. The
                              * predictions do not depend on it, because the session reads the table itself. */
} LimeLdTable;

/* Open a session that reads the input table itself, so it needs no callback. All other functions of this header stay the same.
 * - "phonetic" uses the tones and the column code3r. Each other table uses the column code.
 * - A row without a word has no effect: the word is NULL, empty, or has only spaces.
 * - `used` is a score of more than 0.
 * - The session finds each change of a row or of a score before the next search, so lime_ld_table_changed is not necessary.
 *   Call it only after an import or an edit that can keep the number of rows and the last _id and can bring a longer code.
 *   Its two lengths have no effect here.
 * - It reads with its own connection and has no open transaction between two calls. If another connection locks the file for
 *   more than 0.1 seconds, the search ends with LIME_DATABASE_BUSY, and the next search asks again.
 * LIME_ARGUMENT: the name is unknown. A known table without rows is no error, and neither is a table that the file does not
 * have. The search then has no result, until the rows arrive. The other errors are the errors of lime_ld_open. */
LimeResult lime_ld_open_table(const LimeLdTable *options, LimeLd **session);

/* 快拼: each key is the first key of one character, for example `wf` for 天氣. The input has two to eight keys and no tone. A tone
 * that no character has is without an effect and does not end 快拼. For example, `wf4` gives the phrases of `wf`.
 * The phrases come from an index in lime.db, from the learning, and from the rows of the table whose code
 * is exactly the typed keys.
 *
 * The supplied lime.db has the index, and lime_model_renew brings it to the live file. A session also opens a file without it. 連打 then works as
 * with `quick` 0. lime_ld_quick tells the state, and it stays the same for the whole session:
 *   LIME_LD_QUICK_OFF       `quick` is 0, or the table is not "phonetic".
 *   LIME_LD_QUICK_READY     The list has 快拼.
 *   LIME_LD_QUICK_NO_INDEX  The file had no index that this version can read, or the index is damaged. After
 *                           lime_model_renew, open a new session to get the state READY. LIME can use its own
 *                           search for 快拼.
 * If only a part of the index is damaged, the state can be READY. The codes in this part then have no phrases of the model.
 *
 * The order of the results for the keys of a short code:
 *   1. the first result of 連打 for all keys, usually a character
 *   2. at most three learned phrases, the best score first. A row of the table with `used` is a learned phrase too.
 *   3. the other results of 連打 for all keys, but no unfinished phrase (LIME_LD_UNFINISHED)
 *   4. the other learned phrases
 *   5. all phrases of the model with these keys, together with the rows of the table, in the order of the model. A code can have
 *      more than 900 of them. lime_ld_limit gives a shorter list.
 *   6. the rows of the table that the model does not have
 *   7. the results that take fewer keys, and the unfinished phrases
 * There is an exception, because the keys can also be the start of 連打. It applies if the list has a result of 連打 that takes
 * fewer keys, and one of these conditions is true:
 *   - The first syllable has two or more keys, for example in `suc` and `sucl`.
 *   - All keys are complete codes, for example in `5u`.
 * The first ten results then stay in the places that they have without 快拼. The best phrases of the groups 4 to 6 take the places
 * of the rows of the table there. If no condition is true, for example in `5c`, the best character of the first key comes after
 * the first three phrases. A later version can change the numbers ten and three.
 * Two more rules belong to the exception:
 *   - The learned phrases of group 2 also come before the ten results. After one use of 農藥行, `suc` starts with 農藥行, and 你 is
 *     the second result.
 *   - A row of the table that is a phrase and takes fewer keys leaves the ten places. For `suc`, 農業 (`su`) follows the phrases.
 * A pick teaches each phrase of this list, see lime_learn.h.
 * A phrase that the user removed is in no group. */
enum { LIME_LD_QUICK_OFF = 0, LIME_LD_QUICK_READY = 1, LIME_LD_QUICK_NO_INDEX = 2 };
LimeResult lime_ld_quick(LimeLd *session, int32_t *state);

/* The most results of a list, for lime_ld_search and lime_ld_results. 0 is no limit, and a new session has none. The list then
 * has the first results of the complete list, in the same order. The number of texts for a long input has no practical end, so a list without
 * a limit has at most 1,000 texts from parts at its end. A list with a limit has no such number: a larger limit always gives more. Each
 * result of 連打 costs a read of `ngram`, so ask for a short list for each key, for example 50. If the user opens the complete list, set
 * a larger number and search for the same keys again: only the reads for the results are new work. The function never waits.
 * LIME_ARGUMENT: the number is negative. */
LimeResult lime_ld_limit(LimeLd *session, int32_t most);

/* `only` 1: the list has only rows of the table, for a host whose user switched 智慧組詞 off. It has no text from parts, no known
 * phrase, no prediction, no learned or added phrase of the learning, and no 快拼. 0 is the default and gives the list of 連打.
 * The order:
 *   1. The rows of the typed code, in the order of the table. A row with another tone than the typed one is not there.
 *   2. With `near_codes`: in a table without tones, the rows of longer and shorter codes, in the order of the host. In
 *      "phonetic", the rows of longer codes only. Keys with a tone after the first key are compared with `code`, without Space,
 *      and other keys with `code3r`, as in LIME 6. These rows have LIME_LD_UNFINISHED.
 *   3. The rows whose code is a start of the keys, the longest start first. A pick takes `keys` keys, and the others stay.
 *      For example, 倉頡 `amyoo` gives 是, and `o` stays. The list has these rows also with `near_codes` 0.
 *      A session of lime_ld_open_table orders these starts of a table without tones as LIME 6 with sort: the start with the
 *      highest `basescore` first (with `sort` 1, `score` and then `basescore`), and the longest first between equal ones, up
 *      to 5 keys. The rows of one code keep their order. With `near_codes`, the shorter codes are here and not in step 2.
 *   4. "phonetic", as in LIME 6: if a tone comes after the first key, and either it is
 *      not the last key or there are more than 4 keys, the rows whose `code` is the keys without tones and Space follow. With
 *      `near_codes`, the rows whose `code` begins with it come next. Then the rows of its starts of at most 5 keys follow, the
 *      longest first. A pick of these rows takes all keys. For example, `56j4` gives the rows of `5j`. With 許氏 and 倚天26, this
 *      rule applies to each code that the meanings of the keys give and that the table has, and to each start that the table has.
 * In "phonetic", two more rules of LIME 6 apply:
 *   - If only the last key is a tone and there are at most 4 keys, the rows whose `code` is the keys before the tone follow the
 *     longer codes. A pick of them takes all keys. For example, `5j4` also gives the rows of `5j`.
 *   - With `near_codes`, except with 許氏 and 倚天26, and with two or more syllables: the characters of the first syllable stay near
 *     the top. The characters that start the first phrases go first (a session of lime_ld_open with `sort` 0 has no such
 *     rule, because its rows come from the host): with a tone, the leading phrases (up to 3), and without a tone, the phrases in the first 3 rows. With a tone, a session of lime_ld_open_table puts the phrases that have every typed
 *     tone first: up to 3 of them, then up to 5 characters, then the other phrases and characters, then the other rows.
 * With `sort` 1, the rows of a code without a tone also have the characters that the user uses first.
 * A session of lime_ld_open_table for "phonetic" orders the rows of shorter codes as LIME 6, as one list (with `sort` 0, the
 * longest code first; with `near_codes` 0 and `sort` 0, the order above stays). With 許氏 and 倚天26 and `near_codes`, the
 * whole list has the order of LIME 6, and it has each row that LIME 6 has.
 * Each text is there one time. The source is LIME_LD_TABLE, and LIME_LD_USED comes from `used` of the row. `cuts` is empty for
 * a phrase. A phrase that the user removed (`customorder` -2) is in no part of the list, and it takes no place of lime_ld_limit.
 * As in the list of 連打, a single character stays. The text before the input has no effect.
 * A session of lime_ld_open can get one more request: in "phonetic", a code that is a tone only, for example `3`, comes as
 * LIME_LD_CODE. With `near_codes` 1 or 2, it also gets LIME_LD_CODES_NEAR in "phonetic": `codes` has the typed keys, and the
 * answer has the rows of longer codes by the rule above, each with its `code`. If step 4 applies, the answer has the rows whose
 * `code` begins with the keys without tones, and lime-core asks for the rows of step 4 with LIME_LD_CODE.
 * The order of the table never changes. With `sort` 1 of lime_ld_open_table, the picks that the host saves move a row, as in
 * each lookup of the table. With `sort` 0, they move no row. The call writes nothing, and the host decides about learning with
 * its own calls. It never waits, and it counts from the next search. */
LimeResult lime_ld_rows_only(LimeLd *session, int32_t only);

/* The sources of a result, as a sum. LIME_LD_BUILT: lime-core joined words, and no source has the text as one phrase. */
enum { LIME_LD_TABLE = 1, LIME_LD_MODEL = 2, LIME_LD_LEARNED = 4, LIME_LD_BUILT = 8 };
/* The flags of a result, as a sum. USED: the learning has a use of the text, or a row of the table has `used`.
 * OTHER_TONE: the user typed another tone. These results are at the end of the list.
 * UNFINISHED: in a table without tones, a row whose code is longer than the keys. `keys` is the number of typed keys, and a
 * pick takes all of them. For the phonetic table, a known phrase, and the keys have only the first part of its last syllable,
 * for example 體育會 for `wu3m4cj`. One of them can be the first result
 * only if no complete phrase is there, the user typed a tone, and LIME_LD_TABLE or LIME_LD_LEARNED is set. For example,
 * `su3c` can start with 你好. LIME_LD_TABLE shows here that the table has the complete phrase.
 * For each table, also a prediction: the first characters are complete, and the keys have only the start of the next one, for example 去哪
 * for `f;o` in 大易. A word that the model or the user knows can have more characters that are not started, for example 去哪裡 for the same
 * keys. `keys` is always the number of typed keys, and a pick commits the complete text and takes all of them. docs/DESIGN_LD_UNFINISHED.md
 * has the places in the list. No other result moves because of them.
 * SHORT_CODE: a phrase of 快拼. `cuts` has one key for each character. A Space or a tone without an effect belongs to the
 * character before it.
 * LOOSE: a step of a text from parts that neither the model nor the user knows. lime-core does not offer such a text now, so no
 * result has this flag. A text from parts (LIME_LD_BUILT) needs a supplied or learned pair at each step. The number stays in the
 * interface. */
enum { LIME_LD_USED = 1, LIME_LD_OTHER_TONE = 2, LIME_LD_UNFINISHED = 4, LIME_LD_SHORT_CODE = 8, LIME_LD_LOOSE = 16 };

/* One result. A pick takes the first `keys` typed keys, and the others stay. `cuts` has the number of keys of each
 * character. It is empty (cut_count 0) for a phrase of the table whose code is no joined code of its characters. A character of a
 * prediction without a typed key has no number, so cut_count can be less than the number of characters.
 * Each text is in the list one time. The first result is the one that the user gets without a choice.
 * `code` has the keys of the table for this result. It is the code of the row for an unfinished code of a table without tones, and
 * else the first `keys` keys after the map of the keyboard, with the tones. Learn a phrase with it, not with the typed keys. For a
 * prediction, it has one full code of the started character, the shortest one, so the part after the first `keys` keys (for the keyboards HSU
 * and ETEN26: after the keys of the characters before) is what the user can still type for it. It is only for display. Never give a
 * prediction without LIME_LD_TABLE to lime_learn_place, because its code is no code of a row.
 *
 * The order for a table without tones:
 *   1. The rows whose code is exactly the keys, in the order of the table, also a word before a character. The best known phrase
 *      for all keys is the second result.
 *   2. The rows of LIME_LD_CODES_NEAR, in the order of the host.
 *   3. The other results, with the five best predictions at the place of the unfinished phrases. All other predictions are at the end.
 * If no row has exactly the keys, phrases for all keys come first: at most one known phrase if a longer code starts with the
 * keys, and else at most three, the known ones first.
 *
 * The known phrases. These rules are for each table, but not for a list with 快拼, and not for a list that has a character for all
 * keys:
 *   - A phrase that the model or the learning knows and that takes all typed keys comes before the texts from parts and before the
 *     results that take fewer keys. This includes a phrase whose last syllable or code is only started, and two parts that the model
 *     or the learning knows as a pair. The rows of a table keep their order.
 *   - In 注音, except with the keyboards 許氏 and 倚天26, a phrase that fits only with another reading of a character than the reading
 *     in the model comes after the phrases that fit with their own reading.
 *   - A text of two or more characters that the user picked before does not move back.
 * In a table without tones, if no result takes all typed keys, the results that take more keys come first. With a sorted list
 * (`sort` of lime_ld_open_table), only the table dayi has this rule. */
typedef struct {
    LimeUtf8 text;
    const int32_t *cuts;
    size_t cut_count;
    int32_t keys;
    uint32_t source;
    uint32_t flags;
    LimeUtf8 code;
} LimeLdResult;

/* The complete list, or its start after lime_ld_limit. It is valid until the callback returns. The callback runs one time, in the thread of the caller, and
 * only after a search without an error. The search is complete then, so the callback can call each function here. */
typedef void (*LimeLdVisit)(void *context, const LimeLdResult *results, size_t count);

/* Search for these typed keys: the complete text that the user typed and did not pick yet. lime-core compares it with the
 * last search and does only the work for the new keys, so Backspace and a new key need no other function. The keys after
 * the first 200 have no effect. A phrase that the user removed (mark -2 in `ngram`) is not in the list.
 *
 * Several tones after one syllable of the phonetic table: only the last one counts, if the table has a character of the
 * syllable with this tone. `cl63` gives the list of `cl3`, and 好 takes all four keys. Otherwise all keys stay as typed, and
 * the list is the same as without this rule. A Space directly after a syllable is its first tone, so `cl 3` also gives the
 * list of `cl3`. A Space after a tone is no tone.
 *
 * After an error, `visit` does not run, and there is no partial result:
 *   LIME_BUSY           The callback returned LIME_LD_READ_BUSY. Use another search, or try again later.
 *   LIME_HOST           The callback returned an error. Its number is in `sqlite` of the result.
 *   LIME_CANCELLED      lime_ld_cancel stopped the search.
 *   LIME_OUTDATED       The table changed during the search. Search again.
 *   LIME_DATABASE_BUSY  Another connection locked the file. lime-core waited about 0.1 seconds, and up to 0.5
 *                       seconds on Windows. Search again. */
LimeResult lime_ld_search(LimeLd *session, LimeUtf8 keys, LimeLdVisit visit, void *context);

/* The typing session. lime-core keeps the typed keys, the picks of the open phrase, and the list. LIME calls these functions
 * for each key and each pick, or it uses only lime_ld_search and keeps the keys itself. It must not mix the two ways in one
 * input. These functions write nothing. The session keeps the last 64 phrases that ended for lime_ld_finish of lime_learn.h.
 *
 * - The functions for a key and a pick never wait for a search, so the thread of the keyboard can call them. Call
 *   lime_ld_results in another thread if a search must not stop the keyboard. Call the functions for the keys and the picks
 *   in the order of the user.
 * - Each change of the keys or the picks gives a new revision. A pick is only possible in the list of the present revision.
 *   A pick in an older list gets LIME_OUTDATED and has no effect. This is also so after lime_ld_table_changed: get the list
 *   again. The keys and the open phrase stay then.
 * - The open phrase ends if a pick takes the last key. It also ends at lime_ld_end_input, and if Backspace removes the last
 *   key. If two or more picks are complete then, they are one phrase. One single pick is dropped, because the user did not
 *   finish the phrase.
 * - Another table needs another session. Call lime_ld_end_input for the old one first.
 * `revision` can be null, but not for lime_ld_results. */

/* Add one or more typed keys. They are printable ASCII, before the map of the keyboard. LIME_ARGUMENT: another character, or
 * a pick waits for lime_ld_confirm. The session does not have the key then. So LIME keeps each key that comes between
 * lime_ld_pick and lime_ld_confirm, and gives it again after lime_ld_confirm. */
LimeResult lime_ld_key(LimeLd *session, LimeUtf8 keys, uint64_t *revision);

/* The text directly before the input, in the application. It helps the search to select the word that fits, for example 店還在
 * after 只要我的. It works with the typing session and with lime_ld_search, and it counts from the next search. The
 * function never waits.
 *
 * When LIME must call it:
 * - at the start of each input, before the first search
 * - after each lime_ld_confirm with `applied` 1 if keys stay. The picked text is before the rest then
 * - when the cursor moves, or when another program or the user changes the text before the input
 * - again when the text arrives late. Do not wait for it: search without it first
 * When LIME must clear it, with an empty text:
 * - in a password field, and in each field that is private or asks for no learning or no suggestions (for example
 *   IME_FLAG_NO_PERSONALIZED_LEARNING on Android, isSecureTextEntry on Apple systems). LIME must not read or give the text there
 * - when the field or the application changes, before the first key in the new one
 * - when the application gives no text, or LIME does not know if the text is still correct
 * If LIME cannot tell whether a field is private, it must give an empty text.
 * lime-core clears the text itself at lime_ld_end_input, and at lime_ld_confirm with `applied` 1. So call lime_ld_before after these
 * functions. A forgotten call then gives the list without a text, and never a list for a wrong text.
 *
 * What lime-core does with it:
 * - It uses only the Chinese characters directly before the input, at most eight. A mark, a space, a letter, or a digit ends
 *   them. So `text` can be short: the last 20 characters are sufficient.
 * - An empty text gives exactly the list without this call.
 * - It changes only the order. The rows of the table keep their order, so the list for one syllable starts as before.
 *   A list with a limit, and the joined phrases (LIME_LD_BUILT), can have other results.
 * - It keeps the text in memory only. It writes the text to no file and no log, no message contains it, and the learning never
 *   gets it. The memory is free after lime_ld_end_input.
 * - A pick of the first result that the user sees only confirms the order, as in each list, so no count changes. If the user
 *   picks another result, it gets one use. Then only the first result without the text can lose half of its uses, and only
 *   if it is not the pick. A result that only the text brought to the first place loses nothing.
 *
 * Other characters before the input give a new revision, so get the list again. The same characters change nothing.
 * A call between lime_ld_pick and lime_ld_confirm is permitted, but lime_ld_confirm with `applied` 1 removes this text.
 * LIME_ARGUMENT: the text is no correct UTF-8. The session has no text then. */
LimeResult lime_ld_before(LimeLd *session, LimeUtf8 text, uint64_t *revision);

/* Remove the last key. Without a key, it has no effect on the keys. LIME_ARGUMENT: a pick waits for lime_ld_confirm. LIME then
 * keeps the Backspace, as a key. */
LimeResult lime_ld_backspace(LimeLd *session, uint64_t *revision);

/* Search for the keys that have no pick yet. The list, the callback, and the errors are the same as for lime_ld_search.
 * `revision` belongs to this list. LIME_OUTDATED: the user typed or picked during the search. `visit` does not run then.
 * With a text before the input, the function also searches without the text after `visit`, for the learning. The list is ready
 * at `visit`, and a pick does not wait. If the pick is complete before the end of this search, no phrase loses uses. */
LimeResult lime_ld_results(LimeLd *session, LimeLdVisit visit, void *context, uint64_t *revision);

/* The effect of a pick: `keys` typed keys leave the start of the input, and `rest` keys stay. For the phonetic table, `keys`
 * also has one Space directly after the pick. */
typedef struct { uint64_t action; int32_t keys, rest; } LimeLdEdit;

/* Pick the result with this place in the list of this revision. The first place is 0. Nothing changes before
 * lime_ld_confirm. LIME commits the text of the result, and then it calls lime_ld_confirm.
 * LIME_OUTDATED: the list is not the present list. LIME_ARGUMENT: no such place, or another pick waits. */
LimeResult lime_ld_pick(LimeLd *session, uint64_t revision, size_t index, LimeLdEdit *edit);

/* Finish a pick. `applied` 1: the text is in the application, so its keys leave the input. 0: the text could not be
 * committed, and the keys, the list, and the revision stay. LIME_ARGUMENT: no pick with this action waits, for example
 * after lime_ld_end_input. */
LimeResult lime_ld_confirm(LimeLd *session, uint64_t action, int32_t applied, uint64_t *revision);

/* Stop each search that started before this call, also a search that waits for another one. A later search is normal, so
 * nothing must be set back. The rows that lime-core has already stay. */
LimeResult lime_ld_cancel(LimeLd *session);

/* Tell lime-core that rows of the table changed. Call it after the change is complete (after the commit), and not in a
 * transaction or while you hold a lock that the callback needs. The next search asks for all rows again.
 * Call it after each of these events:
 * - A row or a score changed: learning of LIME, an edit in the settings, and the synchronization of iOS.
 * - The table was imported, emptied, restored, or repaired, for example its column code3r.
 * - The setting that changes the order of the rows changed.
 * The learning and the model do not need this call. */
LimeResult lime_ld_table_changed(LimeLd *session, int32_t longest_code, int32_t longest_code3r);

/* The input ended. LIME must call this function after each input: after a commit, a cancel, and the last Backspace. It removes
 * the keys and ends the open phrase of the typing session at once, and then it frees the memory of the search. The rows of the
 * table stay for the next input, but not the rows of more than 4,096 codes. Without this call, the memory of the last search
 * stays. */
LimeResult lime_ld_end_input(LimeLd *session);

/* Close the session and its connection. Null has no effect.
 * Call lime_ld_finish of lime_learn.h before it. `dropped` gets the number of phrases that nobody took. It can be null. */
LimeResult lime_ld_close(LimeLd *session, size_t *dropped);

#ifdef __cplusplus
}
#endif
#endif
