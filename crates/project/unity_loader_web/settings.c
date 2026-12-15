#include "settings.h"
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
// Public opaque C API of the device's libcjson.so.1. No struct layout
// dependency.
typedef struct cJSON J;
extern J *cJSON_ParseWithOpts(const char *, const char **, int);
extern void cJSON_Delete(J *);
extern J *cJSON_GetObjectItemCaseSensitive(const J *, const char *);
extern int cJSON_GetArraySize(const J *);
extern char *cJSON_GetStringValue(const J *);
extern double cJSON_GetNumberValue(const J *);
#define field cJSON_GetObjectItemCaseSensitive
static const char *buttons[] = {"south", "east",   "west", "north",
                                "start", "select", "l1",   "r1",
                                "up",    "down",   "left", "right"};
static int pick(J *obj, const char *key, const char **names) {
  const char *v = cJSON_GetStringValue(field(obj, key));
  if (v)
    for (int i = 0; names[i]; i++)
      if (!strcmp(v, names[i]))
        return i;
  return -1;
}
static int integer(J *obj, const char *key, int max) {
  double n = cJSON_GetNumberValue(field(obj, key));
  return n >= 0 && n <= max && n == (int)n ? (int)n : -1;
}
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
static bool decode(Settings *s, J *root) {
  J *in = field(root, "input"), *d = field(root, "display"),
    *u = field(root, "unity");
  if (!in || !d || !u || cJSON_GetArraySize(root) != 4 ||
      cJSON_GetArraySize(in) != BUTTONS || cJSON_GetArraySize(d) != 4 ||
      cJSON_GetArraySize(u) != 1)
    return false;
  s->mouse_start = integer(root, "mouse_start", 1);
  if (s->mouse_start < 0)
    return false;
  s->width = integer(d, "render_width", 4096);
  s->height = integer(d, "render_height", 4096);
  s->fps = integer(u, "target_fps", 240);
  s->mode =
      pick(d, "scale_mode",
           (const char *[]){"aspect", "stretch", "crop", "original", NULL});
  s->nearest = pick(d, "filter", (const char *[]){"linear", "nearest", NULL});
  if (s->width < 1 || s->height < 1 || s->fps < 0 || s->mode < 0 ||
      s->nearest < 0)
    return false;
  for (int i = 0; i < BUTTONS; i++)
    if (!action(&s->buttons[i], cJSON_GetStringValue(field(in, buttons[i])),
                s->width, s->height))
      return false;
  return true;
}
int64_t now_ns(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
bool refresh(Settings *s) {
  static int64_t next;
  static char last[4097];
  int64_t now = now_ns();
  if (now < next)
    return false;
  next = now + 500000000;
  const char *path = getenv("LEGACY_SETTINGS");
  if (!path) return false;
  FILE *f = fopen(path, "rb");
  if (!f)
    return false;
  char buf[4097];
  size_t n = fread(buf, 1, sizeof buf, f);
  int error = ferror(f);
  fclose(f);
  if (error || !n || n == sizeof buf || memchr(buf, 0, n))
    return false;
  buf[n] = 0;
  if (!strcmp(last, buf))
    return false;
  memcpy(last, buf, n + 1);
  Settings candidate = {0};
  J *root = cJSON_ParseWithOpts(buf, NULL, 1);
  bool ok = root && decode(&candidate, root);
  cJSON_Delete(root);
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
