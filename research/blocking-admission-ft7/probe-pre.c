#define _GNU_SOURCE
#include <fcntl.h>
#include <unistd.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <errno.h>

struct counts { _Atomic uint64_t n, ns, max; };
static struct counts *counts;
static _Atomic uint64_t calls;
static unsigned long fail_at, hold_first_ms;
__attribute__((constructor)) static void init(void) {
    const char *p = getenv("NAZO_COUNTERS");
    const char *f = getenv("NAZO_FAIL_AT"), *h = getenv("NAZO_HOLD_FIRST_MS");
    if (f) fail_at = strtoul(f, NULL, 10);
    if (h) hold_first_ms = strtoul(h, NULL, 10);
    if (!p) return;
    int fd = open(p, O_RDWR | O_CREAT | O_EXCL, 0600);
    if (fd < 0 || ftruncate(fd, sizeof(*counts))) abort();
    counts = mmap(NULL, sizeof(*counts), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (counts == MAP_FAILED) abort();
    close(fd);
}
static uint64_t now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) abort();
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
int fdatasync(int fd) {
    uint64_t seq = atomic_fetch_add_explicit(&calls, 1, memory_order_relaxed)+1;
    if (seq == 1 && hold_first_ms) {
        struct timespec delay={.tv_sec=hold_first_ms/1000,.tv_nsec=(hold_first_ms%1000)*1000000};
        while (nanosleep(&delay, &delay) < 0 && errno == EINTR) {}
    }
    uint64_t start = now();
    if (seq == fail_at) { if (counts) atomic_fetch_add_explicit(&counts->n,1,memory_order_relaxed); errno=EIO; return -1; }
    int res = (int)syscall(SYS_fdatasync, fd);
    int saved_errno;
    extern int *__errno_location(void);
    saved_errno = *__errno_location();
    uint64_t delta = now()-start;
    if (counts) {
        atomic_fetch_add_explicit(&counts->n, 1, memory_order_relaxed);
        atomic_fetch_add_explicit(&counts->ns, delta, memory_order_relaxed);
        uint64_t old = atomic_load_explicit(&counts->max, memory_order_relaxed);
        while (old < delta && !atomic_compare_exchange_weak_explicit(&counts->max, &old, delta, memory_order_relaxed, memory_order_relaxed)) {}
    }
    if (seq == fail_at && res == 0) { errno=EIO; return -1; }
    *__errno_location() = saved_errno;
    return res;
}
