// SPDX-License-Identifier: MIT
// INPUT: SDL-owned native window.
// OUTPUT: Checked display and surface pair, borrowed together.
// POS: Keep platform-specific SDL_SysWMinfo layout on the C side of both loaders.
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include "window.h"
#include <SDL2/SDL_syswm.h>
#include <dlfcn.h>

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

int rudroid_sdl_window_pixel_size(SDL_Window *window, int *width, int *height) {
    typedef void (*get_size_fn)(SDL_Window *, int *, int *);
    static get_size_fn query;
    static int resolved;
    static void *sdl_handle;
    if (!resolved) {
        query = (get_size_fn)dlsym(RTLD_DEFAULT, "SDL_GetWindowSizeInPixels");
        if (!query) {
            sdl_handle = dlopen("libSDL2-2.0.so.0", RTLD_LAZY | RTLD_LOCAL);
            if (sdl_handle)
                query = (get_size_fn)dlsym(sdl_handle, "SDL_GetWindowSizeInPixels");
        }
        resolved = 1;
    }
    if (!query) {
        SDL_SetError("Vulkan pixel extent requires SDL_GetWindowSizeInPixels (SDL 2.26+)");
        return 0;
    }
    int w = 0, h = 0;
    query(window, &w, &h);
    *width = w;
    *height = h;
    return 1;
}
