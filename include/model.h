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
int lime_model_add(Model*, Text reading, Text word);
int lime_model_learn(Model*, const Pair*, size_t count, size_t wordCount);
int lime_model_sync(Model*, Text head, const Text*, size_t count);
#ifdef LIME_UNIT_TESTING
int lime_model_clear(Model*);
int lime_model_number(Model*, const char* sql);
#endif
}
}
