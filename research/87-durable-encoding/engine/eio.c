// Diagnostic interposer: arm exclusively for the dedicated one-transaction "fault" process.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>
int fdatasync(int fd) {
    int (*real_sync)(int) = (int (*)(int))dlsym(RTLD_NEXT, "fdatasync");
    if (!real_sync) _exit(98);
    if (real_sync(fd) != 0) _exit(97);
    errno = EIO;
    return -1;
}
