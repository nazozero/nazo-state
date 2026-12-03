#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <unistd.h>
#include <stdatomic.h>
static _Atomic unsigned writes, vectors, syncs;
static int target(int fd) {
    const char *path = getenv("COUNT_WAL");
    struct stat a,b;
    return path && stat(path,&a)==0 && fstat(fd,&b)==0 && a.st_dev==b.st_dev && a.st_ino==b.st_ino;
}
ssize_t write(int fd,const void *p,size_t n) {
    if(target(fd)) writes++;
    return syscall(SYS_write,fd,p,n);
}
ssize_t writev(int fd,const struct iovec *iov,int n) {
    if(target(fd)) vectors++;
    return syscall(SYS_writev,fd,iov,n);
}
int fdatasync(int fd) {
    if(target(fd)) syncs++;
    return syscall(SYS_fdatasync,fd);
}
__attribute__((destructor)) static void report(void) {
    FILE *f=fopen(getenv("COUNT_OUTPUT"),"w");
    if(!f) abort();
    fprintf(f,"{\"write\":%u,\"writev\":%u,\"fdatasync\":%u}\n",writes,vectors,syncs);
    fclose(f);
}
