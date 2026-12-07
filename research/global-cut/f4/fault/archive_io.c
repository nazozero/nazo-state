#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Single publisher per test subprocess. Match only its selected archive root. */
static atomic_int installed;

int rename(const char *from, const char *to) {
    int (*real_rename)(const char *, const char *) = dlsym(RTLD_NEXT, "rename");
    if (!real_rename) _exit(120);
    const char *root = getenv("F4_FAULT_ROOT");
    const char *stage = getenv("F4_FAULT_STAGE");
    int match = root && stage && strcmp(root, to) == 0;
    if (match && strcmp(stage, "before") == 0) {
        (void)write(2, "INJECT_ENOSPC_BEFORE_RENAME\n", 28);
        errno = ENOSPC;
        return -1;
    }
    int rc = real_rename(from, to);
    if (rc == 0 && match) atomic_store(&installed, 1);
    return rc;
}

static int four_way(int fd);

int fsync(int fd) {
    if (four_way(fd) != 0) return -1;
    int (*real_fsync)(int) = dlsym(RTLD_NEXT, "fsync");
    if (!real_fsync) _exit(120);
    const char *archive = getenv("F4_FAULT_DIR");
    if (atomic_load(&installed) && archive) {
        char link[64], path[PATH_MAX];
        snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
        ssize_t len = readlink(link, path, sizeof(path) - 1);
        if (len >= 0) {
            path[len] = 0;
            if (strcmp(archive, path) == 0) {
                atomic_store(&installed, 0);
                (void)write(2, "INJECT_EIO_AFTER_RENAME\n", 24);
                errno = EIO;
                return -1;
            }
        }
    }
    return real_fsync(fd);
}
#include <fcntl.h>
#include <sys/syscall.h>
/* Four shard copies reach their own manifest fsync. Fail shard 0, park shard 2,
 * then let the parent compare the return point with release of shard 2. */
static atomic_int seen, failed_once;
static void four_marker(const char *dir, const char *event) {
    char name[PATH_MAX];
    snprintf(name, sizeof(name), "%s/%s", dir, event);
    int f = open(name, O_WRONLY | O_CREAT | O_EXCL, 0600);
    if (f < 0) _exit(117);
    dprintf(f, "%ld", (long)syscall(SYS_gettid));
    close(f);
}
static int four_way(int fd) {
    const char *trial = getenv("F4_PARALLEL_DIR");
    if (!trial || atomic_load(&failed_once)) return 0;
    char link[64], path[PATH_MAX], target[PATH_MAX];
    snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof(path) - 1);
    if (n < 0) return 0;
    path[n] = 0;
    for (int id = 0; id < 4; id++) {
        snprintf(target, sizeof(target), "%s/archive/image.0/shard-%d/manifest", trial, id);
        if (strcmp(path, target) != 0) continue;
        char event[24];
        snprintf(event, sizeof(event), "lane-%d", id);
        four_marker(trial, event);
        atomic_fetch_add(&seen, 1);
        for (int i = 0; atomic_load(&seen) != 4 && i < 20000; i++) usleep(1000);
        if (atomic_load(&seen) != 4) _exit(118);
        if (id == 0) {
            atomic_store(&failed_once, 1);
            four_marker(trial, "failed-in-lane");
            errno = ENOSPC;
            return -1;
        }
        if (id == 2) {
            snprintf(target, sizeof(target), "%s/release", trial);
            for (int i = 0; access(target, F_OK) != 0 && i < 20000; i++) usleep(1000);
            if (access(target, F_OK) != 0) _exit(119);
            four_marker(trial, "released-lane");
        }
        break;
    }
    return 0;
}
