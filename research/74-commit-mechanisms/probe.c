#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <limits.h>
#include <signal.h>
#include <stdint.h>
#include <inttypes.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

static int (*clock_real)(clockid_t,struct timespec*);
static int (*data_sync)(int);
static ssize_t (*write_v)(int,const struct iovec*,int,off_t,int);
static _Atomic unsigned clocks,record,active,peak;
static _Atomic uint64_t separate,fused,vector_calls,ns,batch_frames;
static const char *fault;

__attribute__((constructor)) static void load(void){
    clock_real=dlsym(RTLD_NEXT,"clock_gettime");
    data_sync=dlsym(RTLD_NEXT,"fdatasync");
    write_v=dlsym(RTLD_NEXT,"pwritev2");
    fault=getenv("NAZO_VECTOR_FAULT");
}
static uint64_t now(void){
    struct timespec t;
    clock_real(CLOCK_MONOTONIC,&t);
    return (uint64_t)t.tv_sec*UINT64_C(1000000000)+t.tv_nsec;
}
static void before(void){
    unsigned n=atomic_fetch_add(&active,1)+1;
    unsigned old=atomic_load(&peak);
    while(old<n && !atomic_compare_exchange_weak(&peak,&old,n)){}
}
static void after(uint64_t began,int is_fused){
    atomic_fetch_sub(&active,1);
    atomic_fetch_add(&ns,now()-began);
    atomic_fetch_add(is_fused?&fused:&separate,1);
}
int clock_gettime(clockid_t clk,struct timespec *p){
    if(!fault && clk==CLOCK_PROCESS_CPUTIME_ID){
        unsigned n=atomic_fetch_add(&clocks,1)+1;
        if(n==3 || n==7){
            atomic_store(&peak,0);atomic_store(&ns,0);atomic_store(&fused,0);atomic_store(&separate,0);
            atomic_store(&vector_calls,0);atomic_store(&batch_frames,0);atomic_store(&record,1);
        }
        if(n==4 || n==8) {
            atomic_store(&record,0);
            fprintf(stderr,"MECH %u %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 " %u\n",n,
               atomic_load(&separate),atomic_load(&fused),atomic_load(&vector_calls),
               atomic_load(&batch_frames),atomic_load(&ns),atomic_load(&peak));
        }
    }
    return clock_real(clk,p);
}
int fdatasync(int fd){
    int on=atomic_load(&record);
    uint64_t t=on?now():0;
    if(on)before();
    int r=data_sync(fd);int e=errno;
    if(on)after(t,0);
    errno=e;return r;
}
static int action(const char* name){return fault && !strcmp(fault,name);}
static ssize_t eio(void){errno=EIO;return -1;}
ssize_t pwritev2(int fd,const struct iovec*iov,int n,off_t offset,int flags){
    if(action("pre-eio"))return eio();
    if(action("short-header") || action("short-payload") || action("short-eio")){
        struct iovec cut[2]={iov[0],iov[1]};
        int count=2;
        if(action("short-header")){cut[0].iov_len=7;count=1;}
        else cut[1].iov_len=7;
        ssize_t r=write_v(fd,cut,count,offset,flags);
        if(r<0 || data_sync(fd))return -1;
        if(action("short-eio"))return eio();
        return r;
    }
    int on=atomic_load(&record);
    uint64_t t=on?now():0;
    if(on && flags)before();
    ssize_t r=write_v(fd,iov,n,offset,flags);int old=errno;
    if(on){
        atomic_fetch_add(&vector_calls,1);
        atomic_fetch_add(&batch_frames,n/2);
        if(flags)after(t,1);
    }
    if(r>=0 && (action("post-eio") || action("post-kill"))){
        if(!flags && data_sync(fd))return -1;
        if(action("post-eio"))return eio();
        kill(getpid(),SIGKILL); _exit(71);
    }
    errno=old;return r;
}
