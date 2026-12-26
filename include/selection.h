#pragma once
#include "model.h"

namespace LimeStore
{
struct Graph;
struct State { size_t count, fixed, skipped; };
// The two low bits of kind: 1 short code, 2 symbol. Bit 4 is a phrase boundary after the unit.
// Bit 8 is a two-key code of Dayi. The scores order its characters. Bit 16 is the end of a phrase of the result:
// `end` of the last lime_graph_apply. Only the kind 3 of lime_graph_learning reads it.
// `scores` is empty or has one value for each word. In 注音, it is the share of the reading as a logarithm. In the other
// methods, it is 0, or -infinity for a word that is only in the list: the text gets it if the user selected it for this code.
struct Input
{
    const Text* words;
    size_t count;
    const double* scores;
    size_t scoreCount;
    Text key, value;
    size_t span;
    unsigned selected;
    int locked, punctuation, kind;
};
// `phonetic` is 1 for 注音 and 0 for another method. Add 2 if the caller knows that a sentence starts at the first unit:
// no text or a mark is directly before it. Without 2, an empty `before` means that the text before the units is unknown.
// Add 4 for menus with a fixed order: the phrases have the order of the supplied model, the characters have the order of their
// table, and learning moves no entry. A phrase that is only learned comes at the end, after the characters. Without 4, learning
// moves the entries.
struct Buffer { const Input* data; size_t count; Text before; size_t cursor; int phonetic; };
using Visitor = int (*)(void*, Text, Entry);
struct Source
{
    Model* model;
    void* fixture;
    int (*lookup)(void*, Text, Entry*);
    int (*scan)(void*, Text, Text, void*, Visitor);
};
// The rules of model.h for null pointers and lengths are also valid here. After a wrong argument, the result is 0, and that of
// lime_graph_first is 1. The visitors must not be null. `model`, `lookup` and `scan` of Source can be null.
extern "C" {
Graph* lime_graph_new();
void lime_graph_free(Graph*);
double lime_graph_highest(double, double, double);
double lime_graph_fallback(const Graph*, size_t);
int lime_session_recalculate(Graph*, Source, Buffer, State*);
int lime_graph_build(Graph*, Source, Buffer, State*);
int lime_graph_extend(Graph*, Source, const Input*, State*);
int lime_graph_apply(const Graph*, void*, void (*)(void*, size_t, unsigned, int));
size_t lime_graph_first(const Graph*);
int lime_graph_menu(Source, Buffer, void*, int (*)(void*, Text, size_t, const unsigned*, size_t, double));
int lime_graph_current_menu(const Graph*, Buffer, void*, int (*)(void*, Text, size_t, const unsigned*, size_t, double));
// The records to learn. The third argument: 0 words, 1 choices by code, 2 one selection of the two-key
// mode at the cursor, 3 the phrases without a selection when the user sends the text of the two-key mode.
int lime_graph_learning(const Graph*, Buffer, int, void*, int (*)(void*, Text, Text));
}
}
