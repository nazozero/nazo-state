#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

// Process-local marker "armed" is written after public open succeeds.
static int selected(const char *stage) {
    const char *root=getenv("V42_ROOT"), *requested=getenv("V42_STAGE");
    char path[PATH_MAX];
    return root && requested && !strcmp(requested,stage) &&
        snprintf(path,sizeof(path),"%s/armed",root)>0 && !access(path,F_OK);
}
static int fd_is(int fd,const char *relative) {
    char link[64], actual[PATH_MAX], expected[PATH_MAX];
    const char *root=getenv("V42_ROOT");
    if (!root) return 0;
    snprintf(link,sizeof(link),"/proc/self/fd/%d",fd);
    ssize_t n=readlink(link,actual,sizeof(actual)-1);
    if (n<0) return 0;
    actual[n]=0;
    snprintf(expected,sizeof(expected),"%s/%s",root,relative);
    return !strcmp(expected,actual);
}
static int trip(const char *stage) {
    char message[120];
    int n=snprintf(message,sizeof(message),"GATE %s action=%s\n",stage,getenv("V42_ACTION"));
    syscall(SYS_write, STDERR_FILENO, message,(size_t)n);
    if (!strcmp(getenv("V42_ACTION"),"kill")) kill(getpid(),SIGKILL);
    errno=EIO; return -1;
}
int fsync(int fd) {
    if (selected("before-temp-sync") && fd_is(fd,"store/checkpoint.tmp")) return trip("before-temp-sync");
    if (selected("before-directory-sync") && fd_is(fd,"store")) return trip("before-directory-sync");
    return (int)syscall(SYS_fsync,fd);
}
int rename(const char *from,const char *to) {
    char expected[PATH_MAX]; const char *root=getenv("V42_ROOT");
    if (root && selected("before-rename")) {
        snprintf(expected,sizeof(expected),"%s/store/checkpoint.tmp",root);
        if (!strcmp(expected,from)) return trip("before-rename");
    }
    return (int)syscall(SYS_renameat,AT_FDCWD,from,AT_FDCWD,to);
}
int fdatasync(int fd) {
    if (selected("before-data-sync") && fd_is(fd,"store/state.wal")) return trip("before-data-sync");
    int rc=(int)syscall(SYS_fdatasync,fd);
    if (!rc && selected("after-data-sync") && fd_is(fd,"store/state.wal")) return trip("after-data-sync");
    return rc;
}
