// INPUT:  Explicit test-only meminfo path and GNU linker's wrapped fopen.
// OUTPUT:  The real guard and shared Rust reader run against selected counters.
// POS:    Never linked into NX or a Unity production kit.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
FILE *__real_fopen(const char *, const char *);
FILE *__wrap_fopen(const char *path, const char *mode) {
    return __real_fopen(strcmp(path, "/proc/meminfo") ? path : getenv("FIXTURE_MEMINFO"), mode);
}
