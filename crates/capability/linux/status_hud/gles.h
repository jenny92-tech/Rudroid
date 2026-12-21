// INPUT: A current primary GLES3 context and its native entry resolver.
// OUTPUT: One cached overlay blit to the window, with guest GL state restored.
// POS: Shared GLES transport for SDL guest graphics and Web Player.
#pragma once
#include <stdint.h>

typedef void *(*PortkitGlProc)(const char *);
int portkit_gles_init(PortkitGlProc get);
// default_state: caller already bound read/draw FBO 0 and disabled scissor.
void portkit_gles_draw(unsigned width, unsigned height, uint64_t frame, int default_state);
