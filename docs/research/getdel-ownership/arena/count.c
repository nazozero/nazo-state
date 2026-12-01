#define _GNU_SOURCE
#include <malloc.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

/* Run after the final oracle and JSON output. All worker threads have exited. */
__attribute__((destructor)) static void dump_arena_info(void) {
    const char *path = getenv("GETDEL_MALLOC_INFO_PATH");
    if (path == NULL) return;
    FILE *out = fopen(path, "w");
    if (out == NULL || malloc_info(0, out) != 0 || fclose(out) != 0)
        _exit(91);
}
