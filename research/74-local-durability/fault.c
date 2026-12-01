#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <limits.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

static int mode;
void nazo74_prepare_fault(int m) { mode = m; }
static int eio(void) { mode = 0; errno = EIO; return -1; }
static void die(void) { kill(getpid(), SIGKILL); _exit(71); }
static int plane(int fd) {
    char link[64], path[PATH_MAX];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    ssize_t n = readlink(link, path, sizeof path-1);
    if(n<0) return 0;
    path[n]='\0';
    const char *name=strrchr(path,'/');
    if(!name) return 0;
    return strstr(name,"/data-")==name ? 1 : strstr(name,"/witness-")==name ? 2 : 0;
}
int fdatasync(int fd) {
    int (*real)(int)=dlsym(RTLD_NEXT,"fdatasync");
    if(!mode) return real(fd);
    int p=plane(fd);
    if(mode==1 && p==1) return eio();
    if(mode==6 && p==2) die();
    int result=real(fd);
    if(result) return result;
    if(p==1 && mode==2) return eio();
    if(p==1 && mode==5) die();
    if(p==2 && mode==4) return eio();
    if(p==2 && mode==7) die();
    return result;
}
static ssize_t write_pos(const char *symbol, int fd, const void *b, size_t n, off64_t at) {
    ssize_t (*real)(int,const void*,size_t,off64_t)=dlsym(RTLD_NEXT,symbol);
    if((mode==3||mode==8) && plane(fd)==2) {
        if(real(fd,b,7,at)!=7) return -1;
        if(mode==8) {
            int (*sync_real)(int)=dlsym(RTLD_NEXT,"fdatasync");
            if(sync_real(fd)) return -1;
            die();
        }
        return eio();
    }
    return real(fd,b,n,at);
}
ssize_t pwrite64(int fd,const void *b,size_t n,off64_t at) { return write_pos("pwrite64",fd,b,n,at); }
ssize_t pwrite(int fd,const void *b,size_t n,off_t at) { return write_pos("pwrite",fd,b,n,at); }
int rename(const char *from,const char *to) {
    int (*real)(const char*,const char*)=dlsym(RTLD_NEXT,"rename");
    if(mode==20) die();
    int result=real(from,to);
    if(!result && mode==21) die();
    return result;
}
int fsync(int fd) {
    int (*real)(int)=dlsym(RTLD_NEXT,"fsync");
    if(mode==22 || mode==23) {
        struct stat b;
        if(!fstat(fd,&b) && S_ISDIR(b.st_mode)) {
            if(mode==22) return eio();
            if(real(fd))return -1;
            die();
        }
    }
    return real(fd);
}
