// INPUT: A bounded array of guest memory intervals and their mapping kind.
// OUTPUT: Overflow-safe lookup, insertion, coalescing and physical split rules.
// POS: SVC bookkeeping helper; no host mapping or guest access happens here.
#pragma once
#include <stdint.h>
#include <stddef.h>
#include <string.h>

enum { DM_MAP_KIND_STACK = 1, DM_MAP_KIND_PHYSICAL = 2 };

typedef struct {
    uint64_t base, size, src;
    uint32_t state, kind;
} DmMapEntry;

static inline int dm_map_range_valid(uint64_t base, uint64_t size) {
    return size && base <= UINT64_MAX - size;
}

static inline int dm_map_contains(uint64_t outer_base, uint64_t outer_size,
                                  uint64_t base, uint64_t size) {
    if (!dm_map_range_valid(outer_base, outer_size) || !dm_map_range_valid(base, size)) return 0;
    return base >= outer_base && size <= outer_size && base - outer_base <= outer_size - size;
}

static inline int dm_map_overlaps(uint64_t a_base, uint64_t a_size,
                                  uint64_t b_base, uint64_t b_size) {
    if (!dm_map_range_valid(a_base, a_size) || !dm_map_range_valid(b_base, b_size)) return 0;
    return a_base <= b_base ? b_base - a_base < a_size : a_base - b_base < b_size;
}

static inline int dm_map_find_overlap(const DmMapEntry *map, int count,
                                      uint64_t base, uint64_t size) {
    if (!dm_map_range_valid(base, size)) return -1;
    for (int i = 0; i < count; i++)
        if (dm_map_overlaps(base, size, map[i].base, map[i].size)) return i;
    return -1;
}

static inline int dm_map_find_covering(const DmMapEntry *map, int count,
                                       uint64_t base, uint64_t size, uint32_t kind) {
    int found = -1;
    for (int i = 0; i < count; i++) {
        if (map[i].kind != kind || !dm_map_contains(map[i].base, map[i].size, base, size)) continue;
        if (found >= 0) return -1;
        found = i;
    }
    return found;
}

static inline int dm_map_find_exact(const DmMapEntry *map, int count,
                                    uint64_t base, uint64_t size, uint64_t src, uint32_t kind) {
    for (int i = 0; i < count; i++)
        if (map[i].base == base && map[i].size == size && map[i].src == src && map[i].kind == kind)
            return i;
    return -1;
}

static inline int dm_map_exact_insert_ready(const DmMapEntry *map, int count, int capacity,
                                            uint64_t base, uint64_t size) {
    return dm_map_range_valid(base, size) && count < capacity &&
           dm_map_find_overlap(map, count, base, size) < 0;
}

static inline void dm_map_remove_at(DmMapEntry *map, int *count, int index) {
    memmove(map + index, map + index + 1, (size_t)(*count - index - 1) * sizeof *map);
    (*count)--;
}

static inline int dm_map_insert_exact(DmMapEntry *map, int *count, int capacity,
                                      uint64_t base, uint64_t size, uint64_t src,
                                      uint32_t state, uint32_t kind) {
    if (!dm_map_exact_insert_ready(map, *count, capacity, base, size)) return -1;
    int position = 0;
    while (position < *count && map[position].base < base) position++;
    memmove(map + position + 1, map + position,
            (size_t)(*count - position) * sizeof *map);
    map[position] = (DmMapEntry){base, size, src, state, kind};
    (*count)++;
    return 0;
}

/* Physical alias ranges have no source identity. Adjacent ranges with the same
 * state are one guest span, so keep them as one record. Stack MapMemory ranges
 * deliberately remain separate because UnmapMemory matches source and size. */
static inline int dm_map_physical_span(const DmMapEntry *map, int count,
                                       uint64_t base, uint64_t size, uint32_t state,
                                       uint64_t *span_base, uint64_t *span_end) {
    if (!dm_map_range_valid(base, size)) return 0;
    uint64_t end = base + size;
    int changed;
    do {
        changed = 0;
        for (int i = 0; i < count; i++) {
            if (map[i].kind != DM_MAP_KIND_PHYSICAL || map[i].state != state) continue;
            if (!dm_map_range_valid(map[i].base, map[i].size)) continue;
            uint64_t entry_end = map[i].base + map[i].size;
            if (entry_end >= base && map[i].base <= end) {
                if (map[i].base < base) { base = map[i].base; changed = 1; }
                if (entry_end > end) { end = entry_end; changed = 1; }
            }
        }
    } while (changed);
    *span_base = base;
    *span_end = end;
    return 1;
}

