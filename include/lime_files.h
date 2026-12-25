#ifndef LIME_FILES_H
#define LIME_FILES_H
#include <stddef.h>
#include <stdint.h>

/* Conversion, merge, and backup for LIME on Android and iOS. The library contains these functions only with
 * the Cargo feature "backup". This header is plain C.
 *
 * Rules for each function:
 * - The host gives absolute paths of private copies. No other library can have these files open.
 * - The function works in the calling thread. Do not call it in the thread of the user interface.
 * - It closes each file before it returns. Both databases then have the journal mode DELETE, and no journal
 *   or WAL file is next to them.
 * - After an error, the copies have no defined content. Delete them. The function deletes its own files.
 * - All text is UTF-8 with a length in bytes. No text ends with a zero. The library borrows the input until
 *   the return. The text in a callback is valid until the callback returns.
 *   Kotlin: give the bytes of text.toByteArray(Charsets.UTF_8), and read a text with String(bytes, Charsets.UTF_8). The
 *   functions GetStringUTFChars and NewStringUTF of JNI use a different form for characters above U+FFFF, for example
 *   U+20BB7. The library refuses this form with LIME_ARGUMENT.
 * - A callback must not throw, and it must not use the files of the call. Each callback of this header can be null. */

#ifdef __cplusplus
extern "C" {
#endif

typedef struct { const char *data; size_t size; } LimeUtf8;

/* The result. The numbers never get another meaning. `sqlite` is the result code of SQLite, or 0. */
typedef struct { int32_t code; int32_t sqlite; } LimeResult;

enum {
    LIME_OK = 0,
    LIME_IO = 3,
    LIME_DISK_FULL = 4,
    LIME_NOT_BACKUP = 5,       /* The file is not a backup package. */
    LIME_DAMAGED = 6,
    LIME_NEWER = 7,            /* A newer version made the package or the database. */
    LIME_UNSAFE = 8,           /* The package has a name or a link that is not permitted. */
    LIME_TOO_LARGE = 9,
    LIME_OTHER_SCHEMA = 10,    /* The database does not have the necessary tables. */
    LIME_DATABASE_BUSY = 11,   /* Another connection has a file open. */
    LIME_SQLITE = 12,
    LIME_READ_ONLY = 16,
    LIME_CANCELLED = 17,       /* The progress callback stopped the work. */
    LIME_ARGUMENT = 18,        /* A path is empty, is not UTF-8, or occurs two times. Or `supplied` has no list. */
    LIME_SAME_PRODUCT = 19,    /* The package is from LIME. Use the full restore. */
    LIME_OUTDATED = 20,        /* A restore or an import changed the generation. Only for lime_phrases.h. */
    LIME_INTERNAL = 100
};

/* The position of the work. Return 0 to continue, or another value to stop. During a long statement, the
 * function repeats the last position, so that the host can stop the work. `total` can be 0 at the start. */
enum {
    LIME_PHASE_PACKAGE = 0,    /* The unit is one byte. */
    LIME_PHASE_LEARNING = 1,
    LIME_PHASE_TABLES = 2      /* The unit is one table. */
};
typedef int32_t (*LimeProgress)(void *context, int32_t phase, uint64_t done, uint64_t total);

/* One result. The parts and the status values are the same as in dbserver.h. */
enum {
    LIME_PART_PACKAGE = 4,     /* A file in the package. After an error: the technical text is in `detail`. */
    LIME_PART_ROWS = 5         /* A table, or "ngram" for the learning. */
};
enum {
    LIME_STATUS_DONE = 0,      /* No row stayed out. `detail` can have numbers that are only information. */
    LIME_STATUS_FAILED = 1,
    LIME_STATUS_KEPT = 2,      /* The package has no rows for this table. For "ngram": converted before. */
    LIME_STATUS_IGNORED = 3,   /* This version does not use the file or the table. */
    LIME_STATUS_ABSENT = 5,    /* The package has learning for a table that LIME does not have. */
    LIME_STATUS_PARTIAL = 6    /* Some rows stayed out: `skipped` rows, with the reasons in `detail`. */
};
/* `added`, `changed`, and `skipped` are numbers of rows. `detail` has words with one space between them, and
 * <reason>=<rows>. dbserver.h explains the words. `skipped` does not count the information of a complete merge,
 * for example "windows-table" or "larger-score". The library sends the lines of a merge or a conversion
 * after it closed the files. */
typedef void (*LimeReport)(void *context, int32_t part, int32_t status, LimeUtf8 name, uint64_t added,
                           uint64_t changed, uint64_t skipped, LimeUtf8 detail);

/* Convert the learning of old tables in lime.db into `learning`. If `learning` does not exist, the function
 * makes it. The rows of the tables stay. A second call changes nothing. Its line has LIME_STATUS_KEPT and
 * "converted-before".
 *
 * The order of the functions: convert first, then merge or write a backup. LIME converts one time after its update
 * and again after a full restore of an old backup. */
LimeResult lime_convert_files(LimeUtf8 lime, LimeUtf8 learning, LimeProgress, LimeReport, void *context);

/* Merge a backup of DIME. If the learning file is not converted, the function converts first, as
 * lime_convert_files does. Thus a later conversion changes nothing and cannot bring back a deleted phrase. The
 * line of "ngram" then has the numbers of both steps. `temp` is an existing folder. The function makes its own folder there and deletes
 * it. If the process stops, a folder with the name lime-core-<numbers> can stay. LIME can delete it.
 * The two sides can have different tables `related` with different scales of `basescore`. A pair that the user edited then
 * gets a new number and keeps its place, as in lime_related_update. The deletions of the package have no effect. */
LimeResult lime_merge_files(LimeUtf8 lime, LimeUtf8 learning, LimeUtf8 package, LimeUtf8 temp,
                            LimeProgress, LimeReport, void *context);

/* Give a LIME user new supplied rows of `related` without a loss of learned words.
 *   Source of the new rows: `supplied`, the database in the download file. The function only reads it.
 *   Target: `lime`, the database of the user. Only its table `related` and the list below change.
 * The direction is important. In the other direction, no new row arrives.
 *
 * The new rows come first. Then the function merges the old table of the user into them:
 * - A pair with a score stays with its score. If the new file has the pair, it gets the new `basescore`.
 * - A pair of the user stays. If it has a `basescore` from the user, it keeps its place in the order of its first
 *   word, and gets a new number for this place ("placed-pairs" in the report). The new table has another scale. A
 *   pair that the user moved down never gets a number above the new supplied number.
 * - A pair that is certainly an old supplied pair, without a score and without an edit, stays out ("supplied-pairs" in the report).
 * - A supplied pair that the user deleted or gave other words stays out ("deleted-pairs" in the report), also if one
 *   table does not have it and a later one has it again. All new rows come if the old table is empty, or if more than
 *   1 in 20 of its supplied rows is missing since the last call. An import probably replaced such a table.
 * - The next calls keep the direction of an edit: a pair that the user moved up counts its place from the first pair,
 *   and a pair that the user moved down counts it from the last pair.
 * The change is one transaction. A stop leaves the old or the new table. A second call changes nothing, but it compares
 * all rows and needs nearly the same time as the first one, about 2 seconds on a PC. So do not call the function at each
 * start of LIME. Call it only after an import of `related`, a restore of a full backup, or an update of LIME.
 *
 * Only the edit page of Android writes `basescore` (0 to 9,999). The page of iOS writes `score`.
 * Android: the rows get a new `_id`. Open the database again and clear the cache of the suggestions after the call.
 * iOS: call it only when no learning waits in the keyboard. Raise the revision together with a table fence.
 *
 * Call it for a new installation too, before the user can edit a pair, and again after each restore of a backup. The
 * first call uses the file that `lime` started from. The function writes a list of the supplied rows into the table
 * lime_related_base of `lime`, without text, also if there is no other work. The next call and a restore in DIME find
 * the pairs of the user with this list, so the number of supplied rows can change. The table also has marks for the
 * edited and deleted pairs. lime_merge_files can write marks too, also into a database without a list.
 *
 * The library knows the tables of LIME 6.1.38 and of d9466e7. If the list is missing, is damaged, or does not describe the
 * rows, the function compares the rows with these tables and with `supplied`:
 * - If the rows are nearly a complete table, a pair with its number is a supplied pair, and a pair with another number is
 *   an edit of the user. Otherwise it is not certain who made a pair, so each pair stays.
 * - LIME before June 2015 had other supplied pairs, all without a number. They stay too, because nothing shows who made them.
 * - If most of the pairs have no number, each number of the user is above them, also a small one. So a pair with the number 1
 *   gets the first place, if no supplied pair of its first word has a number.
 * - A pair of the table that fits best was deleted by the user if it is missing. If an import added a second table, the
 *   same is true for its pairs. A pair that is in both tables comes back only if an import brought it back.
 * - Both tables can be in one database, with the old or the new number for the common pairs.
 * An edit that has by chance the number of one of the tables is lost. This is only possible without a good list, so make
 * the first call before the user can edit a pair. docs/LIME_CORE_DBSERVER.md on the branch jrywu/ld-qp-spec has numbers.
 *
 * For a table that the library does not know, the list is necessary. Without it, more than 1 in 10 pairs usually have a
 * number that no table has. The function then cannot find the edits of the user. A pair that looks edited gets the number
 * of `supplied`, and its score stays. A pair that `supplied` does not have stays. The line of "related" then has
 * LIME_STATUS_PARTIAL and "unknown-table=<rows>". lime_merge_files does the same for the pairs of a package.
 *
 * `supplied` must be a table from us, because all its rows count as supplied. A pair of a user in it, without a score, would
 * go away with the next table. The function accepts only
 * - a file with a list of exactly its rows in lime_related_base. For each table that we publish, make the list with
 *   "python -I scripts/build_related_base.py --into <database>" as the last step.
 * - the table of LIME 6.1.38 or of d9466e7, without a list.
 * For another file, the result is LIME_ARGUMENT with the detail "no-list", and nothing changes. A changed row, a new row, or
 * a missing row makes the list wrong, so an exported table with changes of the user is refused.
 *
 * To import a table of a user, do these steps in one transaction:
 * 1. Replace the rows of `related` in `lime` with the rows of the file. A pair without a number gets the basescore 0.
 * 2. If the file is a database with lime_related_base, replace the content of this table in `lime` with its content.
 * 3. For each other file, also for a text file: empty this table with "DELETE FROM lime_related_base". Do not delete the
 *    table itself, because the empty table shows that `related_rows` in `metadata` does not count the imported rows.
 * Then call this function, or lime_model_renew, with the newest table from us. The supplied pairs that the import did not
 * have come too, except the deleted pairs. No imported pair goes away, if one of these rules does not show that it is from us:
 * - The file has a list that describes its rows, and the pair has the number of the list.
 * - The rows are nearly a complete known table: at least half of its pairs are there, and 9 of 10 of them have its number.
 *   Then a pair with the same number is from us. An example is a text file that LIME exported with the numbers.
 * Each other pair stays, for each number of pairs, also without a number and a score, and also if later tables do not have
 * it. A pair without a number that is also in our table gets our number. A mark in lime_related_base keeps this knowledge
 * for the next updates and for a merge.
 * If an import adds its rows to the present ones, do not change lime_related_base. A pair of the file that is present
 * already is a supplied pair, and a later table can remove it. Give it a score of at least 1 if it must stay.
 *
 * LIME_NEWER: `lime` is from a later version. The detail "lime_related_base" means that only the list is. Nothing
 * changes. lime_merge_files then merges the other tables, and the line of "related" has "newer-list".
 * LIME_OTHER_SCHEMA: `supplied` has no pair, or a table does not have the columns score and basescore. */
LimeResult lime_related_update(LimeUtf8 lime, LimeUtf8 supplied, LimeProgress, LimeReport, void *context);

/* Replace the supplied model rows of `database` with the rows of `supplied`, the newer database from the
 * installation. `database` has the model in the table `ngram`. A database with learning only does not need this
 * function. The function works if the number `ngram_data` in `metadata` of `supplied` is larger.
 * - All data of the user stays: the use of a word, added phrases, the import order, and learned or edited pairs.
 * - A supplied row that `supplied` does not have goes away. If the user has data for it, only its supplied score goes
 *   away ("kept-for-user" in the report).
 * - If both databases have the table `related`, it changes as in lime_related_update. Here `supplied` needs no list,
 *   because it is the database of the installation. Never give a database of a user. The rule for the first call is
 *   also the same: call this function with the supplied file of the installation before the user can edit a pair. If the
 *   numbers are equal, the call only writes the list of the supplied pairs.
 * - The change has many short transactions. After an error or a stop, the rule for private copies does not apply:
 *   `database` is usable, with old and new scores, and the next call continues.
 * A second call changes nothing and sends no line. LIME_OTHER_SCHEMA: a database has no current model. */
LimeResult lime_model_renew(LimeUtf8 database, LimeUtf8 supplied, LimeProgress, LimeReport, void *context);

/* Write a backup of LIME. `settings` is the file lime_prefs.json. Its size can be 0 for no settings.
 * `output` must not exist. The package is not encrypted. */
LimeResult lime_package_write(LimeUtf8 lime, LimeUtf8 learning, LimeUtf8 settings, LimeUtf8 output,
                              LimeProgress, LimeReport, void *context);

/* The scores of characters, for the import of a table that has no scores, and for the order of a search with wildcards. They
 * replace getBaseScore and hanconvertv2.db.
 * The library has no scores. It calculates them from the language model in `database`, the live lime.db.
 * The rules are the ones of the file hanconvert.txt for LIME 6 (scripts/build_hanconvert_text.py), so the same model gives the
 * same scores. 的 has 310,665. A character that only its 繁 or 簡 partner has in the model gets 2 to 19.
 *
 * Open the scores at the start of an import, and close them at the end. The open reads all words of the model one time. It
 * needs a part of a second, so do not call it in the thread of the user interface, and do not call it for each row. It closes
 * the file before it returns. It only reads, so in the mode DELETE another connection cannot write during the open. */
typedef struct LimeScores LimeScores;

/* `scores` is null after an error. LIME_SQLITE with `sqlite` 14: the file does not exist. LIME_DAMAGED: it is no database.
 * LIME_OTHER_SCHEMA: it has no table `ngram`, or no 的. After an error, LIME can import the table with the score 0. */
LimeResult lime_scores_open(LimeUtf8 database, LimeScores **scores);

/* `character` is exactly one character. Another text gives LIME_ARGUMENT and the score 0. A character above U+FFFF has two units
 * in Kotlin and in NSString, but it is one character. LIME gives a word with several characters the score 1 itself, as
 * before. An unknown character has the score 0, and the result is LIME_OK. Each thread can call this function at any time
 * between the open and the close. */
LimeResult lime_scores_get(const LimeScores *scores, LimeUtf8 character, int32_t *score);

/* The order of the candidates of a search with * or ?, the most common character first. `texts` has the `count` candidates in the
 * order of the table. `order` has space for `count` numbers. The function writes the place in `texts` of the first candidate, of
 * the second one, and so on, from 0. After an error, `order` does not change.
 * - A character of the model comes first, then a character that only its 繁 or 簡 partner has in the model. Between two rare
 *   characters with the same score, the more common one comes first.
 * - A text with several characters has the score 1. An unknown character, an empty text, and wrong UTF-8 come last.
 * - Candidates with the same score keep their order.
 * Each build has this function, also a build without the feature `backup`. DIME opens the scores with lime_model_scores_open of
 * model.h. Threads: as for lime_scores_get. A list of 3,000 candidates needs less than a millisecond. */
LimeResult lime_scores_order(const LimeScores *scores, const LimeUtf8 *texts, size_t count, size_t *order);

/* Null is permitted. No other thread can use the scores now or later. */
LimeResult lime_scores_close(LimeScores *scores);

#ifdef __cplusplus
}
#endif
#endif
