#ifndef LIME_FILES_H
#define LIME_FILES_H
#include <stddef.h>
#include <stdint.h>
#include "lime_version.h" /* Compare the versions when the host starts. */

/* Conversion, merge, and backup for LIME on Android and iOS. The library contains these functions only with
 * the Cargo feature "backup". This header is plain C.
 *
 * Two kinds of functions:
 * - lime_convert_files, lime_learning_update, lime_model_renew, lime_model_renew_with, lime_package_write, and lime_scores_open use the LIVE lime.db.
 *   LIME and its sessions can have it open, in the mode DELETE or WAL. lime_ld.h has the rules for the connections. After an
 *   error, the file is correct, and a second call continues.
 * - lime_merge_files and lime_related_update use private copies. No other connection can have them open. The databases then have
 *   the journal mode DELETE, and no journal or WAL file is next to them. After an error, the copies have no defined content.
 *   Delete them.
 *
 * Rules for each function:
 * - The host gives absolute paths.
 * - The function works in the calling thread. Do not call it in the thread of the user interface.
 * - It closes each file before it returns, and it deletes its own files.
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
    LIME_BUSY = 1,             /* The callback of the host is busy. Only for lime_ld.h. */
    LIME_NO_DATABASE = 2,      /* The file does not exist. For lime_learning_settle and lime_learn.h. For lime_merge_files: the
                                * package has no database, for example the safety copy of a new computer with DIME. */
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
    LIME_SAME_PRODUCT = 19,    /* Not used now. lime_merge_files takes the packages of LIME 6 and of the test versions of LIME 7 too. */
    LIME_OUTDATED = 20,        /* A restore changed the generation, or the table changed. Not in this header. */
    LIME_HOST = 22,            /* A callback of the host returned an error. Only for lime_ld.h. */
    LIME_OLD_SQLITE = 23,      /* The SQLite of the system is older than 3.34. No file changed. */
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

/* Convert the learning in the old tables of LIME into `ngram` of the same file, in one transaction. If `ngram` does not exist,
 * the function makes it. The rows of the tables stay. A second call changes nothing. Its line has LIME_STATUS_KEPT and
 * "converted-before".
 *
 * The order of the functions: convert first, then merge or write a backup. LIME converts one time after its update
 * and again after a full restore of an old backup. lime_model_renew can come before or after it.
 *
 * This is also the upgrade to `user_version` 106: it adds the column `userversion`, converts, and writes 106 last, in one
 * transaction. A file below 105 waits, so LIME raises it to 105 first. Each program part must accept 105 and 106.
 *
 * The function also gives the file the one form of the common schema, so that a new file and a file from
 * LIME 6 have the same tables and indexes. It does this in one transaction, and also for a file that was converted before. LIME MUST call it
 * one time after each update of LIME and after each restore. If there is nothing to do, the function only reads and is fast.
 * lime_learning_update, lime_merge_files, and lime_model_renew do the same. docs/DESIGN_ONE_DATABASE.md has the form.
 * - Tables without rows come: pair_decision, phrase_time, lime_core, and each other missing table.
 * - `related` has one index for `pword` and one for `cword`: related_idx_pword and related_idx_cword. A second index with the same column goes
 *   away. An index with other columns stays.
 * - The statistics of an old ANALYZE go away.
 * - No row of the user changes. The key `related_rows` can be missing, and LIME must not write it. */
LimeResult lime_convert_files(LimeUtf8 database, LimeProgress, LimeReport, void *context);

