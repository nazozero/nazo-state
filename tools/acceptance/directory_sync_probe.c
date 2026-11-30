#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Correctness-only interposition. Never preload this into a performance run. */
int fsync(int fd) {
    static atomic_int injected = 0;
    int (*real_fsync)(int) = dlsym(RTLD_NEXT, "fsync");
    if (real_fsync == NULL) { errno = ENOSYS; return -1; }
    char descriptor[64], path[PATH_MAX];
    snprintf(descriptor, sizeof descriptor, "/proc/self/fd/%d", fd);
    ssize_t size = readlink(descriptor, path, sizeof path - 1);
    if (size < 0) return real_fsync(fd);
    path[size] = '\0';
    const char *target = getenv("NAZO_DIRECTORY_FAIL_PARENT");
    if (target == NULL || strcmp(path, target) != 0) return real_fsync(fd);
    int fail = atomic_exchange(&injected, 1) == 0;
    int result = fail ? -1 : real_fsync(fd);
    int saved_errno = fail ? EIO : errno;
    const char *log = getenv("NAZO_DIRECTORY_SYNC_LOG");
    if (log != NULL) {
        int output = open(log, O_WRONLY | O_CREAT | O_APPEND, 0600);
        if (output >= 0) {
            const char *event = fail ? "injected-eio\n" :
                                result == 0 ? "successful-resync\n" : "resync-error\n";
            (void)write(output, event, strlen(event));
            (void)close(output);
        }
    }
    errno = saved_errno;
    return result;
}
