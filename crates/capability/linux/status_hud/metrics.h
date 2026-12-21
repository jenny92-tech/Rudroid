// INPUT: Monotonic nanoseconds and the engine's cumulative output frame count.
// OUTPUT: Numeric samples only. One owner per stream, no display dependency.
// POS: Shared Linux performance service for both visible and headless consumers.
#pragma once
#include <stdint.h>

typedef struct {
    double fps, frame_ms;
    uint64_t rss_bytes;
    int timing_valid, rss_valid;
} PortkitMetrics;

typedef struct {
    uint64_t last_ns, last_frame;
    int started;
} PortkitSampler;

typedef int (*PortkitReadRss)(uint64_t *bytes);
int portkit_process_rss(uint64_t *bytes);
// Returns 0 without touching the output or reading RSS between samples.
int portkit_sample(PortkitSampler *state, uint64_t now_ns, uint64_t frames,
                   PortkitReadRss read_rss, PortkitMetrics *out);
