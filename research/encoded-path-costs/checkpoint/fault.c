#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int fail_seek(int fd, off64_t off, int whence) {
    if (whence != SEEK_SET || (off != 8 && off != 24)) return 0;
    const char *action = getenv("CHECKPOINT_FAULT");
    if (!action) return 0;
    char path[512], link[64];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof(path) - 1);
    if (n < 0) return 0;
    path[n] = 0;
    const char *name = strrchr(path, '/');
    if (!name || (strcmp(name,"/checkpoint.tmp") && strcmp(name,"/prefix.tmp"))) return 0;
    if (!strcmp(action,"exit")) _exit(77);
    errno=EIO;
    return 1;
}
off64_t lseek64(int fd, off64_t off, int whence) {
    static off64_t (*real)(int,off64_t,int);
    if (!real) real=dlsym(RTLD_NEXT,"lseek64");
    if (fail_seek(fd,off,whence)) return -1;
    return real(fd,off,whence);
}
off_t lseek(int fd, off_t off, int whence) {
    static off_t (*real)(int,off_t,int);
    if (!real) real=dlsym(RTLD_NEXT,"lseek");
    if (fail_seek(fd,off,whence)) return -1;
    return real(fd,off,whence);
}
