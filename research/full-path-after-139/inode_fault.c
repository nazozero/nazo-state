#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Linux test interposer. Select one new generation file by suffix. */
int fsync(int fd) {
    int (*real_fsync)(int) = dlsym(RTLD_NEXT, "fsync");
    const char *suffix = getenv("INODE_SUFFIX");
    if (!suffix)
        return real_fsync(fd);
    char name[64], path[4096];
    snprintf(name, sizeof(name), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(name, path, sizeof(path) - 1);
    if (n <= 0)
        return real_fsync(fd);
    path[n] = '\0';
    size_t len = strlen(suffix);
    if ((size_t)n >= len && strcmp(path + n - len, suffix) == 0) {
        if (getenv("INODE_KILL"))
            _exit(78);
        errno = EIO;
        return -1;
    }
    return real_fsync(fd);
}
