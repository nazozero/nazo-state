#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sys/prctl.h>
#include <sys/syscall.h>

/* Only the named checkpoint owner reaching exactly checkpoint.tmp/fsync is stopped.
   The original syscall executes after the controller writes one byte to the FIFO. */
int fsync(int fd) {
    char link[64], dest[4096], name[16] = {0};
    snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, dest, sizeof(dest)-1);
    if (n > 0) {
        dest[n] = 0;
        const char *leaf = strrchr(dest, '/');
        prctl(PR_GET_NAME, name);
        if (!strcmp(name, "syncprobe-ckpt") && leaf && !strcmp(leaf + 1, "checkpoint.tmp")) {
            int marker = open(getenv("SYNC_ENTERED"), O_WRONLY | O_CREAT | O_EXCL, 0600);
            if (marker < 0) _exit(81);
            close(marker);
            int go = open(getenv("SYNC_RELEASE"), O_RDONLY);
            char byte;
            if (go < 0 || read(go, &byte, 1) != 1 || byte != 'g') _exit(82);
            close(go);
        }
    }
    return syscall(SYS_fsync, fd);
}
