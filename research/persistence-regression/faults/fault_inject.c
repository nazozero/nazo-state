/* Linux-only, test-only syscall interposition. No production source hooks.
 * All bytes actually written go through the kernel. An armed fault changes
 * exactly the selected syscall result (or bounds one real write/writev), then lets
 * later calls proceed. This does not model device power loss or cache eviction.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <unistd.h>

static atomic_int stage;

static const char *mode(void) {
    const char *value = getenv("NAZO_FAULT_MODE");
    return value ? value : "";
}

static int root_path(char *out, size_t size, const char *name) {
    const char *root = getenv("NAZO_FAULT_ROOT");
    if (!root) return 0;
    int n = snprintf(out, size, "%s%s%s", root, *name ? "/" : "", name);
    return n >= 0 && (size_t)n < size;
}

static int armed(void) {
    char path[4096];
    return root_path(path, sizeof(path), "fault-armed") &&
           syscall(SYS_faccessat, AT_FDCWD, path, F_OK) == 0;
}

static int fd_is(int fd, const char *name) {
    char link[64], actual[4096], expected[4096];
    snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
    ssize_t n = syscall(SYS_readlink, link, actual, sizeof(actual) - 1);
    if (n < 0 || !root_path(expected, sizeof(expected), name)) return 0;
    actual[n] = '\0';
    return strcmp(actual, expected) == 0;
}

static void mark(const char *event) {
    char path[4096];
    if (!root_path(path, sizeof(path), "fault-fired")) abort();
    int fd = syscall(SYS_openat, AT_FDCWD, path, O_WRONLY | O_CREAT | O_APPEND, 0600);
    if (fd < 0) abort();
    syscall(SYS_write, fd, event, strlen(event));
    syscall(SYS_write, fd, "\n", 1);
    syscall(SYS_close, fd);
}

static int claim(const char *wanted, const char *event) {
    int expected = 0;
    if (strcmp(mode(), wanted) || !armed() ||
        !atomic_compare_exchange_strong(&stage, &expected, 1)) return 0;
    mark(event);
    return 1;
}

static int wal_target(int fd) {
    const char *action = getenv("NAZO_FAULT_ACTION");
    return fd_is(fd, action && !strcmp(action, "checkpoint") ? "checkpoint.tmp" : "state.wal");
}

static ssize_t limited_writev(int fd, const struct iovec *iov, int count, size_t cap) {
    struct iovec limited[16];
    if (count < 0 || count > 16) abort();
    int used = 0;
    for (int i = 0; i < count && cap; i++) {
        limited[used] = iov[i];
        if (limited[used].iov_len > cap) limited[used].iov_len = cap;
        cap -= limited[used].iov_len;
        used++;
    }
    return syscall(SYS_writev, fd, limited, used);
}

static ssize_t limited_write(int fd, const void *data, size_t length, size_t cap) {
    return syscall(SYS_write, fd, data, length < cap ? length : cap);
}

ssize_t write(int fd, const void *data, size_t length) {
    if (wal_target(fd)) {
        if (claim("write_short7", "write short inside header"))
            return limited_write(fd, data, length, 7);
        if (claim("write_short20", "write short at header boundary"))
            return limited_write(fd, data, length, 20);
        if (claim("write_short23", "write short inside payload"))
            return limited_write(fd, data, length, 23);
        if (claim("write_eintr", "write EINTR")) { errno = EINTR; return -1; }
        if (claim("write_zero", "write zero")) return 0;
        if (claim("write_eio", "write EIO")) { errno = EIO; return -1; }
        if (!strcmp(mode(), "write_partial_error") && armed()) {
            int expected = 0;
            if (atomic_compare_exchange_strong(&stage, &expected, 1)) {
                mark("write partial 23 bytes");
                return limited_write(fd, data, length, 23);
            }
            expected = 1;
            if (atomic_compare_exchange_strong(&stage, &expected, 2)) {
                mark("write EIO after partial");
                errno = EIO;
                return -1;
            }
        }
        if (!strcmp(mode(), "writev_single_tail_eio") && armed()) {
            int expected = 1;
            if (atomic_compare_exchange_strong(&stage, &expected, 2)) {
                mark("write EIO at final single-frame chunk");
                errno = EIO;
                return -1;
            }
        }
    }
    return syscall(SYS_write, fd, data, length);
}

ssize_t writev(int fd, const struct iovec *iov, int count) {
    if (wal_target(fd)) {
        if (claim("writev_short7", "writev short inside header"))
            return limited_writev(fd, iov, count, 7);
        if (claim("writev_short20", "writev short at header boundary"))
            return limited_writev(fd, iov, count, 20);
        if (claim("writev_short23", "writev short inside payload"))
            return limited_writev(fd, iov, count, 23);
        if (claim("writev_short_frame", "writev short at first frame boundary (25 bytes)"))
            return limited_writev(fd, iov, count, 25);
        if (claim("writev_short_cross", "writev short after two complete frames, inside third payload (68 bytes)"))
            return limited_writev(fd, iov, count, 68);
        if (claim("writev_eintr", "writev EINTR")) { errno = EINTR; return -1; }
        if (claim("writev_zero", "writev zero")) return 0;
        if (claim("writev_eio", "writev EIO")) { errno = EIO; return -1; }
        if (!strcmp(mode(), "writev_partial_error") && armed()) {
            int expected = 0;
            if (atomic_compare_exchange_strong(&stage, &expected, 1)) {
                mark("writev partial 23 bytes");
                return limited_writev(fd, iov, count, 23);
            }
            expected = 1;
            if (atomic_compare_exchange_strong(&stage, &expected, 2)) {
                mark("writev EIO after partial");
                errno = EIO;
                return -1;
            }
        }
        if (!strcmp(mode(), "writev_cross_error") && armed()) {
            int expected = 0;
            if (atomic_compare_exchange_strong(&stage, &expected, 1)) {
                mark("writev first 68 bytes, crossing two complete frames");
                ssize_t written = limited_writev(fd, iov, count, 68);
                if (written != 68) abort(); /* This scenario requires that exact cut. */
                return written;
            }
            expected = 1;
            if (atomic_compare_exchange_strong(&stage, &expected, 2)) {
                mark("writev EIO in third frame after two complete frames");
                errno = EIO;
                return -1;
            }
        }
        if ((!strcmp(mode(), "writev_second_chunk_eio") ||
             !strcmp(mode(), "writev_single_tail_eio")) && armed()) {
            int expected = 0;
            if (atomic_compare_exchange_strong(&stage, &expected, 1)) {
                size_t bytes = 0;
                if (count != 4) abort(); /* Four contiguous frames, including an empty payload. */
                for (int i = 0; i < count; i++) bytes += iov[i].iov_len;
                ssize_t written = syscall(SYS_writev, fd, iov, count);
                if (written < 0 || (size_t)written != bytes) abort();
                mark("writev first four-frame chunk fully written");
                return written;
            }
            expected = 1;
            if (atomic_compare_exchange_strong(&stage, &expected, 2)) {
                mark("writev EIO at second chunk");
                errno = EIO;
                return -1;
            }
        }
    }
    return syscall(SYS_writev, fd, iov, count);
}

int fdatasync(int fd) {
    if (fd_is(fd, "state.wal") && claim("fdatasync_eio", "fdatasync EIO")) {
        errno = EIO;
        return -1;
    }
    return syscall(SYS_fdatasync, fd);
}

int fsync(int fd) {
    if (fd_is(fd, "checkpoint.tmp") && claim("checkpoint_fsync_eio", "replacement fsync EIO")) {
        errno = EIO;
        return -1;
    }
    if (fd_is(fd, "") && claim("directory_fsync_eio", "directory fsync EIO after rename")) {
        errno = EIO;
        return -1;
    }
    return syscall(SYS_fsync, fd);
}

int rename(const char *oldpath, const char *newpath) {
    char expected[4096];
    if (root_path(expected, sizeof(expected), "checkpoint.tmp") && !strcmp(oldpath, expected) &&
        claim("rename_eio", "rename EIO")) {
        errno = EIO;
        return -1;
    }
    return syscall(SYS_rename, oldpath, newpath);
}
