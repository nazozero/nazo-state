#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Each regression process is single-threaded. Only the test arms the shim. */
static int hits;

void reset_fault_count(void) {
    hits = 0;
}

int fault_count(void) {
    return hits;
}

static int mode_is(const char *name) {
    const char *value = getenv("NAZO_TEST_FAULT");
    return value && strcmp(value, name) == 0;
}

static void pause_for_parent(void) {
    static const char marker[] = "paused\n";
    syscall(SYS_write, STDOUT_FILENO, marker, sizeof(marker) - 1);
    raise(SIGSTOP);
}

ssize_t write(int fd, const void *buf, size_t count) {
    if (mode_is("short-then-eio") && fd > STDERR_FILENO) {
        if (++hits == 1) {
            return syscall(SYS_write, fd, buf, count < 5 ? count : 5);
        }
        errno = EIO;
        return -1;
    }
    return syscall(SYS_write, fd, buf, count);
}

int fdatasync(int fd) {
    struct stat st;
    if (mode_is("sync-eio") || (mode_is("empty-sync-eio") &&
        fstat(fd, &st) == 0 && st.st_size == 0)) {
        ++hits;
        errno = EIO;
        return -1;
    }
    if (mode_is("before-sync")) {
        pause_for_parent();
    }
    int result = syscall(SYS_fdatasync, fd);
    if (result == 0 && mode_is("after-sync")) {
        pause_for_parent();
    }
    return result;
}
