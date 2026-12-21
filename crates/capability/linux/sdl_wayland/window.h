// SPDX-License-Identifier: MIT
// INPUT: A live SDL2 window on its creator thread.
// OUTPUT: Two borrowed Wayland handles valid while SDL owns the native window.
// POS: Shared C ABI for the NX and Unity Vulkan backends.
#pragma once
#include <SDL2/SDL_video.h>
struct wl_display;
struct wl_surface;
struct rudroid_wayland_window {
    struct wl_display *display;
    struct wl_surface *surface;
};
// 1 on success, 0 with an SDL error on failure. Writes only on success.
int rudroid_sdl_wayland_window(SDL_Window *window, struct rudroid_wayland_window *out);
// Runtime-resolved SDL_GetWindowSizeInPixels (SDL 2.26+) without raising the
// link-time SDL ABI floor. Returns 1 on success, 0 with an SDL error on failure.
int rudroid_sdl_window_pixel_size(SDL_Window *window, int *width, int *height);
