#include <windows.h>
#include <algorithm>
#include <cstdio>
#include <cstring>
#include "../include/lime_core.h"
// A bridging header of LIME can include all of them.
#include "../include/lime_phrases.h"
#include "../include/lime_text.h"

#define CHECK(expr) do { if (!(expr)) { std::fprintf(stderr, "Line %d failed: %s\n", __LINE__, #expr); return 1; } } while (0)

template<class T>
T resolve(HMODULE library, const char* name)
{
    FARPROC address = GetProcAddress(library, name);
    T function;
    static_assert(sizeof(function) == sizeof(address));
    std::memcpy(&function, &address, sizeof(function));
    return function;
}

int main()
{
    for (int cycle = 0; cycle < 32; ++cycle) {
        HMODULE library = LoadLibraryW(L"lime_core.dll");
        CHECK(library);
        auto create = resolve<decltype(&lime_text_create)>(library, "lime_text_create");
        auto append = resolve<decltype(&lime_text_append)>(library, "lime_text_append");
        auto copy = resolve<decltype(&lime_text_copy)>(library, "lime_text_copy");
        auto release = resolve<decltype(&lime_text_release)>(library, "lime_text_release");
        CHECK(create && append && copy && release);

        LimeHandle a = 0, b = 0;
        size_t length = 0;
        CHECK(create(nullptr) == LIME_INVALID_ARGUMENT);
        CHECK(create(&a) == LIME_TEXT_OK && a);
        CHECK(create(&b) == LIME_TEXT_OK && b && a != b);
        uint16_t text[] = {0x5929, 0xd840, 0xdc00, 0x6c23, 0x8c61};
        CHECK(append(a, nullptr, 1, &length) == LIME_INVALID_ARGUMENT);
        CHECK(append(a, text, 1, &length) == LIME_TEXT_OK && length == 1);
        CHECK(append(a, text + 1, 1, &length) == LIME_INVALID_UTF16);
        CHECK(append(a, text + 1, 2, &length) == LIME_TEXT_OK && length == 3);
        CHECK(append(a, text + 3, 2, &length) == LIME_TEXT_OK && length == 5);
        CHECK(copy(b, nullptr, 0, &length) == LIME_TEXT_OK && length == 0);
        CHECK(copy(a, nullptr, 0, &length) == LIME_BUFFER_TOO_SMALL && length == 5);
        uint16_t output[6] = {};
        CHECK(copy(a, output, 4, &length) == LIME_BUFFER_TOO_SMALL && output[0] == 0);
        text[0] = 0;
        CHECK(copy(a, output, 5, &length) == LIME_TEXT_OK && length == 5);
        text[0] = 0x5929;
        CHECK(std::equal(text, text + 5, output));
        CHECK(release(a) == LIME_TEXT_OK);
        CHECK(release(a) == LIME_INVALID_HANDLE);
        CHECK(create(&a) == LIME_TEXT_OK);
        CHECK(release(a) == LIME_TEXT_OK);
        CHECK(release(b) == LIME_TEXT_OK);

        auto convert = resolve<decltype(&lime_han_convert)>(library, "lime_han_convert");
        auto convert16 = resolve<decltype(&lime_han_convert_utf16)>(library, "lime_han_convert_utf16");
        CHECK(convert && convert16);
        // 發展, then an emoji. Both sizes do not change.
        const char han[] = "\xe7\x99\xbc\xe5\xb1\x95\xf0\x9f\x91\x8d", simplified[] = "\xe5\x8f\x91\xe5\xb1\x95\xf0\x9f\x91\x8d";
        char bytes[11] = {};
        LimeResult result = convert(LIME_HAN_TO_SIMPLIFIED, {han, 10}, nullptr, 0, &length);
        CHECK(result.code == LIME_ARGUMENT && length == 10);
        result = convert(LIME_HAN_TO_SIMPLIFIED, {han, 10}, bytes, 9, &length);
        CHECK(result.code == LIME_ARGUMENT && length == 10 && bytes[0] == 0);
        result = convert(LIME_HAN_TO_SIMPLIFIED, {han, 10}, bytes, 10, &length);
        CHECK(result.code == LIME_OK && length == 10 && !std::strcmp(bytes, simplified));
        result = convert(LIME_HAN_TO_TRADITIONAL, {simplified, 10}, bytes, 10, &length);
        CHECK(result.code == LIME_OK && length == 10 && !std::strcmp(bytes, han));
        result = convert(LIME_HAN_TO_SIMPLIFIED, {han, 5}, bytes, 10, &length);
        CHECK(result.code == LIME_ARGUMENT && length == 0 && !std::strcmp(bytes, han));

        const uint16_t wide[] = {0x767c, 0x5c55, 0xd83d, 0xdc4d}, wide_simplified[] = {0x53d1, 0x5c55, 0xd83d, 0xdc4d};
        uint16_t units[4] = {};
        result = convert16(LIME_HAN_TO_SIMPLIFIED, wide, 4, units, 3, &length);
        CHECK(result.code == LIME_ARGUMENT && length == 4 && units[0] == 0);
        result = convert16(LIME_HAN_TO_SIMPLIFIED, wide, 4, units, 4, &length);
        CHECK(result.code == LIME_OK && length == 4 && std::equal(units, units + 4, wide_simplified));
        result = convert16(LIME_HAN_TO_SIMPLIFIED, wide, 3, units, 4, &length);
        CHECK(result.code == LIME_ARGUMENT && length == 0);
        CHECK(FreeLibrary(library));
    }
    std::puts("Passed 32 library load and unload cycles.");
}
