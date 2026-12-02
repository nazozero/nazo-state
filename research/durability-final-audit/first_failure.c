/* Linux fault fixture. Reject A's first write and park an independent B
 * before its first write until A's public API has returned its error. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static ssize_t (*actual_write)(int, const void *, size_t);
static int (*actual_sync)(int);
static int (*actual_rename)(const char *, const char *);
static const char *root;
static int parallel;
static int checkpoint_cut = -1;
static int renames;

__attribute__((constructor)) static void setup(void) {
    actual_write = dlsym(RTLD_NEXT, "write");
    actual_sync = dlsym(RTLD_NEXT, "fdatasync");
    actual_rename = dlsym(RTLD_NEXT, "rename");
    root = getenv("NAZO_FAILURE_ROOT");
    const char *mode = getenv("NAZO_FAILURE_MODE");
    parallel = mode && strstr(mode, "parallel") != NULL;
    const char *cut = getenv("NAZO_AUDIT_CHECKPOINT_CUT");
    if (cut) checkpoint_cut = atoi(cut);
}

static int exists(const char *name) {
    char path[1024];
    snprintf(path, sizeof(path), "%s/%s", root, name);
    return access(path, F_OK) == 0;
}

static void mark(const char *name) {
    char path[1024];
    snprintf(path, sizeof(path), "%s/%s", root, name);
    int fd = open(path, O_WRONLY | O_CREAT | O_CLOEXEC, 0600);
    if (fd < 0) _exit(89);
    close(fd);
}

static void wait_for(const char *name) {
    for (unsigned i = 0; i < 10000; ++i) {
        if (exists(name)) return;
        usleep(1000);
    }
    _exit(90);
}

static int lane(int fd) {
    char source[80], target[1024], prefix[1024];
    snprintf(source, sizeof(source), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(source, target, sizeof(target) - 1);
    if (n < 0) return -1;
    target[n] = 0;
    snprintf(prefix, sizeof(prefix), "%s/db/", root);
    size_t size = strlen(prefix);
    if (strncmp(target, prefix, size)) return -1;
    const char *part = target + size;
    if (!parallel) return !strcmp(part, "state.wal") ? 0 : -1;
    if (!strcmp(part, "lane-0/state.wal")) return 0;
    if (!strcmp(part, "lane-1/state.wal")) return 1;
    return -1;
}

ssize_t write(int fd, const void *bytes, size_t size) {
    if (root && exists("armed")) {
        int current = lane(fd);
        if (current == 0 && !exists("a-started")) {
            mark("a-started");
            wait_for(parallel ? "b-started" : "b-admitted");
            errno = EIO;
            return -1;
        }
        if (current == 1 && !exists("b-started")) {
            mark("b-started");
            wait_for("a-error-returned");
        }
    }
    return actual_write(fd, bytes, size);
}

int fdatasync(int fd) {
    int result = actual_sync(fd);
    if (result == 0 && root && exists("armed") && lane(fd) == 1) mark("b-synced");
    return result;
}

int rename(const char *old, const char *new) {
    if (root && checkpoint_cut >= 0 && exists("checkpoint-armed")
        && strstr(old, "/checkpoint.tmp") && renames++ == checkpoint_cut) {
        const char note[] = "NAZO_CHECKPOINT_CUT\n";
        actual_write(STDOUT_FILENO, note, sizeof(note) - 1);
        while (1) pause();
    }
    return actual_rename(old, new);
}
