#ifndef LIME_EMOJI_H
#define LIME_EMOJI_H
#include "lime_files.h"

/* The search for emoji, for LIME and DIME. Each build of the library contains these functions, also a build without Cargo
 * features. This header is plain C. All texts are UTF-8 with a length in bytes.
 *
 * lime-core has the names, the search, and the groups. The host has the database with the use of the emoji, the drawing,
 * and the place in the list of candidates. These functions open no file and no database.
 *
 * The data is the file src/emoji/emoji.bin of lime-core. The host puts it into its application and gives its bytes:
 * - Android: an asset without compression. Map it with AssetManager.openFd and FileChannel.map, and keep the buffer.
 * - iPhone: a file of the keyboard, as NSData with NSDataReadingMappedAlways. Keep the object. Its `bytes` stay valid.
 * - Windows: a resource. LockResource gives the bytes.
 * The license texts for the data are in THIRD_PARTY_NOTICES.md. The application must show them.
 *
 * Threads: all threads can call the functions at the same time, except lime_emoji_close. Do not call lime_emoji_open and
 * lime_emoji_filter in the thread of the user interface.
 *
 * Callbacks: they run in the thread of the caller, before the function returns. They must not throw. They can call the
 * functions of this header, except lime_emoji_close for the same session.
 *
 * Errors: LIME_ARGUMENT, LIME_DAMAGED, LIME_NEWER, and LIME_INTERNAL. After an error, `visit` did not run, and the session
 * did not change. Then show no emoji. No result is LIME_OK with the count 0. */

