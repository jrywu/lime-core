#ifndef LIME_PHRASES_H
#define LIME_PHRASES_H
#include "lime_files.h"

/* The phrases that the user adds in the smart selection of LIME. The library contains these functions only with
 * the Cargo feature "backup". This header is plain C.
 *
 * Rules for each function:
 * - `learning` is the path of the live learning file. lime-core can have the file open at the same time.
 *   Another SQLite library must not have it open. On Android, this includes the library of the system.
 * - The function opens the file, makes one transaction, and closes the file. The journal mode stays.
 * - It can wait 1 second for another write. Then it returns LIME_DATABASE_BUSY.
 * - It returns LIME_READ_ONLY for a write to a file that has no write access.
 * - LIME checks the field first. The library does not know if a field is private. */

#ifdef __cplusplus
extern "C" {
#endif

/* The input method of the keys. */
enum {
    LIME_METHOD_PHONETIC = 0,
    LIME_METHOD_DAYI = 1,
    LIME_METHOD_ARRAY = 2,
    LIME_METHOD_DAYI_TWO_KEY = 3,
    LIME_METHOD_OTHER = 4,     /* All other tables. The file does not tell them apart. */
    LIME_METHOD_CANGJIE = 5    /* The table cj. Do not use LIME_METHOD_OTHER for it. */
};

/* The state of a phrase. RESERVED: the user removed the phrase, with these or with other keys. A mark of a later version
 * gives this state too. Accept other values too, and handle them as RESERVED.
 *
 * In the two-key mode, a newer correction of the same keys replaces an added phrase. The phrase then has no effect
 * on the conversion until the user selects or adds it again. Its state stays ADDED, and the list has it. */
enum { LIME_PHRASE_NONE = 0, LIME_PHRASE_ADDED = 1, LIME_PHRASE_RESERVED = 2 };

/* One character and its key: the code of the character, for example "wu0". The library adds the prefix of the
 * input method and changes A-Z to a-z. A key that has a prefix keeps it. */
typedef struct { LimeUtf8 key, character; } LimeUnit;

/* Add one phrase of 2 to 8 units. Each unit has a key without a space, and exactly one Chinese character. A
 * punctuation mark and the sign U+3007 are not permitted. A key cannot be only a prefix. For other units, the
 * result is LIME_ARGUMENT. `generation` is the number from lime_phrase_generation, or -1 for each
 * generation. After a restore or an import, an older number gives LIME_OUTDATED.
 * With LIME_PHRASE_COUNT_USE, the function also counts one use of the text, as the automatic learning does. It
 * counts only if the phrase was not added before. The options can be 0.
 * `before` gets the old state. It can be null. For the undo, call lime_phrase_remove only if the old state was
 * LIME_PHRASE_NONE, and give it the same options. An add replaces a RESERVED mark, and no function brings it
 * back. Thus ask the user before an add to such a phrase. */
enum { LIME_PHRASE_COUNT_USE = 1 };
LimeResult lime_phrase_add(LimeUtf8 learning, int32_t method, const LimeUnit *units, size_t count,
                           int32_t options, int32_t generation, int32_t *before);

/* Take back what lime_phrase_add wrote. This function and lime_phrase_state accept each phrase of the list. Such
 * a phrase can have one unit, a punctuation mark, or an empty key, because earlier versions had no check. They
 * accept 1 to 64 units. The scores of the row stay. The function deletes the row only if it has
 * no score. The removal of a phrase that is not added changes nothing. LIME_PHRASE_COUNT_USE also takes back
 * one use. Give this option only for the undo of an add with this option. */
LimeResult lime_phrase_remove(LimeUtf8 learning, int32_t method, const LimeUnit *units, size_t count,
                              int32_t options, int32_t generation, int32_t *before);

/* Tell if the user added the phrase. */
LimeResult lime_phrase_state(LimeUtf8 learning, int32_t method, const LimeUnit *units, size_t count,
                             int32_t *state);

/* List all added phrases, sorted by their keys. A phrase of an earlier version can have a different number of keys
 * and characters. It is then one unit with all keys and the complete text. `method` is the input method of the first unit. The keys have
 * their prefixes ("#d/", "#a/", "#e/", "#g/", "#c/"), and the other functions accept these units again. The text is
 * valid until the callback returns. The file is closed before the first callback. */
typedef void (*LimePhraseVisit)(void *context, int32_t method, int32_t state, const LimeUnit *units, size_t count);
LimeResult lime_phrase_list(LimeUtf8 learning, LimePhraseVisit, void *context);

/* The generation of the file. A restore and a table import change it. */
LimeResult lime_phrase_generation(LimeUtf8 learning, int32_t *generation);

#ifdef __cplusplus
}
#endif
#endif
