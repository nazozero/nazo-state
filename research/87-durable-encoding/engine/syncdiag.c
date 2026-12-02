// Count real synchronization calls in a separate disposable process.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <inttypes.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>
static _Atomic uint64_t data_calls, full_calls, data_ns, successes;
static uint64_t ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC,&t);
    return (uint64_t)t.tv_sec*1000000000+t.tv_nsec;
}
int fdatasync(int fd) {
    int (*original)(int) = (int (*)(int))dlsym(RTLD_NEXT,"fdatasync");
    if (!original) _exit(95);
    uint64_t t = ns();
    int r = original(fd);
    atomic_fetch_add(&data_ns,ns()-t);
    atomic_fetch_add(&data_calls,1);
    if (!r) atomic_fetch_add(&successes,1);
    return r;
}
int fsync(int fd) {
    int (*original)(int) = (int (*)(int))dlsym(RTLD_NEXT,"fsync");
    if (!original) _exit(96);
    atomic_fetch_add(&full_calls,1);
    return original(fd);
}
__attribute__((destructor))
static void counts(void) {
    fprintf(stderr,"%" PRIu64 "\t%" PRIu64 "\t%" PRIu64 "\t%" PRIu64 "\n",
        atomic_load(&data_calls),atomic_load(&successes),atomic_load(&data_ns),atomic_load(&full_calls));
}
