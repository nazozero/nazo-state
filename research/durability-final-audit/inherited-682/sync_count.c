/* Count barriers entered during the native harness workload. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdatomic.h>
#include <stdio.h>
#include <unistd.h>

static int (*real_fsync)(int);
static int (*real_fdatasync)(int);
static _Atomic int measuring;
static _Atomic unsigned long active, total, peak;

__attribute__((constructor)) static void setup(void) {
    real_fsync = dlsym(RTLD_NEXT, "fsync");
    real_fdatasync = dlsym(RTLD_NEXT, "fdatasync");
}

void native_cnext_probe(int enabled) {
    atomic_store_explicit(&measuring, enabled, memory_order_release);
}

static int observe(int fd, int (*call)(int)) {
    if (!atomic_load_explicit(&measuring, memory_order_acquire)) return call(fd);
    atomic_fetch_add_explicit(&total, 1, memory_order_relaxed);
    unsigned long concurrent = atomic_fetch_add_explicit(&active, 1, memory_order_relaxed) + 1;
    unsigned long high = atomic_load_explicit(&peak, memory_order_relaxed);
    while (high < concurrent && !atomic_compare_exchange_weak_explicit(
           &peak, &high, concurrent, memory_order_relaxed, memory_order_relaxed)) {}
    int result = call(fd);
    atomic_fetch_sub_explicit(&active, 1, memory_order_relaxed);
    return result;
}

int fsync(int fd) { return observe(fd, real_fsync); }
int fdatasync(int fd) { return observe(fd, real_fdatasync); }

__attribute__((destructor)) static void report(void) {
    fprintf(stderr, "syncs=%lu peak_inflight=%lu\n", atomic_load(&total), atomic_load(&peak));
}
