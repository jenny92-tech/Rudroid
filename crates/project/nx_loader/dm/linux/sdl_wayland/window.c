// SPDX-License-Identifier: MIT
// INPUT: SDL-owned native window.
// OUTPUT: Checked display and surface pair, borrowed together.
// POS: Keep platform-specific SDL_SysWMinfo layout on the C side of both loaders.
#include "window.h"
#include <SDL2/SDL_syswm.h>

int rudroid_sdl_wayland_window(SDL_Window *window, struct rudroid_wayland_window *out) {
    SDL_SysWMinfo native = {0};
    SDL_VERSION(&native.version);
    if (!SDL_GetWindowWMInfo(window, &native))
        return 0;
#ifdef SDL_VIDEO_DRIVER_WAYLAND
    if (native.subsystem == SDL_SYSWM_WAYLAND && native.info.wl.display && native.info.wl.surface) {
        out->display = native.info.wl.display;
        out->surface = native.info.wl.surface;
        return 1;
    }
#endif
    SDL_SetError("Vulkan requires a live Wayland window");
    return 0;
}
