#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Isolated child process, only its checkpoint owner is eligible for injection.
   Every injected after-EIO first executes the real successful operation. */
static __thread unsigned count;
static int matches_fd(int fd, const char *leaf) {
    char link[64], target[4096];
    snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, target, sizeof(target) - 1);
    if (n < 0) return 0;
    target[n] = 0;
    const char *end = strrchr(target, '/');
    return end && !strcmp(end + 1, leaf);
}
static int eligible(const char *name) {
    const char *requested = getenv("CUT_OP");
    if (!requested || strcmp(requested, name)) return 0;
    char thread[16] = {0};
    prctl(PR_GET_NAME, thread);
    if (strcmp(thread, "s49-checkpoint")) return 0;
    return ++count == (unsigned)atoi(getenv("CUT_N"));
}
static int hit(int yes, const char *side) {
    if (!yes || strcmp(getenv("CUT_SIDE"), side)) return 0;
    const char msg[] = "cut reached\n";
    syscall(SYS_write, STDERR_FILENO, msg, sizeof(msg)-1);
    if (!strcmp(getenv("CUT_MODE"), "kill")) kill(getpid(), SIGKILL);
    errno = EIO;
    return 1;
}
ssize_t write(int fd, const void *p, size_t n) {
    int yes = fd > 2 && matches_fd(fd, "checkpoint.tmp") && eligible("stage-write");
    if (hit(yes, "before")) return -1;
    ssize_t r = syscall(SYS_write, fd, p, n);
    return r >= 0 && hit(yes, "after") ? -1 : r;
}
int fsync(int fd) {
    int yes = matches_fd(fd,"checkpoint.tmp") ? eligible("stage-sync") :
              matches_fd(fd,"db") ? eligible("dir-sync") : 0;
    if (hit(yes, "before")) return -1;
    int r = syscall(SYS_fsync, fd);
    return r == 0 && hit(yes, "after") ? -1 : r;
}
int rename(const char *from, const char *to) {
    const char *end = strrchr(from,'/');
    int yes = end && !strcmp(end+1,"checkpoint.tmp") && eligible("rename");
    if (hit(yes, "before")) return -1;
    int r = syscall(SYS_rename, from, to);
    return r == 0 && hit(yes, "after") ? -1 : r;
}
