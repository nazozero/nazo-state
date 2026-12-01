#define _GNU_SOURCE
#include <stdlib.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

/* An out-of-sample observer. Only count successful fdatasync on this child's WAL. */
int fdatasync(int fd) {
    int result = (int)syscall(SYS_fdatasync, fd);
    struct stat observed, wal;
    const char *path = getenv("F21001_COUNT_WAL");
    if (result || !path || fstat(fd, &observed) || stat(path, &wal) ||
        observed.st_dev != wal.st_dev || observed.st_ino != wal.st_ino) return result;
    int log = open(getenv("F21001_COUNT_OUTPUT"), O_CREAT | O_APPEND | O_WRONLY | O_CLOEXEC, 0600);
    if (log < 0 || write(log, "1\n", 2) != 2 || close(log)) _exit(110);
    return result;
}
