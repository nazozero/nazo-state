#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static int eligible(int fd,const char* op,const char *leaf) {
    const char *req=getenv("OPEN_CUT");
    if (!req || strcmp(req,op)) return 0;
    char link[64],path[4096];
    snprintf(link,sizeof link,"/proc/self/fd/%d",fd);
    ssize_t n=readlink(link,path,sizeof path-1);
    if (n<0) return 0;
    path[n]=0;
    const char* p=strrchr(path,'/');
    return p && !strcmp(leaf,p+1);
}
static void hit(int selected,const char *side) {
    if (selected && !strcmp(getenv("OPEN_SIDE"),side)) {
        const char msg[]="reopen cut\n";
        syscall(SYS_write,2,msg,sizeof(msg)-1);
        kill(getpid(),SIGKILL);
    }
}
int fsync(int fd) {
    int yes=eligible(fd,"file-sync","state.wal") || eligible(fd,"dir-sync","db");
    hit(yes,"before"); int r=syscall(SYS_fsync,fd); if(r==0) hit(yes,"after"); return r;
}
int ftruncate(int fd,off_t n) {
    int yes=eligible(fd,"truncate","state.wal");
    hit(yes,"before"); int r=syscall(SYS_ftruncate,fd,n); if(r==0) hit(yes,"after"); return r;
}
int ftruncate64(int fd,off64_t n) { return ftruncate(fd,n); }
