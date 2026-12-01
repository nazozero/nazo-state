#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <limits.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static const char *mode;
static int sync_root,exchange_count;
static ssize_t (*write_real)(int,const void*,size_t);
static int (*data_sync)(int);

__attribute__((constructor))
static void setup(void) {
    mode=getenv("NAZO_BOUNDARY_FAULT");
    if(!mode) _exit(72);
    write_real=dlsym(RTLD_NEXT,"write");
    data_sync=dlsym(RTLD_NEXT,"fdatasync");
}
static int want(const char *v){ return !strcmp(mode,v); }
static int broken(void){ errno=EIO;return -1; }
static void die(void){ kill(getpid(),SIGKILL); _exit(71); }
static int active(int fd){
    char proc[64],path[PATH_MAX];
    snprintf(proc,sizeof proc,"/proc/self/fd/%d",fd);
    ssize_t n=readlink(proc,path,sizeof path);
    const char s[]="/state.wal";
    return n>=(ssize_t)(sizeof s-1) && !memcmp(path+n-(sizeof s-1),s,sizeof s-1);
}

ssize_t write(int fd,const void *b,size_t n){
    if(want("ledger-short") && n==20 && active(fd)) {
        if(write_real(fd,b,9)!=9 || data_sync(fd))return -1;
        return broken();
    }
    return write_real(fd,b,n);
}
static ssize_t pos(const char *symbol,int fd,const void*b,size_t n,off64_t o){
    ssize_t (*real)(int,const void*,size_t,off64_t)=dlsym(RTLD_NEXT,symbol);
    if(want("data-short") && n>16 && o>=4096 && active(fd)){
        if(real(fd,b,11,o)!=11 || data_sync(fd))return -1;
        return broken();
    }
    return real(fd,b,n,o);
}
ssize_t pwrite(int fd,const void*b,size_t n,off_t o){return pos("pwrite",fd,b,n,o);}
ssize_t pwrite64(int fd,const void*b,size_t n,off64_t o){return pos("pwrite64",fd,b,n,o);}

int fdatasync(int fd){
    if(want("before-sync-eio") && active(fd)) return broken();
    int r=data_sync(fd);
    if(!r && (want("after-sync-eio") || want("after-sync-kill")) && active(fd)){
        if(want("after-sync-kill")) die();
        return broken();
    }
    return r;
}
int renameat2(int a,const char *b,int c,const char*d,unsigned flags){
    int (*real)(int,const char*,int,const char*,unsigned)=dlsym(RTLD_NEXT,"renameat2");
    ++exchange_count;
    sync_root=0;
    if(exchange_count==2 && want("before-reuse-exchange")) die();
    int r=real(a,b,c,d,flags);
    if(!r && exchange_count==2){
        sync_root=1;
        if(want("after-reuse-exchange")) die();
    }
    return r;
}
int fsync(int fd){
    int (*real)(int)=dlsym(RTLD_NEXT,"fsync");
    struct stat s;
    int dir=sync_root && !fstat(fd,&s) && S_ISDIR(s.st_mode);
    if(dir && want("reuse-dir-eio")) return broken();
    int r=real(fd);
    if(!r && dir && want("after-reuse-dir-sync")) die();
    return r;
}