/* Finish the work of a stopped process in the LIVE file, for a copy of the file without SQLite. A stop during a write leaves a
 * filled journal (lime.db-journal) or a WAL file. Without it, a copy of lime.db is damaged. A copy with VACUUM INTO needs no
 * call of this function. LIME must never delete, rename, or leave out a filled journal.
 *
 * After LIME_OK, the one file is complete, and no journal or WAL file is next to it. Close all connections before the call.
 * - It rolls back an incomplete write, and moves the rows of a WAL file into the file. It changes nothing else.
 * - Without such a file, it writes nothing and is fast. A second call and a stop of the process are safe.
 * - LIME_NO_DATABASE: the file does not exist. The function does not make it.
 * - LIME_DATABASE_BUSY: another connection is open, reads, or writes. The function waited about 0.1 seconds, and up to 0.5
 *   seconds on Windows, and it lost no data. In the mode DELETE, SQLite does not show a connection that does no work. */
LimeResult lime_learning_settle(LimeUtf8 database);

/* Take learned words that came into the tables of LIME after the conversion: from an import of a table, or from the old
 * search. This is the call for incoming data: it compares the scores also in a file of 106. If the file is below 106, the
 * function upgrades it as lime_convert_files does. Call it after each import
 * of a table, and one time before the new search is in use. A second call changes nothing.
 * - Only a word with a larger score than at the last call is new. The table lime_core has these scores as hashes. A score in
 *   `ngram` never goes down. It becomes the larger one of the two scores, because one use can be in both places.
 * - A word that the user removed stays out: a word that was in the tables before and has no use in `ngram` now, a word
 *   of the user with a row without a use, and a word with the mark -2 or -3 for some keys. A row with an import order or a
 *   supplied score only is no removal.
 * - One removal leaves no trace: the user added a phrase in the new search and removed it, and no call saw it in a table.
 *   If a table has it later, it looks like a new word, so it comes.
 * - lime-core 0.2.0 did not write the scores. The first call then only raises words that `ngram` still uses. A missing
 *   word stays out, because nothing shows if the user removed it.
 * The line of "ngram" has the words that stay out ("only-in-tables"). The status is LIME_STATUS_PARTIAL then. */
LimeResult lime_learning_update(LimeUtf8 database, LimeProgress, LimeReport, void *context);

/* Merge a backup into a private copy of lime.db: a backup of DIME, a package of LIME 7 (lime_package_write), also of a test version with a
 * second file for the learning, or a backup of LIME 6 without a manifest. If two devices
 * merge the package of each other, both have the learning of both. For each number the larger one counts, so a second merge changes nothing.
 * For a removed phrase and a deleted pair, the later decision counts. If the copy is not converted, the function converts first, as
 * lime_convert_files does. Thus a later conversion changes nothing and cannot bring back a deleted phrase. The
 * line of "ngram" then has the numbers of both steps. `temp` is an existing folder. The function makes its own folder there and deletes
 * it. If the process stops, a folder with the name lime-core-<numbers> can stay. The next call with the same folder deletes it. LIME can also
 * delete it. The file lime-core.txt in the folder has a random mark, and the name of each private file starts with it. A folder without
 * this file stays, and so does each file of the user, with any name. One exception: versions before 0.8.7 wrote no mark. Such a folder goes away
 * if each file in it has an exact old name and the content that lime-core wrote there. One other file keeps the complete folder.
 * A backup of LIME 6 has its learning in the tables, and the function converts it as lime_convert_files does. LIME 6 can have copied its file
 * during a change. The package then has a rollback journal, and it repairs the private copy. Its line has LIME_PART_PACKAGE and LIME_STATUS_DONE
 * with "repaired", or LIME_STATUS_IGNORED with "interrupted-change" if the journal was not safe or not usable. A supplied pair that the user
 * deleted in LIME 6 stays away here too ("deleted-pairs"). Its deletion has no time, so each decision of this device is the later one, and a
 * pair that this device uses or added stays.
 * An input method that this device does not have comes with its table and its `im` rows, also 注音 and 行列 with the supplied tables, for example
 * from a DIME package with the option SharedFile. If `im` then has no row `keyboard`, the function adds the layout with the name of the table. The
 * Windows table 大易 never comes. The small tables array_shortcode and array_special come only together with a new 行列.
 * If both sides have the table, no present row moves. Tables with the same source get each missing row at the place that its `basescore` gives.
 * If the tables have different sources or versions, only the rows that the user added or scored come, behind all rows of their code. On a
 * phone, the uses of a row still count first in its list, as in LIME 6.
 * An input method that the user removed on one device goes away on the other one too, see lime_table_decide. Its line has "removed", and
 * `changed` is the number of rows that went away now. It is 0 if the table was away before, and the package still has it. The learned words
 * stay, and the learned rows go to `<table>_user`. The line "table_decision" has the numbers of the new decisions. A table that is missing or
 * empty in the package is never a removal.
 * This version does not use some tables of a package from a later version. They have one line together: the name "other-tables",
 * LIME_STATUS_IGNORED, and "unknown-table tables=<number>". No name of an unknown table is in the report.
 * The two sides can have different tables `related` with different scales of `basescore`. A pair that the user edited then
 * gets a new number and keeps its place, as in lime_related_update. The deletions of the package have no effect. */
