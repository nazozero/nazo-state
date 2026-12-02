#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

/* Opt-in positive control on one exact file in a temporary test database. */
static void gate(int fd, const char *kind) {
    const char *root = getenv("U21502_CONTROL");
    const char *file = getenv("U21502_TARGET");
    const char *selected = getenv("U21502_CALL");
    if (!root || !file || !selected || strcmp(kind, selected)) return;
    char proc[64], path[PATH_MAX], armed[PATH_MAX], reached[PATH_MAX], release[PATH_MAX];
    snprintf(proc, sizeof proc, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(proc, path, sizeof path - 1);
    if (n < 0) return;
    path[n] = 0;
    if (strcmp(path, file)) return;
    snprintf(armed, sizeof armed, "%s/armed", root);
    snprintf(reached, sizeof reached, "%s/reached", root);
    snprintf(release, sizeof release, "%s/release", root);
    if (access(armed, F_OK) || access(release, F_OK) == 0) return;
    int mark = open(reached, O_WRONLY|O_CREAT|O_EXCL, 0600);
    if (mark < 0) return;
    close(mark);
    for (int i=0;i<15000;i++) {
        if (access(release,F_OK)==0) return;
        struct timespec ts={0,1000000}; nanosleep(&ts,NULL);
    }
    _exit(124);
}
int fdatasync(int fd) { gate(fd,"fdatasync"); return syscall(SYS_fdatasync,fd); }
int fsync(int fd) { gate(fd,"fsync"); return syscall(SYS_fsync,fd); }
