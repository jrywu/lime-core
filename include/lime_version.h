#ifndef LIME_VERSION_H
#define LIME_VERSION_H
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The version of these headers: major * 10000 + minor * 100 + patch. 807 is version 0.8.7. */
#define LIME_CORE_VERSION 807

/* The version of the library, in the same form. Each build has this function, and it cannot fail.
 *
 * A host MUST compare the two numbers one time when it starts, before each other call:
 *     if (lime_core_version() != LIME_CORE_VERSION) { ... do not use the library ... }
 * A structure or a callback can change between two versions. With different numbers, the library or the host can then read
 * a wrong address. The numbers must be equal, so a newer library is an error too.
 * The versions up to 0.7.0 do not have this function. A host that loads the library with GetProcAddress or dlsym must
 * treat a missing function as another version.
 *
 * For a change of lime-core: a new field, another size of a structure, or another meaning of a number needs a new version,
 * also before a release. */
int32_t lime_core_version(void);

#ifdef __cplusplus
}
#endif
#endif