static inline int dm_map_physical_insert_ready(const DmMapEntry *map, int count, int capacity,
                                               uint64_t base, uint64_t size, uint32_t state) {
    if (!dm_map_range_valid(base, size)) return 0;
    for (int i = 0; i < count; i++)
        if (dm_map_overlaps(base, size, map[i].base, map[i].size) &&
            (map[i].kind != DM_MAP_KIND_PHYSICAL || map[i].state != state)) return 0;
    uint64_t span_base, span_end;
    if (!dm_map_physical_span(map, count, base, size, state, &span_base, &span_end)) return 0;
    int merged = 0;
    for (int i = 0; i < count; i++) {
        if (map[i].kind != DM_MAP_KIND_PHYSICAL || map[i].state != state) continue;
        if (!dm_map_range_valid(map[i].base, map[i].size)) continue;
        if (map[i].base >= span_base && map[i].base + map[i].size <= span_end) merged++;
    }
    return count - merged + 1 <= capacity;
}

static inline int dm_map_insert_physical(DmMapEntry *map, int *count, int capacity,
                                         uint64_t base, uint64_t size, uint32_t state) {
    if (!dm_map_physical_insert_ready(map, *count, capacity, base, size, state)) return -1;
    uint64_t span_base, span_end;
    if (!dm_map_physical_span(map, *count, base, size, state, &span_base, &span_end)) return -1;
    for (int i = 0; i < *count;) {
        if (map[i].kind == DM_MAP_KIND_PHYSICAL && map[i].state == state &&
            dm_map_range_valid(map[i].base, map[i].size) &&
            map[i].base >= span_base && map[i].base + map[i].size <= span_end) {
            dm_map_remove_at(map, count, i);
        } else {
            i++;
        }
    }
    return dm_map_insert_exact(map, count, capacity, span_base, span_end - span_base,
                               0, state, DM_MAP_KIND_PHYSICAL);
}

/* Physical commits/uncommits are idempotent over Normal/Free spans. Unlike
 * MapMemory, they need not match one original allocation or avoid free holes. */
static inline int dm_map_remove_physical_ready(const DmMapEntry *map, int count, int capacity,
                                               uint64_t base, uint64_t size) {
    if (!dm_map_range_valid(base, size)) return 0;
    int needed = count;
    uint64_t end = base + size;
    for (int i = 0; i < count; i++) {
        const DmMapEntry *entry = &map[i];
        if (!dm_map_overlaps(base, size, entry->base, entry->size)) continue;
        if (entry->kind != DM_MAP_KIND_PHYSICAL) return 0;
        uint64_t entry_end = entry->base + entry->size;
        if (base <= entry->base && end >= entry_end) needed--;
        else if (base > entry->base && end < entry_end) needed++;
    }
    return needed <= capacity;
}

static inline int dm_map_remove_physical(DmMapEntry *map, int *count, int capacity,
                                         uint64_t base, uint64_t size) {
    if (!dm_map_remove_physical_ready(map, *count, capacity, base, size)) return -1;
    uint64_t end = base + size;
    for (int i = 0; i < *count;) {
        DmMapEntry entry = map[i];
        if (!dm_map_overlaps(base, size, entry.base, entry.size)) { i++; continue; }
        uint64_t entry_end = entry.base + entry.size;
        if (base <= entry.base && end >= entry_end) { dm_map_remove_at(map, count, i); continue; }
        if (base <= entry.base) { map[i].base = end; map[i].size = entry_end - end; }
        else {
            map[i].size = base - entry.base;
            if (end < entry_end) {
                memmove(map + i + 2, map + i + 1, (size_t)(*count - i - 1) * sizeof *map);
                map[i + 1] = (DmMapEntry){end, entry_end - end, 0, entry.state, entry.kind};
                (*count)++; i++;
            }
        }
        i++;
    }
    return 0;
}

/* The sorted ledger stays unchanged until host operations finish. Use these
 * holes for commits and for rollback, preserving all already-live pages. */
static inline int dm_map_next_gap(const DmMapEntry *map, int count,
                                  uint64_t cursor, uint64_t end,
                                  uint64_t *base, uint64_t *size) {
    for (int i = 0; i < count && cursor < end; i++) {
        uint64_t entry_end = map[i].base + map[i].size;
        if (entry_end <= cursor) continue;
        if (map[i].base > cursor) {
            *base = cursor; *size = (map[i].base < end ? map[i].base : end) - cursor;
            return 1;
        }
        cursor = entry_end;
    }
    if (cursor >= end) return 0;
    *base = cursor; *size = end - cursor; return 1;
}

static inline void dm_map_free_span(const DmMapEntry *map, int count,
                                    uint64_t low, uint64_t high, uint64_t address,
                                    uint64_t *base, uint64_t *size) {
    if (high < low) { *base = low; *size = 0; return; }
    for (int i = 0; i < count; i++) {
        if (!dm_map_range_valid(map[i].base, map[i].size)) continue;
        uint64_t entry_end = map[i].base + map[i].size;
        if (entry_end <= address && entry_end > low && entry_end < high) low = entry_end;
        if (map[i].base > address && map[i].base < high && map[i].base > low) high = map[i].base;
    }
    *base = low;
    *size = high - low;
}
