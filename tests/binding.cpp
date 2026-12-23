#include <windows.h>
#include <algorithm>
#include <cstdio>
#include <cstring>
#include "../include/lime_core.h"
// A bridging header of LIME can include all of them.
#include "../include/lime_phrases.h"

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
        CHECK(FreeLibrary(library));
    }
    std::puts("Passed 32 library load and unload cycles.");
}
