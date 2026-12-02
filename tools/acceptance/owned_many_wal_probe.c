#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <unistd.h>

/* Restrict injection to the armed test child's exact WAL inode. */
static int target(int fd) {
    const char *wal = getenv("NAZO_OWNED_WAL");
    const char *armed = getenv("NAZO_OWNED_ARMED");
    struct stat expected, actual;
    return wal && armed && access(armed, F_OK) == 0 && stat(wal, &expected) == 0 &&
           fstat(fd, &actual) == 0 && expected.st_dev == actual.st_dev && expected.st_ino == actual.st_ino;
}

static void event(const char *text) {
    int out = open(getenv("NAZO_OWNED_EVENTS"), O_WRONLY | O_APPEND | O_CREAT | O_CLOEXEC, 0600);
    if (out < 0 || syscall(SYS_write, out, text, strlen(text)) != (ssize_t)strlen(text)) _exit(107);
    if (close(out) != 0) _exit(108);
}

ssize_t write(int fd, const void *data, size_t len) {
    static unsigned writes;
    if (target(fd)) {
        const char *mode = getenv("NAZO_OWNED_PHASE");
        ++writes;
        if (writes == 1 && strcmp(mode, "enospc-header") == 0) {
            event("header-enospc\n");
            errno = ENOSPC;
            return -1;
        }
        if (writes == 2 && (strcmp(mode, "enospc-partial") == 0 || strcmp(mode, "kill-partial") == 0)) {
            if (len < 2) _exit(109);
            ssize_t written = syscall(SYS_write, fd, data, len / 2);
            if (written != (ssize_t)(len / 2)) _exit(110);
            event("payload-partial\n");
            if (strcmp(mode, "kill-partial") == 0) raise(SIGSTOP);
            return written;
        }
        if (writes == 3 && strcmp(mode, "enospc-partial") == 0) {
            event("payload-enospc\n");
            errno = ENOSPC;
            return -1;
        }
    }
    return syscall(SYS_write, fd, data, len);
}

/* Fault-only legal short write preserves the existing frame-boundary controls. */
ssize_t writev(int fd, const struct iovec *iov, int count) {
    if (target(fd) && count > 0)
        return write(fd, iov[0].iov_base, iov[0].iov_len);
    return syscall(SYS_writev, fd, iov, count);
}

int fdatasync(int fd) {
    int result = (int)syscall(SYS_fdatasync, fd);
    if (result != 0 || !target(fd)) return result;
    const char *mode = getenv("NAZO_OWNED_PHASE");
    event("real-sync-ok\n");
    if (strcmp(mode, "eio-postsync") == 0) {
        event("postsync-eio\n");
        errno = EIO;
        return -1;
    }
    if (strcmp(mode, "kill-postsync") == 0) raise(SIGSTOP);
    return result;
}
