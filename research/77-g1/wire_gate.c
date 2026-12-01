#define _GNU_SOURCE
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <time.h>

/* The caller creates an arm file after all seed ACKs. Select only its WAL inode. */
static int payload_partial;
static int is_target(int fd) {
    struct stat actual, desired;
    const char *arm = getenv("G1_ARM"), *wal = getenv("G1_WAL");
    return arm && wal && !access(arm, F_OK) && !fstat(fd, &actual) && !stat(wal, &desired)
           && actual.st_dev == desired.st_dev && actual.st_ino == desired.st_ino;
}
static void signal_event(const char *text) {
    int fd = open(getenv("G1_EVENT"), O_WRONLY | O_CREAT | O_APPEND, 0600);
    if (fd < 0) _exit(80);
    if (syscall(SYS_write, fd, text, strlen(text)) != (long)strlen(text)) _exit(81);
    close(fd);
}
ssize_t write(int fd, const void *data, size_t n) {
    if (is_target(fd) && !strcmp(getenv("G1_MODE"), "short")) {
        if (payload_partial) { errno=ENOSPC; return -1; }
        /* A complete 20-byte header arrives first; cut inside the following payload. */
        if (n!=20 && n>2) {
            ssize_t done=syscall(SYS_write,fd,data,n/2);
            if (done>0) { payload_partial=1; signal_event("partial-payload\n"); }
            return done;
        }
    }
    return syscall(SYS_write,fd,data,n);
}
int fdatasync(int fd) {
    if (!is_target(fd)) return (int)syscall(SYS_fdatasync,fd);
    const char *mode=getenv("G1_MODE");
    if (!strcmp(mode,"hold-before")) {
        signal_event("before-sync\n");
        while (access(getenv("G1_RELEASE"),F_OK)) usleep(1000);
    }
    int rc=(int)syscall(SYS_fdatasync,fd);
    if (rc!=0) return rc;
    signal_event("real-sync-ok\n");
    if (!strcmp(mode,"error-after")) { errno=EIO; return -1; }
    if (!strcmp(mode,"kill-after")) {
        while (access(getenv("G1_RELEASE"),F_OK)) usleep(1000);
    }
    return rc;
}
