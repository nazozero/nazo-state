#define _GNU_SOURCE
#include <dlfcn.h>
#include <unistd.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <limits.h>

int fdatasync(int fd) {
    int (*real_sync)(int) = dlsym(RTLD_NEXT, "fdatasync");
    int result = real_sync(fd);
    const char *arm = getenv("KEVY_PROBE_ARM");
    if (result == 0 && arm && access(arm, F_OK) == 0) {
        char fdpath[64], path[PATH_MAX];
        snprintf(fdpath, sizeof(fdpath), "/proc/self/fd/%d", fd);
        ssize_t n = readlink(fdpath, path, sizeof(path)-1);
        if (n > 0) {
            path[n] = '\0';
            if (strstr(path, "/aof-0.aof")) {
                const char msg[] = "injected process crash after successful shard0 fdatasync, before shard1 commit\n";
                write(STDERR_FILENO, msg, sizeof(msg)-1);
                _exit(88);
            }
        }
    }
    return result;
}
