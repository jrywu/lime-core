#pragma once
#include <cstddef>

// Internal Windows ABI. Model owns one connection and has no lock. Only one thread at a time can use a Model, also for
// lime_model_close. Different threads can use different Models of the same file.
// Input strings and arrays stay valid until return. Lengths count UTF-16 units. A null pointer is permitted for a text or an
// array with the length 0, for the context of a callback, and where the comment says so. Each other null pointer and an impossible
// length make the call fail. The model then stays valid. The library cannot find another wrong pointer.
namespace LimeStore
{
struct Model;
struct Batch;
struct Text { const wchar_t* data; size_t size; };
struct Pair { Text context, word; };
struct Entry { double base; int uses, order; };
struct Row { Text word; Entry entry; };

extern "C" {
// The result is null after a failure. A path that is not valid UTF-16 is a failure too, also for lime_model_upgrade.
Model* lime_model_open(Text file, Text seed, int readOnly, int firstUse);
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
int lime_model_upgrade(Text file, Text seed);
void lime_model_close(Model*);
int lime_model_valid(Model*);
int lime_model_begin(Model*);
void lime_model_end(Model*);
int lime_model_lookup(Model*, Text context, Text word, Entry*);
Batch* lime_model_scan(Model*, Text context, Text head, int complete, const Row**, size_t*);
void lime_model_free_rows(Batch*);
// The generation of the last read. A restore and a table import change it. A graph of an earlier
// generation starts again at the next build.
int lime_model_generation(Model*);
// The write fails if the database has a different generation. The value -1 accepts each generation.
int lime_model_add(Model*, Text reading, Text word, int generation);
// The phrases that the user adds. Each Pair holds the key and the character of one unit. A new phrase has 2 to 8
// units with one character each, and at least one of them is a Chinese character. Only the key of another character can be empty.
// lime_learn.h of LIME says which characters are Chinese. Remove and state accept each phrase of the list, also
// a phrase of an earlier version with one unit or with punctuation. The library adds the prefix of the input method ("#d/", "#a/", "#e/", "#g/", "#c/"). A key that has a prefix
// keeps it. The host checks first if the field permits learning.
enum class PhraseMethod : int { Phonetic, Dayi, Array, DayiTwoKey, Other, Cangjie };
// Blocked: the user removed the phrase in LIME, with these or with other keys. 智慧選字 does not offer it, and an add takes the
// removal back. A mark of a later version gives this state too. Handle other values as Blocked. Reserved is the earlier name.
// In the two-key mode, a newer correction of the same keys replaces an added phrase. The phrase then has no effect
// until the user selects or adds it again. Its state stays Added, and the list has it.
enum class PhraseState : int { Failed = -1, None, Added, Blocked, Reserved = Blocked };
// Add and remove return the state before the change. Failed: a read-only database, a different generation,
// wrong units, or an error of SQLite. For the undo of an add, remove the phrase only if the old state was None.
// CountUse also counts one use of the text, as the automatic learning does. It counts only if the phrase was not
// added before. Give the same option to the undo, which then takes back this use.
enum class PhraseOption : int { None, CountUse };
PhraseState lime_model_phrase_add(Model*, PhraseMethod, const Pair* units, size_t count, PhraseOption, int generation);
// Take back the mark. The scores stay. The row goes away only if it has no score. This is the undo of an add, and it
// leaves no text and no record. So another device or a backup with the phrase brings it back. For a removal by the user that stays in each merge
// and in the sync, call lime_phrase_block of lime_phrases.h.
PhraseState lime_model_phrase_remove(Model*, PhraseMethod, const Pair* units, size_t count, PhraseOption,
    int generation);
PhraseState lime_model_phrase_state(Model*, PhraseMethod, const Pair* units, size_t count);
// List all added phrases, sorted by their keys. If the number of keys and characters differs, the phrase is one unit
// with all keys and the complete text. The keys have their prefixes, and the other functions accept
// these units again. The method is that of the first unit. LIME has more prefixes, for example "#cj5/". The method of
// such a phrase is Phonetic, and its keys show the prefix. Returns 0 after a failure. The visitor must not throw.
typedef void (*PhraseVisit)(void* context, PhraseMethod, PhraseState, const Pair* units, size_t count);
int lime_model_phrase_list(Model*, PhraseVisit, void* context);
// The first wordCount pairs are words without a context. A pair with the context "^#", the code of an input method, "/", and
// the keys is a selection from its list, for example "^#cj5/ab". "^#c/" is the short form for cj. It adds 1 to the selections of this row, in
// the same transaction. The selections move no row. They are for a phone with the same data.
int lime_model_learn(Model*, const Pair*, size_t count, size_t wordCount, int generation);
// The next words (聯想字): the texts that can follow the text before the cursor. lime_next.h of LIME has the same rules.
// The kinds are bits. Learned: the user used it before. Own: a pair of the host, or a pair that the user added in LIME.
// Completion: the end of the text and this text are one word. Following: this text is a word after the end of the text.
enum NextKind : int { NextLearned = 1, NextOwn = 2, NextCompletion = 4, NextFollowing = 8 };
// A pair of the host, for example of Phrase.cin. before is the number of characters of its first text, and uses can be 0.
struct NextPair { Text word; int before, uses; };
// before is the number of characters of the text that the result continues.
struct NextWord { Text text; int before, kind; };
// The complete list, the best result first. The callback runs one time if the call succeeds, also with the count 0. The texts
// are valid until it returns. It must not throw.
typedef void (*NextVisit)(void* context, const NextWord*, size_t count);
// text is the text before the cursor, in 繁體. The search uses at most 8 Chinese characters at its end. last is the number of
// characters of the last commit, or 0. Each text that the user used or added can come, for example a comma or OK after 卡拉. It can have a line
// break. Show it as a visible sign, and send the text as it is.
// limit is 1 to 1,000, or 0 for the complete list. A shorter list is always the start of the complete one. Returns 0 after a failure.
// Then use another list, and try again later.
int lime_model_next(Model*, Text text, int last, const NextPair* own, size_t count, int limit, NextVisit, void* context);
// The learning of the next words. The library has the rules, and a call that they do not count succeeds too. The host checks
// first if the field permits learning. Do not write these rows with lime_model_learn.
// The duty of the host: word and the last commit are texts that the user picked from a list of the host. Never give a text that the user
// typed letter by letter, and nothing from a password field. The library cannot see the difference.
// Typed: the user committed the word directly after the text before. The word gets one use after the last character, and one use
// after the last two characters. Each text of a list counts, for example OK, 3C, 1234, %, or an emoji. A text of punctuation and spaces
// only starts and ends no pair. Each text counts whole, also with a sign such as @ at its start, with a line break, and with each length. The result
// is 0 for a text that the file cannot keep: it has a NUL, half of a surrogate pair, U+FFFE, or U+FFFF, or it starts with U+FEFF. 智慧選字 does not use these pairs. This function
// does not know the last commit, so it counts nothing if before has no Chinese character at its end.
int lime_model_next_typed(Model*, Text before, Text word, int generation);
// Picked: the user picked a result from the list. Do not call it for the first result. characters and kind are the values before
// and kind of the result.
// With the kind 0, the word comes from another list, for example the one of an input method. It then counts as with
// lime_model_next_typed, and characters is the number of characters of the last commit, or 0 if the host does not know it. If before has
// no Chinese character at its end, the complete last commit is the first text of the pair, for example OK. lime_model_next with the
// same last finds this pair.
int lime_model_next_picked(Model*, Text before, int characters, Text word, int kind, int generation);
int lime_model_sync(Model*, Text head, const Text*, size_t count);
// Start a session for the functions of lime_emoji.h with the rows of the table emoji_data. The result is a LimeEmoji*. It does not
// need the model later, so the database can be closed. Close it with lime_emoji_close. The result is null if the table has no
// rows, and after an error. The function reads all rows, so do not call it in the thread of the user interface.
void* lime_model_emoji_open(Model*);
// The use of emoji in the table emoji_user. lime_emoji.h has the search. Seconds are the time since 1970.
// Count one more use. Returns 0 for a read-only database, a database without the table, or an error. Then nothing changes.
int lime_model_emoji_use(Model*, Text emoji, long long seconds);
// List the last used emoji, the last one first. Give them to lime_emoji_set_used. Returns 0 after a failure, and the visitor
// did not run. The visitor must not throw, and the text is valid until it returns.
typedef void (*EmojiUseVisit)(void* context, Text emoji, long long lastUsed);
int lime_model_emoji_recent(Model*, size_t limit, EmojiUseVisit, void* context);
// The scores of the characters, from the supplied model in the database. The result is a LimeScores* for lime_scores_order of lime_files.h.
// It does not need the model later, so the database can be closed. Close it with lime_scores_close. The result is null if the
// database has no model, and after an error. The function reads all words of the model one time, so keep the result.
void* lime_model_scores_open(Model*);
// The Dayi table. Each Pair holds the lowercase code and the word. The first "native" rows are the
// source rows, in source order. The generated shortcuts follow. The version starts with "dime-dayi-"
// and identifies the source text. The metadata holds titles and values for the im table.
// State: 1 ready, 0 missing or outdated, -1 a user table or an unavailable database.
int lime_model_dayi_state(Model*, Text version);
// The same result for the rule number N in "dime-dayi-N-", without the source text.
int lime_model_dayi_rule(Model*, unsigned int rule);
int lime_model_dayi_store(Model*, Text version, const Pair* metadata, size_t metadataCount,
    const Pair* rows, size_t count, size_t native);
// Search: 0 exact code, 1 exact code of a shortcut, 2 code pattern with * and ?, 3 word.
// Only search 1 returns shortcuts. The visitor must not throw or use the model.
// Returns 0 if the table is missing or has a different version. Then ignore the visited rows.
typedef void (*DayiVisit)(void* context, int id, Text code, Text word);
int lime_model_dayi_rows(Model*, Text version, int search, Text text, DayiVisit, void* context);
// The table cj of the supplied database. ready returns 1 if the table has rows. Codes are in lowercase.
int lime_model_cj_ready(Model*);
// Supplied: one code in the supplied order, for 智慧選字. Exact: one code in the same order, with all added rows.
// Codes: a pattern with * and ?, sorted by code. Pattern: the same, with the most common characters first.
// Word: the codes of a word, see TableSearch.
// A row with a basescore below 0 is an added row. In Codes, the added rows come last. Supplied leaves out an added row that
// 智慧選字 could prefer to another row of the code.
// The selections of the user move no row, also if the counts come from a phone.
// The visitor must not throw or use the model. Returns 0 after a failure.
enum class CangjieSearch : int { Supplied, Exact, Codes, Pattern, Word };
int lime_model_cj_rows(Model*, CangjieSearch, Text text, DayiVisit, void* context);
// The input methods with rows in this database, for example for a list in the settings.
// table: the name for the functions below. code: the name of the input method for the learning, the phrases, and 連打. The two are different
// only for a table of a LIME user that DIME keeps beside its own one, for example table "lime_cj5" and code "cj5".
// name, selkey, endkey, imkeys, and imkeynames are the values in `im`. missing has a bit for each value that the database does not have, and
// the text is empty then. A missing value never hides a table. longest: the number of keys of the longest code, also of a phrase.
// ready: 0 while an upgrade fills the table. The helper tables are not in the list, for example array_ext_b, array_phrase, or related.
enum MissingValue : int { MissingName = 1, MissingSelkey = 2, MissingEndkey = 4, MissingImkeys = 8, MissingImkeynames = 16 };
struct InputTable { Text table, code, name, selkey, endkey, imkeys, imkeynames; int missing, rows, longest, ready; };
typedef void (*InputTableVisit)(void* context, const InputTable*);
// The function only reads. Returns 0 after a failure. The visitor runs after the search, so it can use the model. The texts are valid until
// it returns. It must not throw.
int lime_model_tables(Model*, InputTableVisit, void* context);
// The input tables. A name is one of the tables of LIME ("array", "phonetic", ...), "array40", or one of the tables with
// places: "array_ext_b", "array_ext_cd", "array_ext_ej", "array_shortcode", "array_special", "array_phrase",
// "phonetic_symbol". Use array_phrase only for 行列. lime_model_tables gives more names.
// Table: the supplied order. Entered: the order of the rows only. A selection of the user moves no row. The numbers 1 and 2
// were the orders of a phone. They are now a wrong argument.
enum class TableOrder : int { Table = 0, Entered = 3 };
// supplied: a table of the user with the same name counts as missing.
struct TableSource { Text name; TableOrder order; int supplied; };
// Exact: one code. Toneless: one code without its tones. Codes: a pattern with * and ?, sorted by code. Pattern: the same,
// in the order of the table. Word: the codes of a word. Beginning: the longer codes with this start.
// Word is for the reverse lookup of a word. The host shows the codes with the names of the keys, and a key without a name shows
// itself. A code with a key without a name is left out if the word has another code. A digit does not need a name. The names
// are imkeys and imkeynames in `im`, or the letters a to z for the tables of 倉頡. If the names are not known, all codes stay.
enum class TableSearch : int { Exact, Toneless, Codes, Pattern, Word, Beginning };
// table is the place in the list of the call. text is 0. place counts the rows of a code from 1, or it is 0 in a table
// without places. An empty place of array_shortcode has the word U+2394. score has the selections of the user in the list of this code
// (ngram.userscore with the context "@#table/code"), and base the order.
struct TableRow { size_t table, text; int id, place, score, base; Text code, word; };
// Return 0 to stop. The visitor must not throw or use the model.
typedef int (*TableVisit)(void* context, const TableRow*);
// Missing: a table does not exist, has no rows, or an upgrade fills it now. Failed: a wrong argument, or a busy or damaged
// database. In both cases, ignore the visited rows, use another source, and try again later.
enum class TableState : int { Failed = -1, Missing, Complete };
// Visit the rows of the first table, then the rows of the second one. Codes are in lowercase. Without a visitor, the
// function gives only the state.
TableState lime_model_table_rows(Model*, const TableSource*, size_t count, TableSearch, Text text, TableVisit,
    void* context);
// Give one value of a table in `im`, such as "imkeys" or "imkeynames", to the visitor. Returns 1, or 0 if the table does not
// have this value, or -1 after a failure.
int lime_model_table_info(Model*, Text name, Text title, void (*visit)(void* context, Text value), void* context);
// The Dayi 二碼模式. docs/LIME_CORE_DAYI2.md defines the behavior.
typedef void (*DayiWord)(void* context, Text word);
// The characters of a two-key code from the column code3r. Returns 0 if the table does not have this
// rule or a newer rule.
int lime_model_dayi2_rows(Model*, unsigned int rule, Text code, DayiWord, void* context);
// The same search for rows in memory. The rows are in source order. Each Pair holds the code and the word.
struct DayiTwoKeyTable;
DayiTwoKeyTable* lime_dayi2_table(const Pair* rows, size_t count);
void lime_dayi2_table_free(DayiTwoKeyTable*);
void lime_dayi2_table_rows(const DayiTwoKeyTable*, Text code, DayiWord, void* context);
// The mark of a two-key code, or 0. It is before the characters.
unsigned int lime_dayi2_mark(Text code);
// open is the first key of an incomplete code, or 0. page is the number of visible candidates.
// opened means that Down opened the list. live is the setting 即時選字.
struct TwoKeyState { unsigned int open; int text; unsigned int page; int opened, live; };
enum class TwoKey : int
{
    Char, Keypad, Enter, Escape, Backspace, Delete, Home, End, Left, Right, Up, Down, Tab,
    Typed // Another key of the numeric keypad. It is never a code key or a selection key.
};
enum class TwoKeyActionKind : int
{
    Pass, Nothing, Beep, Open, Convert, ConvertOne, Insert, Send, ClearCode, DeleteBefore, DeleteAt,
    Move, Boundary, Select, NextPage, PreviousPage, ShowList, HideList
};
struct TwoKeyAction { TwoKeyActionKind kind; unsigned int value; };
TwoKeyAction lime_dayi2_key(TwoKeyState, TwoKey, unsigned int value);
#ifdef LIME_UNIT_TESTING
int lime_model_clear(Model*);
int lime_model_number(Model*, const char* sql);
#endif
}
}
