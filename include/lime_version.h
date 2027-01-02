#ifndef LIME_VERSION_H
#define LIME_VERSION_H
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The build writes lime_build.h (docs/BUILD_NUMBER.md). Build the library before you compile with this header. It has:
 *     LIME_CORE_VERSION       major * 10000000 + minor * 100000 + number. 900559 is version 0.9.559.
 *     LIME_CORE_VERSION_TEXT  "major.minor.number"
 *     LIME_CORE_COMMIT        the Git commit, or "unknown"
 * The number is the count of Git commits, so each commit gives another version. */
#include "lime_build.h"

/* The version of the library, in the same form. Each build has this function, and it cannot fail.
 *
 * A host MUST compare the two numbers one time when it starts, before each other call:
 *     if (lime_core_version() != LIME_CORE_VERSION) { ... do not use the library ... }
 * A structure or a callback can change between two versions. With different numbers, the library or the host can then read
 * a wrong address. The numbers must be equal, so a newer library is an error too.
 * The versions up to 0.7.0 do not have this function. A host that loads the library with GetProcAddress or dlsym must
 * treat a missing function as another version.
 *
 * Two builds of the same commit have the same number, also if one has changes without a commit. */
int32_t lime_core_version(void);

#ifdef __cplusplus
}
#endif
#endif
