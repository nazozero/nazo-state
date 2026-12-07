/* Linux/glibc-only diagnostic. Count requests whose size equals the payload. */
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>

extern void *__libc_malloc(size_t);
extern void *__libc_realloc(void *, size_t);
static size_t target;
static _Atomic uint64_t *events;

__attribute__((constructor)) static void init(void) {
    const char *size = getenv("GETEX_COUNT_SIZE");
    const char *path = getenv("GETEX_COUNT_FILE");
    if (!size || !path) return;
    int fd = open(path, O_RDWR | O_CLOEXEC);
    if (fd < 0) _exit(91);
    void *map = mmap(NULL, 16, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (map == MAP_FAILED) _exit(92);
    target = (size_t)strtoull(size, NULL, 10);
    events = map;
}

void *malloc(size_t size) {
    void *p = __libc_malloc(size);
    if (p && events && size == target) atomic_fetch_add_explicit(events, 1, memory_order_relaxed);
    return p;
}

void *realloc(void *old, size_t size) {
    void *p = __libc_realloc(old, size);
    if (p && events && size == target) atomic_fetch_add_explicit(events + 1, 1, memory_order_relaxed);
    return p;
}
