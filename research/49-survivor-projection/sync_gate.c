// Linux test interposer. Pause before the first two fdatasyncs on lane-0
// after "armed". Other files and every released call use the real syscall.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static _Atomic unsigned sequence;
static int path(char *out, const char *dir, const char *suffix, unsigned ticket) {
    int n = snprintf(out, PATH_MAX, "%s/%s%u", dir, suffix, ticket);
    return n > 0 && n < PATH_MAX;
}
int fdatasync(int fd) {
    const char *dir = getenv("FOLD_GATE");
    char name[PATH_MAX], link[64], target[PATH_MAX];
    if (dir && path(name, dir, "armed", 0) && access(name, F_OK) == 0) {
        snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
        ssize_t n = readlink(link, target, sizeof(target) - 1);
        if (n >= 0) {
            target[n] = 0;
            const char *base = strrchr(target, '/');
            if (base && strcmp(base, "/lane-0") == 0) {
                if (!path(name, dir, "calls", 0)) { errno = EINVAL; return -1; }
                int calls = open(name, O_WRONLY | O_CREAT | O_APPEND, 0600);
                if (calls < 0) return -1;
                ssize_t counted = write(calls, ".", 1);
                close(calls);
                if (counted != 1) { errno = EIO; return -1; }
                unsigned ticket = atomic_fetch_add(&sequence, 1) + 1;
                if (ticket <= 2) {
                    if (!path(name, dir, "entered", ticket)) { errno = EINVAL; return -1; }
                    int mark = open(name, O_WRONLY | O_CREAT | O_EXCL, 0600);
                    if (mark < 0) return -1;
                    close(mark);
                    if (!path(name, dir, "release", ticket)) { errno = EINVAL; return -1; }
                    unsigned waited = 0;
                    while (access(name, F_OK) != 0) {
                        if (++waited > 15000) { errno = ETIMEDOUT; return -1; }
                        usleep(1000);
                    }
                }
            }
        }
    }
    return syscall(SYS_fdatasync, fd);
}
