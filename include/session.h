#pragma once
#include "model.h"
#include <cstdint>

namespace LimeStore
{
struct Cell
{
    Text key, value;
    size_t count, span;
    unsigned selected, initial;
    int locked, end;
    int boundary; // A phrase boundary of the user follows this unit.
};
struct MenuEntry { size_t start; const unsigned* indices; size_t count; };
// front selects the cursor rules of the two-key mode. The cursor (size_t)-1 is then the place before
// the first unit, and Target is the unit after the cursor or the last unit.
struct EditState { size_t cursor, anchor; int phonetic, resetGraph, clearMenu, front; };
struct Request
{
    EditState state;
    Cell* cells;
    size_t count;
    const MenuEntry* menu;
    size_t menuCount;
};
enum class Operation : unsigned
{
    Mark, Insert, Erase, Choose, Highlight, LockPhrase, Release, Caret, Trailing, Move, Split,
    EraseNext, Boundary, Target
};
extern "C" {
size_t lime_session_edit(Request*, Operation, size_t);
size_t lime_session_slot(const Text*, size_t, int, size_t, unsigned*, unsigned*);
size_t lime_session_context(Text);
uint64_t lime_session_begin();
int lime_session_finish(uint64_t*, uint64_t, int);
}
}
