#ifndef LIME_NEXT_H
#define LIME_NEXT_H
#include "lime_files.h"

/* The next words for LIME on Android and iOS: the texts that can follow a committed text, for example 民國 after 中華. The
 * library contains these functions only with the Cargo features "backup" and "continuous". This header is plain C.
 * docs/DESIGN_NEXT_WORD.md describes the order and gives the reasons.
 *
 * - These functions write no file, and they keep no text of the user after a call.
 * - The rules for lime.db are the same as in lime_ld.h. Other connections can change the file while a handle is open. The next
 *   call sees the change. Close the handle before you replace or delete the file.
 * - No function keeps a lock on the file after it returns.
 * - The function reads the pairs of the user in lime.db: the uses, the added pairs, and the deleted pairs (lime_pairs.h). A host that
 *   still has pairs in its own table can give them in the call.
 * - A handle can be used in each thread. A second call waits for the first one. No call can run at the same time as
 *   lime_next_close, or after it. Do not call lime_next_words in the thread of the user interface.
 * - LIME checks the field first. Do not give the text of a private field, for example of a password. */

#ifdef __cplusplus
extern "C" {
#endif

typedef struct LimeNext LimeNext;

/* Open lime.db. One handle is enough for all tables of LIME. It needs no session of lime_ld.h.
 * `next` is null after an error. LIME_SQLITE with the SQLite code 14: the file does not exist. LIME_OTHER_SCHEMA: its
 * table `ngram` has another form. A file without it, or without a complete model, is no error: there are fewer next words until
 * lime_model_renew starts. During its work, the handle uses the model of the supplied file, see lime_ld_open. LIME_OLD_SQLITE: see lime_sqlite_version. */
LimeResult lime_next_open(LimeUtf8 database, LimeNext **next);

/* A pair that LIME has in its own table: the user or LIME wrote it. The supplied rows of `related` are not necessary, because
 * the model replaces them.
 * - `word` is the second text, `cword`. It can have each length. LIME_ARGUMENT: it is empty.
 * - `before` is the number of characters of the first text, `pword`. The first text must be the end of the committed text. A pair
 *   with a number that is larger than 8, or larger than the number of Chinese characters at the end of the text, has no effect. If
 *   the text does not end with a Chinese character, only a pair with the number `last` counts.
 * - `uses` is the number of uses by the user, `score`. A pair with 0 comes after all pairs with a use. */
typedef struct { LimeUtf8 word; int32_t before, uses; } LimeNextPair;

/* The kinds of a result. They are bits, and a result has one or more of them. Later versions can add bits.
 * LEARNED: the user used the word or the pair before.
 * OWN: the user added the phrase, or it is a pair of the call without a use.
 * COMPLETION: the end of the committed text and this text together are one word, for example 中華 and 民國.
 * FOLLOWING: this text is a word that comes after the end of the committed text, for example 中華 and 電信. */
enum { LIME_NEXT_LEARNED = 1, LIME_NEXT_OWN = 2, LIME_NEXT_COMPLETION = 4, LIME_NEXT_FOLLOWING = 8 };

/* One result. `text` is the text to commit. `before` is the number of committed characters that it continues, 1 to 8,
 * or `last` if the text does not end with a Chinese character. After a
 * pick, LIME can learn: for a COMPLETION the word of these characters and `text`, and for a FOLLOWING the pair. */
typedef struct { LimeUtf8 text; int32_t before, kind; } LimeNextWord;

/* The complete list, the best result first. The callback runs one time in each call with LIME_OK, also with the count 0. The texts
 * are valid until it returns. It can call the functions of this header, but not lime_next_close. It must not throw. */
typedef void (*LimeNextVisit)(void *context, const LimeNextWord *words, size_t count);

/* Find the texts that can follow `text`.
 * - `text` is the text before the cursor, for example the last 20 characters, or only the last commit. More text gives better
 *   results. The function uses the Chinese characters at the end, at most 8. If the text does not end with a Chinese
 *   character, exactly the last commit (`last` characters) is the first text, for example 3C, and the list has only the
 *   pairs of the user for it. `before` of the results is then `last`. With `last` 0, the list is empty. The size can be 0.
 *   Give the original text, before lime_han_convert or lime_han_convert_words changes it for the application.
 * - `last` is the number of characters (not bytes) of the last commit. After a word of two or more characters, the words that follow it come
 *   before the completions. The completions of only a part of this word come last, also if the user used them before.
 *   0: not known.
 * - `pairs` are the pairs of LIME for the end of this text, at most 10,000. It can be null if `count` is 0.
 * - `limit` is 1 to 1,000. A list with a larger limit starts with the same results.
 * - Each text that the user used or added can come, for example an emoji, a comma, or OK after 卡拉. No character and no meaning keeps it
 *   out. LIME must not filter the list either. A text can have a line break or start with a sign such as @. LIME shows a line break as a visible
 *   sign, and it commits the text as it is.
 * - No result makes a phrase that the user removed.
 * - LIME_ARGUMENT: a wrong number, a null handle or callback, or a text that is no correct UTF-8. LIME_DATABASE_BUSY: another
 *   connection changes the file now. Call it again, or show no list. */
LimeResult lime_next_words(LimeNext *next, LimeUtf8 text, int32_t last, const LimeNextPair *pairs, size_t count,
                           int32_t limit, LimeNextVisit visit, void *context);

/* Null has no effect. */
void lime_next_close(LimeNext *next);

#ifdef __cplusplus
}
#endif
#endif
