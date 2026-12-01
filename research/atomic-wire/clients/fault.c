/* Isolated loopback service fault probe. Non-WAL operations are forwarded. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static unsigned wal_writes;

static int wal_armed(int fd) {
    const char *gate = getenv("NAZO_ATOMIC_ARM");
    if (!gate || access(gate, F_OK) != 0) return 0;
    char fd_name[64], target[4096];
    (void)snprintf(fd_name, sizeof fd_name, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(fd_name, target, sizeof target - 1);
    if (n < 10) return 0;
    target[n] = '\0';
    return strcmp(target + n - 10, "/state.wal") == 0;
}

static void note(const char *kind, long rc, int err) {
    int saved = errno;
    const char *path = getenv("NAZO_ATOMIC_EVENTS");
    if (path) {
        int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
        if (fd >= 0) {
            char line[128];
            int n = snprintf(line, sizeof line, "%s,%ld,%d\n", kind, rc, err);
            if (n > 0 && (size_t)n < sizeof line) (void)syscall(SYS_write, fd, line, n);
            close(fd);
        }
    }
    errno = saved;
}

ssize_t write(int fd, const void *buf, size_t len) {
    const char *mode = getenv("NAZO_ATOMIC_CASE");
    if (!mode || strcmp(mode, "enospc-payload") != 0 || !wal_armed(fd))
        return syscall(SYS_write, fd, buf, len);
    ++wal_writes;
    if (wal_writes == 1) {
        ssize_t rc = syscall(SYS_write, fd, buf, len);
        note("wal-header", rc, rc < 0 ? errno : 0);
        return rc;
    }
    int full = open("/dev/full", O_WRONLY | O_CLOEXEC);
    if (full < 0) {
        note("dev-full-open", -1, errno);
        return -1;
    }
    ssize_t rc = syscall(SYS_write, full, buf, len);
    int saved = errno;
    close(full);
    note("dev-full-payload", rc, rc < 0 ? saved : 0);
    errno = saved;
    return rc;
}

int fdatasync(int fd) {
    const char *mode = getenv("NAZO_ATOMIC_CASE");
    if (!mode || !wal_armed(fd)) return syscall(SYS_fdatasync, fd);
    if (strcmp(mode, "hold-sync") == 0) {
        note("at-sync-entry", 0, 0);
        const char *release = getenv("NAZO_ATOMIC_RELEASE");
        if (!release) _exit(91);
        const struct timespec step = {0, 2000000};
        while (access(release, F_OK) != 0) (void)nanosleep(&step, NULL);
    }
    int rc = syscall(SYS_fdatasync, fd);
    int saved = errno;
    note("sync-real", rc, rc < 0 ? saved : 0);
    if (rc == 0 && strcmp(mode, "eio-after-sync") == 0) {
        rc = -1;
        saved = EIO;
        note("sync-reported", rc, saved);
    }
    errno = saved;
    return rc;
}

