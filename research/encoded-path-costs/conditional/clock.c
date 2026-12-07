#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

static _Atomic uint64_t *count;
static int (*real_clock)(clockid_t, struct timespec *);
__attribute__((constructor)) static void bind_clock(void) {
    real_clock = dlsym(RTLD_NEXT, "clock_gettime");
    const char *path = getenv("NAZO_CLOCK_FILE");
    if (!path) return;
    int fd = open(path, O_RDWR);
    if (fd < 0) abort();
    count = mmap(NULL, sizeof(*count), PROT_READ|PROT_WRITE, MAP_SHARED, fd, 0);
    if (count == MAP_FAILED) abort();
    close(fd);
}
int clock_gettime(clockid_t id, struct timespec *tp) {
    if (!real_clock) real_clock = dlsym(RTLD_NEXT, "clock_gettime");
    if (count && id == CLOCK_MONOTONIC) atomic_fetch_add_explicit(count, 1, memory_order_relaxed);
    return real_clock(id, tp);
}
