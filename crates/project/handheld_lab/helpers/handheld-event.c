// INPUT:  Linux evdev、sysfs、poll 与设备名称/超时/事件数参数
// OUTPUT: main()；匹配输入设备的有界事件观测文本
// POS:    为端到端测试确认真实消费者可见的按键事件
#define _POSIX_C_SOURCE 200809L

#include <errno.h>
#include <linux/input.h>
#include <poll.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static bool parse_uint(const char *text, unsigned int maximum, unsigned int *value) {
    char *end = NULL;
    errno = 0;
    unsigned long parsed = strtoul(text, &end, 10);
    if (errno != 0 || end == text || *end != '\0' || parsed > maximum) return false;
    *value = (unsigned int)parsed;
    return true;
}

static long long monotonic_ms(void) {
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now) != 0) return 0;
    return (long long)now.tv_sec * 1000LL + now.tv_nsec / 1000000LL;
}

struct selection {
    const char *needle;
    int fd;
    char event[128], name[256];
};
#include "../../../capability/linux/evdev/evdev.h"

static void select_event(const char *event, const char *id, const char *name, void *user) {
    struct selection *s = user;
    if (s->fd >= 0 || !strstr(name, s->needle)) return;
    int fd = rd_event_open(event, id);
    if (fd < 0) {
        if (fd != -ENOENT && fd != -ENODEV) s->fd = fd;
        return;
    }
    s->fd = fd;
    snprintf(s->event, sizeof s->event, "%s", event);
    snprintf(s->name, sizeof s->name, "%s", name);
}

int main(int argc, char **argv) {
    if (argc < 2 || argc > 4) {
        fprintf(stderr, "usage: %s NAME_SUBSTRING [TIMEOUT_MS] [EVENT_COUNT]\n", argv[0]);
        return 64;
    }
    unsigned int timeout_ms = 5000;
    unsigned int event_count = 4;
    if (argc >= 3 && !parse_uint(argv[2], 300000, &timeout_ms)) {
        fprintf(stderr, "invalid timeout: %s\n", argv[2]);
        return 64;
    }
    if (argc >= 4 && (!parse_uint(argv[3], 10000, &event_count) || event_count == 0)) {
        fprintf(stderr, "invalid event count: %s\n", argv[3]);
        return 64;
    }

    struct selection selected = {.needle = argv[1], .fd = -ENOENT};
    int rc = rd_events(select_event, &selected);
    int input = rc < 0 ? rc : selected.fd;
    if (input < 0) {
        fprintf(stderr, "input device %s: %s\n", argv[1], strerror(-input));
        return input == -ENOENT ? 66 : 1;
    }
    printf("device=/dev/input/%s name=%s\n", selected.event, selected.name);
    fflush(stdout);

    long long deadline = monotonic_ms() + timeout_ms;
    unsigned int observed = 0;
    while (observed < event_count) {
        long long remaining = deadline - monotonic_ms();
        if (remaining <= 0) {
            fprintf(stderr, "timed out after %u ms with %u events\n", timeout_ms, observed);
            close(input);
            return 124;
        }
        struct pollfd descriptor = {.fd = input, .events = POLLIN, .revents = 0};
        int status = poll(&descriptor, 1, remaining > 2147483647LL ? 2147483647 : (int)remaining);
        if (status < 0) {
            if (errno == EINTR) continue;
            perror("poll input device");
            close(input);
            return 1;
        }
        if (status == 0) continue;
        struct input_event event;
        ssize_t bytes = read(input, &event, sizeof(event));
        if (bytes < 0 && (errno == EAGAIN || errno == EINTR)) continue;
        if (bytes != (ssize_t)sizeof(event)) {
            fprintf(stderr, "short input event read\n");
            close(input);
            return 1;
        }
        printf("event type=%u code=%u value=%d\n", event.type, event.code, event.value);
        fflush(stdout);
        observed++;
    }
    close(input);
    return 0;
}
