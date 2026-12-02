#define _GNU_SOURCE
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static _Atomic int held;
static int match(int fd, const char *name) {
    char path[4096]; struct stat a,b;
    const char *dir=getenv("CONTROL_DIR");
    if (!dir) return 0;
    snprintf(path,sizeof path,"%s/armed",dir);
    if (access(path,F_OK)) return 0;
    snprintf(path,sizeof path,"%s/%s",dir,name);
    return !stat(path,&a) && !fstat(fd,&b) && a.st_dev==b.st_dev && a.st_ino==b.st_ino;
}
static void event(const char *name,int fd,long result) {
    struct stat st; struct timespec ts; char out[256];
    if (fstat(fd,&st)) _exit(99);
    clock_gettime(CLOCK_MONOTONIC,&ts);
    int n=snprintf(out,sizeof out,"{\"event\":\"%s\",\"tid\":%ld,\"inode\":%lu,\"result\":%ld,\"ns\":%llu}\n",name,syscall(SYS_gettid),(unsigned long)st.st_ino,result,(unsigned long long)ts.tv_sec*1000000000ULL+ts.tv_nsec);
    if (syscall(SYS_write,atoi(getenv("EVENT_FD")),out,n)!=n) _exit(98);
}
static void hold(const char *which,int fd) {
    if (strcmp(getenv("CONTROL_MODE"),which) || atomic_exchange(&held,1)) return;
    event("held",fd,0);
    char release;
    if (syscall(SYS_read,atoi(getenv("RELEASE_FD")),&release,1)!=1) _exit(97);
    event("released",fd,0);
}
ssize_t write(int fd,const void *buf,size_t len) {
    if (match(fd,"state.wal") && len>20) hold("payload",fd);
    return syscall(SYS_write,fd,buf,len);
}
int fdatasync(int fd) {
    int target=match(fd,"state.wal");
    if (target) { event("fdatasync-enter",fd,0); hold("sync",fd); }
    int result=syscall(SYS_fdatasync,fd);
    if (target) event("fdatasync-return",fd,result);
    return result;
}
int fsync(int fd) {
    int target=match(fd,".");
    if (target) { event("directory-fsync-enter",fd,0); hold("directory",fd); }
    int result=syscall(SYS_fsync,fd);
    if (target) event("directory-fsync-return",fd,result);
    return result;
}
