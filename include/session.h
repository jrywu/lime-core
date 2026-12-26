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
// The largest buffer. A host can have a smaller limit.
constexpr size_t MaximumUnits = 64;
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
enum class Operation : unsigned
{
    Mark, Insert, Erase, Choose, Highlight, LockPhrase, Release, Caret, Trailing, Move, Split,
    EraseNext, Boundary, Target
};
// The rules of model.h for null pointers and lengths are also valid here. After a wrong argument, the result of the first two
// functions is (size_t)-1, and lime_session_finish returns 0. The last two arguments of lime_session_slot are outputs, and both
// are necessary.
extern "C" {
size_t lime_session_edit(Request*, Operation, size_t);
size_t lime_session_slot(const Text*, size_t, int, size_t, unsigned*, unsigned*);
size_t lime_session_context(Text);
uint64_t lime_session_begin();
int lime_session_finish(uint64_t*, uint64_t, int);
}
}
