#include <windows.h>
#include <algorithm>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <iterator>
#include <string>
#include <vector>
#include "../include/lime_core.h"
// A bridging header of LIME can include all of them.
#include "../include/lime_emoji.h"
#include "../include/lime_ld.h"
#include "../include/lime_next.h"
#include "../include/lime_pairs.h"
#include "../include/lime_phrases.h"
#include "../include/lime_text.h"

#define CHECK(expr) do { if (!(expr)) { std::fprintf(stderr, "Line %d failed: %s\n", __LINE__, #expr); return 1; } } while (0)

// src/ld_ffi/tests.rs has the same numbers for Rust. It tells what to do if they change.
static_assert(sizeof(void*) != 8 || (sizeof(LimeLdOptions) == 64 && sizeof(LimeLdTable) == 56 && sizeof(LimeLdResult) == 64
    && sizeof(LimeLdRow) == 48));

template<class T>
T resolve(HMODULE library, const char* name)
{
    FARPROC address = GetProcAddress(library, name);
    T function;
    static_assert(sizeof(function) == sizeof(address));
    std::memcpy(&function, &address, sizeof(function));
    return function;
}

// The emoji of a list, one after another
void collect(void* context, const LimeEmojiRow* rows, size_t count)
{
    for (size_t i = 0; i < count; ++i)
        static_cast<std::string*>(context)->append(rows[i].emoji.data, rows[i].emoji.size);
}

// The device of this test has no flags.
int32_t can_show(void*, const LimeEmojiRow* row)
{
    return row->group != 8;
}

int main()
{
    std::ifstream file("src/emoji/emoji.bin", std::ios::binary);
    std::vector<char> emoji{std::istreambuf_iterator<char>(file), {}};
    CHECK(!emoji.empty());
    for (int cycle = 0; cycle < 32; ++cycle) {
        HMODULE library = LoadLibraryW(L"lime_core.dll");
        CHECK(library);
        auto version = resolve<decltype(&lime_core_version)>(library, "lime_core_version");
        CHECK(version && version() == LIME_CORE_VERSION);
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

        auto words = resolve<decltype(&lime_han_convert_words)>(library, "lime_han_convert_words");
        auto words16 = resolve<decltype(&lime_han_convert_words_utf16)>(library, "lime_han_convert_words_utf16");
        CHECK(words && words16);
        // 头发 gives 頭髮. The single characters give 頭發.
        const char hair[] = "\xe5\xa4\xb4\xe5\x8f\x91";
        result = words(LIME_HAN_TO_TRADITIONAL, {hair, 6}, bytes, 10, &length);
        CHECK(result.code == LIME_OK && length == 6 && !std::memcmp(bytes, "\xe9\xa0\xad\xe9\xab\xae", 6));
        result = convert(LIME_HAN_TO_TRADITIONAL, {hair, 6}, bytes, 10, &length);
        CHECK(result.code == LIME_OK && length == 6 && !std::memcmp(bytes, "\xe9\xa0\xad\xe7\x99\xbc", 6));
        const uint16_t hair16[] = {0x5934, 0x53d1};
        result = words16(LIME_HAN_TO_TRADITIONAL, hair16, 2, units, 4, &length);
        CHECK(result.code == LIME_OK && length == 2 && units[0] == 0x982d && units[1] == 0x9aee);

        auto open = resolve<decltype(&lime_emoji_open)>(library, "lime_emoji_open");
        auto filter = resolve<decltype(&lime_emoji_filter)>(library, "lime_emoji_filter");
        auto set_used = resolve<decltype(&lime_emoji_set_used)>(library, "lime_emoji_set_used");
        auto search = resolve<decltype(&lime_emoji_search)>(library, "lime_emoji_search");
        auto recent = resolve<decltype(&lime_emoji_recent)>(library, "lime_emoji_recent");
        auto group = resolve<decltype(&lime_emoji_group)>(library, "lime_emoji_group");
        auto close = resolve<decltype(&lime_emoji_close)>(library, "lime_emoji_close");
        CHECK(open && filter && set_used && search && recent && group && close);
        const auto data = reinterpret_cast<const uint8_t*>(emoji.data());
        LimeEmoji* session = nullptr;
        CHECK(open(data, emoji.size() - 1, &session).code == LIME_DAMAGED && !session);
        CHECK(open(data, emoji.size(), &session).code == LIME_OK && session);
        // 飛機 finds the airplane, which has U+FE0F.
        const LimeUtf8 airplane{"\xe9\xa3\x9b\xe6\xa9\x9f", 6};
        const std::string plane = "\xe2\x9c\x88\xef\xb8\x8f", flag = "\xf0\x9f\x8f\x81";
        std::string found;
        CHECK(search(session, LIME_EMOJI_PANEL, airplane, 8, collect, &found).code == LIME_OK);
        CHECK(found.find(plane) != std::string::npos);
        const LimeEmojiUse used[] = {{{flag.data(), flag.size()}, 5}, {{plane.data(), plane.size()}, 9}};
        CHECK(set_used(session, used, 2).code == LIME_OK);
        found.clear();
        CHECK(recent(session, SIZE_MAX, collect, &found).code == LIME_OK && found == plane + flag);
        CHECK(filter(session, can_show, nullptr).code == LIME_OK);
        found.clear();
        CHECK(recent(session, SIZE_MAX, collect, &found).code == LIME_OK && found == plane);
        found.clear();
        CHECK(group(session, 8, collect, &found).code == LIME_OK && found.empty());
        CHECK(group(session, 0, collect, &found).code == LIME_OK && !found.empty());
        CHECK(group(session, 9, collect, &found).code == LIME_ARGUMENT);
        CHECK(close(session).code == LIME_OK);
        CHECK(FreeLibrary(library));
    }
    std::puts("Passed 32 library load and unload cycles.");
}
