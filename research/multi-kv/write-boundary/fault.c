#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static int cut, writes, rejected, syncs;

static int wal(int fd) {
    char proc[40], path[4096];
    snprintf(proc, sizeof proc, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(proc, path, sizeof path);
    return n >= 10 && memcmp(path + n - 10, "/state.wal", 10) == 0;
}

void write_boundary_mark(int n) {
    cut = n;
    if (n) {
        writes = rejected = syncs = 0;
        return;
    }
    char line[160];
    n = snprintf(line, sizeof line,
        "{\"wal_writes_attempted\":%d,\"wal_writes_rejected\":%d,\"successful_real_fdatasync\":%d}\n",
        writes, rejected, syncs);
    syscall(SYS_write, STDERR_FILENO, line, (size_t)n);
}

ssize_t write(int fd, const void *p, size_t n) {
    if (cut && wal(fd) && ++writes == cut) {
        ++rejected;
        errno = ENOSPC;
        return -1;
    }
    return syscall(SYS_write, fd, p, n);
}
int fdatasync(int fd) {
    int r = (int)syscall(SYS_fdatasync, fd);
    if (cut && !r && wal(fd)) ++syncs;
    return r;
}

