#define _GNU_SOURCE
#include <sys/epoll.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <stdlib.h>
static unsigned calls;
int epoll_wait(int fd, struct epoll_event *ev, int n, int timeout) {
    if (++calls % 67 == 0) {
        const char *path=getenv("NAZO82_EINTR_LOG");
        if (!path) _exit(91);
        int out=syscall(SYS_openat,AT_FDCWD,path,O_WRONLY|O_CREAT|O_APPEND,0600);
        if(out<0 || syscall(SYS_write,out,"x",1)!=1) _exit(92);
        syscall(SYS_close,out);
        errno=EINTR;return -1;
    }
    return syscall(SYS_epoll_wait,fd,ev,n,timeout);
}

