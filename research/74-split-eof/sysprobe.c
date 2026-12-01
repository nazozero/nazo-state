#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <inttypes.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

static int (*clock_real)(clockid_t,struct timespec*);
static ssize_t (*write_real)(int,const void*,size_t);
static ssize_t (*pwrite_real)(int,const void*,size_t,off64_t);
static int (*sync_real)(int);
static _Atomic unsigned marker, enabled;
static _Atomic uint64_t values[9];
__attribute__((constructor)) static void first(void){
    clock_real=dlsym(RTLD_NEXT,"clock_gettime");
    write_real=dlsym(RTLD_NEXT,"write");
    pwrite_real=dlsym(RTLD_NEXT,"pwrite64");
    sync_real=dlsym(RTLD_NEXT,"fdatasync");
}
static uint64_t now(void){
    struct timespec s;clock_real(CLOCK_MONOTONIC,&s);
    return s.tv_sec*UINT64_C(1000000000)+s.tv_nsec;
}
static void add(unsigned at, uint64_t start,uint64_t bytes){
    atomic_fetch_add(&values[at],1);
    atomic_fetch_add(&values[at+1],bytes);
    atomic_fetch_add(&values[at+2],now()-start);
}
int clock_gettime(clockid_t id,struct timespec*t){
    if(id==CLOCK_PROCESS_CPUTIME_ID){
        unsigned n=atomic_fetch_add(&marker,1)+1;
        if(n==5 || n==9 || n==13){
            for(unsigned i=0;i<9;i++)atomic_store(&values[i],0);
            atomic_store(&enabled,1);
        }
        if(n==6 || n==10 || n==14){
            atomic_store(&enabled,0);
            fprintf(stderr,"BOUNDARY_IO %u",n);
            for(unsigned i=0;i<9;i++)fprintf(stderr," %" PRIu64,atomic_load(&values[i]));
            fputc('\n',stderr);
        }
    }
    return clock_real(id,t);
}
ssize_t write(int fd,const void*b,size_t n){
    unsigned on=atomic_load(&enabled);
    uint64_t t=on?now():0;
    ssize_t r=write_real(fd,b,n);int e=errno;
    if(on && r>=0 && fd>2)add(0,t,r);
    errno=e;return r;
}
ssize_t pwrite64(int fd,const void*b,size_t n,off64_t o){
    unsigned on=atomic_load(&enabled);
    uint64_t t=on?now():0;
    ssize_t r=pwrite_real(fd,b,n,o);int e=errno;
    if(on && r>=0 && fd>2)add(3,t,r);
    errno=e;return r;
}
ssize_t pwrite(int fd,const void*b,size_t n,off_t o){return pwrite64(fd,b,n,o);}
int fdatasync(int fd){
    unsigned on=atomic_load(&enabled);
    uint64_t t=on?now():0;
    int r=sync_real(fd);int e=errno;
    if(on && r==0)add(6,t,0);
    errno=e;return r;
}
