// Linux test-only libc interposition. Scope to this worker, its armed store
// and one selected stage. Successful calls issue the real syscall.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static int armed(const char *point) {
    const char *wanted = getenv("NZ_FAULT_POINT");
    const char *marker = getenv("NZ_FAULT_ARM");
    return wanted && marker && strcmp(wanted, point) == 0 && access(marker, F_OK) == 0;
}
static int same(const char *path, const char *name) {
    char wanted[PATH_MAX];
    const char *dir = getenv("NZ_FAULT_DIRECTORY");
    if (!dir) return 0;
    int n = snprintf(wanted, sizeof(wanted), "%s%s", dir, name);
    return n > 0 && n < (int)sizeof(wanted) && strcmp(wanted,path) == 0;
}
static int same_fd(int fd, const char *name) {
    char link[64], path[PATH_MAX];
    snprintf(link, sizeof(link), "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link,path,sizeof(path)-1);
    if (n < 0) return 0;
    path[n] = 0;
    return same(path,name);
}
static void receipt(const char *msg) {
    const char *path = getenv("NZ_FAULT_RECEIPT");
    int fd = open(path,O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC,0600);
    if (fd < 0 || syscall(SYS_write,fd,msg,strlen(msg)) != (ssize_t)strlen(msg)) _exit(120);
    close(fd);
}
static int eio(const char *reason) {
    receipt(reason);
    errno=EIO;
    return -1;
}
ssize_t write(int fd, const void *buf, size_t len) {
    static int shortened;
    if (armed("partial-write") && same_fd(fd,"/work-0")) {
        if (shortened) return eio("write-EIO\n");
        if (len <= 7) _exit(121);
        ssize_t n = syscall(SYS_write,fd,buf,7);
        if (n != 7) _exit(122);
        receipt("short-write-7\n");
        shortened=1;
        return n;
    }
    return syscall(SYS_write,fd,buf,len);
}
int fsync(int fd) {
    if (armed("file-fsync") && same_fd(fd,"/work-0")) return eio("file-fsync-EIO\n");
    if (armed("dir-fsync") && same_fd(fd,"")) return eio("dir-fsync-EIO\n");
    return syscall(SYS_fsync,fd);
}
int linkat(int oldfd,const char *old,int newfd,const char *new,int flags) {
    if (armed("link") && same(new,"/work-1")) return eio("link-EIO\n");
    return syscall(SYS_linkat,oldfd,old,newfd,new,flags);
}
int rename(const char *old,const char *new) {
    if (armed("rename-first") && same(new,"/h-0")) return eio("rename-first-EIO\n");
    if (armed("rename-later") && same(new,"/h-1")) return eio("rename-later-EIO\n");
    return syscall(SYS_renameat,AT_FDCWD,old,AT_FDCWD,new);
}
