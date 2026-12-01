#define _GNU_SOURCE
#include <dlfcn.h>
#include <limits.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int stage;
void arm(int mode){stage=mode;}
static int suffix(int fd,const char *s){
    char link[64],name[PATH_MAX];
    snprintf(link,sizeof link,"/proc/self/fd/%d",fd);
    ssize_t n=readlink(link,name,sizeof name);
    size_t len=strlen(s);
    return n>=(ssize_t)len && !memcmp(name+n-len,s,len);
}
static int call(const char*m,int fd){
    int (*real)(int)=dlsym(RTLD_NEXT,m);
    int rc=real(fd);
    if(!rc && ((stage==1 && suffix(fd,".db-wal")) || (stage==2 && suffix(fd,".db")))){
        kill(getpid(),SIGKILL);_exit(71);
    }
    return rc;
}
int fdatasync(int fd){return call("fdatasync",fd);}
int fsync(int fd){return call("fsync",fd);}
