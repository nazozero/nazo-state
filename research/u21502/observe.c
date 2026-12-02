#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>
/* Trace-only process. Forward to Linux first and record its actual return. */
static long long now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return 1000000000LL * ts.tv_sec + ts.tv_nsec;
}
static int observe_fd(int fd, int number, const char *name) {
    char link[64], path[4096]; snprintf(link,sizeof link,"/proc/self/fd/%d",fd);
    ssize_t n=readlink(link,path,sizeof path-1);
    if (n<0) n=0;
    path[n]=0;
    long long t=now();
    int ret=(int)syscall(number,fd), saved=errno;
    dprintf(2,"%s\t%d\t%lld\t%s\n",name,ret,now()-t,path);
    errno=saved; return ret;
}
int fsync(int fd) { return observe_fd(fd,SYS_fsync,"fsync"); }
int fdatasync(int fd) { return observe_fd(fd,SYS_fdatasync,"fdatasync"); }
int rename(const char *old, const char *newpath) {
    long long t=now();
    int ret=(int)syscall(SYS_rename,old,newpath), saved=errno;
    dprintf(2,"rename\t%d\t%lld\t%s -> %s\n",ret,now()-t,old,newpath);
    errno=saved; return ret;
}
