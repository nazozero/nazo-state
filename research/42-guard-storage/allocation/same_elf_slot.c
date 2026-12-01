// Diagnostic for a single validated glibc/Linux executable, ABI and source PC.
// Both modes run the same interposer; the only selected allocation has size 32
// and is owned and released by the calling thread before the next transaction.
// All other allocations use glibc. Never use as an application allocator.
#define _GNU_SOURCE
#include <link.h>
#include <pthread.h>
#include <stdalign.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

extern void *__libc_malloc(size_t);
extern void __libc_free(void *);
static uintptr_t target;
static int local_mode;
static pthread_key_t thread_key;
static _Atomic uint64_t total_alloc, total_free;
static _Thread_local struct {
    alignas(max_align_t) unsigned char slot[32];
    void *held;
    uint64_t alloc, freed;
} state __attribute__((tls_model("initial-exec")));

static void finish_thread(void *unused) {
    (void)unused;
    if (state.held || state.alloc != state.freed) _exit(84);
    atomic_fetch_add(&total_alloc, state.alloc);
    atomic_fetch_add(&total_free, state.freed);
}

static int main_image(struct dl_phdr_info *info, size_t size, void *offset) {
    (void)size;
    if (!*info->dlpi_name) {
        target = info->dlpi_addr + *(uintptr_t *)offset;
        return 1;
    }
    return 0;
}

__attribute__((constructor))
static void start(void) {
    const char *mode = getenv("NAZO_SLOT_MODE");
    const char *ret = getenv("NAZO_GUARD_RETURN_PC");
    if (!mode || !ret || (strcmp(mode, "slot") && strcmp(mode, "system"))) _exit(85);
    local_mode = !strcmp(mode, "slot");
    uintptr_t offset = strtoull(ret, NULL, 16);
    if (!offset || pthread_key_create(&thread_key, finish_thread)) _exit(86);
    if (dl_iterate_phdr(main_image, &offset) != 1) _exit(87);
}

void *malloc(size_t n) {
    if (n != sizeof state.slot || (uintptr_t)__builtin_return_address(0) != target)
        return __libc_malloc(n);
    if (state.held) _exit(88);
    if (!state.alloc && pthread_setspecific(thread_key, &state)) _exit(89);
    state.alloc++;
    state.held = local_mode ? state.slot : __libc_malloc(n);
    return state.held;
}

void free(void *p) {
    if (p && p == state.held) {
        state.held = NULL;
        state.freed++;
        if (local_mode) return;
    }
    __libc_free(p);
}

__attribute__((destructor))
static void report(void) {
    FILE *f = fopen(getenv("NAZO_SLOT_RECEIPT"), "w");
    if (!f) _exit(90);
    fprintf(f, "%llu %llu\n", (unsigned long long)atomic_load(&total_alloc),
            (unsigned long long)atomic_load(&total_free));
    if (fclose(f)) _exit(91);
}
