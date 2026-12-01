// Linux/glibc diagnostic only. Count every intercepted malloc(32) by return PC.
// No symbolization, allocation, or I/O while collecting. Do not time this ELF preload.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <inttypes.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

extern void *__libc_malloc(size_t);
struct counter {
    _Atomic uintptr_t pc;
    _Atomic uint64_t count;
};
static struct counter counters[512];
static _Atomic int stopped, overflow;

void *malloc(size_t size) {
    if (size == 32 && !atomic_load_explicit(&stopped, memory_order_relaxed)) {
        uintptr_t pc = (uintptr_t)__builtin_return_address(0);
        size_t i = (pc >> 3) % 512;
        for (size_t probes = 0; ; probes++, i = (i + 1) % 512) {
            if (probes == 512) {
                atomic_store(&overflow, 1);
                break;
            }
            uintptr_t seen = atomic_load_explicit(&counters[i].pc, memory_order_relaxed);
            if (!seen && atomic_compare_exchange_strong(&counters[i].pc, &seen, pc))
                seen = pc;
            if (seen == pc) {
                atomic_fetch_add_explicit(&counters[i].count, 1, memory_order_relaxed);
                break;
            }
        }
    }
    return __libc_malloc(size);
}

__attribute__((destructor))
static void report(void) {
    atomic_store(&stopped, 1);
    if (atomic_load(&overflow)) _exit(80);
    const char *path = getenv("NAZO_MALLOC_REPORT");
    FILE *f = path ? fopen(path, "w") : NULL;
    if (!f) _exit(81);
    for (size_t i = 0; i < 512; i++) {
        uintptr_t pc = atomic_load(&counters[i].pc);
        if (!pc) continue;
        Dl_info info;
        if (!dladdr((void *)(pc - 1), &info) || !info.dli_fname) _exit(82);
        const char *name = strrchr(info.dli_fname, '/');
        fprintf(f, "%s\t%" PRIxPTR "\t%" PRIu64 "\n",
                name ? name + 1 : info.dli_fname,
                pc - 1 - (uintptr_t)info.dli_fbase, atomic_load(&counters[i].count));
    }
    if (fclose(f)) _exit(83);
}
