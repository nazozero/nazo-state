/* Linux diagnostic interposer. All tracked calls execute their real syscall. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

enum { WAL_WRITE, WAL_WRITEV, WAL_SYNC, RECV, SEND, EPOLL, WAL_PWRITE, COUNTERS };
enum { MAX_EVENTS = 24000 };

struct stats {
    _Atomic uint64_t calls, bytes, failures, wall_ns;
};
struct event {
    uint64_t kind, fd, start, end, result;
};
struct receipt {
    _Atomic uint64_t active, wal, trace, count;
    struct stats stats[COUNTERS];
    struct event events[MAX_EVENTS];
};
static struct receipt *record;

__attribute__((constructor))
static void attach(void) {
    const char *path = getenv("NAZO_SYNC_DIAGNOSTIC");
    if (!path) return;
    int fd = open(path, O_RDWR | O_CLOEXEC);
    if (fd < 0) _exit(97);
    void *p = mmap(0, sizeof(struct receipt), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (p == MAP_FAILED) _exit(98);
    record = p;
}
static uint64_t now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
static int wal(int fd) {
    return record && atomic_load_explicit(&record->wal, memory_order_relaxed) == (uint64_t)fd;
}
static uint64_t begin(int kind) {
    if (kind < 0 || !record || !atomic_load_explicit(&record->active, memory_order_relaxed))
        return 0;
    if (kind == WAL_SYNC || atomic_load_explicit(&record->trace, memory_order_relaxed))
        return now();
    return 1;
}
static long end(int kind, int fd, uint64_t start, long result) {
    if (!start) return result;
    int old_errno = errno;
    uint64_t done = start > 1 ? now() : 0;
    struct stats *s = &record->stats[kind];
    atomic_fetch_add_explicit(&s->calls, 1, memory_order_relaxed);
    if (result < 0) atomic_fetch_add_explicit(&s->failures, 1, memory_order_relaxed);
    else atomic_fetch_add_explicit(&s->bytes, (uint64_t)result, memory_order_relaxed);
    if (done) atomic_fetch_add_explicit(&s->wall_ns, done - start, memory_order_relaxed);
    if (atomic_load_explicit(&record->trace, memory_order_relaxed)) {
        uint64_t i = atomic_fetch_add_explicit(&record->count, 1, memory_order_relaxed);
        if (i < MAX_EVENTS) record->events[i] = (struct event){kind, (uint64_t)fd, start, done, (uint64_t)result};
    }
    errno = old_errno;
    return result;
}
#define TRACK(kind, fd, syscall_expr)       \
    int label = (kind);                    \
    uint64_t start = begin(label);         \
    return end(label,fd,start,(syscall_expr))

ssize_t write(int fd, const void *p, size_t n) {
    TRACK(wal(fd) ? WAL_WRITE : SEND, fd, syscall(SYS_write,fd,p,n));
}
ssize_t writev(int fd, const struct iovec *p, int n) {
    TRACK(wal(fd) ? WAL_WRITEV : SEND, fd, syscall(SYS_writev,fd,p,n));
}
ssize_t pwrite(int fd, const void *p, size_t n, off_t off) {
    TRACK(wal(fd) ? WAL_PWRITE : -1, fd, syscall(SYS_pwrite64,fd,p,n,off));
}
ssize_t pwrite64(int fd, const void *p, size_t n, off64_t off) {
    TRACK(wal(fd) ? WAL_PWRITE : -1, fd, syscall(SYS_pwrite64,fd,p,n,off));
}
int fdatasync(int fd) {
    TRACK(wal(fd) ? WAL_SYNC : -1, fd, syscall(SYS_fdatasync,fd));
}
int fsync(int fd) {
    TRACK(wal(fd) ? WAL_SYNC : -1, fd, syscall(SYS_fsync,fd));
}
ssize_t read(int fd, void *p, size_t n) {
    TRACK(RECV, fd, syscall(SYS_read,fd,p,n));
}
ssize_t recv(int fd, void *p, size_t n, int flags) {
    TRACK(RECV, fd, syscall(SYS_recvfrom,fd,p,n,flags,0,0));
}
ssize_t send(int fd, const void *p, size_t n, int flags) {
    TRACK(SEND, fd, syscall(SYS_sendto,fd,p,n,flags,0,0));
}
int epoll_wait(int fd, struct epoll_event *p, int cap, int timeout) {
    TRACK(EPOLL, fd, syscall(SYS_epoll_wait,fd,p,cap,timeout));
}

