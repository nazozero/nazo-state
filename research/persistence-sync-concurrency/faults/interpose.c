#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

/* Linux correctness controller, never a performance preload. All EIO returns
 * below are synthetic API failures. They do not model actual media corruption.
 * error-race finishes real A sync, pauses its return, permits real B sync, then
 * returns synthetic EIO from A. This makes the unclassified-result window real
 * while deliberately leaving the actual bytes durable. */

static atomic_uint writes_seen;
static atomic_uint syncs_seen;
static atomic_int injected;
static pthread_mutex_t log_lock = PTHREAD_MUTEX_INITIALIZER;

static const char *mode(void) {
    const char *value = getenv("NAZO_FAULT_MODE");
    return value != NULL ? value : "";
}

static int path_for(char out[PATH_MAX], const char *name) {
    const char *root = getenv("NAZO_FAULT_ROOT");
    if (root == NULL) return 0;
    int length = snprintf(out, PATH_MAX, "%s/%s", root, name);
    return length > 0 && length < PATH_MAX;
}

static int armed(void) {
    char path[PATH_MAX];
    return path_for(path, "armed") && access(path, F_OK) == 0;
}

static int matches(int fd, const char *suffix) {
    if (!armed()) return 0;
    char descriptor[64], target[PATH_MAX], expected[PATH_MAX];
    snprintf(descriptor, sizeof descriptor, "/proc/self/fd/%d", fd);
    ssize_t length = readlink(descriptor, target, sizeof target - 1);
    if (length < 0) return 0;
    target[length] = '\0';
    if (!path_for(expected, suffix)) return 0;
    return strcmp(target, expected) == 0;
}

