#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>
#include <unistd.h>

static const char *fault;
static int capture_fd = -1;
static unsigned writes;
static ssize_t (*real_write)(int, const void *, size_t);
static int (*real_sync)(int);

__attribute__((constructor))
static void setup(void) {
    real_write = dlsym(RTLD_NEXT, "write");
    real_sync = dlsym(RTLD_NEXT, "fdatasync");
    fault = getenv("NAZO_WAL_FAULT");
    const char *capture = getenv("NAZO_WAL_CAPTURE");
    if (capture) {
        capture_fd = open(capture, O_WRONLY|O_CREAT|O_EXCL|O_CLOEXEC, 0600);
        if (capture_fd < 0) _exit(73);
    }
}

static int wal(int fd) {
    char p[64], name[PATH_MAX];
    snprintf(p,sizeof p,"/proc/self/fd/%d",fd);
    ssize_t n=readlink(p,name,sizeof name);
    const char *suffix="/state.wal";
    size_t len=strlen(suffix);
    return n >= (ssize_t)len && !memcmp(name+n-len,suffix,len);
}

static void die(void) {
    kill(getpid(),SIGKILL);
    _exit(72);
}

static int eio(void) { errno=EIO;return -1; }

int fdatasync(int fd) {
    if (capture_fd < 0 && !fault) return real_sync(fd);
    if (!wal(fd)) return real_sync(fd);
    if (fault && !strcmp(fault,"pre-sync-eio")) return eio();
    int r=real_sync(fd);
    if (r) return r;
    if (fault && !strcmp(fault,"post-sync-eio")) return eio();
    if (fault && !strcmp(fault,"post-sync-kill")) die();
    if (capture_fd >= 0) {
        off_t end=lseek(fd,0,SEEK_CUR);
        if (end<=0 || real_write(capture_fd,&end,sizeof end)!=sizeof end) _exit(74);
    }
    return r;
}

ssize_t write(int fd,const void *b,size_t n) {
    if (fault && wal(fd)) {
        ++writes;
        if ((writes==1 && !strcmp(fault,"short-header")) ||
            (writes==2 && !strcmp(fault,"short-payload"))) {
            if (n<7 || real_write(fd,b,7)!=7) return eio();
            if (real_sync(fd)) return -1;
            return eio();
        }
    }
    return real_write(fd,b,n);
}
