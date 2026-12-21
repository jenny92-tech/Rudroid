// INPUT: Primary surface extent and cumulative present count.
// OUTPUT: A small opaque bitmap copied after scaling, before swap.
// POS: Per-renderer GLES adapter. Context destruction owns GPU object lifetime.
#define _POSIX_C_SOURCE 200809L
#include "gles.h"
#ifdef PORTKIT_KEYBOARD
#include "../soft_keyboard/overlay.h"
#endif
#include "status_hud.h"
#include <GLES3/gl3.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

// Resolve once through the real driver, never through the guest's scaled GL.
#define GL_PROCS(X) X(glGetString) X(glGetIntegerv) X(glBindFramebuffer) \
 X(glGenFramebuffers) X(glFramebufferTexture2D) X(glCheckFramebufferStatus) \
 X(glGenTextures) X(glBindTexture) X(glTexImage2D) X(glTexSubImage2D) \
 X(glBindBuffer) X(glPixelStorei) X(glIsEnabled) X(glEnable) X(glDisable) X(glBlitFramebuffer)
#define FIELD(name) __typeof__(&name) name;
static struct {
    GL_PROCS(FIELD)
    GLuint texture, fbo;
    unsigned width, height;
    size_t cap;
    uint8_t *pixels;
    int ready,metrics,keyboard;
} gl;

int portkit_gles_init(PortkitGlProc get) {
    free(gl.pixels);
    memset(&gl, 0, sizeof gl);
    dm_linux_status_hud_invalidate();
#ifdef PORTKIT_KEYBOARD
    portkit_keyboard_ready(0);
    if (!get) return 0;
#else
    if (!portkit_hud_requested() || !get) return 0;
#endif
#define RESOLVE(name) if (!(gl.name = get(#name))) return 0;
    GL_PROCS(RESOLVE)
    const char *version = (const char *)gl.glGetString(GL_VERSION);
    if (!version || !strstr(version, "OpenGL ES 3.")) return 0;
    dm_linux_status_hud_init("GLES", (const char *)gl.glGetString(GL_RENDERER));
#ifdef PORTKIT_KEYBOARD
    GLint samples=0;
    gl.glGetIntegerv(GL_SAMPLE_BUFFERS,&samples);
    if(samples)return 0;
    portkit_keyboard_ready(1);
#endif
    gl.metrics=portkit_hud_requested();
    gl.ready = 1;
    return 1;
}

// Upload only on text/size changes. A bound pixel unpack buffer would turn
// the CPU pointer into an offset. Preserve all 2D unpack state we change.
static int upload(int resize, unsigned w, unsigned h) {
    GLint texture, buffer, row, x, y, alignment;
    gl.glGetIntegerv(GL_TEXTURE_BINDING_2D, &texture);
    gl.glGetIntegerv(GL_PIXEL_UNPACK_BUFFER_BINDING, &buffer);
    gl.glGetIntegerv(GL_UNPACK_ROW_LENGTH, &row);
    gl.glGetIntegerv(GL_UNPACK_SKIP_PIXELS, &x);
    gl.glGetIntegerv(GL_UNPACK_SKIP_ROWS, &y);
    gl.glGetIntegerv(GL_UNPACK_ALIGNMENT, &alignment);
    gl.glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
    gl.glPixelStorei(GL_UNPACK_ROW_LENGTH, 0);
    gl.glPixelStorei(GL_UNPACK_SKIP_PIXELS, 0);
    gl.glPixelStorei(GL_UNPACK_SKIP_ROWS, 0);
    gl.glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    gl.glBindTexture(GL_TEXTURE_2D, gl.texture);
    if (resize) {
        gl.glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, w, h, 0,
                        GL_RGBA, GL_UNSIGNED_BYTE, gl.pixels);
        gl.glFramebufferTexture2D(GL_READ_FRAMEBUFFER, GL_COLOR_ATTACHMENT0,
                                  GL_TEXTURE_2D, gl.texture, 0);
    } else {
        gl.glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, w, h,
                           GL_RGBA, GL_UNSIGNED_BYTE, gl.pixels);
    }
    gl.glBindTexture(GL_TEXTURE_2D, texture);
    gl.glPixelStorei(GL_UNPACK_ALIGNMENT, alignment);
    gl.glPixelStorei(GL_UNPACK_SKIP_ROWS, y);
    gl.glPixelStorei(GL_UNPACK_SKIP_PIXELS, x);
    gl.glPixelStorei(GL_UNPACK_ROW_LENGTH, row);
    gl.glBindBuffer(GL_PIXEL_UNPACK_BUFFER, buffer);
    return !resize || gl.glCheckFramebufferStatus(GL_READ_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE;
}

