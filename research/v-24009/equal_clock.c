/* Isolated equality control. Both clock samples for the store map to one exact time. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <time.h>
int clock_gettime(clockid_t id, struct timespec *t) {
    if (id==CLOCK_REALTIME || id==CLOCK_MONOTONIC) {
        t->tv_sec=(id==CLOCK_REALTIME ? 1700000000 : 100000);
        t->tv_nsec=0; return 0;
    }
    int (*real)(clockid_t,struct timespec*)=dlsym(RTLD_NEXT,"clock_gettime");
    return real(id,t);
}

