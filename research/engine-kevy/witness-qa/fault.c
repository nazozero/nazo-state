#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int enabled(const char *point) {
    const char *want = getenv("NAZO_WITNESS_POINT");
    const char *armed = getenv("NAZO_WITNESS_ARMED");
    return want && armed && strcmp(want, point) == 0 && access(armed, F_OK) == 0;
}

static int fd_path_ends(int fd, const char *tail) {
    char link[64], actual[PATH_MAX];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, actual, sizeof actual);
    size_t suffix = strlen(tail);
    return n >= 0 && (size_t)n >= suffix && !memcmp(actual + n - suffix, tail, suffix);
}

static void signal_and_wait(const char *data) {
    const char *event = getenv("NAZO_WITNESS_EVENT");
    ssize_t (*emit)(int, const void *, size_t) = dlsym(RTLD_NEXT, "write");
    int marker = open(event, O_WRONLY | O_CREAT | O_EXCL, 0600);
    if (marker < 0 || emit(marker, data, strlen(data)) != (ssize_t)strlen(data))
        _exit(211);
    close(marker);
    for (;;)
        pause();
}

ssize_t write(int fd, const void *buf, size_t size) {
    ssize_t (*emit)(int, const void *, size_t) = dlsym(RTLD_NEXT, "write");
    // A complete 20-byte frame header precedes this real short payload write.
    if (size > 40 && enabled("partial") && fd_path_ends(fd, "/lane-0/state.wal")) {
        size_t part = size / 2;
        if (emit(fd, buf, part) != (ssize_t)part)
            _exit(212);
        signal_and_wait("partial lane-0 payload, no fdatasync");
    }
    return emit(fd, buf, size);
}

int fsync(int fd) {
    int (*sync_file)(int) = dlsym(RTLD_NEXT, "fsync");
    int rc = sync_file(fd);
    if (rc == 0 && enabled("checkpoint") && fd_path_ends(fd, "/lane-0"))
        signal_and_wait("control checkpoint and lane-0 directory synchronized");
    return rc;
}
