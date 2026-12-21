// Standalone C11 regression: no display, clock, procfs or driver required.
#define _POSIX_C_SOURCE 200809L
#include "../status_hud.h"
#include <assert.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>

static int reads;
static int rss(uint64_t *out) {
    ++reads;
    *out = 7 * 1048576;
    return 1;
}
int main(void) {
    PortkitSampler s = {0};
    PortkitMetrics m;
    assert(portkit_sample(&s, 0, 0, rss, &m) && !m.timing_valid);
    for (unsigned i = 1; i < 60; ++i)
        assert(!portkit_sample(&s, i * 1000000000ull / 60, i, rss, &m));
    assert(reads == 1);
    assert(portkit_sample(&s, 1000000000, 60, rss, &m) && reads == 2);
    assert(m.timing_valid && m.fps == 60 && m.frame_ms > 16.66 && m.frame_ms < 16.67);
    DmLinuxHudRect r;
    setenv("DM_LINUX_STATUS_HUD", "1", 1);
    setenv("PORTKIT_PERF_OVERLAY", "0", 1);
    dm_linux_status_hud_init("GLES","test");
    assert(!dm_linux_status_hud_rect(640,480,&r));
    setenv("PORTKIT_PERF_OVERLAY", "1", 1);
    dm_linux_status_hud_init("GLES","test");
    assert(dm_linux_status_hud_rect(640,480,&r));
    uint8_t pixels[640*24*4];
    assert(r.width <= 640 && r.height <= 24);
    assert(portkit_hud_render(pixels,r.width,r.height,0,&m));
    assert(!portkit_hud_render(pixels,r.width,r.height,0,NULL));
    assert(!portkit_hud_render(pixels,r.width,r.height,0,&m));
    m.fps = 59.99;
    assert(!portkit_hud_render(pixels,r.width,r.height,0,&m));
    m.fps = 59.5;
    assert(portkit_hud_render(pixels,r.width,r.height,0,&m));
    assert(portkit_sample(&s, 2000000000, 60, NULL, &m));
    assert(!m.rss_valid && m.fps == 0 && m.frame_ms == 0);
    assert(portkit_sample(&s, 2100000000, 0, rss, &m) && !m.timing_valid);
    assert(portkit_sample(&s, 0, 1, rss, &m) && !m.timing_valid);
    memset(&s, 0, sizeof s);
    reads = 0;
    int redraws = 0;
    for (unsigned i=0; i<3600; ++i) {
        int fresh = portkit_sample(&s, i*1000000000ull/60, i, rss, &m);
        redraws += portkit_hud_render(pixels,r.width,r.height,0,fresh ? &m : NULL);
    }
    assert(reads == 60 && redraws == 2);
    printf("3600 frames, %d samples, %d bitmap updates\n", reads, redraws);
}
