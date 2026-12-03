#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

ssize_t write(int fd, const void *buf, size_t count) {
    static ssize_t (*original)(int,const void*,size_t);
    if (!original) original=dlsym(RTLD_NEXT,"write");
    const char* arm=getenv("FAIL_AOF_WRITE_MARKER");
    if (arm && access(arm,F_OK)==0) {
        char linkname[64],path[1024];
        snprintf(linkname,sizeof(linkname),"/proc/self/fd/%d",fd);
        ssize_t len=readlink(linkname,path,sizeof(path)-1);
        if (len>4 && (size_t)len<sizeof(path)) {
            path[len]=0;
            if (!strcmp(path+len-4,".aof")) {errno=EIO;return -1;}
        }
    }
    return original(fd,buf,count);
}
