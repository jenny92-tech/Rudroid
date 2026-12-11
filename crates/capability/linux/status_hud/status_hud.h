// INPUT: Active renderer identity, game present callbacks and Linux process RSS.
// OUTPUT: Scanout status with FPS, API, renderer name and process RSS.
// POS: Shared Linux display overlay. The renderer owns the pixels and call thread.
#pragma once
#include <stdint.h>

typedef struct { unsigned x,y,width,height; } DmLinuxHudRect;
/* One renderer per process. Init reads DM_LINUX_STATUS_HUD (1 enables it) and
 * DM_LINUX_STATUS_HUD_POSITION (bottom-center or the default top-left).
 * DM_LINUX_STATUS_HUD_LOG=1 also prints the sampled values to stderr.
 * Query the rectangle before painting into width * height * 4 owned bytes. */
void dm_linux_status_hud_init(const char *api,const char *renderer);
int dm_linux_status_hud_rect(unsigned output_width,unsigned output_height,DmLinuxHudRect *rect);
int dm_linux_status_hud_pixels(uint8_t *pixels,unsigned width,unsigned height,int bgra,
                              uint64_t now_ns,uint64_t presented_frames);
