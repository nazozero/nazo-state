#define _GNU_SOURCE
#include <sys/uio.h>
#include <unistd.h>
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
static unsigned w, v, s;
static int wal(int fd) {
    char link[64], name[4096];
    snprintf(link,sizeof(link),"/proc/self/fd/%d",fd);
    ssize_t n=readlink(link,name,sizeof(name));
    return (n>=5 && !memcmp(name+n-5,".data",5)) || (n>=6 && (!memcmp(name+n-6,".proof",6) || !memcmp(name+n-6,".write",6)));
}
ssize_t write(int fd,const void* p,size_t n) {
    static ssize_t(*real)(int,const void*,size_t);
    if (!real) real=dlsym(RTLD_NEXT,"write");
    if (wal(fd)) ++w;
    return real(fd,p,n);
}
ssize_t writev(int fd,const struct iovec *iov,int n) {
    static ssize_t(*real)(int,const struct iovec*,int);
    if (!real) real=dlsym(RTLD_NEXT,"writev");
    if(wal(fd)) ++v;
    return real(fd,iov,n);
}
int fdatasync(int fd) {
    static int(*real)(int);
    if(!real) real=dlsym(RTLD_NEXT,"fdatasync");
    int r=real(fd);
    if(wal(fd)) {
        ++s;
        if(!r && getenv("FAIL_POST_SYNC")) {errno=EIO; return -1;}
    }
    return r;
}
__attribute__((destructor)) static void report(void) {
    const char *f=getenv("SINGLE_PROBE_OUTPUT");
    if(f) {FILE *out=fopen(f,"w"); if(out) {fprintf(out,"%u,%u,%u\n",w,v,s);fclose(out);}}
}
