#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Only this process's first selected checkpoint.tmp boundary is gated. */
static _Atomic int fired = 0;
static pthread_once_t symbols_once = PTHREAD_ONCE_INIT;
static int (*next_fsync)(int);
static int (*next_rename)(const char *, const char *);
static int (*next_renameat)(int, const char *, int, const char *);
static int (*next_renameat2)(int, const char *, int, const char *, unsigned int);

static void resolve_symbols(void) {
    *(void **)(&next_fsync) = dlsym(RTLD_NEXT, "fsync");
    *(void **)(&next_rename) = dlsym(RTLD_NEXT, "rename");
    *(void **)(&next_renameat) = dlsym(RTLD_NEXT, "renameat");
    *(void **)(&next_renameat2) = dlsym(RTLD_NEXT, "renameat2");
}

static int is_temp_name(const char *path) {
    const char *name = strrchr(path, '/');
    return strcmp(name ? name + 1 : path, "checkpoint.tmp") == 0;
}

static int is_temp_fd(int fd) {
    char link[64], path[PATH_MAX + 1];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof path - 1);
    if (n < 0) return 0;
    path[n] = '\0';
    return is_temp_name(path);
}

static int boundary(const char *phase) {
    const char *selected = getenv("NAZO_CP_GATE_PHASE");
    const char *out_text = getenv("NAZO_CP_GATE_EVENT_FD");
    const char *in_text = getenv("NAZO_CP_GATE_RELEASE_FD");
    if (!selected || !out_text || !in_text || strcmp(selected, phase) != 0) return 0;
    int expected = 0;
    if (!atomic_compare_exchange_strong(&fired, &expected, 1)) return 0;
    int out = atoi(out_text), in = atoi(in_text);
    char message[64];
    int length = snprintf(message, sizeof message, "%s\n", phase);
    size_t done = 0;
    while (done < (size_t)length) {
        ssize_t n = write(out, message + done, (size_t)length - done);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) { errno = EIO; return -1; }
        done += (size_t)n;
    }
    char command;
    ssize_t n;
    do { n = read(in, &command, 1); } while (n < 0 && errno == EINTR);
    if (n != 1 || command != 'R') { errno = EIO; return -1; }
    return 0;
}

int fsync(int fd) {
    pthread_once(&symbols_once, resolve_symbols);
    int temporary = is_temp_fd(fd);
    if (temporary && boundary("before-sync") < 0) return -1;
    int result = next_fsync ? next_fsync(fd) : (int)syscall(SYS_fsync, fd);
    int saved_errno = errno;
    if (result == 0 && temporary && boundary("after-sync") < 0) return -1;
    errno = saved_errno;
    return result;
}

int rename(const char *from, const char *to) {
    pthread_once(&symbols_once, resolve_symbols);
    int result = next_rename ? next_rename(from, to)
        : (int)syscall(SYS_renameat, AT_FDCWD, from, AT_FDCWD, to);
    int saved_errno = errno;
    if (result == 0 && is_temp_name(from) && boundary("after-rename") < 0) return -1;
    errno = saved_errno;
    return result;
}

int renameat(int from_dir, const char *from, int to_dir, const char *to) {
    pthread_once(&symbols_once, resolve_symbols);
    int result = next_renameat ? next_renameat(from_dir, from, to_dir, to)
        : (int)syscall(SYS_renameat, from_dir, from, to_dir, to);
    int saved_errno = errno;
    if (result == 0 && is_temp_name(from) && boundary("after-rename") < 0) return -1;
    errno = saved_errno;
    return result;
}

int renameat2(int from_dir, const char *from, int to_dir, const char *to, unsigned int flags) {
    pthread_once(&symbols_once, resolve_symbols);
    int result = next_renameat2 ? next_renameat2(from_dir, from, to_dir, to, flags)
        : (int)syscall(SYS_renameat2, from_dir, from, to_dir, to, flags);
    int saved_errno = errno;
    if (result == 0 && is_temp_name(from) && boundary("after-rename") < 0) return -1;
    errno = saved_errno;
    return result;
}
