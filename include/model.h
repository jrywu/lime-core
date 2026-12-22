#pragma once

// Internal Windows ABI. Model owns one connection and serializes access.
// Input strings and arrays stay valid until return. Lengths count UTF-16 units.
namespace LimeStore
{
struct Model;
struct Batch;
struct Text { const wchar_t* data; size_t size; };
struct Pair { Text context, word; };
struct Entry { double base; int uses, order; };
struct Row { Text word; Entry entry; };

extern "C" {
Model* lime_model_open(Text file, Text seed, int readOnly, int firstUse);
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
int lime_model_learn(Model*, const Pair*, size_t count, size_t wordCount, int generation);
int lime_model_sync(Model*, Text head, const Text*, size_t count);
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
#ifdef LIME_UNIT_TESTING
int lime_model_clear(Model*);
int lime_model_number(Model*, const char* sql);
#endif
}
}
