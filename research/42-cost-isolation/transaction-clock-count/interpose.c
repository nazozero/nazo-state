#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static int (*next_clock_gettime)(clockid_t, struct timespec *);
static _Thread_local uint64_t monotonic_calls;
static _Thread_local int counting;

__attribute__((constructor)) static void resolve_clock(void) {
    *(void **)(&next_clock_gettime) = dlsym(RTLD_NEXT, "clock_gettime");
}

int nazo_clock_ready(void) { return next_clock_gettime != 0; }
void nazo_clock_begin(void) {
    monotonic_calls = 0;
    counting = 1;
}
uint64_t nazo_clock_end(void) {
    counting = 0;
    return monotonic_calls;
}

int clock_gettime(clockid_t clock_id, struct timespec *time) {
    if (counting && clock_id == CLOCK_MONOTONIC) {
        ++monotonic_calls;
    }
    if (next_clock_gettime) {
        return next_clock_gettime(clock_id, time);
    }
    // Before constructors, preserve the real Linux operation if it is needed.
    return (int)syscall(SYS_clock_gettime, clock_id, time);
}