#ifdef __cplusplus
extern "C" {
#endif

typedef struct LimeEmoji LimeEmoji; /* One session */

/* One emoji. `group` is 0 to 8: Smileys & Emotion, People & Body, Animals & Nature, Food & Drink, Travel & Places,
 * Activities, Objects, Symbols, Flags. `version` is the version of Unicode Emoji * 10, for example 170 for 17.0. The texts
 * are parts of the data, so they are valid until the close. */
typedef struct {
    LimeUtf8 emoji, name_en, name_tw;
    int32_t group;
    int32_t version;
} LimeEmojiRow;

/* The list of a search, a group, or the recent emoji. The callback runs one time, also for an empty list. `rows` is valid
 * until the callback returns. */
typedef void (*LimeEmojiVisit)(void *context, const LimeEmojiRow *rows, size_t count);

/* Start a session. The bytes must stay valid and must not change until lime_emoji_close. lime-core makes no copy.
 *
 * Open the session at the first search or when the user opens the panel, and not when the keyboard starts. This function
 * reads all bytes, because it checks the complete data one time. After that, no function can read outside the data.
 * One session is sufficient for a process.
 *
 * LIME_DAMAGED: the bytes are damaged or not complete. LIME_NEWER: the data has a newer format than the library.
 * `session` is null after an error. */
LimeResult lime_emoji_open(const uint8_t *data, size_t size, LimeEmoji **session);

/* 1: the device can show this emoji. 0: it cannot. An emoji with the answer 0 is in no list. */
typedef int32_t (*LimeEmojiCanShow)(void *context, const LimeEmojiRow *row);

/* Ask the host one time for each emoji of the data, and keep the answers in the session. A null `can_show` shows all emoji,
 * as after the open. The new answers replace the old ones at the end, so another search in this time uses the old ones.
 *
 * The host can store its answers, so that the next start is faster. The stored answers belong to one font and to one
 * version of the data. Throw them away after an update of the application and after an update of the system:
 * - Android: store Build.FINGERPRINT with the answers, and compare it at each start. It contains the build number of the
 *   system. The version of Android is not sufficient, because an update of the phone can bring a new font and keep the
 *   version. From Android 12, Google can also update the emoji font without an update of the system. The build number then
 *   stays the same. So also ask again after some days.
 * - iPhone: ProcessInfo.operatingSystemVersionString. It contains the build number of the system.
 * - Windows: the build number and the revision of Windows. */
LimeResult lime_emoji_filter(LimeEmoji *session, LimeEmojiCanShow can_show, void *context);

/* One row of the table emoji_user: an emoji and the time of its last use in seconds. */
typedef struct { LimeUtf8 emoji; int64_t last_used; } LimeEmojiUse;

/* Give the recent emoji of the user. The host reads them from its database, for example with
 * "SELECT value, last_used FROM emoji_user WHERE last_used IS NOT NULL ORDER BY last_used DESC LIMIT 200". Call this function
 * after the open and after each pick. The new list replaces the old one. lime-core copies it. The order of the list has no
 * effect.
 *
 * An emoji that the data does not have, or that is no correct UTF-8, has no effect here. Do not delete its row in the
 * database, because a later version can know it. An emoji with and without U+FE0F is the same one, and the last use
 * counts.
 *
 * LIME made emoji_user with a reference to the table emoji_data, which does not have the new emoji. If foreign keys are on in
 * the connection of the host, SQLite refuses the row of a new emoji, and also each new row after emoji_data is deleted. GRDB
 * on the iPhone has them on. Set `foreignKeysEnabled = false` in its Configuration. Android has them off. */
LimeResult lime_emoji_set_used(LimeEmoji *session, const LimeEmojiUse *used, size_t count);

enum {
    LIME_EMOJI_CANDIDATE = 0,  /* For the list of candidates */
    LIME_EMOJI_PANEL = 1       /* For the search field of the panel */
};

/* Search in the English and in the Chinese names and tags. `limit` counts only the emoji that the device can show. LIME uses
 * 8 for candidates. SIZE_MAX gives all.
 *
 * - The order is: the recent emoji with the last use first, and then the order of Unicode. A candidate has two groups with
 *   this order, see below.
 * - A typed word finds each word that starts with it. Capital letters and accents have no effect. A `_` divides a typed
 *   word, and all its parts must match. Other punctuation in a word has no effect.
 * - Panel: all typed words must match.
 * - Candidate: one matching word is sufficient. One single letter from A to Z finds nothing. A word that starts with a
 *   Chinese character also finds the words that start with this character, so 國中 also finds the emoji of 國.
 *   The first group has the emoji of the whole typed word. The second group has the emoji that match only its first
 *   character. So 飛機 gives the emoji of 飛機 first, and then the others of 飛. A recent emoji of the second group stays
 *   behind the first group. `limit` counts both groups together.
 * - Candidate, flags: the complete name of a country or region, for example 日本 or Japan, puts its flag at place 2, behind the
 *   first emoji. Case and accents have no effect, and also punctuation around the name and after its first word. So 「日本」 and
 *   Timor-Leste work, but 日-本 does not. The flag has place 1 if the first emoji is the flag of another country, or if no other
 *   emoji matches the whole word. A recent emoji of the first group stays the first one. A flag that the device cannot show gets
 *   no place. txt/emoji_flag_cases.txt has examples for a test of the host.
 * - The complete word 國旗 finds only the flags of countries and regions, for both modes. The other flags stay with 旗子. Other
 *   words that start with 國 do not change. If the device shows no flag of a country, 國旗 finds nothing.
 * - txt/emoji_country_names.txt has other usual names in Taiwan, for example 韓國 and 中華民國. They also find their flag, for
 *   both modes. Only the complete word counts, and not its start.
 * - 臺 and 台 are the same character, and also 祕 and 秘. So 臺灣 and 台灣 give the same list.
 * - LIME 6 does not have these rules for flags and characters.
 * - AND, OR, and NOT are normal words.
 *
 * The host limits the length of the text, for example to 100 characters. The time of a search grows with the length, and a user
 * can paste a long text into the search field of the panel.
 *
 * Give the original text of a candidate, and not the text after the 繁簡 conversion. */
LimeResult lime_emoji_search(LimeEmoji *session, int32_t mode, LimeUtf8 text, size_t limit, LimeEmojiVisit visit,
                             void *context);

/* The recent emoji of lime_emoji_set_used that the device can show, with the last use first. */
LimeResult lime_emoji_recent(LimeEmoji *session, size_t limit, LimeEmojiVisit visit, void *context);

/* All emoji of one group that the device can show, in the order of Unicode. */
LimeResult lime_emoji_group(LimeEmoji *session, int32_t group, LimeEmojiVisit visit, void *context);

/* End the session. No other call can use it at this time or later. The bytes can go away after it. A null session has no
 * effect. */
LimeResult lime_emoji_close(LimeEmoji *session);

#ifdef __cplusplus
}
#endif
#endif
