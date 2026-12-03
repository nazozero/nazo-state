#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
ssize_t write(int fd,const void*buf,size_t len){
    static ssize_t (*next)(int,const void*,size_t);
    if(!next) next=dlsym(RTLD_NEXT,"write");
    const char *arm=getenv("PREFIX_ARM");
    if(arm && access(arm,F_OK)==0) {
        char p[48],name[PATH_MAX+1];
        snprintf(p,sizeof p,"/proc/self/fd/%d",fd);
        ssize_t n=readlink(p,name,PATH_MAX);
        if(n>=10 && memcmp(name+n-10,"/state.wal",10)==0){
            int reached=open(getenv("PREFIX_ENTERED"),O_CREAT|O_WRONLY,0600);if(reached>=0)close(reached);
            for(int i=0;i<10000 && access(arm,F_OK)==0;i++)usleep(1000);
        }
    }
    return next(fd,buf,len);
}
