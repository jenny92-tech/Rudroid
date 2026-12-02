# SDL2 Wayland native handles

## Role

Provide one stateless C query for SDL2 Vulkan callers. Unity’s sdl_runtime and the NX Make targets compile the same C and header against their own SDL2 development ABI.

## Design

Call on the SDL window’s creator thread. Both returned pointers are borrowed for the native window lifetime. The function writes the pair only on success. SDL supplies the error on failure. Each caller retains responsibility for its window, Vulkan surface, lifetime and fallback.

## Constraints

Preserve the public C symbol, struct layout, error text and return convention. Source and header moved unchanged from crates/project/nxloader/dm/linux/sdl_wayland in Rudroid d629df6. The original MIT license is included here.

## Contents

| File | Responsibility |
|---|---|
| `window.h`, `window.c` | SDL ABI and WM subsystem check |
| `LICENSE` | NX Linux MIT attribution |