LimeResult lime_merge_files(LimeUtf8 database, LimeUtf8 package, LimeUtf8 temp,
                            LimeProgress, LimeReport, void *context);

/* The user installs (`removed` 0) or removes (`removed` 1) the input method with this table in the live lime.db. The function writes only the
 * decision with its time. LIME changes the table and its `im` rows itself. A merge and the daily sync take the later decision of the two sides,
 * so a removal reaches each device, and a later installation wins over it. With equal times, the removal wins. The next run of the sync takes
 * the decision without another call.
 * - Installation, also an import over a present table: call it BEFORE the rows come. After a stop, no other device can then remove them.
 * - Removal: call it AFTER the rows went away. After a stop between the two steps, the table comes back with the next merge.
 * - Call it only for an action of the user. Do not call it for a merge, a restore, 還原預設資料庫, or a table that LIME supplies at its first
 *   start. A table without a decision is no removal.
 * - DIME and LIME on a Mac keep the input methods with an own place there if another device removes them: `dayi`, `array`, `array40`,
 *   `phonetic`, and `cj`. The decision still goes through both to the next device.
 * The clock can be wrong. The new decision is always later than the last one that this device knows.
 * The decisions are in the table `table_decision`. The key `removed_tables` of `metadata` has the tables that are removed in this file. A
 * version without this function opens the file as before and keeps the table, but it does not follow the decisions. A merge there can bring a removed
 * table back on that device. LIME_ARGUMENT: the table is no input method. */
LimeResult lime_table_decide(LimeUtf8 database, LimeUtf8 table, int32_t removed);

