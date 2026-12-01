#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <inttypes.h>
#include <stdatomic.h>
#include <stdio.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

static _Atomic unsigned markers;
static _Atomic int active;
static _Atomic uint64_t counts[7];
static int (*clock_real)(clockid_t,struct timespec *);

static uint64_t wall(void) {
    struct timespec ts;
    clock_real(CLOCK_MONOTONIC,&ts);
    return (uint64_t)ts.tv_sec*1000000000u+(uint64_t)ts.tv_nsec;
}
int clock_gettime(clockid_t id, struct timespec *ts) {
    if (!clock_real)clock_real=dlsym(RTLD_NEXT,"clock_gettime");
    if (id==CLOCK_PROCESS_CPUTIME_ID){
        unsigned n=atomic_fetch_add(&markers,1)+1;
        if(n==9)atomic_store(&active,1);
        if(n==10){
            atomic_store(&active,0);
            fprintf(stderr,"IO74");
            for(unsigned i=0;i<7;i++)fprintf(stderr," %" PRIu64,atomic_load(&counts[i]));
            fputc('\n',stderr);
        }
    }
    return clock_real(id,ts);
}
static void written(ssize_t result,int on) {
    if (on && result>=0){
        atomic_fetch_add(&counts[0],1);
        atomic_fetch_add(&counts[1],result);
    }
}
ssize_t write(int fd,const void *b,size_t n){
    ssize_t(*real)(int,const void*,size_t)=dlsym(RTLD_NEXT,"write");
    int on=atomic_load(&active);
    ssize_t r=real(fd,b,n);int err=errno;
    written(r,on);errno=err;return r;
}
ssize_t writev(int fd,const struct iovec *v,int n){
    ssize_t(*real)(int,const struct iovec*,int)=dlsym(RTLD_NEXT,"writev");
    int on=atomic_load(&active);
    ssize_t r=real(fd,v,n);int err=errno;
    written(r,on);errno=err;return r;
}
static ssize_t positioned(const char *symbol,int fd,const void*b,size_t n,off64_t off){
    ssize_t(*real)(int,const void*,size_t,off64_t)=dlsym(RTLD_NEXT,symbol);
    int on=atomic_load(&active);
    ssize_t r=real(fd,b,n,off);int err=errno;
    if(on&&r>=0){atomic_fetch_add(&counts[2],1);atomic_fetch_add(&counts[3],r);}
    errno=err;return r;
}
ssize_t pwrite(int fd,const void*b,size_t n,off_t off){return positioned("pwrite",fd,b,n,off);}
ssize_t pwrite64(int fd,const void*b,size_t n,off64_t off){return positioned("pwrite64",fd,b,n,off);}
static int synced(const char *symbol,int fd,unsigned slot) {
    int(*real)(int)=dlsym(RTLD_NEXT,symbol);
    int on=atomic_load(&active);
    uint64_t a=on?wall():0;
    int r=real(fd);int err=errno;
    if(on){atomic_fetch_add(&counts[slot],1);atomic_fetch_add(&counts[6],wall()-a);}
    errno=err;return r;
}
int fdatasync(int fd){return synced("fdatasync",fd,4);}
int fsync(int fd){return synced("fsync",fd,5);}

