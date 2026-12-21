// INPUT: A monotonic clock, frame counter, optional process RSS provider.
// OUTPUT: One consistent interval for FPS and mean frame time.
// POS: No GL calls, text formatting, timers or background threads.
#include "metrics.h"
#include <stdio.h>

int portkit_process_rss(uint64_t *bytes) {
    FILE *file = fopen("/proc/self/status", "r");
    if (!file) return 0;
    char line[192];
    unsigned long long kib;
    int valid = 0;
    while (fgets(line, sizeof line, file)) {
        if (line[0] == 'V' && sscanf(line, "VmRSS: %llu kB", &kib) == 1) {
            if (kib <= UINT64_MAX / 1024) {
                *bytes = (uint64_t)kib * 1024;
                valid = 1;
            }
            break;
        }
    }
    fclose(file);
    return valid;
}

int portkit_sample(PortkitSampler *state, uint64_t now_ns, uint64_t frames,
                   PortkitReadRss read_rss, PortkitMetrics *out) {
    int continuous = state->started && now_ns >= state->last_ns && frames >= state->last_frame;
    uint64_t elapsed = now_ns - state->last_ns;
    if (continuous && elapsed < 1000000000) return 0;
    *out = (PortkitMetrics){0};
    if (continuous) {
        uint64_t count = frames - state->last_frame;
        out->fps = (double)count * 1e9 / elapsed;
        if (count) out->frame_ms = (double)elapsed / 1e6 / count;
        out->timing_valid = 1;
    }
    *state = (PortkitSampler){now_ns, frames, 1};
    if (read_rss) out->rss_valid = read_rss(&out->rss_bytes);
    return 1;
}