/* The daily sync of all devices with one common file. DIME, LIME on phones and LIME on a Mac use the same functions.
 * The file has only what the user taught the program:
 * - The rows of `ngram` with a use, an order or a mark: context, word, userscore, customorder. The picks in the lists of the codes are such rows.
 * - pair_decision: the added and the deleted pairs with their time. Without it, a deleted pair comes back.
 * - phrase_time: the time of each added and removed phrase. Without it, an old addition can win over a later removal.
 * - table_decision: the installed and the removed input methods with their time, see lime_table_decide. A file of a trial version can lack it.
 * It has no supplied row, no `basescore`, no input table, no setting, and no name of a device. So the programs can have different models and
 * tables. It is not encrypted. It is no backup: lime_merge_files and a restore refuse it with LIME_NOT_BACKUP, and these functions refuse a backup.
 *
 * Merge: the larger number of uses counts and never the sum, so the same use never counts two times. The later decision wins. With equal times,
 * the removal wins. A lower count of one device does not travel: the larger number comes back. An input method that the user removed on
 * one device goes away on this one too. After a later installation, the table stays where it is. The file has no input table, so another device
 * gets the table only from a backup or an import.
 *
 * `database` is the live file in each function, and the program can have it open. The program converted it before (lime_convert_files; DIME:
 * lime_model_upgrade). A program holds its own lock for one run, so that only one run works with this database.
 *
 * One run:
 * 1. lime_bridge_check with an empty `file`. `seen` is the date and the size of the common file as the storage shows them without a
 *    download, as one text that the program makes. Give an empty text if there is no usable date. LIME_BRIDGE_STOP: the run is over.
 *    On Windows, read the entry of the folder and do not open the file, so that OneDrive does not download it.
 * 2. Take a private copy of the common file. Read the date and the size before and after it. If they differ, give an empty `seen` in step 6.
 * 3. After LIME_BRIDGE_READ, call lime_bridge_check with the private copy. LIME_BRIDGE_STOP: call lime_bridge_done with this result and the
 *    present `seen`, and the run is over. So the next run needs no download.
 * 4. After LIME_BRIDGE_FULL, make a safety backup, and call lime_bridge_merge. After LIME_BRIDGE_WRITE there is no merge, because only this
 *    device has something new.
 * 5. lime_bridge_write with the private copy as `old`. If `changed` is 1, look at the common file again. If it changed since step 2, start again
 *    at step 2. Else put `output` in its place. If `changed` is 0, the common file has everything already.
 * 6. After the common file is at its place, call lime_bridge_done with the `LimeBridge` of step 5 and the date and the size that the storage
 *    shows now.
 * If a step fails, stop. Do not write the common file, and do not call lime_bridge_done. The next run then does the work again. A common
 * file that the program cannot read is an error, and never a reason to write a new one. Only the user can start a new common file.
 *
 * A new device and a device that joins do the same run. The first device has no common file and gives an empty `old`. */
enum {
    LIME_BRIDGE_FULL = 0,      /* Merge the common file, and then write what it lacks. Also without a last run, each seven days, after an update
                                * of lime-core, and after a restore. */
    LIME_BRIDGE_WRITE = 1,     /* The common file is the one of the last run, and only this device has something new. */
    LIME_BRIDGE_STOP = 2,      /* Nothing is new. */
    LIME_BRIDGE_READ = 3       /* Only for an empty `file`: call the function again with the file. */
};
typedef struct {
    int32_t step;              /* lime_bridge_check sets it. For lime_bridge_write, it is LIME_BRIDGE_FULL or LIME_BRIDGE_WRITE. */
    int32_t changed;           /* Set by lime_bridge_write. 1: `output` is a new common file. 0: there is no `output`. */
    char last[192];            /* The state for lime_bridge_done. The program does not read or change it. */
} LimeBridge;

/* Find out what a run must do. The function only reads. From `file` it reads only the list of the files and the random name of this version. The
 * name says only if the common file is another one. It never decides which data wins.
 * LIME_NEWER: the file has a later format. The program must not write it. Tell the user to update. A different version of lime.db or of the
 * model never gives this result. */
LimeResult lime_bridge_check(LimeUtf8 database, LimeUtf8 file, LimeUtf8 seen, LimeBridge *bridge);

/* Merge the common file into the database, in one short transaction. The lines of the report are "ngram", "table_decision", and
 * "pair_decision". Each input method that went away now has a line with its name and "removed", as in lime_merge_files. The program then reads
 * its list of input methods again. The library for Windows takes the database as the one of DIME. The words of a new phrase count from the
 * next search. If nothing is new, no row changes. After an error, the database is as before. */
LimeResult lime_bridge_merge(LimeUtf8 database, LimeUtf8 file, LimeUtf8 temp, LimeProgress, LimeReport, void *context);

/* Make the new common file from a copy of `old` and the data of the database. So everything that this program does not know stays for the other
 * devices: tables, columns, files and fields of a later version. A new or empty device takes nothing away. The function compares the
 * result with `old`, and it writes `output` only if a row is new. `output` must not exist. After an error there is no `output`, and `old`
 * and the database are as before. */
