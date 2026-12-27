#pragma once
#include <stddef.h>
#include <stdint.h>

// Apple desktop bindings. All text and both file paths use UTF-16. Lengths count uint16_t units.
// Keep inputs alive through the call. Copy callback data before return. Do not reenter a handle.
// Use one thread at a time per handle. Release scan rows with lime_model_free_rows.
// In password fields and private windows, pass empty context and open the model with readOnly = 1.
// Skip all learning, phrase edits, emoji use and next-word writes. Treat unknown privacy as private.
// accepted in lime_session_finish reports application acceptance only. It does not authorize learning.
// Set bit 4 in LimeDeskBuffer.phonetic for every desktop menu. Use table order for every input table.
// Only next words may change rank with use.
#ifdef __cplusplus
extern "C" {
#endif

typedef struct LimeDeskModel LimeDeskModel;
typedef struct LimeDeskBatch LimeDeskBatch;
typedef struct LimeDeskText LimeDeskText;
typedef struct LimeDeskPair LimeDeskPair;
typedef struct LimeDeskEntry LimeDeskEntry;
typedef struct LimeDeskRow LimeDeskRow;
typedef struct LimeDeskNextPair LimeDeskNextPair;
typedef struct LimeDeskNextWord LimeDeskNextWord;
typedef struct LimeDeskInputTable LimeDeskInputTable;
typedef struct LimeDeskTableSource LimeDeskTableSource;
typedef struct LimeDeskTableRow LimeDeskTableRow;
typedef struct LimeDeskDayiTwoKeyTable LimeDeskDayiTwoKeyTable;
typedef struct LimeDeskTwoKeyState LimeDeskTwoKeyState;
typedef struct LimeDeskTwoKeyAction LimeDeskTwoKeyAction;
struct LimeDeskText { const uint16_t* data; size_t size; };
struct LimeDeskPair { LimeDeskText context, word; };
struct LimeDeskEntry { double base; int uses, order; };
struct LimeDeskRow { LimeDeskText word; LimeDeskEntry entry; };

// The result is null after a failure. A path that is not valid UTF-16 is a failure too, also for lime_model_upgrade.
LimeDeskModel* lime_model_open(LimeDeskText file, LimeDeskText seed, int readOnly, int firstUse);
// Upgrade a personal database. First add the LIME tables in one transaction. Then, if `ngram_data` in the metadata of
// the seed is larger, replace the supplied rows of `ngram` and `related`. All data of the user stays. Returns 0 after
// a failure, 1 if there was nothing to do, and 2 after a change.
// The second part has many short transactions and needs about 6 seconds for a new model. After each write, it waits
// two times as long as the write, but at most 1 second. So it needs some minutes on a slow disk. A key can read and
// learn during this time. The text of the old supplied rows does not stay in the file, except for single copies in
// unused parts of pages. A backup does not contain these copies. A failure or a stop leaves a usable database with old and new scores, and the next call
// continues. So call this function at each start and after each restore, from a worker. Open models can stay open.
// Only one process works. The others get 0 at once and try again later. If there is nothing to do, the function only
// reads. A process that cannot write, for example in an app container, gets 0 and must not call it.
// `related` can have learned or changed pairs, or a restore can have merged it. Then only a build with the Cargo
// feature "backup" can replace its supplied rows. Another build leaves this table and returns 2 or 1. The next call
// of a build with the feature replaces them.
int lime_model_upgrade(LimeDeskText file, LimeDeskText seed);
void lime_model_close(LimeDeskModel*);
int lime_model_valid(LimeDeskModel*);
int lime_model_begin(LimeDeskModel*);
void lime_model_end(LimeDeskModel*);
int lime_model_lookup(LimeDeskModel*, LimeDeskText context, LimeDeskText word, LimeDeskEntry*);
LimeDeskBatch* lime_model_scan(LimeDeskModel*, LimeDeskText context, LimeDeskText head, int complete, const LimeDeskRow**, size_t*);
void lime_model_free_rows(LimeDeskBatch*);
// The generation of the last read. A restore and a table import change it. A graph of an earlier
// generation starts again at the next build.
int lime_model_generation(LimeDeskModel*);
// The write fails if the database has a different generation. The value -1 accepts each generation.
int lime_model_add(LimeDeskModel*, LimeDeskText reading, LimeDeskText word, int generation);
// The phrases that the user adds. Each LimeDeskPair holds the key and the character of one unit. A new phrase has 2 to 8
// units with one character each, and at least one of them is a Chinese character. Only the key of another character can be empty.
// lime_learn.h of LIME says which characters are Chinese. Remove and state accept each phrase of the list, also
// a phrase of an earlier version with one unit or with punctuation. The library adds the prefix of the input method ("#d/", "#a/", "#e/", "#g/", "#c/"). A key that has a prefix
// keeps it. The host checks first if the field permits learning.
typedef int LimeDeskPhraseMethod;
enum { LimeDeskPhraseMethodPhonetic, LimeDeskPhraseMethodDayi, LimeDeskPhraseMethodArray, LimeDeskPhraseMethodDayiTwoKey, LimeDeskPhraseMethodOther, LimeDeskPhraseMethodCangjie };
// Blocked: the user removed the phrase in LIME, with these or with other keys. 智慧選字 does not offer it, and an add takes the
// removal back. A mark of a later version gives this state too. Handle other values as Blocked. Reserved is the earlier name.
// In the two-key mode, a newer correction of the same keys replaces an added phrase. The phrase then has no effect
// until the user selects or adds it again. Its state stays Added, and the list has it.
typedef int LimeDeskPhraseState;
enum { LimeDeskPhraseStateFailed = -1, LimeDeskPhraseStateNone, LimeDeskPhraseStateAdded, LimeDeskPhraseStateBlocked, LimeDeskPhraseStateReserved = LimeDeskPhraseStateBlocked };
// Add and remove return the state before the change. Failed: a read-only database, a different generation,
// wrong units, or an error of SQLite. For the undo of an add, remove the phrase only if the old state was None.
// CountUse also counts one use of the text, as the automatic learning does. It counts only if the phrase was not
// added before. Give the same option to the undo, which then takes back this use.
typedef int LimeDeskPhraseOption;
enum { LimeDeskPhraseOptionNone, LimeDeskPhraseOptionCountUse };
LimeDeskPhraseState lime_model_phrase_add(LimeDeskModel*, LimeDeskPhraseMethod, const LimeDeskPair* units, size_t count, LimeDeskPhraseOption, int generation);
// Take back the mark. The scores stay. The row goes away only if it has no score.
LimeDeskPhraseState lime_model_phrase_remove(LimeDeskModel*, LimeDeskPhraseMethod, const LimeDeskPair* units, size_t count, LimeDeskPhraseOption,
    int generation);
LimeDeskPhraseState lime_model_phrase_state(LimeDeskModel*, LimeDeskPhraseMethod, const LimeDeskPair* units, size_t count);
// List all added phrases, sorted by their keys. If the number of keys and characters differs, the phrase is one unit
// with all keys and the complete text. The keys have their prefixes, and the other functions accept
// these units again. The method is that of the first unit. LIME has more prefixes, for example "#cj5/". The method of
// such a phrase is Phonetic, and its keys show the prefix. Returns 0 after a failure. The visitor must not throw.
typedef void (*LimeDeskPhraseVisit)(void* context, LimeDeskPhraseMethod, LimeDeskPhraseState, const LimeDeskPair* units, size_t count);
int lime_model_phrase_list(LimeDeskModel*, LimeDeskPhraseVisit, void* context);
// The first wordCount pairs are words without a context. A pair with the context "^#", the code of an input method, "/", and
// the keys is a selection from its list, for example "^#cj5/ab". "^#c/" is the short form for cj. It adds 1 to the selections of this row, in
// the same transaction. The selections move no row. They are for a phone with the same data.
int lime_model_learn(LimeDeskModel*, const LimeDeskPair*, size_t count, size_t wordCount, int generation);
// The next words (聯想字): the texts that can follow the text before the cursor. lime_next.h of LIME has the same rules.
// The kinds are bits. Learned: the user used it before. Own: a pair of the host, or a pair that the user added in LIME.
// Completion: the end of the text and this text are one word. Following: this text is a word after the end of the text.
typedef int LimeDeskNextKind;
enum { LimeDeskNextKindNextLearned = 1, LimeDeskNextKindNextOwn = 2, LimeDeskNextKindNextCompletion = 4, LimeDeskNextKindNextFollowing = 8 };
// A pair of the host, for example of Phrase.cin. before is the number of characters of its first text, and uses can be 0.
struct LimeDeskNextPair { LimeDeskText word; int before, uses; };
// before is the number of characters of the text that the result continues.
struct LimeDeskNextWord { LimeDeskText text; int before, kind; };
// The complete list, the best result first. The callback runs one time if the call succeeds, also with the count 0. The texts
// are valid until it returns. It must not throw.
typedef void (*LimeDeskNextVisit)(void* context, const LimeDeskNextWord*, size_t count);
// text is the text before the cursor, in 繁體. The search uses at most 8 Chinese characters at its end. last is the number of
// characters of the last commit, or 0. Each text that the user used or added can come, for example a comma or OK after 卡拉.
// limit is 1 to 1,000, or 0 for the complete list. A shorter list is always the start of the complete one. Returns 0 after a failure.
// Then use another list, and try again later.
int lime_model_next(LimeDeskModel*, LimeDeskText text, int last, const LimeDeskNextPair* own, size_t count, int limit, LimeDeskNextVisit, void* context);
// The learning of the next words. The library has the rules, and a call that they do not count succeeds too. The host checks
// first if the field permits learning. Do not write these rows with lime_model_learn.
// The duty of the host: word and the last commit are texts that the user picked from a list of the host. Never give a text that the user
// typed letter by letter, and nothing from a password field. The library cannot see the difference.
// Typed: the user committed the word directly after the text before. The word gets one use after the last character, and one use
// after the last two characters. Each text of a list counts, for example OK, 3C, 1234, %, or an emoji. A text of punctuation and spaces
// only starts and ends no pair, and also no text that starts with @ ~ * + - or !#e/. 智慧選字 does not use these pairs. This function
// does not know the last commit, so it counts nothing if before has no Chinese character at its end.
int lime_model_next_typed(LimeDeskModel*, LimeDeskText before, LimeDeskText word, int generation);
// Picked: the user picked a result from the list. Do not call it for the first result. characters and kind are the values before
// and kind of the result.
// With the kind 0, the word comes from another list, for example the one of an input method. It then counts as with
// lime_model_next_typed, and characters is the number of characters of the last commit, or 0 if the host does not know it. If before has
// no Chinese character at its end, the complete last commit is the first text of the pair, for example OK. lime_model_next with the
// same last finds this pair.
int lime_model_next_picked(LimeDeskModel*, LimeDeskText before, int characters, LimeDeskText word, int kind, int generation);
int lime_model_sync(LimeDeskModel*, LimeDeskText head, const LimeDeskText*, size_t count);
// Start a session for the functions of lime_emoji.h with the rows of the table emoji_data. The result is a LimeEmoji*. It does not
// need the model later, so the database can be closed. Close it with lime_emoji_close. The result is null if the table has no
// rows, and after an error. The function reads all rows, so do not call it in the thread of the user interface.
void* lime_model_emoji_open(LimeDeskModel*);
// The use of emoji in the table emoji_user. lime_emoji.h has the search. Seconds are the time since 1970.
// Count one more use. Returns 0 for a read-only database, a database without the table, or an error. Then nothing changes.
int lime_model_emoji_use(LimeDeskModel*, LimeDeskText emoji, long long seconds);
// List the last used emoji, the last one first. Give them to lime_emoji_set_used. Returns 0 after a failure, and the visitor
// did not run. The visitor must not throw, and the text is valid until it returns.
typedef void (*LimeDeskEmojiUseVisit)(void* context, LimeDeskText emoji, long long lastUsed);
int lime_model_emoji_recent(LimeDeskModel*, size_t limit, LimeDeskEmojiUseVisit, void* context);
// The scores of the characters, from the supplied model in the database. The result is a LimeScores* for lime_scores_order of lime_files.h.
// It does not need the model later, so the database can be closed. Close it with lime_scores_close. The result is null if the
// database has no model, and after an error. The function reads all words of the model one time, so keep the result.
void* lime_model_scores_open(LimeDeskModel*);
// The Dayi table. Each LimeDeskPair holds the lowercase code and the word. The first "native" rows are the
// source rows, in source order. The generated shortcuts follow. The version starts with "dime-dayi-"
// and identifies the source text. The metadata holds titles and values for the im table.
// State: 1 ready, 0 missing or outdated, -1 a user table or an unavailable database.
int lime_model_dayi_state(LimeDeskModel*, LimeDeskText version);
// The same result for the rule number N in "dime-dayi-N-", without the source text.
int lime_model_dayi_rule(LimeDeskModel*, unsigned int rule);
int lime_model_dayi_store(LimeDeskModel*, LimeDeskText version, const LimeDeskPair* metadata, size_t metadataCount,
    const LimeDeskPair* rows, size_t count, size_t native);
// Search: 0 exact code, 1 exact code of a shortcut, 2 code pattern with * and ?, 3 word.
// Only search 1 returns shortcuts. The visitor must not throw or use the model.
// Returns 0 if the table is missing or has a different version. Then ignore the visited rows.
typedef void (*LimeDeskDayiVisit)(void* context, int id, LimeDeskText code, LimeDeskText word);
int lime_model_dayi_rows(LimeDeskModel*, LimeDeskText version, int search, LimeDeskText text, LimeDeskDayiVisit, void* context);
// The table cj of the supplied database. ready returns 1 if the table has rows. Codes are in lowercase.
int lime_model_cj_ready(LimeDeskModel*);
// Supplied: one code in the supplied order, for 智慧選字. Exact: one code in the same order, with all added rows.
// Codes: a pattern with * and ?, sorted by code. Pattern: the same, with the most common characters first.
// Word: the codes of a word, see LimeDeskTableSearch.
// A row with a basescore below 0 is an added row. In Codes, the added rows come last. Supplied leaves out an added row that
// 智慧選字 could prefer to another row of the code.
// The selections of the user move no row, also if the counts come from a phone.
// The visitor must not throw or use the model. Returns 0 after a failure.
typedef int LimeDeskCangjieSearch;
enum { LimeDeskCangjieSearchSupplied, LimeDeskCangjieSearchExact, LimeDeskCangjieSearchCodes, LimeDeskCangjieSearchPattern, LimeDeskCangjieSearchWord };
int lime_model_cj_rows(LimeDeskModel*, LimeDeskCangjieSearch, LimeDeskText text, LimeDeskDayiVisit, void* context);
// The input methods with rows in this database, for example for a list in the settings.
// table: the name for the functions below. code: the name of the input method for the learning, the phrases, and 連打. The two are different
// only for a table of a LIME user that DIME keeps beside its own one, for example table "lime_cj5" and code "cj5".
// name, selkey, endkey, imkeys, and imkeynames are the values in `im`. missing has a bit for each value that the database does not have, and
// the text is empty then. A missing value never hides a table. longest: the number of keys of the longest code, also of a phrase.
// ready: 0 while an upgrade fills the table. The helper tables are not in the list, for example array_ext_b, array_phrase, or related.
typedef int LimeDeskMissingValue;
enum { LimeDeskMissingValueName = 1, LimeDeskMissingValueSelkey = 2, LimeDeskMissingValueEndkey = 4, LimeDeskMissingValueImkeys = 8, LimeDeskMissingValueImkeynames = 16 };
struct LimeDeskInputTable { LimeDeskText table, code, name, selkey, endkey, imkeys, imkeynames; int missing, rows, longest, ready; };
typedef void (*LimeDeskInputTableVisit)(void* context, const LimeDeskInputTable*);
// The function only reads. Returns 0 after a failure. The visitor runs after the search, so it can use the model. The texts are valid until
// it returns. It must not throw.
int lime_model_tables(LimeDeskModel*, LimeDeskInputTableVisit, void* context);
// The input tables. A name is one of the tables of LIME ("array", "phonetic", ...), "array40", or one of the tables with
// places: "array_ext_b", "array_ext_cd", "array_ext_ej", "array_shortcode", "array_special", "array_phrase",
// "phonetic_symbol". Only 行列 can use array_phrase. lime_model_tables gives more names.
// Table: the supplied order. Entered: the order of the rows only. A selection of the user moves no row. The numbers 1 and 2
// were the orders of a phone. They are now a wrong argument.
typedef int LimeDeskTableOrder;
enum { LimeDeskTableOrderTable = 0, LimeDeskTableOrderEntered = 3 };
// supplied: a table of the user with the same name counts as missing.
struct LimeDeskTableSource { LimeDeskText name; LimeDeskTableOrder order; int supplied; };
// Exact: one code. Toneless: one code without its tones. Codes: a pattern with * and ?, sorted by code. Pattern: the same,
// in the order of the table. Word: the codes of a word. Beginning: the longer codes with this start.
// Word is for the reverse lookup of a word. The host shows the codes with the names of the keys, and a key without a name shows
// itself. A code with a key without a name is left out if the word has another code. A digit does not need a name. The names
// are imkeys and imkeynames in `im`, or the letters a to z for the tables of 倉頡. If the names are not known, all codes stay.
typedef int LimeDeskTableSearch;
enum { LimeDeskTableSearchExact, LimeDeskTableSearchToneless, LimeDeskTableSearchCodes, LimeDeskTableSearchPattern, LimeDeskTableSearchWord, LimeDeskTableSearchBeginning };
// table is the place in the list of the call. text is 0. place counts the rows of a code from 1, or it is 0 in a table
// without places. An empty place of array_shortcode has the word U+2394. score has the selections of the user in the list of this code
// (ngram.userscore with the context "@#table/code"), and base the order.
struct LimeDeskTableRow { size_t table, text; int id, place, score, base; LimeDeskText code, word; };
// Return 0 to stop. The visitor must not throw or use the model.
typedef int (*LimeDeskTableVisit)(void* context, const LimeDeskTableRow*);
// Missing: a table does not exist, has no rows, or an upgrade fills it now. Failed: a wrong argument, or a busy or damaged
// database. In both cases, ignore the visited rows, use another source, and try again later.
typedef int LimeDeskTableState;
enum { LimeDeskTableStateFailed = -1, LimeDeskTableStateMissing, LimeDeskTableStateComplete };
// Visit the rows of the first table, then the rows of the second one. Codes are in lowercase. Without a visitor, the
// function gives only the state.
LimeDeskTableState lime_model_table_rows(LimeDeskModel*, const LimeDeskTableSource*, size_t count, LimeDeskTableSearch, LimeDeskText text, LimeDeskTableVisit,
    void* context);
// For one input table, use lime_model_table_rows with count 1, order 0 and supplied 0.
// Use Exact for a literal code, Pattern for * and ?, and Word for reverse lookup.
// For 行列30, pass mapped lowercase keys. A final apostrophe selects 行列詞庫 in Convert or Preview.
// Never send phrase rows to learning or other input methods. Convert and Preview accept * and ?.
// Preview uses 簡碼 for one or two literal keys. Keep each place. U+2394 marks an empty slot.
// Special takes two literal keys. SpecialWord finds the 特別碼 of a word. Use a hint only for a unique result.
// Word searches the base and extension tables. Extensions 0, 1, 2, 3 end at A, B, D, J respectively.
// The table index follows the order array, array_ext_b, array_ext_cd, array_ext_ej.
// Use lime_model_table_rows with array40 for 行列40. The same result and callback rules apply.
enum { LimeDeskArrayConvert, LimeDeskArrayPreview, LimeDeskArraySpecial, LimeDeskArraySpecialWord, LimeDeskArrayWord };
LimeDeskTableState lime_model_array_rows(LimeDeskModel*, int mode, int extensions, LimeDeskText text,
    LimeDeskTableVisit, void* context);
// Give one value of a table in `im`, such as "imkeys" or "imkeynames", to the visitor. Returns 1, or 0 if the table does not
// have this value, or -1 after a failure.
int lime_model_table_info(LimeDeskModel*, LimeDeskText name, LimeDeskText title, void (*visit)(void* context, LimeDeskText value), void* context);
// The Dayi 二碼模式. docs/LIME_CORE_DAYI2.md defines the behavior.
typedef void (*LimeDeskDayiWord)(void* context, LimeDeskText word);
// The characters of a two-key code from the column code3r. Returns 0 if the table does not have this
// rule or a newer rule.
int lime_model_dayi2_rows(LimeDeskModel*, unsigned int rule, LimeDeskText code, LimeDeskDayiWord, void* context);
// The same search for rows in memory. The rows are in source order. Each LimeDeskPair holds the code and the word.
LimeDeskDayiTwoKeyTable* lime_dayi2_table(const LimeDeskPair* rows, size_t count);
void lime_dayi2_table_free(LimeDeskDayiTwoKeyTable*);
void lime_dayi2_table_rows(const LimeDeskDayiTwoKeyTable*, LimeDeskText code, LimeDeskDayiWord, void* context);
// The mark of a two-key code, or 0. It is before the characters.
unsigned int lime_dayi2_mark(LimeDeskText code);
// open is the first key of an incomplete code, or 0. page is the number of visible candidates.
// opened means that Down opened the list. live is the setting 即時選字.
struct LimeDeskTwoKeyState { unsigned int open; int text; unsigned int page; int opened, live; };
typedef int LimeDeskTwoKey;
enum { LimeDeskTwoKeyChar, LimeDeskTwoKeyKeypad, LimeDeskTwoKeyEnter, LimeDeskTwoKeyEscape, LimeDeskTwoKeyBackspace, LimeDeskTwoKeyDelete, LimeDeskTwoKeyHome, LimeDeskTwoKeyEnd, LimeDeskTwoKeyLeft, LimeDeskTwoKeyRight, LimeDeskTwoKeyUp, LimeDeskTwoKeyDown, LimeDeskTwoKeyTab, LimeDeskTwoKeyTyped };
typedef int LimeDeskTwoKeyActionKind;
enum { LimeDeskTwoKeyActionKindPass, LimeDeskTwoKeyActionKindNothing, LimeDeskTwoKeyActionKindBeep, LimeDeskTwoKeyActionKindOpen, LimeDeskTwoKeyActionKindConvert, LimeDeskTwoKeyActionKindConvertOne, LimeDeskTwoKeyActionKindInsert, LimeDeskTwoKeyActionKindSend, LimeDeskTwoKeyActionKindClearCode, LimeDeskTwoKeyActionKindDeleteBefore, LimeDeskTwoKeyActionKindDeleteAt, LimeDeskTwoKeyActionKindMove, LimeDeskTwoKeyActionKindBoundary, LimeDeskTwoKeyActionKindSelect, LimeDeskTwoKeyActionKindNextPage, LimeDeskTwoKeyActionKindPreviousPage, LimeDeskTwoKeyActionKindShowList, LimeDeskTwoKeyActionKindHideList };
struct LimeDeskTwoKeyAction { LimeDeskTwoKeyActionKind kind; unsigned int value; };
LimeDeskTwoKeyAction lime_dayi2_key(LimeDeskTwoKeyState, LimeDeskTwoKey, unsigned int value);
#ifdef LIME_UNIT_TESTING
int lime_model_clear(LimeDeskModel*);
int lime_model_number(LimeDeskModel*, const char* sql);
#endif

typedef struct LimeDeskGraph LimeDeskGraph;
typedef struct LimeDeskState LimeDeskState;
typedef struct LimeDeskInput LimeDeskInput;
typedef struct LimeDeskBuffer LimeDeskBuffer;
typedef struct LimeDeskSource LimeDeskSource;
struct LimeDeskState { size_t count, fixed, skipped; };
// The two low bits of kind: 1 short code, 2 symbol. Bit 4 is a phrase boundary after the unit.
// Bit 8 is a two-key code of Dayi. The scores order its characters. Bit 16 is the end of a phrase of the result:
// `end` of the last lime_graph_apply. Only the kind 3 of lime_graph_learning reads it.
// `scores` is empty or has one value for each word. In 注音, it is the share of the reading as a logarithm. In the other
// methods, it is 0, or -infinity for a word that is only in the list: the text gets it if the user selected it for this code.
struct LimeDeskInput
{
    const LimeDeskText* words;
    size_t count;
    const double* scores;
    size_t scoreCount;
    LimeDeskText key, value;
    size_t span;
    unsigned selected;
    int locked, punctuation, kind;
};
// `phonetic` is 1 for 注音 and 0 for another method. Add 2 if the caller knows that a sentence starts at the first unit:
// no text or a mark is directly before it. Without 2, an empty `before` means that the text before the units is unknown.
// Add 4 for menus with a fixed order: the phrases have the order of the supplied model, the characters have the order of their
// table, and learning moves no entry. A phrase that is only learned comes at the end, after the characters. Without 4, learning
// moves the entries.
struct LimeDeskBuffer { const LimeDeskInput* data; size_t count; LimeDeskText before; size_t cursor; int phonetic; };
typedef int (*LimeDeskVisitor)(void*, LimeDeskText, LimeDeskEntry);
struct LimeDeskSource
{
    LimeDeskModel* model;
    void* fixture;
    int (*lookup)(void*, LimeDeskText, LimeDeskEntry*);
    int (*scan)(void*, LimeDeskText, LimeDeskText, void*, LimeDeskVisitor);
};
// The rules of model.h for null pointers and lengths are also valid here. After a wrong argument, the result is 0, and that of
// lime_graph_first is 1. The visitors must not be null. `model`, `lookup` and `scan` of LimeDeskSource can be null.
LimeDeskGraph* lime_graph_new(void);
void lime_graph_free(LimeDeskGraph*);
double lime_graph_highest(double, double, double);
double lime_graph_fallback(const LimeDeskGraph*, size_t);
int lime_session_recalculate(LimeDeskGraph*, LimeDeskSource, LimeDeskBuffer, LimeDeskState*);
int lime_graph_build(LimeDeskGraph*, LimeDeskSource, LimeDeskBuffer, LimeDeskState*);
int lime_graph_extend(LimeDeskGraph*, LimeDeskSource, const LimeDeskInput*, LimeDeskState*);
int lime_graph_apply(const LimeDeskGraph*, void*, void (*)(void*, size_t, unsigned, int));
size_t lime_graph_first(const LimeDeskGraph*);
int lime_graph_menu(LimeDeskSource, LimeDeskBuffer, void*, int (*)(void*, LimeDeskText, size_t, const unsigned*, size_t, double));
int lime_graph_current_menu(const LimeDeskGraph*, LimeDeskBuffer, void*, int (*)(void*, LimeDeskText, size_t, const unsigned*, size_t, double));
// The records to learn. The third argument: 0 words, 1 choices by code, 2 one selection of the two-key
// mode at the cursor, 3 the phrases without a selection when the user sends the text of the two-key mode.
int lime_graph_learning(const LimeDeskGraph*, LimeDeskBuffer, int, void*, int (*)(void*, LimeDeskText, LimeDeskText));

typedef struct LimeDeskCell LimeDeskCell;
typedef struct LimeDeskMenuEntry LimeDeskMenuEntry;
typedef struct LimeDeskEditState LimeDeskEditState;
typedef struct LimeDeskRequest LimeDeskRequest;
struct LimeDeskCell
{
    LimeDeskText key, value;
    size_t count, span;
    unsigned selected, initial;
    int locked, end;
    int boundary; // A phrase boundary of the user follows this unit.
};
struct LimeDeskMenuEntry { size_t start; const unsigned* indices; size_t count; };
// front selects the cursor rules of the two-key mode. The cursor (size_t)-1 is then the place before
// the first unit, and Target is the unit after the cursor or the last unit.
struct LimeDeskEditState { size_t cursor, anchor; int phonetic, resetGraph, clearMenu, front; };
struct LimeDeskRequest
{
    LimeDeskEditState state;
    LimeDeskCell* cells;
    size_t count;
    const LimeDeskMenuEntry* menu;
    size_t menuCount;
};
// The largest buffer. A host can have a smaller limit.
enum { LimeDeskMaximumUnits = 64 };
// A new unit in a full buffer:
// 1. If the buffer has reached the limit of the host, the host calls Release with the size of the first phrase.
//    The size 0 means that the phrase ends at the first unit with `end`. The result is the number of units
//    that the host can send alone. The state then has the cursor in the rest of the text. The host uses this state
//    after the application accepts the release.
// 2. The result is (size_t)-1 if the first phrase is the complete text or if the insertion point is inside it.
//    Without `front`, the end of the phrase is also inside, because no cursor is before the first unit of the rest.
//    The state then does not change.
// 3. After this result, or if the application refuses to release the phrase, the host keeps the text and the cursor.
//    It inserts the unit, and the buffer grows up to MaximumUnits.
// 4. If the buffer already has MaximumUnits, the host also inserts the unit first. Then it sends the complete text.
//    If it sent the text before the insertion, the unit would go to the end. Caret gives the insertion point in the
//    text that the host sends.
typedef unsigned LimeDeskOperation;
enum { LimeDeskOperationMark, LimeDeskOperationInsert, LimeDeskOperationErase, LimeDeskOperationChoose, LimeDeskOperationHighlight, LimeDeskOperationLockPhrase, LimeDeskOperationRelease, LimeDeskOperationCaret, LimeDeskOperationTrailing, LimeDeskOperationMove, LimeDeskOperationSplit, LimeDeskOperationEraseNext, LimeDeskOperationBoundary, LimeDeskOperationTarget };
// The rules of model.h for null pointers and lengths are also valid here. After a wrong argument, the result of the first two
// functions is (size_t)-1, and lime_session_finish returns 0. The last two arguments of lime_session_slot are outputs, and both
// are necessary.
size_t lime_session_edit(LimeDeskRequest*, LimeDeskOperation, size_t);
size_t lime_session_slot(const LimeDeskText*, size_t, int, size_t, unsigned*, unsigned*);
size_t lime_session_context(LimeDeskText);
uint64_t lime_session_begin(void);
int lime_session_finish(uint64_t*, uint64_t, int);

#ifdef __cplusplus
}
#endif
