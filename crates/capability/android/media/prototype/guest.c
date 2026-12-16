// Freestanding AArch64 guest facade. A real named ELF handles dlopen/dlsym,
// including the NDK's data globals. No host file paths or linker are exposed.
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <sys/types.h>
typedef struct Format Format;
typedef struct Extractor Extractor;
typedef struct Codec Codec;
typedef struct Info Info;
typedef struct Source Source;
#include "keys.h"
extern uintptr_t rudroid_media_lookup(const char *);
#define API(type,name,args,call,fail) \
    type name args { \
        type (*target) args=(type (*) args)rudroid_media_lookup(#name); \
        return target?target call:fail; \
    }
#include "api.h"