LimeResult lime_bridge_write(LimeUtf8 database, LimeUtf8 old, LimeUtf8 output, LimeUtf8 temp, LimeBridge *bridge,
                             LimeProgress, LimeReport, void *context);

/* The run is complete. The function writes the state of the run and `seen` into the database. A word that the user learned after
 * lime_bridge_write read the database is new for the next run. A backup never has these values, so a full run follows a restore. `seen` has up
 * to 1,000 bytes. LIME_ARGUMENT: `bridge` has no state of a run. */
LimeResult lime_bridge_done(LimeUtf8 database, LimeUtf8 seen, const LimeBridge *bridge);

/* The program changed learned data with its own SQL. The change counter of the database goes up, so that the next run of the sync takes the
 * change. The functions of lime-core do this themselves. The program can also do it in its own transaction. This is better, because a stop
 * between the change and the call then loses nothing:
 *   INSERT INTO lime_core(key,value) VALUES('sync_state','1-'||lower(hex(randomblob(8))))
 *   ON CONFLICT(key) DO UPDATE SET value=(CAST(value AS INTEGER)%1000000000+1)||'-'||lower(hex(randomblob(8)));
 * Without the call, the change goes with the next full run. */
LimeResult lime_data_changed(LimeUtf8 database);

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
 * the first call before the user can edit a pair.
 *
 * For a table that the library does not know, the list is necessary. Without it, more than 1 in 10 pairs usually have a
 * number that no table has. The function then cannot find the edits of the user. A pair that looks edited gets the number
 * of `supplied`, and its score stays. A pair that `supplied` does not have stays. The line of "related" then has
 * LIME_STATUS_PARTIAL and "unknown-table=<rows>". lime_merge_files does the same for the pairs of a package.
 *
 * `supplied` must be a table from us, because all its rows count as supplied. A pair of a user in it, without a score, would
 * go away with the next table. The function accepts only
 * - a file with a list of exactly its rows in lime_related_base. For each table that we publish, make the list with
 *   "python -I scripts/build_related_base.py --into <database> <number>" as the last step.
 * - the table of LIME 6.1.38 or of d9466e7, without a list.
 * For another file, the result is LIME_ARGUMENT with the detail "no-list", and nothing changes. A changed row, a new row, or
 * a missing row makes the list wrong, so an exported table with changes of the user is refused.
 *
 * Each table that we publish has a number in its list. LIME 6.1.38 has the number 1, d9466e7 has the number 2, and each
 * later table has a larger number. If `lime` has a table with a larger number than `supplied`, the result is LIME_NEWER with
 * the detail "related", and nothing changes. LIME can then continue with the table that it has. The number stays with the
 * table: a backup and a restore keep it, and a merge keeps the table and the number of the target. A table without a known
 * number has no age, so each table can replace it, and it can replace each table.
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
 * LIME_NEWER: `lime` is from a later version. The detail "lime_related_base" means that only the list is. The detail
 * "related" means that `lime` has a newer supplied table, see above. Nothing
 * changes. lime_merge_files then merges the other tables, and the line of "related" has "newer-list".
 * LIME_OTHER_SCHEMA: `supplied` has no pair, or a table does not have the columns score and basescore. */
LimeResult lime_related_update(LimeUtf8 lime, LimeUtf8 supplied, LimeProgress, LimeReport, void *context);

