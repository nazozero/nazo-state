#define _GNU_SOURCE
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

typedef _Atomic uint64_t counter;
static _Atomic int active;
static counter writes, vectors, write_bytes, syncs, errors, sync_current, sync_peak, sync_ns;
static counter sync_files[4096], file_overflow;
static counter mallocs, frees, reallocs, callocs, malloc_bytes;
extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
extern void __libc_free(void *);
#define ADD(x, n) (void)atomic_fetch_add_explicit(&(x), (n), memory_order_relaxed)
static inline int enabled(void) { return atomic_load_explicit(&active, memory_order_relaxed); }
static inline uint64_t now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000000u + t.tv_nsec;
}

void *malloc(size_t n) {
    if (enabled()) { ADD(mallocs, 1); ADD(malloc_bytes, n); }
    return __libc_malloc(n);
}
void *calloc(size_t n, size_t m) {
    if (enabled()) ADD(callocs, 1);
    return __libc_calloc(n,m);
}
void *realloc(void *p, size_t n) {
    if (enabled()) ADD(reallocs, 1);
    return __libc_realloc(p,n);
}
void free(void *p) {
    if (enabled() && p) ADD(frees, 1);
    __libc_free(p);
}

ssize_t write(int fd, const void *ptr, size_t n) {
    ssize_t r = syscall(SYS_write, fd, ptr, n);
    if (enabled()) {
        ADD(writes, 1);
        if (r > 0) ADD(write_bytes, (uint64_t)r);
        if (r < 0) ADD(errors, 1);
    }
    return r;
}
ssize_t writev(int fd, const struct iovec *iov, int n) {
    ssize_t r = syscall(SYS_writev, fd, iov, n);
    if (enabled()) {
        ADD(vectors, 1);
        if (r > 0) ADD(write_bytes, (uint64_t)r);
        if (r < 0) ADD(errors, 1);
    }
    return r;
}
static int synchronize(long call, int fd) {
    if (!enabled()) return (int)syscall(call, fd);
    ADD(syncs, 1);
    if (fd >= 0 && fd < 4096) atomic_store_explicit(&sync_files[fd], 1, memory_order_relaxed);
    else ADD(file_overflow, 1);
    uint64_t n = atomic_fetch_add_explicit(&sync_current, 1, memory_order_relaxed) + 1;
    uint64_t old = atomic_load_explicit(&sync_peak, memory_order_relaxed);
    while (n > old && !atomic_compare_exchange_weak_explicit(&sync_peak, &old, n, memory_order_relaxed, memory_order_relaxed)) {}
    uint64_t t = now();
    int r = (int)syscall(call, fd);
    ADD(sync_ns, now() - t);
    atomic_fetch_sub_explicit(&sync_current, 1, memory_order_relaxed);
    if (r < 0) ADD(errors, 1);
    return r;
}
int fdatasync(int fd) { return synchronize(SYS_fdatasync, fd); }
int fsync(int fd) { return synchronize(SYS_fsync, fd); }

void native_cnext_probe(int enable) {
    atomic_store_explicit(&active, enable, memory_order_relaxed);
    if (enable) return;
    unsigned distinct = 0;
    for (unsigned i=0;i<4096;i++) distinct += atomic_load(&sync_files[i]) != 0;
    char b[768];
    int n = snprintf(b, sizeof b, "CNEXT_COUNTS {\"write\":%lu,\"writev\":%lu,\"bytes\":%lu,"
                      "\"sync\":%lu,\"errors\":%lu,\"sync_peak\":%lu,\"sync_ns_sum\":%lu,"
                      "\"sync_fd_distinct\":%u,\"fd_overflow\":%lu,\"malloc\":%lu,"
                      "\"realloc\":%lu,\"calloc\":%lu,\"free\":%lu,\"malloc_bytes\":%lu}\n",
                      (unsigned long)writes,(unsigned long)vectors,(unsigned long)write_bytes,
                      (unsigned long)syncs,(unsigned long)errors,(unsigned long)sync_peak,(unsigned long)sync_ns,
                      distinct,(unsigned long)file_overflow,(unsigned long)mallocs,
                      (unsigned long)reallocs,(unsigned long)callocs,(unsigned long)frees,(unsigned long)malloc_bytes);
    if (n > 0 && n < (int)sizeof b) (void)syscall(SYS_write, STDERR_FILENO, b, n);
}

