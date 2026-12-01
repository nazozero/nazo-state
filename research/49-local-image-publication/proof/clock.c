#define _GNU_SOURCE
#include <stdatomic.h>
#include <time.h>
#include <unistd.h>
#include <sys/syscall.h>

/* Only the probe process sees the synthetic pair. The host clocks are untouched.
 * One atomic phase ensures a reader sees a coherent member of either phase.
 * The probe explicitly parks all clock-relevant engine work during transitions. */
static _Atomic unsigned phase;
void nazo_probe_clock(unsigned value) { atomic_store(&phase, value); }

int clock_gettime(clockid_t id, struct timespec *out) {
    unsigned index = atomic_load(&phase);
    static const long monotonic[] = {0, 10002, 10003};
    static const long realtime[] = {0, 9999, 10000};
    if (id == CLOCK_MONOTONIC || id == CLOCK_REALTIME) {
        out->tv_sec = id == CLOCK_MONOTONIC ? 1000 : 1700000000;
        out->tv_nsec = id == CLOCK_MONOTONIC ? monotonic[index] : realtime[index];
        return 0;
    }
    return (int)syscall(SYS_clock_gettime, id, out);
}
