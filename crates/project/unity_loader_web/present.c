#define _GNU_SOURCE
#include "settings.h"
#include "../../capability/linux/status_hud/gles.h"
#include <GLES3/gl3.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>
#define LOAD(n)                                                                \
  __typeof__(&n) p##n = get(#n);                                               \
  if (!p##n)                                                                   \
  return
static void present(Settings s) {
  static GLuint tex, fb;
  static void *(*get)(const char *);
  static void *egl;
  if (!egl)
    egl = dlopen("libEGL.so.1", RTLD_NOW);
  if (!egl)
    return;
  if (!get)
    get = dlsym(egl, "eglGetProcAddress");
  if (!get)
    return;
  LOAD(glGetIntegerv);
  LOAD(glBindFramebuffer);
  LOAD(glBlitFramebuffer);
  LOAD(glGenTextures);
  LOAD(glBindTexture);
  LOAD(glTexImage2D);
  LOAD(glTexSubImage2D);
  LOAD(glGenFramebuffers);
  LOAD(glFramebufferTexture2D);
  LOAD(glCheckFramebufferStatus);
  LOAD(glEnable);
  LOAD(glDisable);
  LOAD(glIsEnabled);
  LOAD(glClearBufferfv);
  LOAD(glColorMask);
  LOAD(glScissor);
  // Sway can configure fullscreen after the first buffer. The panel may
  // also be smaller than the logical X display (e.g. 640x480 vs 680x510).
  int width, height;
  {
    void *(*display)(void) = dlsym(egl, "eglGetCurrentDisplay");
    void *(*surface)(int) = dlsym(egl, "eglGetCurrentSurface");
    unsigned (*query)(void *, void *, int, int *) =
        dlsym(egl, "eglQuerySurface");
    if (!display || !surface || !query)
      return;
    void *draw = surface(0x3059);
    int w = 0, h = 0;
    if (!query(display(), draw, 0x3057, &w) ||
        !query(display(), draw, 0x3056, &h) || w <= 0 || h <= 0)
      return;
    width = w;
    height = h;
  }
  int source_w = s.width < width ? s.width : width;
  int source_h = s.height < height ? s.height : height;
  Rect rect = viewport(s, width, height);
  GLint src, dst, t, mask[4];
  pglGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &dst);
  pglGetIntegerv(GL_READ_FRAMEBUFFER_BINDING, &src);
  // Stage the original image before clearing black bars on the same surface.
  if (!fb) {
    pglGetIntegerv(GL_TEXTURE_BINDING_2D, &t);
    pglGenTextures(1, &tex);
    pglBindTexture(GL_TEXTURE_2D, tex);
    pglTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, s.width, s.height, 0, GL_RGBA,
                  GL_UNSIGNED_BYTE, NULL);
    pglBindTexture(GL_TEXTURE_2D, t);
    pglGenFramebuffers(1, &fb);
    pglBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
    pglFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0,
                            GL_TEXTURE_2D, tex, 0);
  }
  int sc = pglIsEnabled(GL_SCISSOR_TEST);
  pglDisable(GL_SCISSOR_TEST);
  pglBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
  pglBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
  if (pglCheckFramebufferStatus(GL_DRAW_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE)
    goto restore;
  pglBlitFramebuffer(0, 0, source_w, source_h, 0, 0, source_w, source_h,
                     GL_COLOR_BUFFER_BIT, GL_NEAREST);
  pglBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
  pglBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
  pglGetIntegerv(GL_COLOR_WRITEMASK, mask);
  pglColorMask(1, 1, 1, 1);
  GLfloat black[4] = {0, 0, 0, 1};
  pglClearBufferfv(GL_COLOR, 0, black);
  // The shared tile is opaque and top-down. Reuse the staging texture
  // only when the complete tile fits and unpack state is safe.
  static bool first = true;
  enum { SIDE = 480 };
  extern const unsigned char rudroid_web_frame[SIDE * SIDE * 4];
  if (first && s.width >= SIDE && s.height >= SIDE) {
    first = false;
    const unsigned char *pixels = rudroid_web_frame;
    GLint unpack, stride, rows, cols;
    pglGetIntegerv(GL_PIXEL_UNPACK_BUFFER_BINDING, &unpack);
    pglGetIntegerv(GL_UNPACK_ROW_LENGTH, &stride);
    pglGetIntegerv(GL_UNPACK_SKIP_ROWS, &rows);
    pglGetIntegerv(GL_UNPACK_SKIP_PIXELS, &cols);
    if (!unpack && !stride && !rows && !cols) {
      // Linear blits sample the neighboring texels at the tile boundary.
      // Clear the staging texture too, so no original frame leaks through.
      GLfloat bg[] = {pixels[0]/255.f, pixels[1]/255.f, pixels[2]/255.f, 1};
      pglBindFramebuffer(GL_DRAW_FRAMEBUFFER, fb);
      pglClearBufferfv(GL_COLOR, 0, bg);
      pglBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
      pglGetIntegerv(GL_TEXTURE_BINDING_2D, &t);
      pglBindTexture(GL_TEXTURE_2D, tex);
      pglTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, SIDE, SIDE, GL_RGBA,
                       GL_UNSIGNED_BYTE, pixels);
      pglBindTexture(GL_TEXTURE_2D, t);
      pglClearBufferfv(GL_COLOR, 0, bg);
      int side = width < height ? width : height;
      int x = (width - side) / 2, y = (height - side) / 2;
      pglBlitFramebuffer(0, SIDE, SIDE, 0, x, y, x+side, y+side,
                         GL_COLOR_BUFFER_BIT, GL_LINEAR);
      fprintf(stderr, "Unity Web: startup mascot submitted\n");
      goto color_restore;
    }
  }
  pglBlitFramebuffer(0, 0, source_w, source_h, rect.x, rect.y, rect.x + rect.w,
                     rect.y + rect.h, GL_COLOR_BUFFER_BIT,
                     s.nearest ? GL_NEAREST : GL_LINEAR);
  // Only gameplay reaches this point. Leave the brand frame untouched.
  static int overlay = -1;
  static uint64_t frames;
  if (overlay < 0)
    overlay = portkit_gles_init(get);
  if (overlay) {
    pglBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
    portkit_gles_draw(width, height, frames++, 1);
  }
  // Crusty bypasses the compositor cursor. Draw after scaling in output pixels.
  static int fd = -2;
  if (fd == -2) {
    const char *path = getenv("LEGACY_CURSOR");
    fd = path ? open(path, O_RDONLY) : -1;
  }
  Cursor c;
  if (fd >= 0 && pread(fd, &c, sizeof c, 0) == sizeof c && c.visible) {
    int x = rect.x + (2 * c.x + 1) * rect.w / (2 * s.width);
    int y = rect.y + rect.h - 1 - (2 * c.y + 1) * rect.h / (2 * s.height);
    GLint box[4];
    pglGetIntegerv(GL_SCISSOR_BOX, box);
    pglEnable(GL_SCISSOR_TEST);
    // Desktop pointer in output pixels. Its upper-left tip is the X11
    // hotspot. Paint only opaque spans, preserving the game in the notch.
    static const char *const arrow[] = {
        "#",
        "##",
        "###",
        "####",
        "##.##",
        "##..##",
        "##...##",
        "##....##",
        "##.....##",
        "##......##",
        "##.......##",
        "##........##",
        "##.........##",
        "##..........##",
        "##...........##",
        "##............##",
        "##.............##",
        "##..............##",
        "##...............##",
        "##................##",
        "##.................##",
        "##..........##########",
        "##.....#....##########",
        "##....###....##",
        "##...####....##",
        "##..##  ##....##",
        "##.##   ##....##",
        "####     ##....##",
        "###      ##....##",
        "##        ##....##",
        "#         ##....##",
        "           ##..##",
        "           #####",
        "            ##",
    };
    const GLfloat white[] = {1, 1, 1, 1};
    for (unsigned row = 0; row < sizeof arrow / sizeof *arrow; row++) {
      const char *line = arrow[row];
      for (int col = 0; line[col];) {
        int start = col;
        char ink = line[col++];
        while (line[col] == ink)
          col++;
        if (ink == ' ')
          continue;
        pglScissor(x + start, y - (int)row, col - start, 1);
        pglClearBufferfv(GL_COLOR, 0, ink == '#' ? black : white);
      }
    }
    pglScissor(box[0], box[1], box[2], box[3]);
    pglDisable(GL_SCISSOR_TEST);
  }
color_restore:
  pglColorMask(mask[0], mask[1], mask[2], mask[3]);
restore:
  if (sc)
    pglEnable(GL_SCISSOR_TEST);
  pglBindFramebuffer(GL_READ_FRAMEBUFFER, src);
  pglBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
}
// Limit swap starts, so rendering and GPU blocking count toward the budget.
__attribute__((visibility("default")))
void crusty_glXSwapBuffers(void *d, unsigned long w) {
  static Settings s;

  static void (*swap)(void *, unsigned long);
  if (!swap)
    swap = dlsym(RTLD_NEXT, "crusty_glXSwapBuffers");
  refresh(&s);
  if (s.width)
    present(s);
  pace(s.fps);
  swap(d, w);
}
