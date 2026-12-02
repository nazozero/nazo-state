#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <time.h>
static _Thread_local int armed;
static _Thread_local uint64_t calls;
static int (*real_clock)(clockid_t,struct timespec *);
__attribute__((constructor)) static void connect_clock(void) {
    real_clock = dlsym(RTLD_NEXT,"clock_gettime");
}
int clock_gettime(clockid_t id,struct timespec *out) {
    if (armed && id==CLOCK_MONOTONIC) ++calls;
    return real_clock(id,out);
}
void start_calls(void) { calls=0;armed=1; }
uint64_t stop_calls(void) { armed=0;return calls; }
