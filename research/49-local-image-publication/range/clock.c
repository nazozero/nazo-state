#define _GNU_SOURCE
#include <time.h>
#include <stdatomic.h>
#include <dlfcn.h>

static _Atomic int phase = -1;
void nazo_range_phase(int p) { atomic_store(&phase, p); }
int clock_gettime(clockid_t id, struct timespec *result) {
    int p = atomic_load(&phase);
    if (p >= 0 && (id == CLOCK_REALTIME || id == CLOCK_MONOTONIC)) {
        static const time_t wall[] = {1000, 1001, 1005};
        static const time_t mono[] = {1009, 1011, 1015};
        result->tv_sec = (id == CLOCK_REALTIME ? wall : mono)[p];
        result->tv_nsec = 0;
        return 0;
    }
    typedef int (*function)(clockid_t, struct timespec *);
    function real = (function)dlsym(RTLD_NEXT, "clock_gettime");
    return real(id, result);
}
