// Linux fault fixture. Pause the first retiring generation after the probe arms.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static __thread int retiring;

static int pause_cleanup(void) {
    int fd = open("reached", O_CREAT | O_WRONLY, 0600);
    if (fd < 0) _exit(90);
    close(fd);
    while (access("release", F_OK) != 0) usleep(1000);
    if (getenv("EIO_AT_CLEANUP")) {
        errno = EIO;
        return -1;
    }
    return 0;
}

int unlink(const char *path) {
    int (*real_unlink)(const char *) = dlsym(RTLD_NEXT, "unlink");
    size_t len = strlen(path);
    if (len >= 6 && strcmp(path + len - 6, ".write") == 0 &&
        access("armed", F_OK) == 0 && access("reached", F_OK) != 0) {
        retiring = 1;
        if (strcmp(getenv("PHASE"), "unlink") == 0 && pause_cleanup() < 0)
            return -1;
    }
    return real_unlink(path);
}

int fsync(int fd) {
    int (*real_fsync)(int) = dlsym(RTLD_NEXT, "fsync");
    if (retiring && strcmp(getenv("PHASE"), "dir") == 0 &&
        access("reached", F_OK) != 0) {
        struct stat statbuf;
        if (fstat(fd, &statbuf) == 0 && S_ISDIR(statbuf.st_mode) &&
            pause_cleanup() < 0)
            return -1;
    }
    return real_fsync(fd);
}
