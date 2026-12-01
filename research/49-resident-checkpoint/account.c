/* Preserve the inherited syscall accounting. Sample the checkpoint owner itself
   at the stage fsync, while both file images and the serializer state exist. */
#define fsync account_original_fsync
#include "count.c"
#undef fsync

#include <fcntl.h>
#include <malloc.h>
#include <sys/resource.h>

static long long kb_value(const char *text, const char *name) {
    const char *field = strstr(text, name);
    long long value = -1;
    if (field) sscanf(field + strlen(name), "%lld", &value);
    return value;
}

static void sample_stage(int fd) {
    char link[64], path[4096], buffer[4096], line[256];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t len = readlink(link, path, sizeof path - 1);
    if (len <= 0) return;
    path[len] = 0;
    const char *leaf = strrchr(path, '/');
    if (!leaf || strcmp(leaf, "/checkpoint.tmp") != 0) return;
    long long heap = -1, mmap = -1;
#if defined(__GLIBC__) && __GLIBC_PREREQ(2, 33)
    struct mallinfo2 mem = mallinfo2();
    heap = mem.uordblks;
    mmap = mem.hblkhd;
#endif
    struct rusage usage;
    long long high = getrusage(RUSAGE_SELF, &usage) == 0 ? usage.ru_maxrss : -1;
    buffer[0] = 0;
    int maps = open("/proc/self/smaps_rollup", O_RDONLY | O_CLOEXEC);
    if (maps >= 0) {
        long n = syscall(SYS_read, maps, buffer, sizeof buffer - 1);
        if (n > 0) buffer[n] = 0;
        close(maps);
    }
    len = snprintf(line, sizeof line, "mem %lld %lld %lld %lld %lld\n",
                   kb_value(buffer, "\nRss:"), kb_value(buffer, "\nPss:"), high, heap, mmap);
    syscall(SYS_write, STDERR_FILENO, line, len);
}

int fsync(int fd) {
    int result = account_original_fsync(fd);
    int saved = errno;
    if (result == 0) sample_stage(fd);
    errno = saved;
    return result;
}
