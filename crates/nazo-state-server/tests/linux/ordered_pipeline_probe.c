#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <unistd.h>

/* Arm only after startup. Each test has a private directory and one writer. */
static int active(int fd) {
    struct stat actual, expected;
    return access("armed", F_OK) == 0 && fstat(fd, &actual) == 0 &&
        stat("state.wal", &expected) == 0 && actual.st_ino == expected.st_ino &&
        actual.st_dev == expected.st_dev;
}
static void event(char code) {
    int fd = open("events", O_APPEND | O_CREAT | O_WRONLY, 0600);
    if (fd < 0 || syscall(SYS_write, fd, &code, 1) != 1) _exit(90);
    close(fd);
    if (code == 'w' || code == 'v')
        while (access("write-gate", F_OK) == 0) usleep(1000);
}
ssize_t write(int fd, const void *ptr, size_t n) {
    if (active(fd)) {
        event('w');
        /* A scheduling boundary may leave one frame in the first turn. */
        if (getenv("CUT")) {
            static int started;
            if (started++) { errno = ENOSPC; return -1; }
            return syscall(SYS_write, fd, ptr, n < 20 ? n : 20);
        }
    }
    return syscall(SYS_write, fd, ptr, n);
}
ssize_t writev(int fd, const struct iovec *iov, int n) {
    if (active(fd)) {
        event('v');
        if (getenv("CUT")) {
            static int started;
            if (started++) { errno = ENOSPC; return -1; }
            /* One full command and the next 20-byte header. */
            return syscall(SYS_writev, fd, iov, n < 3 ? n : 3);
        }
    }
    return syscall(SYS_writev, fd, iov, n);
}
int fdatasync(int fd) {
    if (!active(fd)) return syscall(SYS_fdatasync, fd);
    event('s');
    while (access("gate", F_OK) == 0) usleep(1000);
    int result = syscall(SYS_fdatasync, fd);
    if (result == 0 && getenv("POST_EIO")) { errno = EIO; return -1; }
    return result;
}
