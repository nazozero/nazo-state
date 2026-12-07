#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

ssize_t write(int fd, const void *buf, size_t len) {
    static ssize_t (*real_write)(int,const void *,size_t);
    static int seen;
    if (!real_write) real_write=dlsym(RTLD_NEXT,"write");
    const char *arm=getenv("BYTE_FAULT_ARM");
    const char *mode=getenv("BYTE_FAULT_MODE");
    if (arm && mode && access(arm,F_OK)==0) {
        char name[48], path[PATH_MAX+1];
        snprintf(name,sizeof name,"/proc/self/fd/%d",fd);
        ssize_t n=readlink(name,path,PATH_MAX);
        if(n>0) {
            path[n]=0;
            if(n>=10 && strcmp(path+n-10,"/state.wal")==0) {
                if(seen++==0 && len>7) return real_write(fd,buf,7);
                if(strcmp(mode,"short")!=0) {
                    errno=strcmp(mode,"space")==0 ? ENOSPC : EIO;
                    return -1;
                }
            }
        }
    }
    return real_write(fd,buf,len);
}
