#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Single-threaded fold-once fault probe. Each selected operation executes
 * the normal Linux syscall except a requested before-call EIO. */
enum { DATA_SYNC, RENAME, DIR_SYNC, TRUNCATE };
static const char *const names[] = {"fdatasync", "rename", "fsync", "ftruncate"};
static unsigned calls[4];

struct action { unsigned ordinal; int inject; };

static void report(int op, unsigned n, const char *event) {
    char line[96];
    int len = snprintf(line, sizeof line, "NAZOFAULT %s %u %s\n", names[op], n, event);
    if (len > 0 && (size_t)len < sizeof line)
        (void)syscall(SYS_write, STDERR_FILENO, line, (size_t)len);
}

static struct action prepare(int op) {
    const char *armed = getenv("FOLD_ARMED");
    if (!armed || strcmp(armed, "1") || !getenv("FOLD_TRACE"))
        return (struct action){0, 0};
    unsigned ordinal = ++calls[op];
    const char *target = getenv("FOLD_SYSCALL");
    const char *nth = getenv("FOLD_ORDINAL");
    const char *mode = getenv("FOLD_INJECT");
    int hit = target && !strcmp(target, names[op]) && nth
        && ordinal == strtoul(nth, NULL, 10);
    if (hit && mode && !strcmp(mode, "eio-before")) {
        report(op, ordinal, "eio-before");
        errno = EIO;
        return (struct action){ordinal, -1};
    }
    return (struct action){ordinal, hit && mode && !strcmp(mode, "kill-after")};
}

static int finish(int op, struct action a, int result) {
    if (!a.ordinal) return result;
    int saved = errno;
    if (a.inject && result == 0) {
        report(op, a.ordinal, "kill-after");
        (void)syscall(SYS_kill, getpid(), SIGKILL);
        _exit(190);
    }
    report(op, a.ordinal, result == 0 ? "ok" : "real-error");
    errno = saved;
    return result;
}

int fdatasync(int fd) {
    struct action a = prepare(DATA_SYNC);
    return a.inject < 0 ? -1 : finish(DATA_SYNC, a, syscall(SYS_fdatasync, fd));
}

int fsync(int fd) {
    struct action a = prepare(DIR_SYNC);
    return a.inject < 0 ? -1 : finish(DIR_SYNC, a, syscall(SYS_fsync, fd));
}

int rename(const char *from, const char *to) {
    struct action a = prepare(RENAME);
    return a.inject < 0 ? -1 : finish(RENAME, a,
        syscall(SYS_renameat, AT_FDCWD, from, AT_FDCWD, to));
}

int renameat(int fdir, const char *from, int tdir, const char *to) {
    struct action a = prepare(RENAME);
    return a.inject < 0 ? -1 : finish(RENAME, a,
        syscall(SYS_renameat, fdir, from, tdir, to));
}

#ifdef SYS_renameat2
int renameat2(int fdir, const char *from, int tdir, const char *to, unsigned flags) {
    struct action a = prepare(RENAME);
    return a.inject < 0 ? -1 : finish(RENAME, a,
        syscall(SYS_renameat2, fdir, from, tdir, to, flags));
}
#endif

int ftruncate(int fd, off_t length) {
    struct action a = prepare(TRUNCATE);
    return a.inject < 0 ? -1 : finish(TRUNCATE, a, syscall(SYS_ftruncate, fd, length));
}

int ftruncate64(int fd, off64_t length) {
    struct action a = prepare(TRUNCATE);
    return a.inject < 0 ? -1 : finish(TRUNCATE, a, syscall(SYS_ftruncate, fd, length));
}
