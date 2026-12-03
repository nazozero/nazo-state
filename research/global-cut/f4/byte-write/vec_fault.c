#define _GNU_SOURCE
#include <dlfcn.h>
#include <sys/uio.h>
#include <errno.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <unistd.h>

ssize_t writev(int fd,const struct iovec *iov,int cnt) {
    static ssize_t (*next)(int,const struct iovec*,int);
    static int observed;
    if(!next) next=dlsym(RTLD_NEXT,"writev");
    const char *arm=getenv("VEC_ARM");
    if(arm && access(arm,F_OK)==0){
        char p[40],name[PATH_MAX+1];
        snprintf(p,sizeof p,"/proc/self/fd/%d",fd);
        ssize_t n=readlink(p,name,PATH_MAX);
        if(n>=10 && memcmp(name+n-10,"/state.wal",10)==0){
            if(observed++==0 && cnt>=2 && iov[1].iov_len>=7) {
                struct iovec v[2]={iov[0],iov[1]};
                v[1].iov_len=7;
                return next(fd,v,2);
            }
            if(strcmp(getenv("VEC_MODE"),"short")!=0) {errno=EIO;return -1;}
        }
    }
    return next(fd,iov,cnt);
}
