#define _GNU_SOURCE
#include <stdlib.h>
#include <fcntl.h>
#include <errno.h>
#include <unistd.h>
#include <stdint.h>
#include <stdatomic.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <sys/epoll.h>
#include <time.h>
static _Atomic uint64_t *d;
static __thread int lastfd=-1;
static __thread uint64_t last;
static uint64_t now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return (uint64_t)t.tv_sec*1000000000+t.tv_nsec;}
__attribute__((constructor)) static void init(void){
 const char *p=getenv("WIRE278");if(!p)return;
 int fd=open(p,O_RDWR);if(fd<0)_exit(111);
 d=mmap(0,8192,PROT_READ|PROT_WRITE,MAP_SHARED,fd,0);if((void*)d==MAP_FAILED)_exit(112);close(fd);
}
#define ACTIVE (d && atomic_load_explicit(d,memory_order_relaxed))
#define INC(i,n) atomic_fetch_add_explicit(d+(i),(n),memory_order_relaxed)
static ssize_t rec(int fd,ssize_t n) {if(n>0 && ACTIVE){INC(1,1);INC(2,n);lastfd=fd;last=now();}return n;}
static void emit(int fd){if(ACTIVE && fd==lastfd){uint64_t dt=now()-last;INC(5,dt);INC(6,1);uint64_t bin=dt/50;INC(20+(bin>999?999:bin),1);lastfd=-1;}}
static ssize_t sent(ssize_t n){if(n>0 && ACTIVE){INC(3,1);INC(4,n);}return n;}
ssize_t read(int fd,void *b,size_t n){return rec(fd,syscall(SYS_read,fd,b,n));}
ssize_t recv(int fd,void *b,size_t n,int flags){ssize_t r=syscall(SYS_recvfrom,fd,b,n,flags,0,0);return flags&MSG_PEEK?r:rec(fd,r);}
ssize_t write(int fd,const void *b,size_t n){emit(fd);return sent(syscall(SYS_write,fd,b,n));}
ssize_t send(int fd,const void *b,size_t n,int flags){emit(fd);return sent(syscall(SYS_sendto,fd,b,n,flags,0,0));}
ssize_t writev(int fd,const struct iovec *v,int n){emit(fd);return sent(syscall(SYS_writev,fd,v,n));}
int epoll_wait(int fd,struct epoll_event *ev,int n,int ms){int r=syscall(SYS_epoll_wait,fd,ev,n,ms);if(ACTIVE){INC(ms==0?7:8,1);if(r==0)INC(9,1);}return r;}

