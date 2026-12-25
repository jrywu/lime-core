#ifndef LIME_PHRASES_H
#define LIME_PHRASES_H
#include "lime_files.h"

/* The phrases that the user adds in the smart selection of LIME. The library contains these functions only with
 * the Cargo feature "backup". This header is plain C.
 *
 * Rules for each function:
 * - `database` is the path of the live lime.db. lime_ld.h has the rules for the connections of LIME.
 * - The function opens the file, makes one transaction, and closes the file. The journal mode stays.
 * - It can wait 1 second for another write. Then it returns LIME_DATABASE_BUSY.
 * - It returns LIME_READ_ONLY for a write to a file that has no write access.
 * - LIME checks the field first. The library does not know if a field is private. */

#ifdef __cplusplus
extern "C" {
#endif

/* `table` is the name of a table of lime.db, for example "cj5". The names are: phonetic, dayi, array, array10, cj, cj4,
 * cj5, scj, ecj, ez, hs, pinyin, tricode, wb, custom, imtable2 to imtable10, and array40 (行列40 of DIME). Another name gives LIME_ARGUMENT.
 *
 * The learned words of each table are separate. The keys in the file start with a prefix:
 *   phonetic   no prefix
 *   dayi       "#d/", and "#e/" for the keys of the two-key mode (LIME_TABLE_DAYI_TWO_KEY)
 *   array      "#a/"
 *   cj         "#c/"
 *   custom     "#g/". The own table of a DIME user has the same prefix.
 *   others     "#", the name of the table, and "/", for example "#cj5/"
 * LIME must use the same prefixes for all keys that it gives to the learning of lime-core. */
#define LIME_TABLE_DAYI_TWO_KEY "dayi_two_key"

/* The state of a phrase. BLOCKED: the user removed the phrase, with these or with other keys. A mark of a later version
 * gives this state too. Accept other values too, and handle them as BLOCKED. RESERVED is the earlier name of BLOCKED.
 *
 * In the two-key mode, a newer correction of the same keys replaces an added phrase. The phrase then has no effect
 * on the conversion until the user selects or adds it again. Its state stays ADDED, and the list has it. */
enum { LIME_PHRASE_NONE = 0, LIME_PHRASE_ADDED = 1, LIME_PHRASE_BLOCKED = 2,
       LIME_PHRASE_RESERVED = LIME_PHRASE_BLOCKED };

/* One character (one code point) and its key: the code of the character, for example "wu0". The library adds the prefix of the
 * table and changes A-Z to a-z. A key can already have the prefix of its table. A key with the prefix of another
 * table gives LIME_ARGUMENT. */
typedef struct { LimeUtf8 key, character; } LimeUnit;

/* Add one phrase of 2 to 8 units. The units together are a phrase that a pick can teach, see lime_learn.h: at least one of them has a
 * Chinese character, and 3C店 has the units 3, C, and 店. Each unit has exactly one character, and a key without a space. Only the key
 * of another than a Chinese character can be empty or only a prefix. For other units, the result is LIME_ARGUMENT. `generation` is the number from lime_phrase_generation, or -1 for each
 * generation. After a restore, an older number gives LIME_OUTDATED.
 * With LIME_PHRASE_COUNT_USE, the function also counts one use of the text, as the automatic learning does. It
 * counts only if the phrase was not added before. The options can be 0.
 * `before` gets the old state. It can be null. For the undo, call lime_phrase_remove only if the old state was
 * LIME_PHRASE_NONE, and give it the same options. An add takes back a removal, and no function brings the
 * removal back. Thus ask the user before an add to such a phrase. */
enum { LIME_PHRASE_COUNT_USE = 1 };

/* iOS has two databases (lime_learn.h). Add one of these numbers to the options of lime_phrase_add and
 * lime_phrase_block, so that the change comes to the other file. Android has one file and uses none of them. The two
 * together give LIME_ARGUMENT. */
enum {
    LIME_PHRASE_KEYBOARD = 2,  /* The file of the keyboard: the change waits for lime_learn_transfer. */
    LIME_PHRASE_APP = 4        /* The file of the app: the change is newer than an older change of the keyboard. */
};
LimeResult lime_phrase_add(LimeUtf8 database, LimeUtf8 table, const LimeUnit *units, size_t count,
                           int32_t options, int32_t generation, int32_t *before);

/* Remove a phrase for the user: the search and the smart selection do not give it, and the automatic learning does not
 * bring it back. Only lime_phrase_add does. The units and `generation` are the same as for lime_phrase_add, but each key can be
 * empty here. LIME needs this for a result with cut_count 0 in lime_ld.h, for example the row `sc` for 你好: LIME does not know
 * the keys of its characters. The mark blocks the text for all keys. The state is
 * then LIME_PHRASE_BLOCKED. The database keeps the time of each addition and each removal. If a backup has the other
 * decision for a phrase, the newer decision wins in a merge. A decision of an earlier version has no time and counts as the
 * older one. With equal times, the removal wins. On iOS, the file of the keyboard keeps the times
 * too, so a change has its own time in the app, also after a late lime_learn_transfer. Use this function there for each
 * removal, because a phrase that is only missing in one file comes back from the other file. LIME_PHRASE_COUNT_USE gives LIME_ARGUMENT. */
LimeResult lime_phrase_block(LimeUtf8 database, LimeUtf8 table, const LimeUnit *units, size_t count,
                             int32_t options, int32_t generation, int32_t *before);

/* Take back what lime_phrase_add wrote in the only database of Android. LIME_PHRASE_KEYBOARD and LIME_PHRASE_APP give
 * LIME_ARGUMENT. This function and lime_phrase_state accept each phrase of the list. Such
 * a phrase can have one unit, a punctuation mark, or an empty key, because earlier versions had no check. They
 * accept 1 to 64 units. The scores of the row stay. The function deletes the row only if it has
 * no score. The removal of a phrase that is not added changes nothing. LIME_PHRASE_COUNT_USE also takes back
 * one use. Give this option only for the undo of an add with this option. */
LimeResult lime_phrase_remove(LimeUtf8 database, LimeUtf8 table, const LimeUnit *units, size_t count,
                              int32_t options, int32_t generation, int32_t *before);

/* Tell if the user added or removed the phrase. */
LimeResult lime_phrase_state(LimeUtf8 database, LimeUtf8 table, const LimeUnit *units, size_t count,
                             int32_t *state);

/* List all added phrases, sorted by their keys. A phrase of an earlier version can have a different number of keys
 * and characters. It is then one unit with all keys and the complete text. `table` is the name of the table of the
 * first unit. The keys have their prefixes. lime_phrase_state and lime_phrase_remove accept this name and these units.
 * A later version can write other prefixes. The name is then empty (size 0), and the two functions accept the empty
 * name for these units. The texts are valid until the callback returns. The file is closed before the first
 * callback. This callback cannot be null: the result is then LIME_ARGUMENT. */
typedef void (*LimePhraseVisit)(void *context, LimeUtf8 table, int32_t state, const LimeUnit *units, size_t count);
LimeResult lime_phrase_list(LimeUtf8 database, LimePhraseVisit, void *context);

/* The generation of the file. A restore (lime_learning_restored) and a reset change it. The import of a table and the functions of lime_files.h that change
 * the learning keep it. */
LimeResult lime_phrase_generation(LimeUtf8 database, int32_t *generation);

#ifdef __cplusplus
}
#endif
#endif
