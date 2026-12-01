#define _GNU_SOURCE
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <errno.h>

/* Linux read/write/fsync/fdatasync as called by this fixed single-threaded
   production driver. Diagnostics bypass the wrappers. */
static void count_fd(const char *op, int fd, ssize_t result, int sync) {
    if (result < 0 || fd <= 2) return;
    int saved = errno;
    char link[64], path[4096], line[256];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof path - 1);
    if (n <= 0) goto out;
    path[n] = '\0';
    const char *leaf = strrchr(path, '/');
    int wal = leaf && strcmp(leaf, "/state.wal") == 0;
    int stage = leaf && strcmp(leaf, "/checkpoint.tmp") == 0;
    struct stat m;
    if (!(wal || stage || (sync && fstat(fd, &m) == 0 && S_ISDIR(m.st_mode)))) goto out;
    long long both = 0, disk = 0;
    if (stage && sync && fstat(fd, &m) == 0) {
        strcpy(strrchr(path, '/')+1, "state.wal");
        struct stat old;
        if (stat(path,&old) == 0) {
            both = m.st_size + old.st_size;
            disk = 512LL*(m.st_blocks + old.st_blocks);
        }
    }
    int len = snprintf(line, sizeof line, "io %s %s %zd %lld %lld\n", op,
                       wal ? "wal" : stage ? "stage" : "directory", result, both, disk);
    syscall(SYS_write, STDERR_FILENO, line, len);
out:
    errno = saved;
}

ssize_t read(int fd, void *buf, size_t n) {
    ssize_t r = syscall(SYS_read,fd,buf,n); count_fd("read", fd, r, 0); return r;
}
ssize_t write(int fd, const void *buf, size_t n) {
    ssize_t r = syscall(SYS_write,fd,buf,n); count_fd("write", fd, r, 0); return r;
}
int fsync(int fd) {
    int r = (int)syscall(SYS_fsync,fd); count_fd("fsync",fd,r,1); return r;
}
int fdatasync(int fd) {
    int r = (int)syscall(SYS_fdatasync,fd); count_fd("fdatasync",fd,r,1); return r;
}
