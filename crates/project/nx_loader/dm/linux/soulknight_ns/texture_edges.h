/* Only cache the two partial host pages after exact equality with an
 * immutable CPU baseline. A full-page multiple needs one page for both.
 * Renderer-owned, bounded across all textures, no reference into guest RAM. */
#pragma once
#include <stdint.h>
#include <string.h>

enum { SOUL_EDGE_BYTES=4096, SOUL_EDGE_COUNT=4 };
typedef struct {
    uint64_t incarnation,version,pool,registration,stamp;
    uint8_t bytes[SOUL_EDGE_BYTES];
} SoulTextureEdges;
typedef struct {
    SoulTextureEdges slot[SOUL_EDGE_COUNT];
    unsigned next;
    uint64_t hits;
} SoulEdgeCache;

static inline int soul_edge_eligible(const void *mem,size_t size) {
    return size>=2*SOUL_EDGE_BYTES && !(size%SOUL_EDGE_BYTES) &&
        (uintptr_t)mem%SOUL_EDGE_BYTES;
}

static inline void soul_edge_copy(SoulTextureEdges *entry,const uint8_t *snapshot,size_t size,size_t tail) {
    size_t head=SOUL_EDGE_BYTES-tail;
    memcpy(entry->bytes,snapshot,head);
    memcpy(entry->bytes+head,snapshot+size-tail,tail);
}

static inline int soul_edge_equal(const SoulTextureEdges *entry,const uint8_t *mem,size_t size,size_t tail) {
    size_t head=SOUL_EDGE_BYTES-tail;
    return !memcmp(entry->bytes,mem,head)&&!memcmp(entry->bytes+head,mem+size-tail,tail);
}