/* Replace the supplied model rows of `database`, the live lime.db, with the rows of `supplied`, the newer database from the
 * installation. The function works if the number `ngram_data` in `metadata` of `supplied` is larger.
 * - `database` can be a lime.db of LIME 6 without `ngram` and `metadata`, or a restored backup without supplied rows. Its
 *   user_version must be 105 or 106. The function makes the tables and adds the model.
 * - All data of the user stays: the use of a word, added phrases, the import order, and learned or edited pairs.
 * - A supplied row that `supplied` does not have goes away. If the user has data for it, only its supplied score goes
 *   away ("kept-for-user" in the report).
 * - If `database` has a newer table `related` than `supplied`, this table stays ("newer-table" in the report).
 * - If both databases have the table `related`, it changes as in lime_related_update. Here `supplied` needs no list,
 *   because it is the database of the installation. Never give a database of a user. The rule for the first call is
 *   also the same: call this function with the supplied file of the installation before the user can edit a pair. If the
 *   numbers are equal, the call only writes the list of the supplied pairs.
 * - The change has many short transactions. After an error or a stop, `database` is usable, with old and new
 *   scores, and the next call continues.
 * - If `database` has no complete model yet, the sessions use the model of `supplied` during the change. LIME MUST keep this file at its
 *   place until LIME_OK, also after an error or a stop. lime_ld.h has the conditions and the order of the calls, see
 *   "The first start". Only the first model has parts that follow the speed of the disk, from 500 to 20,000 rows.
 * - The index of 快拼 (see lime_ld_quick) goes with the model. During the change from an older model, a search has no 快拼. If `supplied` has the
 *   index and `database` with the same model does not, the function adds it.
 * - The function also brings the English words of `supplied` into `dictionary`, if `words_data` in `metadata` of
 *   `supplied` is larger than the one of `database`, or if the table is empty. New words get the score 0, and `score`
 *   of the user stays. This work sends no line. LIME MUST call the function also if only the words are newer.
 * A second call changes nothing and sends no line. LIME_OTHER_SCHEMA: a database has no current model. This is also the result for a
 * `supplied` without a model or without the number `ngram_data`, for example an empty file. */
LimeResult lime_model_renew(LimeUtf8 database, LimeUtf8 supplied, LimeProgress, LimeReport, void *context);

/* The same with options.
 * LIME_RENEW_WITHOUT_RELATED: the function does not read or change the table `related`. The next words come from `ngram`, so
 * LIME 7 needs no supplied row there. All write transactions are then short. Without this option, the change of `related` is one
 * transaction: a stop between two parts would mix two tables, and an edit of the user could look like a supplied row.
 * LIME_ARGUMENT: an unknown option. */
enum { LIME_RENEW_WITHOUT_RELATED = 1 };
LimeResult lime_model_renew_with(LimeUtf8 database, LimeUtf8 supplied, uint32_t options, LimeProgress, LimeReport, void *context);

/* Write a backup of LIME. `settings` is the file lime_prefs.json. Its size can be 0 for no settings.
 * The package is not encrypted.
 * The package has one database: the tables, and the rows of `ngram` with data of the user. It has no supplied row of the model and no
 * index of 快拼, and no table of the exchange on iOS (learn_*), because a restore begins the exchange again. `database` can be the live file, and the package has its state of one moment. The function works
 * in a new folder lime-core-<numbers> next to `output`. It needs free space for two copies of the database. The package gets the name
 * `output` after the checks. The next call with an `output` in the
 * same folder deletes the folder of a stopped process. The file lime-core.txt in the folder has a random mark, and the name of
 * each private file starts with it. A folder without this file stays, and so does each file of the user, with any name.
 * If the output name is in use, the call returns LIME_IO. On Android before version 11, and on a volume without a rename that never
 * replaces a file and without hard links, an empty file takes the name first. A stop can leave the empty file. If another process writes
 * into it after the check, the rename can replace this data. Use an output path that other programs leave alone.
 * To restore a package of version 0.8.0 completely: take databases/lime.db as the private copy, call lime_learning_restored,
 * put the copy in the place of the live file, and call lime_model_renew.
 * iOS has two databases (lime_learn.h). Always give the file of the app as `database`. A restore replaces the file of the
 * app, and the keyboard then follows it. A backup of the file of the keyboard would lose the changes of the app that the
 * keyboard did not take yet. */
LimeResult lime_package_write(LimeUtf8 database, LimeUtf8 settings, LimeUtf8 output,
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
 * - A character of the model comes first, then a character that only its 繁 or 簡 partner has in the model.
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
