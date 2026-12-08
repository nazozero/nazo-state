#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <unistd.h>

extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
static _Atomic uint64_t calls[3];
static int fd = -1;

void *malloc(size_t n) {
    atomic_fetch_add_explicit(&calls[0], 1, memory_order_relaxed);
    return __libc_malloc(n);
}
void *calloc(size_t n, size_t k) {
    atomic_fetch_add_explicit(&calls[1], 1, memory_order_relaxed);
    return __libc_calloc(n, k);
}
void *realloc(void *p, size_t n) {
    atomic_fetch_add_explicit(&calls[2], 1, memory_order_relaxed);
    return __libc_realloc(p, n);
}
static void snapshot(int sig) {
    uint64_t values[3];
    (void)sig;
    for (int i = 0; i < 3; i++) values[i] = atomic_load_explicit(&calls[i], memory_order_relaxed);
    if (fd >= 0) (void)write(fd, values, sizeof(values));
}
__attribute__((constructor)) static void init(void) {
    const char *path = getenv("NZ_ALLOC_FILE");
    if (path) {
        fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0600);
        signal(SIGUSR1, snapshot);
    }
}
