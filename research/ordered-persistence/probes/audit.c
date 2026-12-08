#define _GNU_SOURCE
#include <dlfcn.h>
#include <unistd.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <time.h>
#include <fcntl.h>
#include <stdlib.h>
#include <errno.h>
#include <string.h>
#include <stdio.h>
static void record(const char* name,int fd,ssize_t v) {
  int e=errno;
  char link[72],path[1024],buf[1200]; snprintf(link,sizeof(link),"/proc/self/fd/%d",fd);
  long n=syscall(SYS_readlink,link,path,sizeof(path)-1);
  if(n>0 && n<sizeof(path)){path[n]=0;if((strstr(path,"appendonly.aof")!=NULL || strstr(path,"state.wal")!=NULL)){
    int out=syscall(SYS_openat,AT_FDCWD,getenv("KIVI_AUDIT"),O_WRONLY|O_APPEND|O_CREAT,0600);
    if(out>=0){struct timespec t;clock_gettime(CLOCK_REALTIME,&t);
      int k=snprintf(buf,sizeof(buf),"%ld %ld.%09ld %s(%d<%s>) = %zd\n",syscall(SYS_gettid),t.tv_sec,t.tv_nsec,name,fd,path,v);
      syscall(SYS_write,out,buf,k);syscall(SYS_close,out);
    }
  }}
  errno=e;
}

static void hold(const char* operation,int fd) {
  const char *what=getenv("KIVI_HOLD_OP"),*gate=getenv("KIVI_HOLD_FILE");
  if (!what || !gate || strcmp(what,operation) || access(gate,F_OK))return;
  char link[72],path[1024];snprintf(link,sizeof(link),"/proc/self/fd/%d",fd);
  long n=syscall(SYS_readlink,link,path,sizeof(path)-1);
  if(n<=0 || n>=sizeof(path))return;
  path[n]=0;if(!strstr(path,"appendonly.aof") && !strstr(path,"state.wal"))return;
  record("hold",fd,0);
  while(access(gate,F_OK)==0) usleep(1000);
}
static int fail_here(const char* what,int fd) {
  const char *path=getenv("KIVI_FAIL_FILE"), *op=getenv("KIVI_FAIL_OP");
  if(!op || !path || strcmp(what,op) || access(path,F_OK)) return 0;
  char name[72],p[1024];snprintf(name,sizeof(name),"/proc/self/fd/%d",fd);
  long n=syscall(SYS_readlink,name,p,sizeof(p)-1);if(n<=0||n>=sizeof(p))return 0;
  p[n]=0;if(!strstr(p,"appendonly.aof") && !strstr(p,"state.wal"))return 0;
  record("fail",fd,-1);errno=strcmp(what,"fdatasync")==0?EIO:ENOSPC;return 1;
}
int fdatasync(int fd){hold("fdatasync",fd);if(fail_here("fdatasync",fd))return -1;int v=syscall(SYS_fdatasync,fd);record("fdatasync",fd,v);return v;}
int fsync(int fd){int v=syscall(SYS_fsync,fd);record("fsync",fd,v);return v;}
ssize_t write(int fd,const void *b,size_t n){hold("write",fd);if(fail_here("write",fd))return -1;ssize_t v=syscall(SYS_write,fd,b,n);record("write",fd,v);return v;}
ssize_t writev(int fd,const struct iovec *v,int n){ssize_t r=syscall(SYS_writev,fd,v,n);record("writev",fd,r);return r;}
