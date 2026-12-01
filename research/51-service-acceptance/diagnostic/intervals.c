#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

enum { MAP_PEER = 1, READY = 2, RECEIVE = 3, SEND = 4, SYNC = 5 };
enum { CAPACITY = 8192 };
struct event { uint64_t begin, end; int32_t kind, tid, fd, tag; int64_t value; };
struct trace_file { _Atomic uint64_t used; uint64_t magic; struct event events[CAPACITY]; };
_Static_assert(sizeof(struct event) == 40, "trace format");
static struct trace_file *trace;
static int peer_port, probe = -1, pollfd = -1;
static uint64_t token = UINT64_MAX;
static int (*ctl_real)(int,int,int,struct epoll_event *);
static int (*wait_real)(int,struct epoll_event *,int,int);
static ssize_t (*recv_real)(int,void *,size_t,int);
static ssize_t (*send_real)(int,const void *,size_t,int);
static int (*sync_real)(int);

static uint64_t now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000 + ts.tv_nsec;
}
static void record(uint64_t begin, uint64_t end, int kind, int fd, int tag, int64_t value) {
    uint64_t i = atomic_fetch_add_explicit(&trace->used, 1, memory_order_relaxed);
    if (i < CAPACITY)
        trace->events[i] = (struct event){begin,end,kind,(int)syscall(SYS_gettid),fd,tag,value};
}
__attribute__((constructor)) static void attach(void) {
    ctl_real = dlsym(RTLD_NEXT, "epoll_ctl");
    wait_real = dlsym(RTLD_NEXT, "epoll_wait");
    recv_real = dlsym(RTLD_NEXT, "recv");
    send_real = dlsym(RTLD_NEXT, "send");
    sync_real = dlsym(RTLD_NEXT, "fdatasync");
    if (!ctl_real || !wait_real || !recv_real || !send_real || !sync_real) _exit(118);
    const char *path = getenv("U51_TRACE_PATH"), *port = getenv("U51_PROBE_PORT");
    if (!path || !port) _exit(119);
    peer_port = atoi(port);
    int fd = open(path, O_CREAT|O_EXCL|O_RDWR|O_CLOEXEC, 0600);
    if (fd < 0 || ftruncate(fd,sizeof(*trace)) != 0) _exit(120);
    trace = mmap(NULL,sizeof(*trace),PROT_READ|PROT_WRITE,MAP_SHARED|MAP_POPULATE,fd,0);
    if (trace == MAP_FAILED) _exit(121);
    close(fd);
    trace->magic = UINT64_C(0x5535314556543031);
}
static int tag_of(const void *buffer, ssize_t length, char kind) {
    const unsigned char *p = buffer;
    for (ssize_t i=0; i+12 <= length; ++i) {
        if (p[i]!='u' || p[i+1]!='5' || p[i+2]!='1' || p[i+3]!=kind) continue;
        int tag=0;
        for (int j=0; j<8; ++j) {
            if (p[i+4+j]<'0' || p[i+4+j]>'9') return -1;
            tag = tag*10+p[i+4+j]-'0';
        }
        return tag;
    }
    return -1;
}
int epoll_ctl(int epfd, int op, int fd, struct epoll_event *ev) {
    int rc = ctl_real(epfd,op,fd,ev), saved = errno;
    if (!rc && op==EPOLL_CTL_ADD) {
        struct sockaddr_in peer = {0};
        socklen_t len=sizeof(peer);
        if (!getpeername(fd,(struct sockaddr *)&peer,&len) && peer.sin_family==AF_INET
            && peer.sin_addr.s_addr==htonl(INADDR_LOOPBACK) && ntohs(peer.sin_port)==peer_port) {
            probe=fd; pollfd=epfd; token=ev->data.u64;
            uint64_t t=now(); record(t,t,MAP_PEER,fd,(int)token,peer_port);
        } else if (epfd==pollfd && (fd==probe || ev->data.u64==token)) {
            probe=-1; token=UINT64_MAX;
        }
    }
    errno=saved;
    return rc;
}
int epoll_wait(int epfd, struct epoll_event *ev, int max, int timeout) {
    int n=wait_real(epfd,ev,max,timeout), saved=errno;
    uint64_t t=now();
    for (int i=0; i<n && epfd==pollfd; ++i) {
        if (ev[i].data.u64==token && (ev[i].events & EPOLLIN))
            record(t,t,READY,probe,(int)token,ev[i].events);
    }
    errno=saved;
    return n;
}
ssize_t recv(int fd, void *buf, size_t len, int flags) {
    if (fd!=probe) return recv_real(fd,buf,len,flags);
    uint64_t a=now();
    ssize_t n=recv_real(fd,buf,len,flags);
    int saved=errno;
    uint64_t b=now();
    record(a,b,RECEIVE,fd,tag_of(buf,n,'p'),n);
    errno=saved;
    return n;
}
ssize_t send(int fd, const void *buf, size_t len, int flags) {
    if (fd!=probe) return send_real(fd,buf,len,flags);
    uint64_t a=now();
    ssize_t n=send_real(fd,buf,len,flags);
    int saved=errno;
    uint64_t b=now();
    record(a,b,SEND,fd,tag_of(buf,n,'v'),n);
    errno=saved;
    return n;
}
int fdatasync(int fd) {
    uint64_t a=now();
    int n=sync_real(fd);
    int saved=errno;
    record(a,now(),SYNC,fd,-1,n);
    errno=saved;
    return n;
}
