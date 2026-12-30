#ifndef LIME_PAIRS_H
#define LIME_PAIRS_H
#include "lime_files.h"

/* The pairs of the user for LIME on Android and iOS: a text and the text that follows it, for example 今天 and 天氣. The library
 * contains these functions only with the Cargo features "backup" and "continuous". This header is plain C.
 *
 * - lime.db keeps the uses of a pair in `ngram`, and the decisions of the user in `pair_decision`. LIME does not read or write
 *   these tables itself. lime_learn_pair in lime_learn.h counts the uses.
 * - Only lime_next_words reads the decisions. The conversion of keys does not depend on them.
 * - The decision with the later time wins in a merge and between the two files of iOS. With equal times, the deletion wins.
 *   lime_convert_files keeps the pairs that the
 *   user made in the old table `related`, also a pair without a use. Their time is not known, so each other decision wins.
 * - lime_convert_files and lime_model_renew also keep the supplied pairs that the user deleted in LIME 6. The model can have such a
 *   pair, and it stays away as after lime_pair_remove. This is done only if the list of the file is certain: all rows come from one
 *   released list, and each missing pair left a gap in `_id`. After an update of `related` in LIME 6, nothing counts as deleted.
 * - The paths have the rules of lime_learn.h. Call these functions in a worker.
 * - `first` is the text that the user committed before. LIME gives the complete text. If it ends with a
 *   Chinese character, lime-core takes only the Chinese characters at its end, at most 8: 3C店 and 家 are the pair 店 and 家, as
 *   lime_next_words looks for it. Each other text stays complete, for example 3C or LINE. `second` always stays complete.
 * - Each text can have each length and each character, also a line break, and each sign at its start, for example @home or +1. LIME shows a
 *   line break in a list as a visible sign. It gives the text to these functions as it is.
 * - LIME_ARGUMENT: the file cannot keep the text. It is empty, it is no correct UTF-8, it has a NUL, U+FFFE, or U+FFFF, or it starts with
 *   U+FEFF. No function cuts a text.
 * - `generation` is the number from lime_phrase_generation, or -1 for each generation. After a restore, an older number gives
 *   LIME_OUTDATED. */

#ifdef __cplusplus
extern "C" {
#endif

/* The options. The last two are for iOS only, which has two files, and they have the meaning of LIME_PHRASE_KEYBOARD and
 * LIME_PHRASE_APP in lime_phrases.h. The two together give LIME_ARGUMENT. */
enum { LIME_PAIR_ADDED = 1, LIME_PAIR_KEYBOARD = 2, LIME_PAIR_APP = 4 };

/* Delete a pair from the next words, also a pair of the model. It stays away until the user adds it: only lime_pair_allow brings it
 * back. A later use with lime_learn_pair has no effect. The uses from before stay in the file. LIME_PAIR_ADDED gives LIME_ARGUMENT.
 * On iOS, the uses of the keyboard from after a deletion in the app do not count in the app. If the user allows the pair again, the
 * keyboard can have a larger count of it than the app.
 * This function and lime_pair_allow accept the two texts of each pair of lime_pair_list. A merge can bring a pair that the rules above
 * refuse.
 * For a result of lime_next_words, `first` is the last `before` characters of the text, and `second` is the result. */
LimeResult lime_pair_remove(LimeUtf8 database, LimeUtf8 first, LimeUtf8 second, int32_t options, int32_t generation);

/* Take back the deletion of a pair. Without LIME_PAIR_ADDED, a pair that is not deleted does not change.
 * With LIME_PAIR_ADDED, the user adds the pair: lime_next_words gives it also without a use, after the pairs with uses. */
LimeResult lime_pair_allow(LimeUtf8 database, LimeUtf8 first, LimeUtf8 second, int32_t options, int32_t generation);

/* Restore each deleted pair that has a supplied row in `supplied`. The pair returns to its former place in the next words.
 * `lime_pair_list` does not show it. The file must have a complete current model. The function reads `supplied` only.
 * It makes all matching decisions later than their deletions in one transaction. Uses, scores, and rows in `ngram` and
 * `related` do not change. A second call changes nothing. A pair that is absent from the supplied model stays deleted.
 * LIME_OTHER_SCHEMA: either file has no complete model. LIME_OUTDATED: a restore changed the generation. The paths must
 * be different. `options` must be 0. */
LimeResult lime_pair_restore(LimeUtf8 database, LimeUtf8 supplied, int32_t options, int32_t generation);

/* Empty the list: forget the uses of all pairs, and the pairs that the user added. The rows in which DIME counts the text that the
 * user typed after another text are such uses too, so they also leave the file and the next backup. This is no deletion. LIME can learn each pair
 * again, and the pairs of the model stay in the next words. A pair that the user deleted with lime_pair_remove stays away. This is also so
 * for the old pair of a lime_learning_move. So the file keeps the texts of these pairs, and only of these. The
 * phrases, their uses, the corrections of 智慧選字, and the tables of LIME do not change.
 * `options` is 0 for one file, or LIME_PAIR_APP for the file of the app on iOS. The keyboard then follows with lime_learn_take, and
 * its waiting uses from before have no effect. A use in the keyboard can be lost until lime_learn_take reads a copy from after this
 * call. lime_learn_transfer alone does not end this time. Another option gives LIME_ARGUMENT.
 * The old scores in the table `related` do not bring the pairs back: lime_convert_files and lime_learning_update count only a larger
 * score. A merge of a backup can bring its pairs back. A file of LIME 6 without `ngram` gives LIME_SQLITE with the code 1. Call
 * lime_convert_files first. */
LimeResult lime_pair_clear(LimeUtf8 database, int32_t options, int32_t generation);

/* The states of a pair in the list. */
enum { LIME_PAIR_LEARNED = 0, LIME_PAIR_OF_USER = 1, LIME_PAIR_REMOVED = 2 };

typedef struct {
    LimeUtf8 first, second;
    int32_t uses;  /* The number of uses. It can be 0 for an added or a deleted pair. */
    int32_t state; /* LIME_PAIR_LEARNED: only the uses show this pair. */
} LimePair;

/* The complete list. The callback runs one time for each call with LIME_OK, also with the count 0. The texts are valid until it
 * returns. The file is closed then, so the callback can call the other functions. It must not throw. */
typedef void (*LimePairVisit)(void *context, const LimePair *pairs, size_t count);

/* List all pairs that the user used, added, or deleted, in the order of their texts. The pairs of the model are not in it. */
LimeResult lime_pair_list(LimeUtf8 database, LimePairVisit visit, void *context);

#ifdef __cplusplus
}
#endif
#endif
