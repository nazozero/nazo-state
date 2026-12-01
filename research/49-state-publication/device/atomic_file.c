#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <linux/stat.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <sys/utsname.h>
#include <unistd.h>

static char path[] = ".nazo-atomic-probe-XXXXXX";

static void remove_probe(void) {
    if (path[0]) unlink(path);
}

static void die(const char *what) {
    perror(what);
    exit(1);
}

static bool constant_bytes(const unsigned char *data, size_t len, unsigned char byte) {
    for (size_t i = 0; i < len; ++i)
        if (data[i] != byte) return false;
    return true;
}

/* Record errors, short results and readback independently; never retry with weaker flags. */
static void observe_write(int fd, int normal, unsigned char *buf, size_t len,
                          int flags, const char *name, unsigned char byte) {
    memset(buf, byte, len);
    struct iovec io = { .iov_base = buf, .iov_len = len };
    ssize_t wrote = pwritev2(fd, &io, 1, 0, flags);
    int write_errno = wrote < 0 ? errno : 0;
    memset(buf, 0, len);
    ssize_t read_back = pread(normal, buf, len, 0);
    int read_errno = read_back < 0 ? errno : 0;
    printf("    {\"mode\":\"%s\",\"flags\":%d,\"write_return\":%zd,\"write_errno\":%d,"
           "\"read_return\":%zd,\"read_errno\":%d,\"matches_requested_bytes\":%s}",
           name, flags, wrote, write_errno, read_back, read_errno,
           (read_back == (ssize_t)len && constant_bytes(buf, len, byte)) ? "true" : "false");
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fputs("usage: atomic_file existing-directory\n", stderr);
        return 2;
    }
    if (chdir(argv[1]) < 0) die("chdir");
    int normal = mkostemp(path, O_CLOEXEC);
    if (normal < 0) die("mkostemp");
    if (atexit(remove_probe) != 0) { unlink(path); return 1; }
    int dirfd = open(".", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (dirfd < 0) die("open directory");
    int direct = open(path, O_RDWR | O_CLOEXEC | O_DIRECT | O_NOFOLLOW);
    int direct_errno = direct < 0 ? errno : 0;
    struct statx sx = {0};
    unsigned int request = STATX_BASIC_STATS | STATX_DIOALIGN | STATX_WRITE_ATOMIC;
    if (syscall(SYS_statx, normal, "", AT_EMPTY_PATH, request, &sx) < 0) die("statx");
    struct statfs fs;
    struct utsname host;
    if (fstatfs(normal, &fs) < 0 || uname(&host) < 0) die("environment");

    const bool units_reported = (sx.stx_mask & STATX_WRITE_ATOMIC) != 0;
    const bool dio_reported = (sx.stx_mask & STATX_DIOALIGN) != 0;
    const bool attr_known = (sx.stx_attributes_mask & STATX_ATTR_WRITE_ATOMIC) != 0;
    const bool attr_set = (sx.stx_attributes & STATX_ATTR_WRITE_ATOMIC) != 0;
    size_t alignment = 4096;
    if (dio_reported && alignment < sx.stx_dio_mem_align) alignment = sx.stx_dio_mem_align;
    size_t wanted = 4096;
    if (units_reported && wanted < sx.stx_atomic_write_unit_min) wanted = sx.stx_atomic_write_unit_min;
    if (dio_reported && wanted < sx.stx_dio_offset_align) wanted = sx.stx_dio_offset_align;
    /* For a device with units below 4 KiB, also exercise its advertised maximum. */
    if (units_reported && sx.stx_atomic_write_unit_max && wanted > sx.stx_atomic_write_unit_max)
        wanted = sx.stx_atomic_write_unit_max;
    if (wanted > 16u * 1024 * 1024) {
        fputs("advertised test unit exceeds this disposable probe's 16 MiB budget\n", stderr);
        return 2;
    }
    size_t len = 1;
    while (len < wanted) len *= 2;
    bool within = units_reported && attr_known && attr_set && sx.stx_atomic_write_unit_min > 0 &&
                  len >= sx.stx_atomic_write_unit_min && len <= sx.stx_atomic_write_unit_max &&
                  sx.stx_atomic_write_segments_max >= 1 &&
                  (!dio_reported || !sx.stx_dio_offset_align || len % sx.stx_dio_offset_align == 0);
    void *allocation = NULL;
    int alloc_error = posix_memalign(&allocation, alignment, len);
    if (alloc_error) { errno = alloc_error; die("posix_memalign"); }
    unsigned char *buf = allocation;
    memset(buf, 0x31, len);
    if (pwrite(normal, buf, len, 0) != (ssize_t)len || fdatasync(normal) < 0)
        die("initialize and fdatasync");
    if (fsync(dirfd) < 0) die("fsync directory");
    printf("{\n  \"kernel\":\"%s\",\"machine\":\"%s\",\"fs_magic\":\"0x%lx\","
           "\"dev_major\":%u,\"dev_minor\":%u,\n", host.release, host.machine,
           (unsigned long)fs.f_type, sx.stx_dev_major, sx.stx_dev_minor);
    printf("  \"statx_requested\":\"0x%x\",\"statx_returned\":\"0x%x\","
           "\"stx_attributes\":\"0x%" PRIx64 "\",\"stx_attributes_mask\":\"0x%" PRIx64 "\",\n",
           request, sx.stx_mask, (uint64_t)sx.stx_attributes, (uint64_t)sx.stx_attributes_mask);
    printf("  \"atomic_units_reported\":%s,\"atomic_attr_known\":%s,\"atomic_attr_set\":%s,\n"
           "  \"unit_min\":%u,\"unit_max\":%u,\"segments_max\":%u,\n",
           units_reported ? "true" : "false", attr_known ? "true" : "false",
           attr_set ? "true" : "false", sx.stx_atomic_write_unit_min, sx.stx_atomic_write_unit_max,
           sx.stx_atomic_write_segments_max);
    printf("  \"dio_align_reported\":%s,\"dio_mem_align\":%u,\"dio_offset_align\":%u,\n"
           "  \"open_direct_errno\":%d,\"buffer_alignment\":%zu,\"nbytes\":%zu,"
           "\"offset\":0,\"segments\":1,\"within_advertised_atomic_contract\":%s,\n",
           dio_reported ? "true" : "false", sx.stx_dio_mem_align, sx.stx_dio_offset_align,
           direct_errno, alignment, len, within ? "true" : "false");
    printf("  \"buffered_pwrite_and_fdatasync\":\"ok\",\n  \"direct_observations\":[\n");
    if (direct >= 0) {
        observe_write(direct, normal, buf, len, RWF_DSYNC, "RWF_DSYNC", 0x6d);
        puts(",");
        observe_write(direct, normal, buf, len, RWF_SYNC, "RWF_SYNC", 0x4c);
        puts(",");
        observe_write(direct, normal, buf, len, RWF_ATOMIC | RWF_DSYNC, "RWF_ATOMIC|RWF_DSYNC", 0x7a);
        puts("");
        if (close(direct) < 0) die("close direct fd");
    }
    puts("  ]\n}");
    free(buf);
    if (close(normal) < 0) die("close buffered fd");
    if (unlink(path) < 0) die("unlink disposable probe");
    path[0] = 0;
    if (fsync(dirfd) < 0 || close(dirfd) < 0) die("close directory");
    return 0;
}
