// Linux/glibc diagnostic, separate from timing. The shared file is mapped
// before traffic starts. Read counters only with the server quiescent.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <unistd.h>

extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
extern void __libc_free(void *);
extern void *__libc_memalign(size_t, size_t);

struct counts {
    _Atomic uint64_t malloc_calls, calloc_calls, realloc_calls, aligned_calls;
    _Atomic uint64_t free_nonnull, requested_bytes;
};

static struct counts *shared;
#define COUNT(field, delta) atomic_fetch_add_explicit(&shared->field, (delta), memory_order_relaxed)

__attribute__((constructor)) static void init(void) {
    const char *file = getenv("F42_ALLOC_FILE");
    if (file == NULL) return;
    int fd = open(file, O_RDWR);
    if (fd < 0) _exit(90);
    void *p = mmap(NULL, sizeof(struct counts), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    close(fd);
    if (p == MAP_FAILED) _exit(91);
    shared = p;
}

void *malloc(size_t n) {
    if (shared) { COUNT(malloc_calls, 1); COUNT(requested_bytes, n); }
    return __libc_malloc(n);
}

void *calloc(size_t n, size_t size) {
    if (shared) { COUNT(calloc_calls, 1); COUNT(requested_bytes, n * size); }
    return __libc_calloc(n, size);
}

void *realloc(void *p, size_t n) {
    if (shared) { COUNT(realloc_calls, 1); COUNT(requested_bytes, n); }
    return __libc_realloc(p, n);
}

void free(void *p) {
    if (shared && p) COUNT(free_nonnull, 1);
    __libc_free(p);
}

static void note_aligned(size_t size) {
    if (shared) { COUNT(aligned_calls, 1); COUNT(requested_bytes, size); }
}

void *aligned_alloc(size_t align, size_t size) {
    note_aligned(size);
    return __libc_memalign(align, size);
}

int posix_memalign(void **out, size_t align, size_t size) {
    if (align < sizeof(void *) || (align & (align - 1))) return EINVAL;
    int saved = errno;
    void *p = __libc_memalign(align, size);
    errno = saved;
    if (!p) return ENOMEM;
    *out = p;
    note_aligned(size);
    return 0;
}
