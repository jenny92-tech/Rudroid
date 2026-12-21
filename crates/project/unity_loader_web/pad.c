#define _GNU_SOURCE
#include <glob.h>
#include "../../capability/linux/joydev/joydev.h"
#include <sched.h>
#include <sys/mount.h>
#include "settings.h"
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/joystick.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>
static volatile sig_atomic_t stop;
static void done(int s) {
  (void)s;
  stop = 1;
}
static int slot(int c) {
  const int codes[BUTTONS] = {BTN_SOUTH,     BTN_EAST,      BTN_WEST,
                              BTN_NORTH,     BTN_START,     BTN_SELECT,
                              BTN_TL,        BTN_TR,        BTN_DPAD_UP,
                              BTN_DPAD_DOWN, BTN_DPAD_LEFT, BTN_DPAD_RIGHT};
  for (int i = 0; i < BUTTONS; i++)
    if (codes[i] == c)
      return i;
  return -1;
}
int main(int argc, char **argv) {
  // Keep Unity from also reading the pad. Only the Player child sees
  // the empty input directory. Weston and this translator keep real input.
  if (argc > 2 && !strcmp(argv[1], "--player")) {
    if (unshare(CLONE_NEWNS) ||
        mount(NULL, "/", NULL, MS_PRIVATE | MS_REC, NULL) ||
        mount("tmpfs", "/dev/input", "tmpfs", MS_RDONLY | MS_NOSUID | MS_NODEV, NULL)) {
      perror("legacy: isolate player input");
      return 1;
    }
    execvp(argv[2], argv + 2);
    perror("legacy: launch player");
    return 1;
  }
  Settings s = {0};
  if (!refresh(&s))
    return 1;
  if (argc == 2 && !strcmp(argv[1], "--size")) {
    printf("%d %d\n", s.width, s.height);
    return 0;
  }
  RudroidJoydev joy = {0};
  int fd = rudroid_joydev_open(&joy, getenv("LEGACY_JOYSTICK"));
  if (fd < 0)
    return 2;
  if (argc == 2 && !strcmp(argv[1], "--check-pad")) {
    close(fd);
    return 0;
  }
  void *x = dlopen("libX11.so.6", RTLD_NOW | RTLD_GLOBAL),
       *t = dlopen("libXtst.so.6", RTLD_NOW);
  if (!x || !t) {
    fprintf(stderr, "legacy: libX11 or libXtst unavailable\n");
    return 3;
  }
  void *(*openD)(char *) = dlsym(x, "XOpenDisplay");
  int (*motion)(void *, int, int, int, unsigned long) =
      dlsym(t, "XTestFakeMotionEvent");
  int (*click)(void *, unsigned, int, unsigned long) =
      dlsym(t, "XTestFakeButtonEvent");
  int (*key)(void *, unsigned, int, unsigned long) =
      dlsym(t, "XTestFakeKeyEvent");
  int (*flush)(void *) = dlsym(x, "XFlush");
  if (!openD || !motion || !click || !key || !flush)
    return 4;
  // Keep the probing client connected while Box64 starts. XWayland is
  // socket-activated and its socket alone does not imply X11 readiness.
  const char *display = getenv("DISPLAY");
  if (!display || !*display)
    return 5;
  void *d = NULL;
  for (int i = 0; !d && i < 80; i++) {
    d = openD(NULL);
    if (!d)
      usleep(100000);
  }
  if (!d) {
    fprintf(stderr, "legacy: cannot connect to %s\n", display);
    return 5;
  }
  const char *ready = getenv("LEGACY_READY");
  if (ready) {
    int marker = open(ready, O_CREAT | O_EXCL | O_WRONLY, 0600);
    if (marker < 0)
      return 5;
    close(marker);
  }
  signal(SIGTERM, done);
  signal(SIGINT, done);
  int held[BUTTONS] = {0}, old[SECONDARY + 1] = {0};
  const char *path = getenv("LEGACY_CURSOR");
  int cursor_fd = path ? open(path, O_WRONLY) : -1;
  Cursor cursor = {s.width / 2, s.height / 2, 0};
  double px = cursor.x, py = cursor.y;
  int rx = 0, ry = 0;
  bool active = s.mouse_start && cursor_fd >= 0;
  bool blocked[BUTTONS] = {0}, center = false;
  int64_t last = now_ns();
  while (!stop) {
    struct js_event e;
    int changed = refresh(&s), pressed = -1;
    ssize_t bytes = read(fd, &e, sizeof e);
    if (bytes == sizeof e) {
      int n = e.number, v = e.value;
      if ((e.type & ~JS_EVENT_INIT) == JS_EVENT_BUTTON && n < joy.nb) {
        int i = slot(joy.buttons[n]);
        if (i >= 0) {
          if (!held[i] && v && !(e.type & JS_EVENT_INIT))
            pressed = i;
          held[i] = !!v;
        }
      } else if ((e.type & ~JS_EVENT_INIT) == JS_EVENT_AXIS && n < joy.na) {
        int c = joy.axes[n];
        if (c == ABS_X)
          rx = v;
        if (c == ABS_Y)
          ry = v;
        if (c != ABS_HAT0X && c != ABS_HAT0Y)
          goto dispatch;
        int lo = c == ABS_HAT0X ? LEFT : UP, hi = lo + 1;
        if (!(e.type & JS_EVENT_INIT)) {
          if (v < -10000 && !held[lo])
            pressed = lo;
          if (v > 10000 && !held[hi])
            pressed = hi;
        }
        held[lo] = v < -10000;
        held[hi] = v > 10000;
      }
    } else if (bytes < 0 && (errno == EAGAIN || errno == EINTR)) {
      if (!changed && !active && !cursor.visible) {
        usleep(8000);
        continue;
      }
    } else
      break;
dispatch:
    if (held[SELECT] && held[START])
      break;
    if (pressed >= 0 && s.buttons[pressed].code == POINTER && cursor_fd >= 0) {
      active = !active;
      // Never convert an already held click to a jump on exit or vice versa.
      for (int i = 0; i < BUTTONS; i++)
        blocked[i] = held[i] && (i == SOUTH || i == EAST || i >= UP);
      center = !active;
      pressed = -1;
    }
    if (abs(rx) < 7000 && abs(ry) < 7000)
      center = false;
    for (int i = 0; i < BUTTONS; i++)
      if (!held[i])
        blocked[i] = false;
    if (active || cursor.visible) {
      int64_t now = now_ns();
      double dt = cursor.visible ? (now - last) / 1e9 : 0;
      last = now;
      if (dt > 0.05)
        dt = 0.05;
      int dx = (held[RIGHT] && !blocked[RIGHT]) - (held[LEFT] && !blocked[LEFT]);
      int dy = (held[DOWN] && !blocked[DOWN]) - (held[UP] && !blocked[UP]);
      double vx = dx ? dx * 0.18 : (abs(rx) > 7000 ? rx / 32768.0 : 0);
      double vy = dy ? dy * 0.18 : (abs(ry) > 7000 ? ry / 32768.0 : 0);
      px += vx * dt * s.height;
      py += vy * dt * s.height;
      px = px < 0 ? 0 : px >= s.width ? s.width - 1 : px;
      py = py < 0 ? 0 : py >= s.height ? s.height - 1 : py;
      Cursor next = {(int)px, (int)py, active};
      if (next.x != cursor.x || next.y != cursor.y || active != cursor.visible) {
        cursor = next;
        if (active)
          motion(d, 0, cursor.x, cursor.y, 0);
        pwrite(cursor_fd, &cursor, sizeof cursor, 0);
      }
      if (active && (pressed >= UP || pressed == SOUTH || pressed == EAST))
        pressed = -1;
    }
    // Reconcile held buttons even on idle reloads and many-to-one bindings.
    int state[SECONDARY + 1] = {0};
    int stick[4] = {ry < -14000, ry > 14000, rx < -14000, rx > 14000};
    for (int i = 0; i < BUTTONS; i++) {
      if (blocked[i])
        continue;
      if (active && (i == EAST || i == SOUTH)) {
        // TrimUI shell labels A on the east button and B on the south.
        if (held[i])
          state[i == EAST ? MOUSE : SECONDARY] = 1;
        continue;
      }
      if (active && i >= UP)
        continue;
      if ((held[i] || (i >= UP && !center && stick[i-UP])) &&
          s.buttons[i].code <= MOUSE)
        state[s.buttons[i].code] = 1;
    }
    for (int i = 1; i <= SECONDARY; i++)
      if (state[i] != old[i]) {
        if (i >= MOUSE)
          click(d, i == MOUSE ? 1 : 3, state[i], 0);
        else
          key(d, i, state[i], 0);
        old[i] = state[i];
      }
    if (pressed >= 0 && s.buttons[pressed].code == CLICK && !state[MOUSE]) {
      Action a = s.buttons[pressed];
      px = a.x;
      py = a.y;
      motion(d, 0, a.x, a.y, 0);
      flush(d);
      usleep(150000);
      click(d, 1, 1, 0);
      flush(d);
      usleep(120000);
      click(d, 1, 0, 0);
    }
    flush(d);
    if (bytes < 0)
      usleep(8000);
  }
  if (cursor_fd >= 0) {
    cursor.visible = 0;
    pwrite(cursor_fd, &cursor, sizeof cursor, 0);
    close(cursor_fd);
  }
  for (int i = 1; i < MOUSE; i++)
    if (old[i])
      key(d, i, 0, 0);
  if (old[SECONDARY])
    click(d, 3, 0, 0);
  if (old[MOUSE])
    click(d, 1, 0, 0);
  flush(d);
  return 0;
}
