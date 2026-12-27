#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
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
// Each FIFO has exactly two participants. Its first open tells the test this
// syscall was reached; the reverse open waits until the test releases it.
static void gate(const char *name) {
    char path[4096];
    snprintf(path, sizeof path, "%s/%s", getenv("NAZO_WRITE_DIR"), name);
    int entered = open(path, O_WRONLY | O_CLOEXEC);
    if (entered < 0) _exit(102);
    close(entered);
    int released = open(path, O_RDONLY | O_CLOEXEC);
    if (released < 0) _exit(103);
    close(released);
}
static void event(const char *s) {
    char path[4096]; snprintf(path, sizeof path, "%s/events", getenv("NAZO_WRITE_DIR"));
    int fd=open(path, O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC, 0600);
    if (fd < 0 || syscall(SYS_write,fd,s,strlen(s)) != (ssize_t)strlen(s)) _exit(100);
    close(fd);
}
ssize_t writev(int fd, const struct iovec *iov, int count) {
    // TCP may emit the complete native frame through scatter/gather.
    if (mode("eio") && same(fd,"state.wal")) {
        event("header-fault\n");
        errno = EIO;
        return -1;
    }
    return syscall(SYS_writev,fd,iov,count);
}
ssize_t write(int fd, const void *buf, size_t n) {
    // Target an offset in the first armed frame, independent of how many
    // syscalls the writer uses for its header, payload, and retries.
    static uint64_t end, written;
    static int started, cut;
    const size_t header = 20;
    if (same(fd,"state.wal")) {
        if (!started) {
            started = 1;
            if (n < header) _exit(101);
            const unsigned char *bytes = buf;
            uint64_t length = 0;
            for (unsigned i = 0; i < 8; ++i) length |= (uint64_t)bytes[i] << (8 * i);
            end = header + length;
            if (mode("enospc") || mode("eio") || mode("zero") || mode("eintr-ok")) {
                event("header-fault\n");
                if (mode("zero")) return 0;
                errno=mode("enospc") ? ENOSPC : mode("eintr-ok") ? EINTR : EIO; return -1;
            }
        }
        int in_header = mode("partial-header") || mode("kill-header");
        int in_payload = mode("partial") || mode("kill-partial") || mode("short-ok");
        uint64_t offset = in_header ? header / 2 : header + (end - header) / 2;
        if (!cut && (in_header || in_payload) && written < offset && n >= offset - written) {
            ssize_t result=syscall(SYS_write,fd,buf,(size_t)(offset-written));
            if (result > 0) written += (uint64_t)result;
            if (written == offset) {
                cut = 1;
                event(in_header ? "short-header\n" : "short-payload\n");
                if (mode("kill-header") || mode("kill-partial")) raise(SIGSTOP);
            }
            return result;
        }
        if (cut && (mode("partial-header") || mode("partial"))) { errno=ENOSPC; return -1; }
        ssize_t result=syscall(SYS_write,fd,buf,n);
        if (result > 0) {
            written += (uint64_t)result;
            if (written == end && mode("kill-written")) { event("written\n"); raise(SIGSTOP); }
            if (written == end && mode("writeback-eio")) { event("written-eio\n"); errno=EIO; return -1; }
        }
        return result;
    }
    return syscall(SYS_write,fd,buf,n);
}
int fdatasync(int fd) {
    if (same(fd,"barrier-target")) {
        int result = (int)syscall(SYS_fdatasync,fd);
        if (result == 0) gate("barrier-gate");
        return result;
    }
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
    if (same(fd,"checkpoint-target")) {
        gate("checkpoint-gate");
        errno = EIO;
        return -1;
    }
    if (same(fd,"checkpoint.tmp")) {
        if (mode("checkpoint-temp-eio")) { event("temp-eio\n"); errno=EIO; return -1; }
        int result=(int)syscall(SYS_fsync,fd);
        if (mode("checkpoint-lag")) {
            event("snapshot-sync\n");
            usleep(2100000);
        }
        if (mode("kill-checkpoint-temp")) { event("temp-synced\n"); raise(SIGSTOP); }
        return result;
    }
    // Only the final root rename has a complete snapshot in the first generation.
    if (same(fd,".")) {
        char image[4096];
        snprintf(image, sizeof image, "%s/.nazo-fixed/snapshot-2", getenv("NAZO_WRITE_DIR"));
        if (access(image, F_OK)) return (int)syscall(SYS_fsync,fd);
        if (mode("checkpoint-dir-eio")) { event("directory-eio\n"); errno=EIO; return -1; }
        if (mode("kill-checkpoint-renamed")) { event("renamed\n"); raise(SIGSTOP); }
    }
    return (int)syscall(SYS_fsync,fd);
}
