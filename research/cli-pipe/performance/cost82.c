#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdatomic.h>
#include <signal.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <fcntl.h>
#include <sys/syscall.h>
#include <sys/socket.h>
#include <sys/epoll.h>
/* Diagnostic process only. Signals bracket a completed workload; never fake I/O.
 * Eleven lock-free counters, no per-call file access or log allocation. */
static _Atomic uint64_t counters[11];
static _Atomic int active;
static _Atomic int event_fd=-1;
static char output[1024];
static void signal_cost(int sig) {
    if(sig==SIGUSR1) {
        for(int i=0;i<11;i++)atomic_store_explicit(&counters[i],0,memory_order_relaxed);
        active=1;
    } else {
        active=0;
        uint64_t result[11];
        for(int i=0;i<11;i++)result[i]=atomic_load_explicit(&counters[i],memory_order_relaxed);
        int fd=syscall(SYS_openat,AT_FDCWD,output,O_WRONLY|O_CREAT|O_TRUNC,0600);
        if(fd<0 || syscall(SYS_write,fd,result,sizeof result)!=sizeof result)_exit(94);
        syscall(SYS_close,fd);
    }
}
__attribute__((constructor)) static void init(void) {
    const char *p=getenv("NAZO81_COST_FILE");
    if(!p||strlen(p)>=sizeof output)_exit(95);
    strcpy(output,p);
    if(!atomic_is_lock_free(&counters[0]))_exit(96);
    struct sigaction sa={0};sa.sa_handler=signal_cost;sigemptyset(&sa.sa_mask);
    sigaction(SIGUSR1,&sa,0);sigaction(SIGUSR2,&sa,0);
}
static void count(int i){if(active)atomic_fetch_add_explicit(&counters[i],1,memory_order_relaxed);}
ssize_t read(int fd,void *p,size_t n){count(0);if(fd==event_fd)count(8);return syscall(SYS_read,fd,p,n);}
ssize_t write(int fd,const void *p,size_t n){count(1);if(fd==event_fd)count(9);return syscall(SYS_write,fd,p,n);}
ssize_t recv(int fd,void *p,size_t n,int flags){count(2);return syscall(SYS_recvfrom,fd,p,n,flags,0,0);}
ssize_t send(int fd,const void *p,size_t n,int flags){count(3);return syscall(SYS_sendto,fd,p,n,flags,0,0);}
int epoll_wait(int fd,struct epoll_event *e,int n,int timeout){count(4);return syscall(SYS_epoll_wait,fd,e,n,timeout);}
int epoll_ctl(int ep,int op,int fd,struct epoll_event *e){if(op==EPOLL_CTL_ADD)count(5);else if(op==EPOLL_CTL_MOD)count(6);else if(op==EPOLL_CTL_DEL)count(7);return syscall(SYS_epoll_ctl,ep,op,fd,e);}

int eventfd(unsigned int init,int flags){int fd=syscall(SYS_eventfd2,init,flags);event_fd=fd;return fd;}
int fdatasync(int fd){count(10);return syscall(SYS_fdatasync,fd);}
