#pragma once
// Linux joydev clients. Define _GNU_SOURCE before including system headers.
#include <fcntl.h>
#include <glob.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <unistd.h>
#include <linux/input.h>
#include <linux/joystick.h>
#include <string.h>

typedef struct {
  unsigned short buttons[KEY_MAX - BTN_MISC + 1];
  unsigned char axes[ABS_CNT], nb, na;
  char name[256];
} RudroidJoydev;

// Motion sensors can expose ABS_X/Y too. Require gamepad buttons, then
// prefer the logical controller over the underlying physical device.
static int rudroid_joydev_score(const RudroidJoydev *j) {
  if (j->na > ABS_CNT || strcasestr(j->name, "motion") ||
      strcasestr(j->name, "gyro") || strcasestr(j->name, "accelerometer"))
    return 0;
  int faces = 0, menu = 0;
  for (int i = 0; i < j->nb; i++) {
    int code = j->buttons[i];
    faces += code == BTN_SOUTH || code == BTN_EAST ||
             code == BTN_NORTH || code == BTN_WEST;
    menu += code == BTN_START || code == BTN_SELECT;
  }
  if (faces < 2)
    return 0;
  int virtual_pad = strcasestr(j->name, "inputplumber") ||
                    strcasestr(j->name, "virtual");
  return faces + menu + (virtual_pad ? 16 : 0);
}

static inline int rudroid_joydev_open(RudroidJoydev *selected, const char *override) {
  glob_t paths = {0};
  int best = -1, score = 0;
  const char *chosen = NULL;
  if (!override || !*override) {
    override = NULL;
    glob("/dev/input/js[0-9]*", 0, NULL, &paths);
  }
  for (size_t i = 0; i < (override ? 1 : paths.gl_pathc); i++) {
    const char *path = override ? override : paths.gl_pathv[i];
    int fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
    if (fd < 0)
      continue;
    RudroidJoydev j = {0};
    ioctl(fd, JSIOCGNAME(sizeof j.name - 1), j.name);
    if (ioctl(fd, JSIOCGBTNMAP, j.buttons) < 0 ||
        ioctl(fd, JSIOCGAXMAP, j.axes) < 0 ||
        ioctl(fd, JSIOCGBUTTONS, &j.nb) < 0 ||
        ioctl(fd, JSIOCGAXES, &j.na) < 0 || rudroid_joydev_score(&j) <= score) {
      close(fd);
      continue;
    }
    if (best >= 0)
      close(best);
    best = fd;
    score = rudroid_joydev_score(&j);
    *selected = j;
    chosen = path;
  }
  if (best >= 0)
    fprintf(stderr, "joydev: controller %s (%s)\n", chosen, selected->name);
  else
    fprintf(stderr, "joydev: no usable controller at %s\n",
            override ? override : "/dev/input/js*");
  globfree(&paths);
  return best;
}
