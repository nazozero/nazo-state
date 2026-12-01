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

static const char *scenario;
static int renamed;

__attribute__((constructor))
static void load(void) {
    scenario=getenv("NAZO_ROTATION_FAULT");
    if(!scenario) _exit(72);
}

static void die(void) { kill(getpid(),SIGKILL); _exit(73); }
static int want(const char *m) { return !strcmp(scenario,m); }

int rename(const char *from,const char *to) {
    int (*real)(const char *,const char *)=dlsym(RTLD_NEXT,"rename");
    if(want("before-rename")) die();
    int r=real(from,to);
    if(!r) {
        renamed=1;
        if(want("after-rename")) die();
    }
    return r;
}

int fsync(int fd) {
    int (*real)(int)=dlsym(RTLD_NEXT,"fsync");
    struct stat st;
    int directory=renamed && !fstat(fd,&st) && S_ISDIR(st.st_mode);
    if(directory && want("directory-eio")) { errno=EIO; return -1; }
    int r=real(fd);
    if(!r && directory && want("after-directory-sync")) die();
    return r;
}

static int allocate(const char *symbol,int fd,int mode,off64_t offset,off64_t size) {
    int (*real)(int,int,off64_t,off64_t)=dlsym(RTLD_NEXT,symbol);
    if(want("replacement-enospc")) {
        char link[64],name[PATH_MAX];
        snprintf(link,sizeof link,"/proc/self/fd/%d",fd);
        ssize_t n=readlink(link,name,sizeof name);
        static const char suffix[]="/checkpoint.tmp";
        if(n>=(ssize_t)(sizeof suffix-1) && !memcmp(name+n-(sizeof suffix-1),suffix,sizeof suffix-1)) {
            errno=ENOSPC;
            return -1;
        }
    }
    return real(fd,mode,offset,size);
}
int fallocate(int fd,int mode,off_t offset,off_t size) { return allocate("fallocate",fd,mode,offset,size); }
int fallocate64(int fd,int mode,off64_t offset,off64_t size) { return allocate("fallocate64",fd,mode,offset,size); }
