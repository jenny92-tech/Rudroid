// INPUT: production helper with recording Linux syscall substitutes
// OUTPUT: assertions for direct-touch setup, real event sequence and cleanup
// POS: no uinput/device access; run in the existing Linux helper build image
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <linux/uinput.h>
#include <signal.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static int opens, closes, creates, destroys, event_writes, fail_write;
static bool direct, abs_enabled, touch_enabled, axes[ABS_CNT];
static struct uinput_user_dev recorded_setup;
static struct input_event events[64];
static size_t event_count;

static int record_open(const char *path, int flags, ...) {
    assert(strcmp(path, "/dev/uinput") == 0);
    assert(flags == (O_WRONLY | O_NONBLOCK));
    ++opens;
    return 73;
}
static int record_close(int fd) { assert(fd == 73); ++closes; return 0; }
static int record_ioctl(int fd, unsigned long request, ...) {
    assert(fd == 73);
    if (request == UI_DEV_CREATE) { ++creates; return 0; }
    if (request == UI_DEV_DESTROY) { ++destroys; return 0; }
    va_list ap; va_start(ap, request); int value = va_arg(ap, int); va_end(ap);
    if (request == UI_SET_EVBIT && value == EV_ABS) abs_enabled = true;
    else if (request == UI_SET_PROPBIT && value == INPUT_PROP_DIRECT) direct = true;
    else if (request == UI_SET_KEYBIT && value == BTN_TOUCH) touch_enabled = true;
    else if (request == UI_SET_ABSBIT) { assert(value >= 0 && value < ABS_CNT); axes[value] = true; }
    else assert(request == UI_SET_EVBIT && value == EV_KEY);
    return 0;
}
static ssize_t record_write(int fd, const void *data, size_t bytes) {
    assert(fd == 73);
    if (bytes == sizeof(recorded_setup)) {
        memcpy(&recorded_setup, data, bytes);
        return (ssize_t)bytes;
    }
    assert(bytes % sizeof(struct input_event) == 0);
    if (++event_writes == fail_write) { errno = EIO; return -1; }
    size_t count = bytes / sizeof(struct input_event);
    assert(event_count + count <= sizeof(events) / sizeof(events[0]));
    memcpy(events + event_count, data, bytes); event_count += count;
    return (ssize_t)bytes;
}
static int record_sleep(const struct timespec *requested, struct timespec *remaining) {
    (void)remaining;
    assert(requested->tv_sec >= 0 && requested->tv_sec <= 10);
    assert(requested->tv_nsec >= 0 && requested->tv_nsec < 1000000000L);
    return 0;
}

#define main handheld_input_main
#define open record_open
#define close record_close
#define ioctl record_ioctl
#define write record_write
#define nanosleep record_sleep
#include "../helpers/handheld-input.c"
#undef main

static void reset(int failure) {
    assert(device_fd == -1);
    opens = closes = creates = destroys = event_writes = 0;
    fail_write = failure; event_count = 0;
    direct = abs_enabled = touch_enabled = false;
    memset(axes, 0, sizeof(axes)); memset(events, 0, sizeof(events));
}
static void check_event(size_t index, int type, int code, int value) {
    assert(index < event_count);
    assert(events[index].type == type && events[index].code == code && events[index].value == value);
}
static void check_closed_release(void) {
    assert(opens == 1 && creates == 1 && destroys == 1 && closes == 1);
    assert(device_fd == -1 && touch_device == 0);
    check_event(event_count - 2, EV_KEY, BTN_TOUCH, 0);
    check_event(event_count - 1, EV_SYN, SYN_REPORT, 0);
}
int main(void) {
    char *tap[] = {"handheld-input", "touch", "25054", "46421", "100"};
    reset(0); assert(handheld_input_main(5, tap) == 0);
    assert(direct && abs_enabled && touch_enabled);
    assert(axes[ABS_X] && axes[ABS_Y] && axes[ABS_MT_SLOT] && axes[ABS_MT_PRESSURE]);
    assert(recorded_setup.absmin[ABS_X] == 0 && recorded_setup.absmax[ABS_X] == 65535);
    assert(recorded_setup.absmin[ABS_Y] == 0 && recorded_setup.absmax[ABS_Y] == 65535);
    assert(recorded_setup.absmax[ABS_MT_SLOT] == 0 && recorded_setup.absmax[ABS_MT_PRESSURE] == 1);
    check_event(0, EV_ABS, ABS_X, 25054); check_event(1, EV_ABS, ABS_Y, 46421);
    check_event(2, EV_ABS, ABS_MT_PRESSURE, 1); check_event(3, EV_KEY, BTN_TOUCH, 1);
    check_event(4, EV_SYN, SYN_REPORT, 0); check_event(6, EV_KEY, BTN_TOUCH, 0);
    check_event(7, EV_SYN, SYN_REPORT, 0); check_closed_release();
    for (int failure = 5; failure <= 6; ++failure) {
        reset(failure); assert(handheld_input_main(5, tap) == 1);
        check_closed_release();
    }
    for (size_t index = 0; index < 3; ++index) {
        const char *bad[] = {"", "-1", "+1", " 1", "1.0", "65536", "99999999999999999999999999"};
        for (size_t item = 0; item < sizeof(bad) / sizeof(bad[0]); ++item) {
            char *argv[] = {"handheld-input", "touch", "0", "65535", "10000"};
            argv[index + 2] = (char *)bad[item]; reset(0);
            /* 65536 is invalid for both coordinates and hold. */
            assert(handheld_input_main(5, argv) == 64 && opens == 0);
        }
    }
    reset(0); assert(handheld_input_main(3, tap) == 64 && opens == 0);
    reset(0); assert(handheld_input_main(6, tap) == 64 && opens == 0);
    unsigned int value;
    assert(parse_hold("10000", &value) && value == 10000);
    assert(!parse_hold("10001", &value));
    puts("direct touch event/cleanup/argument tests passed");
    return 0;
}