#ifdef PORTKIT_KEYBOARD
int portkit_gles_has_overlay(void){
    return gl.ready && (gl.metrics || portkit_keyboard_visible() || gl.pixels);
}
#endif
static void disable_blit(void){
    gl.ready=0;
#ifdef PORTKIT_KEYBOARD
    portkit_keyboard_ready(0);
#endif
}
void portkit_gles_draw(unsigned width, unsigned height, uint64_t frame, int default_state) {
    DmLinuxHudRect r;
    if (!gl.ready) return;
#ifdef PORTKIT_KEYBOARD
    int keyboard=portkit_keyboard_rect(width,height,&r);
    if (!keyboard && !gl.metrics) {
        free(gl.pixels);gl.pixels=NULL;gl.cap=0;gl.width=gl.height=0;gl.keyboard=0;
        dm_linux_status_hud_invalidate();
        return;
    }
    if (!keyboard)
#else
    int keyboard = 0;
#endif
    if (!dm_linux_status_hud_rect(width, height, &r)) return;
    int resize = r.width != gl.width || r.height != gl.height;
    int switched = gl.keyboard != keyboard;
    size_t need = (size_t)r.width * r.height * 4;
    if (need > gl.cap || !gl.pixels) {
        uint8_t *p = realloc(gl.pixels, need);
        if (!p) { disable_blit(); return; }
        gl.pixels = p;
        gl.cap = need;
        dm_linux_status_hud_invalidate();
    } else if (switched) {
        dm_linux_status_hud_invalidate();
    }
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts)) return;
    uint64_t ns = (uint64_t)ts.tv_sec * 1000000000 + ts.tv_nsec;
    int dirty =
#ifdef PORTKIT_KEYBOARD
        keyboard ? portkit_keyboard_paint(gl.pixels,r.width,r.height,0,resize || switched) :
#endif
        dm_linux_status_hud_pixels(gl.pixels, r.width, r.height, 0, ns, frame);
    if (dirty<0) return;
    if (!gl.fbo) {
        gl.glGenTextures(1, &gl.texture);
        gl.glGenFramebuffers(1, &gl.fbo);
        if (!gl.fbo || !gl.texture) { disable_blit(); return; }
    }
    GLint read = 0, draw = 0;
    if (!default_state) {
        gl.glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING, &read);
        gl.glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &draw);
    }
    if (draw) gl.glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
    if (resize) {
        // GLES forbids blitting into a multisampled destination.
        GLint samples = 0;
        gl.glGetIntegerv(GL_SAMPLE_BUFFERS, &samples);
        if (samples) {
            if (draw) gl.glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
            disable_blit();
            return;
        }
    }
    gl.glBindFramebuffer(GL_READ_FRAMEBUFFER, gl.fbo);
    if (dirty || resize || switched) {
        if (!upload(resize, r.width, r.height)) {
            disable_blit();
        } else {
            gl.width = r.width;
            gl.height = r.height;
            gl.keyboard = keyboard;
        }
    }
    if (gl.ready) {
        GLboolean scissor = !default_state && gl.glIsEnabled(GL_SCISSOR_TEST);
        if (scissor) gl.glDisable(GL_SCISSOR_TEST);
        gl.glBlitFramebuffer(0, 0, r.width, r.height, r.x, height-r.y,
                             r.x+r.width, height-r.y-r.height, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        if (scissor) gl.glEnable(GL_SCISSOR_TEST);
    }
    if (draw) gl.glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
    gl.glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
}
