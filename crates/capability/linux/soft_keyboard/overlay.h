// Shared by the existing GLES and Wayland presentation adapters.
#pragma once
#include "../status_hud/status_hud.h"
#include <stdint.h>
struct keyboard_frame {
    uint8_t focus,page,undo,masked,preview[40],cells[40],edges[7];
};
int portkit_keyboard_set(const struct keyboard_frame *frame);
void portkit_keyboard_ready(int ready);
int portkit_keyboard_visible(void);
int portkit_keyboard_rect(unsigned width,unsigned height,DmLinuxHudRect *rect);
int portkit_keyboard_paint(uint8_t *pixels,unsigned w,unsigned h,int bgra,int force);
