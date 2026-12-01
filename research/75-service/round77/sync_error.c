#define _GNU_SOURCE
#include <stdlib.h>
#include <unistd.h>
#include <sys/syscall.h>
#include <errno.h>

/* Deliberate test fault: actual sync succeeds, then report an ambiguous EIO.
 * The frontend must not acknowledge or publish a value on this failed call.
 * Reopen may recover it; unacknowledged is not synonymous with absent. */
int fdatasync(int fd) {
    int result = syscall(SYS_fdatasync, fd);
    const char *gate = getenv("NAZO77_ERROR_GATE");
    if (result == 0 && gate && unlink(gate) == 0) {
        errno = EIO;
        return -1;
    }
    return result;
}
