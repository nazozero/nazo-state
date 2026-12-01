#define _GNU_SOURCE
#include <fcntl.h>
#include <stdlib.h>
#include <stdio.h>
#include <stdint.h>
#include <unistd.h>
#include <sys/syscall.h>
#include <time.h>
#include <errno.h>

/* Test-only interposition: delay BEFORE the real syscall; never skip, fake,
 * batch or weaken a sync. A private gate enables logging after setup. */
static uint64_t ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
int fdatasync(int fd) {
    const char *gate = getenv("NAZO77_SYNC_GATE");
    int active = gate && access(gate, F_OK) == 0;
    uint64_t begin = ns();
    if (active) {
        const char *delay = getenv("NAZO77_SYNC_DELAY_US");
        if (delay && strtol(delay, 0, 10) > 0) {
            long us = strtol(delay, 0, 10);
            struct timespec t = {us / 1000000, us % 1000000 * 1000};
            while (nanosleep(&t, &t) && errno == EINTR) {}
        }
    }
    uint64_t real = ns();
    int rc = syscall(SYS_fdatasync, fd), saved = errno;
    uint64_t end = ns();
    if (active) {
        const char *path = getenv("NAZO77_SYNC_LOG");
        int log = path ? open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600) : -1;
        if (log >= 0) {
            char line[192];
            int n = snprintf(line, sizeof line, "%llu,%llu,%llu,%d,%d\n",
                (unsigned long long)begin, (unsigned long long)real,
                (unsigned long long)end, fd, rc);
            (void)write(log, line, n);
            close(log);
        }
    }
    errno = saved;
    return rc;
}
