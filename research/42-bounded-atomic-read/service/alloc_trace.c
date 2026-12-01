// Independent realloc call-site witness. Enable only for address attribution.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <execinfo.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

extern void *__libc_realloc(void *, size_t);
static int fd = -1;
static _Thread_local int busy;
__attribute__((constructor)) static void init(void) {
    const char *path = getenv("F42_TRACE_FILE");
    if (path) fd = open(path, O_WRONLY | O_APPEND);
}
void *realloc(void *p, size_t n) {
    if (fd >= 0 && !busy && n == 65536) {
        busy = 1;
        void *frames[24];
        int count = backtrace(frames, 24);
        dprintf(fd, "realloc %zu caller stack\n", n);
        for (int i = 1; i < count; i++) {
            Dl_info info;
            if (dladdr(frames[i], &info))
                dprintf(fd, "%s %#zx\n", info.dli_fname,
                        (size_t)((uintptr_t)frames[i] - (uintptr_t)info.dli_fbase));
        }
        busy = 0;
    }
    return __libc_realloc(p, n);
}
