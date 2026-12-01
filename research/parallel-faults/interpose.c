#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

/* Correctness controller, never a performance preload. A held fsync has
 * actually completed before its return is delayed. Injected EIO is synthetic;
 * this is not a physical writeback-error or power-loss experiment. */
static atomic_uint syncs;
static atomic_uint writes;
static atomic_int injected;

static const char *mode(void) {
    const char *s = getenv("NAZO_PARALLEL_FAULT_MODE");
    return s ? s : "";
}
static int path(char out[PATH_MAX], const char *name) {
    const char *root = getenv("NAZO_PARALLEL_FAULT_ROOT");
    if (!root) return 0;
    int n = snprintf(out, PATH_MAX, "%s/%s", root, name);
    return n > 0 && n < PATH_MAX;
}
static int armed(void) {
    char p[PATH_MAX];
    return path(p, "armed") && access(p, F_OK) == 0;
}
static int released(void) {
    char p[PATH_MAX];
    return path(p, "release-first") && access(p, F_OK) == 0;
}
static int s4_mode(void) {
    return strncmp(mode(), "s4-", 3) == 0;
}
static int delayed_mode(void) {
    return !strcmp(mode(), "reverse") || !strcmp(mode(), "error-race")
        || s4_mode();
}
static int delayed_error(void) {
    return !strcmp(mode(), "error-race")
        || !strcmp(mode(), "s4-singleton-error")
        || !strcmp(mode(), "s4-batch-error");
}
static int matches(int fd, const char *suffix) {
    if (!armed()) return 0;
    char link[64], actual[PATH_MAX], expected[PATH_MAX];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, actual, sizeof actual - 1);
    if (n < 0) return 0;
    actual[n] = 0;
    return path(expected, suffix) && strcmp(actual, expected) == 0;
}
static int lane(int fd) {
    return matches(fd, "store/lane-0/state.wal")
        || matches(fd, "store/lane-1/state.wal");
}
static void marker(const char *name) {
    int saved = errno;
    char p[PATH_MAX];
    if (!path(p, name)) _exit(96);
    int fd = (int)syscall(SYS_openat, AT_FDCWD, p,
                         O_WRONLY | O_CREAT | O_CLOEXEC, 0600);
    if (fd < 0) _exit(96);
    (void)syscall(SYS_close, fd);
    errno = saved;
}
static void wait_release(void) {
    char p[PATH_MAX];
    if (!path(p, "release-first")) _exit(96);
    struct timespec start, now, delay = {.tv_sec = 0, .tv_nsec = 1000000};
    clock_gettime(CLOCK_MONOTONIC, &start);
    while (access(p, F_OK) != 0) {
        nanosleep(&delay, NULL);
        clock_gettime(CLOCK_MONOTONIC, &now);
        if (now.tv_sec - start.tv_sec > 20) _exit(97);
    }
}

ssize_t write(int fd, const void *buffer, size_t length) {
    if (lane(fd) && strncmp(mode(), "write-", 6) == 0) {
        unsigned n = atomic_fetch_add(&writes, 1);
        if (n == 0 && !strcmp(mode(), "write-short") && length > 1) {
            marker("write-short-hit");
            return (ssize_t)syscall(SYS_write, fd, buffer, length / 2);
        }
        if (n == 0 && !strcmp(mode(), "write-eintr")) {
            marker("write-eintr-hit"); errno = EINTR; return -1;
        }
        if (n == 0 && !strcmp(mode(), "write-zero")) {
            marker("write-zero-hit"); return 0;
        }
        if (!strcmp(mode(), "write-eio")) {
            if (n == 0 && length > 1)
                return (ssize_t)syscall(SYS_write, fd, buffer, length / 2);
            if (n == 1) { marker("write-eio-hit"); errno = EIO; return -1; }
        }
    }
    return (ssize_t)syscall(SYS_write, fd, buffer, length);
}

int fdatasync(int fd) {
    if (!lane(fd)) return (int)syscall(SYS_fdatasync, fd);
    unsigned n = atomic_fetch_add(&syncs, 1);
    int result = (int)syscall(SYS_fdatasync, fd);
    int saved = errno;
    if (result != 0) { errno = saved; return result; }
    if (s4_mode() && n == 1) {
        marker("second-sync-complete");
        marker(released() ? "second-sync-after-release" : "second-sync-before-release");
    }
    if (s4_mode() && n >= 2) marker("extra-sync-complete");
    if (delayed_mode() && n == 0) {
        marker("first-sync-held");
        wait_release();
        if (delayed_error()) {
            marker("delayed-eio-hit"); errno = EIO; return -1;
        }
        marker("first-sync-released");
    }
    if (!strcmp(mode(), "sync-eio") && atomic_exchange(&injected, 1) == 0) {
        marker("sync-eio-hit"); errno = EIO; return -1;
    }
    errno = saved;
    return result;
}
