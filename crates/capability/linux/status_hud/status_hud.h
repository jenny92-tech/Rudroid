// INPUT: Active renderer identity, game present callbacks and Linux process RSS.
// OUTPUT: Scanout status with FPS, API, renderer name and process RSS.
// POS: Shared Linux display overlay. The renderer owns the pixels and call thread.
#pragma once
#include "metrics.h"

typedef struct { unsigned x,y,width,height; } DmLinuxHudRect;
/* One renderer per process. Init reads PORTKIT_PERF_OVERLAY (legacy DM_LINUX_STATUS_HUD) (1 enables it) and
 * DM_LINUX_STATUS_HUD_POSITION (bottom-center or the default top-left).
 * DM_LINUX_STATUS_HUD_LOG=1 also prints the sampled values to stderr.
 * Query the rectangle before painting into width * height * 4 owned bytes. */
int portkit_hud_requested(void);
void dm_linux_status_hud_init(const char *api,const char *renderer);
int dm_linux_status_hud_rect(unsigned output_width,unsigned output_height,DmLinuxHudRect *rect);
// Display-only consumer. A NULL snapshot reuses the last text.
int portkit_hud_render(uint8_t *pixels,unsigned width,unsigned height,int bgra,const PortkitMetrics *snapshot);
int dm_linux_status_hud_pixels(uint8_t *pixels,unsigned width,unsigned height,int bgra,
                              uint64_t now_ns,uint64_t presented_frames);
void dm_linux_status_hud_invalidate(void);
