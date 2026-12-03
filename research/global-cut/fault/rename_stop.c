#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* The fixture starts one publisher. Only this thread may rename its exact selector. */
int rename(const char *source, const char *target) {
    int (*actual)(const char *, const char *) = dlsym(RTLD_NEXT, "rename");
    if (!actual) _exit(123);
    const char *selector = getenv("CHECKPOINT_FAULT_SELECTOR");
    const char *stage = getenv("CHECKPOINT_FAULT_STAGE");
    if (!selector || !stage || strcmp(selector, target) != 0)
        return actual(source, target);
    if (strcmp(stage, "before") == 0) {
        (void)write(STDOUT_FILENO, "BEFORE\n", 7);
        raise(SIGSTOP);
    }
    int result = actual(source, target);
    int saved_errno = errno;
    if (result == 0 && strcmp(stage, "after") == 0) {
        (void)write(STDOUT_FILENO, "AFTER\n", 6);
        raise(SIGSTOP);
    }
    errno = saved_errno;
    return result;
}
/* Test-only barrier immediately after restore creates a chosen path. */
#include <sys/stat.h>
int mkdir(const char *path, mode_t mode) {
    int (*actual)(const char *, mode_t) = dlsym(RTLD_NEXT, "mkdir");
    if (!actual) _exit(123);
    int result = actual(path, mode);
    int saved_errno = errno;
    const char *target = getenv("CHECKPOINT_FAULT_CREATED");
    if (target && result == 0 && strcmp(target, path) == 0) {
        (void)write(STDOUT_FILENO, "CREATED\n", 8);
        raise(SIGSTOP);
    }
    errno = saved_errno;
    return result;
}
#include <fcntl.h>
#include <limits.h>
/* Block only the publisher thread. The two actual shard workers continue rotating. */
int fsync(int fd) {
    int (*actual)(int) = dlsym(RTLD_NEXT, "fsync");
    if (!actual) _exit(123);
    const char *chosen = getenv("CHECKPOINT_PIN_FILE");
    if (chosen) {
        char link[64], path[PATH_MAX];
        snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
        ssize_t n = readlink(link, path, sizeof(path) - 1);
        if (n >= 0) {
            path[n] = 0;
            if (strcmp(chosen, path) == 0) {
                const char *ready = getenv("CHECKPOINT_PIN_READY");
                const char *resume = getenv("CHECKPOINT_PIN_RESUME");
                if (!ready || !resume) _exit(124);
                int f = open(ready, O_CREAT | O_EXCL | O_WRONLY, 0600);
                if (f < 0) _exit(124);
                close(f);
                for (int i = 0; i < 15000 && access(resume, F_OK) != 0; i++)
                    usleep(1000);
                if (access(resume, F_OK) != 0) _exit(125);
            }
        }
    }
    return actual(fd);
}
int renameat2(int sdir, const char *source, int tdir, const char *target, unsigned int flags) {
    int (*actual)(int, const char *, int, const char *, unsigned int) = dlsym(RTLD_NEXT, "renameat2");
    if (!actual) _exit(123);
    const char *selector = getenv("CHECKPOINT_FAULT_SELECTOR");
    const char *stage = getenv("CHECKPOINT_FAULT_STAGE");
    int chosen = selector && stage && strcmp(selector, target) == 0;
    if (chosen && strcmp(stage, "before") == 0) {
        (void)write(STDOUT_FILENO, "BEFORE\n", 7);
        raise(SIGSTOP);
    }
    int result = actual(sdir, source, tdir, target, flags);
    int saved_errno = errno;
    if (chosen && result == 0 && strcmp(stage, "after") == 0) {
        (void)write(STDOUT_FILENO, "AFTER\n", 6);
        raise(SIGSTOP);
    }
    errno = saved_errno;
    return result;
}
