#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int fdatasync(int fd) {
    static int (*real_sync)(int);
    if (!real_sync) real_sync = dlsym(RTLD_NEXT, "fdatasync");
    const char *arm = getenv("KEVY_PROBE_ARM");
    const char *mode = getenv("KEVY_PROBE_FAULT");
    char proc[64], path[PATH_MAX];
    snprintf(proc, sizeof(proc), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(proc, path, sizeof(path) - 1);
    if (n >= 0) path[n] = '\0';
    int armed = arm && mode && access(arm, F_OK) == 0 && n >= 0 && strstr(path, "/aof-");
    if (armed && strcmp(mode, "eio") == 0) {
        errno = EIO;
        return -1;
    }
    int ret = real_sync(fd);
    if (armed && strcmp(mode, "exit_after_sync") == 0 && ret == 0) _exit(86);
    return ret;
}
