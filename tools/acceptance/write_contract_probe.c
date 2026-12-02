#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <unistd.h>

static int same(int fd, const char *name) {
    char path[4096]; struct stat a, b;
    const char *dir = getenv("NAZO_WRITE_DIR");
    if (!dir) return 0;
    snprintf(path, sizeof path, "%s/armed", dir);
    if (access(path, F_OK)) return 0;
    snprintf(path, sizeof path, "%s/%s", dir, name);
    return stat(path, &a) == 0 && fstat(fd, &b) == 0 && a.st_dev == b.st_dev && a.st_ino == b.st_ino;
}
static int mode(const char *s) { const char *p=getenv("NAZO_WRITE_PHASE"); return p && !strcmp(p,s); }
static void event(const char *s) {
    char path[4096]; snprintf(path, sizeof path, "%s/events", getenv("NAZO_WRITE_DIR"));
    int fd=open(path, O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC, 0600);
    if (fd < 0 || syscall(SYS_write,fd,s,strlen(s)) != (ssize_t)strlen(s)) _exit(100);
    close(fd);
}
ssize_t write(int fd, const void *buf, size_t n) {
    static int calls;
    if (same(fd,"state.wal")) {
        ++calls;
        if (calls == 1 && (mode("enospc") || mode("eio") || mode("eagain") || mode("zero") || mode("eintr-ok"))) {
            event("header-fault\n");
            if (mode("zero")) return 0;
            errno=mode("enospc") ? ENOSPC : mode("eintr-ok") ? EINTR : mode("eagain") ? EAGAIN : EIO; return -1;
        }
        if (calls == 2 && (mode("partial") || mode("kill-partial") || mode("short-ok"))) {
            ssize_t result=syscall(SYS_write,fd,buf,n/2);
            event("short-payload\n");
            if (mode("kill-partial")) raise(SIGSTOP);
            return result;
        }
        if (calls == 3 && mode("partial")) { errno=ENOSPC; return -1; }
        ssize_t result=syscall(SYS_write,fd,buf,n);
        if (calls == 2 && mode("kill-written")) { event("written\n"); raise(SIGSTOP); }
        if (calls == 2 && mode("writeback-eio")) { event("written-eio\n"); errno=EIO; return -1; }
        return result;
    }
    return syscall(SYS_write,fd,buf,n);
}
/* Fault-only adapter: force a legal short vectored write at the first buffer.
 * The existing header/payload boundary faults then exercise the retry path.
 * Unarmed descriptors retain the real writev path; never use this in timings. */
ssize_t writev(int fd, const struct iovec *iov, int count) {
    if (same(fd, "state.wal") && count > 0)
        return write(fd, iov[0].iov_base, iov[0].iov_len);
    return syscall(SYS_writev, fd, iov, count);
}

int fdatasync(int fd) {
    if (same(fd,"state.wal")) {
        if (mode("sync-eio")) { event("sync-eio\n"); errno=EIO; return -1; }
        int result=(int)syscall(SYS_fdatasync,fd);
        event("sync-returned\n");
        if (mode("sync-post-eio")) { errno=EIO; return -1; }
        if (mode("kill-sync")) raise(SIGSTOP);
        return result;
    }
    return (int)syscall(SYS_fdatasync,fd);
}
int fsync(int fd) {
    if (same(fd,"checkpoint.tmp")) {
        if (mode("checkpoint-temp-eio")) { event("temp-eio\n"); errno=EIO; return -1; }
        int result=(int)syscall(SYS_fsync,fd);
        if (mode("kill-checkpoint-temp")) { event("temp-synced\n"); raise(SIGSTOP); }
        return result;
    }
    if (same(fd,".")) {
        if (mode("checkpoint-dir-eio")) { event("directory-eio\n"); errno=EIO; return -1; }
        if (mode("kill-checkpoint-renamed")) { event("renamed\n"); raise(SIGSTOP); }
    }
    return (int)syscall(SYS_fsync,fd);
}
