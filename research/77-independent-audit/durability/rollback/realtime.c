#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <time.h>

int clock_gettime(clockid_t id, struct timespec *out) {
    static int (*real_clock_gettime)(clockid_t, struct timespec *);
    if (!real_clock_gettime) {
        real_clock_gettime = dlsym(RTLD_NEXT, "clock_gettime");
    }
    int rc = real_clock_gettime(id, out);
    const char *offset = getenv("V77_REALTIME_OFFSET");
    if (rc == 0 && id == CLOCK_REALTIME && offset) {
        out->tv_sec += strtoll(offset, NULL, 10);
    }
    return rc;
}
