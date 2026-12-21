#define _GNU_SOURCE
#include "../../capability/linux/joydev/joydev.h"
// Standalone settings and live-reload test. Run beside the unmodified example.
#include "settings.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static char path[] = "/tmp/settings.XXXXXX";
static void change(const char *from, const char *to) {
  FILE *f = fopen("config.toml", "rb");
  assert(f);
  char buf[4097] = {0};
  assert(fread(buf, 1, 4096, f) > 0);
  fclose(f);
  char *p = strstr(buf, from);
  assert(p);
  *p = 0;
  f = fopen(path, "wb");
  assert(f);
  fprintf(f, "%s%s%s", buf, to, p + strlen(from));
  fclose(f);
  usleep(510000);
}
int main(void) {
  RudroidJoydev physical = {.buttons = {BTN_SOUTH, BTN_EAST}, .nb = 2};
  RudroidJoydev virtual_pad = physical, sensor = physical;
  strcpy(virtual_pad.name, "InputPlumber Virtual Gamepad");
  strcpy(sensor.name, "Virtual Motion Sensors");
  assert(rudroid_joydev_score(&physical) > 0);
  assert(rudroid_joydev_score(&virtual_pad) > rudroid_joydev_score(&physical));
  assert(!rudroid_joydev_score(&sensor));
  assert(!rudroid_joydev_score(&(RudroidJoydev){.na = 3}));
  int fd = mkstemp(path);
  assert(fd >= 0);
  close(fd);
  setenv("LEGACY_TOML", path, 1);
  Settings s = {0};
  change("aspect", "aspect");
  assert(refresh(&s));
  assert(s.buttons[SOUTH].code == 53 && s.buttons[NORTH].code == 65 &&
         s.buttons[SELECT].x == 350);
  assert(s.mouse_start == 1);
  assert(s.buttons[L1].code == POINTER && s.buttons[R1].code == MOUSE);
  Rect r = viewport(s, 1280, 720);
  assert(r.x == 160 && r.w == 960 && r.y == 0 && r.h == 720);
  r = viewport(s, 640, 480);
  assert(r.x == 0 && r.y == 0 && r.w == 640 && r.h == 480);
  change("aspect", "stretch");
  assert(refresh(&s));
  r = viewport(s, 1280, 720);
  assert(r.x == 0 && r.w == 1280);
  change("aspect", "crop");
  assert(refresh(&s));
  r = viewport(s, 1280, 720);
  assert(r.y == -120 && r.h == 960);
  change("aspect", "original");
  assert(refresh(&s));
  r = viewport(s, 1280, 720);
  assert(r.x == 300 && r.y == 105);
  change("BUTTON_A = \"x\"", "BUTTON_A = \"enter\"");
  assert(refresh(&s) && s.buttons[SOUTH].code == 36);
  change("fps = 0", "fps = 20");
  assert(refresh(&s) && s.fps == 20);
  change("fps = 0", "fps = -1");
  assert(!refresh(&s) && s.fps == 20);
  change("fps = 0", "fps = 241");
  assert(!refresh(&s) && s.fps == 20);
  change("350,374", "900,374");
  assert(!refresh(&s) && s.fps == 20);
  change("680", "800");
  assert(!refresh(&s) && s.width == 680);
  change("aspect", "aspect");
  assert(refresh(&s) && s.fps == 0);
  pace(0);
  int64_t begin = now_ns();
  for (int i = 0; i < 20; i++)
    pace(20);
  int64_t elapsed = now_ns() - begin;
  assert(elapsed >= 1000000000LL);
  printf("20 intervals at 20 fps: %.3f s\n", elapsed / 1e9);
  unlink(path);
  puts("settings tests passed");
}
