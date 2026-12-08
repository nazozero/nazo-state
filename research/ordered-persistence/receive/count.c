#define _GNU_SOURCE
#include <stdatomic.h>
#include <stdlib.h>
#include <unistd.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <stdint.h>
static _Atomic uint64_t*counts;
__attribute__((constructor)) static void init(void) {
    const char* p=getenv("N_RX_COUNT");
    if(!p)return;
    int fd=open(p,O_RDWR);
    if(fd>=0){void*q=mmap(0,32,PROT_READ|PROT_WRITE,MAP_SHARED,fd,0);if(q!=MAP_FAILED)counts=q;close(fd);}
}
ssize_t recv(int fd,void*b,size_t n,int flags) {
    static ssize_t(*real)(int,void*,size_t,int);
    if(!real)real=dlsym(RTLD_NEXT,"recv");
    ssize_t got=real(fd,b,n,flags);
    if(counts){atomic_fetch_add(counts,1);if(got>0)atomic_fetch_add(counts+1,(uint64_t)got);if(n>16384)atomic_fetch_add(counts+2,1);}
    return got;
}
int fdatasync(int fd) {
    static int(*real)(int);
    if(!real)real=dlsym(RTLD_NEXT,"fdatasync");
    if(counts)atomic_fetch_add(counts+3,1);
    return real(fd);
}
