#include "settings.h"
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
// Matches the by-value Snapshot in src/lib.rs. C owns key translation.
typedef struct {
  int32_t status, width, height, mode, sharp, fps, mouse;
  char actions[BUTTONS][32];
} Snapshot;
extern Snapshot rudroid_web_poll(void);

// XWayland keycodes for the standard evdev layout used by this backend.
static bool action(Action *a, const char *v, int w, int h) {
  if (!v || !*v)
    return false;
  const char *letters = "qwertyuiopasdfghjklzxcvbnm";
  const char *p = strchr(letters, v[0]);
  if (p && !v[1]) {
    int i = p - letters;
    a->code = i + (i < 10 ? 24 : i < 19 ? 28 : 33);
    return true;
  }
  if (!v[1] && v[0] >= '0' && v[0] <= '9') {
    a->code = v[0] == '0' ? 19 : v[0] - '1' + 10;
    return true;
  }
  const char *names[] = {"mouse_mode", "none", "mouse1", "space", "enter", "escape",
                         "tab",  "shift",  "ctrl",  "alt",   "up",
                         "down", "left",   "right", NULL};
  int codes[] = {POINTER, NONE, MOUSE, 65, 36, 9, 23, 50, 37, 64, 111, 116, 113, 114};
  for (int i = 0; names[i]; i++)
    if (!strcmp(v, names[i])) {
      a->code = codes[i];
      return true;
    }
  char tail;
  if (sscanf(v, "click:%5d,%5d%c", &a->x, &a->y, &tail) == 2 && a->x >= 0 &&
      a->x < w && a->y >= 0 && a->y < h) {
    a->code = CLICK;
    return true;
  }
  return false;
}
int64_t now_ns(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
bool refresh(Settings *s) {
  static int64_t next;
  int64_t now = now_ns();
  if (now < next)
    return false;
  next = now + 500000000;
  Snapshot doc = rudroid_web_poll();
  if (doc.status == 0)
    return false;
  Settings candidate = {.width = doc.width, .height = doc.height,
                        .mode = doc.mode, .nearest = doc.sharp,
                        .fps = doc.fps, .mouse_start = doc.mouse};
  bool ok = doc.status == 1;
  for (int i = 0; ok && i < BUTTONS; i++)
    ok = action(&candidate.buttons[i], doc.actions[i], doc.width, doc.height);
  if (!ok) {
    fprintf(stderr, "legacy: invalid settings, retaining previous values\n");
    return false;
  }
  if (s->width &&
      (s->width != candidate.width || s->height != candidate.height)) {
    fprintf(stderr, "legacy: resolution change requires restart\n");
    return false;
  }
  *s = candidate;
  return true;
}
Rect viewport(Settings s, int w, int h) {
  int x = w, y = h;
  if (s.mode == ORIGINAL) {
    x = s.width;
    y = s.height;
  } else if (s.mode != STRETCH) {
    if ((w * s.height > h * s.width) != (s.mode == CROP))
      x = h * s.width / s.height;
    else
      y = w * s.height / s.width;
  }
  return (Rect){(w - x) / 2, (h - y) / 2, x, y};
}

void pace(int fps) {
  static int64_t last;
  if (fps && last) {
    int64_t target = last + 1000000000LL / fps;
    struct timespec deadline = {target / 1000000000, target % 1000000000};
    while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &deadline, NULL) ==
           EINTR) {
    }
  }
  last = now_ns();
}
