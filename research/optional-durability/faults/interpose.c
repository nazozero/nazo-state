#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static _Atomic int partial = 0;

static int armed_wal(int fd) {
    const char *root = getenv("NAZO_FAULT_CONTROL");
    if (!root) return 0;
    char marker[4096], proc[64], target[4096];
    snprintf(marker, sizeof(marker), "%s/armed", root);
    if (access(marker, F_OK)) return 0;
    snprintf(proc, sizeof(proc), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(proc, target, sizeof(target)-1);
    if (n < 0) return 0;
    target[n] = 0;
    size_t len = strlen(target);
    return len >= 10 && strcmp(target + len - 10, "/state.wal") == 0;
}

static void trace(const char *event, size_t bytes) {
    const char *root = getenv("NAZO_FAULT_CONTROL");
    char file[4096], line[256], name[32] = {0};
    snprintf(file, sizeof(file), "%s/syscalls.txt", root);
    pthread_getname_np(pthread_self(), name, sizeof(name));
    int n = snprintf(line, sizeof(line), "%s %ld %s %zu\n", event, syscall(SYS_gettid), name, bytes);
    int fd = open(file, O_WRONLY | O_CREAT | O_APPEND, 0600);
    if (fd >= 0) { syscall(SYS_write, fd, line, n); close(fd); }
}

ssize_t write(int fd, const void *buf, size_t n) {
    ssize_t (*real_write)(int,const void*,size_t) = dlsym(RTLD_NEXT, "write");
    if (armed_wal(fd)) {
        trace("write", n);
        const char *mode = getenv("NAZO_FAULT_MODE");
        if (!strcmp(mode, "write-eio")) { trace("injected_write_eio", EIO); errno = EIO; return -1; }
        if (!strcmp(mode, "partial-enospc")) {
            if (!atomic_exchange(&partial, 1)) {
                ssize_t wrote = real_write(fd, buf, n > 1 ? n / 2 : n);
                trace("partial_return", wrote > 0 ? (size_t)wrote : 0);
                return wrote;
            }
            trace("injected_enospc", ENOSPC);
            errno = ENOSPC; return -1;
        }
        if (!strcmp(mode, "block-write")) {
            char release[4096], blocked[4096];
            snprintf(release, sizeof(release), "%s/release", getenv("NAZO_FAULT_CONTROL"));
            if (access(release, F_OK)) {
                trace("block_enter", 0);
                snprintf(blocked, sizeof(blocked), "%s/blocked", getenv("NAZO_FAULT_CONTROL"));
                int marker = open(blocked, O_WRONLY | O_CREAT, 0600);
                if (marker >= 0) { syscall(SYS_write, marker, "1", 1); close(marker); }
            }
            while (access(release, F_OK)) usleep(1000);
        }
    }
    return real_write(fd, buf, n);
}

int fdatasync(int fd) {
    int (*real_sync)(int) = dlsym(RTLD_NEXT, "fdatasync");
    if (armed_wal(fd)) {
        trace("fdatasync", 0);
        if (!strcmp(getenv("NAZO_FAULT_MODE"), "sync-eio")) { trace("injected_sync_eio", EIO); errno = EIO; return -1; }
    }
    return real_sync(fd);
}
