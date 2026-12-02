/* Fail exactly one real file-sync call in the controlled child process. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>

static int (*real_fsync)(int);
static int (*real_fdatasync)(int);
static const char *marker;
static unsigned boundary, calls;

__attribute__((constructor)) static void setup(void) {
    real_fsync = dlsym(RTLD_NEXT, "fsync");
    real_fdatasync = dlsym(RTLD_NEXT, "fdatasync");
    marker = getenv("NAZO_EIO_MARKER");
    const char *value = getenv("NAZO_EIO_BOUNDARY");
    if (value) boundary = (unsigned)strtoul(value, NULL, 10);
}

static int inject(void) {
    if (marker && access(marker, F_OK) == 0 && ++calls == boundary) {
        errno = EIO;
        return 1;
    }
    return 0;
}

int fsync(int fd) {
    return inject() ? -1 : real_fsync(fd);
}

int fdatasync(int fd) {
    return inject() ? -1 : real_fdatasync(fd);
}
