#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    LIME_TEXT_OK = 0,             // LIME_OK is in lime_files.h.
    LIME_INVALID_ARGUMENT = 1,
    LIME_INVALID_HANDLE = 2,
    LIME_INVALID_UTF16 = 3,
    LIME_BUFFER_TOO_SMALL = 4,
    LIME_INTERNAL_ERROR = 5
};

// Test interface. Handles expire on release or library unload.
// Callers own all input and output buffers. Lengths count UTF-16 code units.
typedef uint64_t LimeHandle;
int32_t lime_text_create(LimeHandle* handle);
int32_t lime_text_release(LimeHandle handle);
int32_t lime_text_append(LimeHandle handle, const uint16_t* text, size_t length, size_t* end_offset);
// The output contains no terminator. Pass NULL and zero to query the required length.
int32_t lime_text_copy(LimeHandle handle, uint16_t* output, size_t capacity, size_t* required);

#ifdef __cplusplus
}
#endif
