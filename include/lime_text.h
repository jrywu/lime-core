#ifndef LIME_TEXT_H
#define LIME_TEXT_H
#include "lime_files.h"

/* The changes of a text before it goes to the application. Each build of the library contains these functions, also a
 * build without Cargo features. This header is plain C.
 *
 * The functions need no file, no session, and no SQLite. They keep nothing after the call. All threads can call them at
 * the same time, also the thread of the user interface.
 *
 * Give the text to these functions only for the output. The search, the learning, and the context always use the
 * original text. */

#ifdef __cplusplus
extern "C" {
#endif

/* The directions of the 繁簡 conversion. LIME has the same numbers in the option han_convert_option. LIME_HAN_OFF gives the
 * text without a change. */
enum { LIME_HAN_OFF = 0, LIME_HAN_TO_SIMPLIFIED = 1, LIME_HAN_TO_TRADITIONAL = 2 };

/* Convert a text. The table is a part of the library. It converts one character to one character and knows no words. All
 * other characters do not change: emoji, punctuation, characters for private use, and characters that the table does not
 * have. The table never gives a character above U+FFFF for a character up to U+FFFF.
 *
 * `buffer` has space for `size` bytes, and it does not overlap the text. The function writes the new text without a zero
 * at the end. `needed` gets the size of the new text. It cannot be null.
 *
 * - LIME_OK: the buffer has the complete text.
 * - LIME_ARGUMENT, and `needed` is larger than `size`: the buffer is too small. Call the function again with a buffer of
 *   this size. To get only the size, give a null buffer and the size 0.
 * - LIME_ARGUMENT, and `needed` is 0: the text is not correct UTF-8, the direction is not known, or a pointer is null.
 * After an error, the buffer did not change. Then use the original text.
 *
 * The new text can have another size than the original one: a character of four bytes can become one of three bytes. With
 * this table, it is never larger. Do not depend on that, and do not depend on an equal number of characters. A later
 * version can convert words. */
LimeResult lime_han_convert(int32_t direction, LimeUtf8 text, char *buffer, size_t size, size_t *needed);

/* The same for UTF-16, for DIME. `length`, `size`, and `needed` count UTF-16 code units. A surrogate without its partner
 * gives LIME_ARGUMENT. */
LimeResult lime_han_convert_utf16(int32_t direction, const uint16_t *text, size_t length, uint16_t *buffer, size_t size,
                                  size_t *needed);

#ifdef __cplusplus
}
#endif
#endif