static void event(const char *label) {
    int saved = errno;
    char path[PATH_MAX];
    if (!path_for(path, "events.log")) return;
    pthread_mutex_lock(&log_lock);
    int fd = (int)syscall(SYS_openat, AT_FDCWD, path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (fd >= 0) {
        struct timespec now;
        clock_gettime(CLOCK_MONOTONIC, &now);
        char line[256];
        int length = snprintf(line, sizeof line, "%lld.%09ld %s\n", (long long)now.tv_sec, now.tv_nsec, label);
        if (length > 0 && length < (int)sizeof line) {
            (void)syscall(SYS_write, fd, line, (size_t)length);
        }
        (void)syscall(SYS_close, fd);
    }
    pthread_mutex_unlock(&log_lock);
    errno = saved;
}

static void marker(const char *name) {
    char path[PATH_MAX];
    if (!path_for(path, name)) _exit(97);
    int fd = (int)syscall(SYS_openat, AT_FDCWD, path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (fd < 0) _exit(97);
    (void)syscall(SYS_close, fd);
}

static void wait_release(void) {
    char path[PATH_MAX];
    if (!path_for(path, "release-first")) _exit(97);
    struct timespec delay = { .tv_sec = 0, .tv_nsec = 1000000 };
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    while (access(path, F_OK) != 0) {
        (void)nanosleep(&delay, NULL);
        clock_gettime(CLOCK_MONOTONIC, &now);
        if (now.tv_sec - start.tv_sec > 25) { event("GATE_TIMEOUT"); _exit(98); }
    }
}

ssize_t write(int fd, const void *buffer, size_t length) {
    const char *selected = mode();
    if (matches(fd, "store/state.wal") && strncmp(selected, "write-", 6) == 0) {
        unsigned call = atomic_fetch_add(&writes_seen, 1);
        if (call == 0 && strcmp(selected, "write-short") == 0 && length > 1) {
            event("INJECT_WRITE_SHORT");
            return (ssize_t)syscall(SYS_write, fd, buffer, length / 2);
        }
        if (call == 0 && strcmp(selected, "write-eintr") == 0) {
            event("INJECT_WRITE_EINTR"); errno = EINTR; return -1;
        }
        if (call == 0 && strcmp(selected, "write-zero") == 0) {
            event("INJECT_WRITE_ZERO"); return 0;
        }
        if (strcmp(selected, "write-eio") == 0) {
            if (call == 0 && length > 1) {
                event("INJECT_PARTIAL_BEFORE_EIO");
                return (ssize_t)syscall(SYS_write, fd, buffer, length / 2);
            }
            if (call == 1) { event("INJECT_WRITE_EIO"); errno = EIO; return -1; }
        }
    }
    if (strcmp(selected, "cp-temp-write") == 0 && matches(fd, "store/checkpoint.tmp") && atomic_exchange(&injected, 1) == 0) {
        event("INJECT_CP_TEMP_WRITE_EIO"); errno = EIO; return -1;
    }
    return (ssize_t)syscall(SYS_write, fd, buffer, length);
}

int fdatasync(int fd) {
    if (!matches(fd, "store/state.wal")) return (int)syscall(SYS_fdatasync, fd);
    const char *selected = mode();
    if (strcmp(selected, "error-race") == 0 || strcmp(selected, "reverse") == 0) {
        unsigned call = atomic_fetch_add(&syncs_seen, 1);
        int result = (int)syscall(SYS_fdatasync, fd);
        int saved = errno;
        if (result != 0) { event("UNEXPECTED_REAL_SYNC_FAILURE"); errno = saved; return result; }
        if (call == 0) {
            event("FIRST_REAL_SYNC_DONE_HELD");
            marker("first-sync-held");
            wait_release();
            if (strcmp(selected, "error-race") == 0) {
                event("FIRST_SYNTHETIC_EIO_RETURN"); errno = EIO; return -1;
            }
            event("FIRST_SUCCESS_RETURN");
        } else if (call == 1) {
            event("SECOND_REAL_SYNC_SUCCESS_RETURN");
        } else {
            event("ADDITIONAL_REAL_SYNC_RETURN");
        }
        return 0;
    }
    int result = (int)syscall(SYS_fdatasync, fd);
    if (strcmp(selected, "sync-eio") == 0 && result == 0 && atomic_exchange(&injected, 1) == 0) {
        event("INJECT_SYNC_EIO_AFTER_REAL_SUCCESS"); errno = EIO; return -1;
    }
    return result;
}

int fsync(int fd) {
    const char *selected = mode();
    if (strcmp(selected, "cp-temp-sync") == 0 && matches(fd, "store/checkpoint.tmp") && atomic_exchange(&injected, 1) == 0) {
        event("INJECT_CP_TEMP_SYNC_EIO"); errno = EIO; return -1;
    }
    if (strcmp(selected, "cp-dir-sync") == 0 && matches(fd, "store") && atomic_exchange(&injected, 1) == 0) {
        event("INJECT_CP_DIRECTORY_SYNC_EIO"); errno = EIO; return -1;
    }
    return (int)syscall(SYS_fsync, fd);
}

static int fail_rename(const char *oldpath, const char *newpath) {
    char old_expected[PATH_MAX], new_expected[PATH_MAX];
    if (!armed() || strcmp(mode(), "cp-rename") != 0 ||
        !path_for(old_expected, "store/checkpoint.tmp") || !path_for(new_expected, "store/state.wal")) return 0;
    if (strcmp(oldpath, old_expected) != 0 || strcmp(newpath, new_expected) != 0) return 0;
    if (atomic_exchange(&injected, 1) != 0) return 0;
    event("INJECT_CP_RENAME_EIO");
    return 1;
}

int rename(const char *oldpath, const char *newpath) {
    if (fail_rename(oldpath, newpath)) { errno = EIO; return -1; }
    return (int)syscall(SYS_renameat, AT_FDCWD, oldpath, AT_FDCWD, newpath);
}

int renameat(int olddirfd, const char *oldpath, int newdirfd, const char *newpath) {
    if (fail_rename(oldpath, newpath)) { errno = EIO; return -1; }
    return (int)syscall(SYS_renameat, olddirfd, oldpath, newdirfd, newpath);
}

static int fail_duplicate(int fd) {
    const char *selected = mode();
    if ((strcmp(selected, "cp-dup") == 0 || strcmp(selected, "open-dup") == 0) &&
        matches(fd, "store/state.wal") && atomic_exchange(&injected, 1) == 0) {
        event("INJECT_SYNC_HANDLE_EMFILE");
        return 1;
    }
    return 0;
}

static long fcntl_argument(int command, va_list arguments) {
    switch (command) {
        case F_GETFD: case F_GETFL: case F_GETOWN: case F_GETSIG:
        case F_GETLEASE: case F_GETPIPE_SZ: case F_GET_SEALS:
            return 0;
        case F_DUPFD: case F_DUPFD_CLOEXEC: case F_SETFD: case F_SETFL:
        case F_SETOWN: case F_SETSIG: case F_SETLEASE: case F_NOTIFY:
        case F_SETPIPE_SZ: case F_ADD_SEALS:
            return va_arg(arguments, int);
        default:
            return (long)va_arg(arguments, void *);
    }
}

static int controlled_fcntl(int fd, int command, long argument) {
    if ((command == F_DUPFD || command == F_DUPFD_CLOEXEC) && fail_duplicate(fd)) {
        errno = EMFILE;
        return -1;
    }
    return (int)syscall(SYS_fcntl, fd, command, argument);
}

int fcntl(int fd, int command, ...) {
    va_list arguments;
    va_start(arguments, command);
    long argument = fcntl_argument(command, arguments);
    va_end(arguments);
    return controlled_fcntl(fd, command, argument);
}

int fcntl64(int fd, int command, ...) {
    va_list arguments;
    va_start(arguments, command);
    long argument = fcntl_argument(command, arguments);
    va_end(arguments);
    return controlled_fcntl(fd, command, argument);
}

int dup(int fd) {
    if (fail_duplicate(fd)) { errno = EMFILE; return -1; }
    return (int)syscall(SYS_dup, fd);
}
