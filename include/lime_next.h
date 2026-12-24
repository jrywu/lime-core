#ifndef LIME_NEXT_H
#define LIME_NEXT_H
#include "lime_files.h"

/* The next words for LIME on Android and iOS: the texts that can follow a committed text, for example 民國 after 中華. The
 * library contains these functions only with the Cargo features "backup" and "continuous". This header is plain C.
 * docs/DESIGN_NEXT_WORD.md describes the order and gives the reasons.
 *
 * - These functions write no file, and they keep no text of the user after a call.
 * - The rules for the two files are the same as in lime_ld.h: nobody changes the model while it is open, and only
 *   lime-core opens the learning file. The functions of lime_phrases.h and lime_learn.h can change the learning file while a
 *   handle is open. The next call sees the change. Close the handle before you replace or delete a file.
 * - No function keeps a lock on the learning file after it returns. lime_ld.h has the rules for iOS, also for a keyboard without
 *   full access.
 * - lime-core never opens lime.db. LIME gives the pairs of its table `related` in the call.
 * - A handle can be used in each thread. A second call waits for the first one. No call can run at the same time as
 *   lime_next_close, or after it. Do not call lime_next_words in the thread of the user interface.
 * - LIME checks the field first. Do not give the text of a private field, for example of a password. */

#ifdef __cplusplus
extern "C" {
#endif

typedef struct LimeNext LimeNext;

/* Open the two files. One handle is enough for all tables of LIME. It needs no session of lime_ld.h.
 * `learning` can have the size 0. Then the list has only the words of the model and the pairs of the call.
 * `next` is null after an error. LIME_SQLITE with the SQLite code 14: a file does not exist. LIME_OTHER_SCHEMA: a file has no
 * table `ngram`. LIME_OLD_SQLITE: see lime_sqlite_version. */
LimeResult lime_next_open(LimeUtf8 model, LimeUtf8 learning, LimeNext **next);

/* A pair that LIME has in its own table: the user or LIME wrote it. The supplied rows of `related` are not necessary, because
 * the model replaces them.
 * - `word` is the second text, `cword`. It has 1 to 64 characters.
 * - `before` is the number of characters of the first text, `pword`. The first text must be the end of the committed text. A pair
 *   with a number that is larger than 8, or larger than the number of Chinese characters at the end of the text, has no effect.
 * - `uses` is the number of uses by the user, `score`. A pair with 0 comes after all pairs with a use. */
typedef struct { LimeUtf8 word; int32_t before, uses; } LimeNextPair;

/* The kinds of a result. They are bits, and a result has one or more of them. Later versions can add bits.
 * LEARNED: the user used the word or the pair before.
 * OWN: the user added the phrase, or it is a pair of the call without a use.
 * COMPLETION: the end of the committed text and this text together are one word, for example 中華 and 民國.
 * FOLLOWING: this text is a word that comes after the end of the committed text, for example 中華 and 電信. */
enum { LIME_NEXT_LEARNED = 1, LIME_NEXT_OWN = 2, LIME_NEXT_COMPLETION = 4, LIME_NEXT_FOLLOWING = 8 };

/* One result. `text` is the text to commit. `before` is the number of committed characters that it continues, 1 to 8. After a
 * pick, LIME can learn: for a COMPLETION the word of these characters and `text`, and for a FOLLOWING the pair. */
typedef struct { LimeUtf8 text; int32_t before, kind; } LimeNextWord;

/* The complete list, the best result first. The callback runs one time in each call with LIME_OK, also with the count 0. The texts
 * are valid until it returns. It can call the functions of this header, but not lime_next_close. It must not throw. */
typedef void (*LimeNextVisit)(void *context, const LimeNextWord *words, size_t count);

/* Find the texts that can follow `text`.
 * - `text` is the text before the cursor, for example the last 20 characters, or only the last commit. More text gives better
 *   results. The function uses the Chinese characters at the end, at most 8. The list is empty if the text does not end with a
 *   Chinese character. The size can be 0.
 *   Give the original text, before lime_han_convert or lime_han_convert_words changes it for the application.
 * - `last` is the number of characters (not bytes) of the last commit. After a word of two or more characters, the words that follow it come
 *   before the completions. The completions of only a part of this word come last, also if the user used them before.
 *   0: not known.
 * - `pairs` are the pairs of LIME for the end of this text, at most 10,000. It can be null if `count` is 0.
 * - `limit` is 1 to 1,000. A list with a larger limit starts with the same results.
 * - No result makes a phrase that the user removed.
 * - LIME_ARGUMENT: a wrong number, a null handle or callback, or a text that is no correct UTF-8. LIME_DATABASE_BUSY: another
 *   connection changes the learning file now. Call it again, or show no list. */
LimeResult lime_next_words(LimeNext *next, LimeUtf8 text, int32_t last, const LimeNextPair *pairs, size_t count,
                           int32_t limit, LimeNextVisit visit, void *context);

/* Null has no effect. */
void lime_next_close(LimeNext *next);

#ifdef __cplusplus
}
#endif
#endif
