/* Inherited verbatim logic from #64 CNB64-methods.tar.gz, sync_probe.c.
 * Counts are a separate instrumented diagnostic, never a ranking pass. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>
struct account { _Atomic uint64_t calls[2], wall[2], errors[2]; };
static struct account *totals;
static int (*real_clock)(clockid_t, struct timespec *);
static int (*real_sync[2])(int);
static const char *events;
__attribute__((constructor)) static void init(void) {
    real_clock=dlsym(RTLD_NEXT,"clock_gettime");
    real_sync[0]=dlsym(RTLD_NEXT,"fdatasync");
    real_sync[1]=dlsym(RTLD_NEXT,"fsync");
    const char *file=getenv("NAZO_SYNC_COUNTER");
    events=getenv("NAZO_SYNC_EVENTS");
    if (!file || !events) return;
    int fd=open(file,O_RDWR|O_CLOEXEC);
    if (fd<0 || !real_clock || !real_sync[0] || !real_sync[1]) _exit(125);
    void *mapping=mmap(NULL,sizeof(*totals),PROT_READ|PROT_WRITE,MAP_SHARED,fd,0);
    if (mapping==MAP_FAILED) _exit(125);
    totals=mapping;close(fd);
}
static uint64_t ns(const struct timespec *t) {return (uint64_t)t->tv_sec*1000000000ull+t->tv_nsec;}
static uint64_t now(void) {
    struct timespec t;
    if (syscall(SYS_clock_gettime,CLOCK_MONOTONIC,&t)!=0) _exit(125);
    return ns(&t);
}
static int observe(int which,int fd) {
    if (!totals) return real_sync[which] ? real_sync[which](fd) : (int)syscall(which?SYS_fsync:SYS_fdatasync,fd);
    uint64_t start=now();
    int rc=real_sync[which](fd),saved=errno;
    uint64_t elapsed=now()-start;
    atomic_fetch_add(&totals->calls[which],1);
    atomic_fetch_add(&totals->wall[which],elapsed);
    if(rc!=0) atomic_fetch_add(&totals->errors[which],1);
    errno=saved;
    return rc;
}
int fdatasync(int fd) {return observe(0,fd);}
int fsync(int fd) {return observe(1,fd);}
int clock_gettime(clockid_t clock,struct timespec *t) {
    int rc=real_clock?real_clock(clock,t):(int)syscall(SYS_clock_gettime,clock,t);
    if(rc || clock!=CLOCK_PROCESS_CPUTIME_ID || !totals) return rc;
    int saved=errno;
    char line[320];
    int length=snprintf(line,sizeof(line),"%ld %llu %llu %llu %llu %llu %llu %llu\n",(long)getpid(),
       (unsigned long long)ns(t),(unsigned long long)atomic_load(&totals->calls[0]),(unsigned long long)atomic_load(&totals->calls[1]),
       (unsigned long long)atomic_load(&totals->wall[0]),(unsigned long long)atomic_load(&totals->wall[1]),
       (unsigned long long)atomic_load(&totals->errors[0]),(unsigned long long)atomic_load(&totals->errors[1]));
    int f=open(events,O_WRONLY|O_APPEND|O_CLOEXEC);
    if(f<0 || write(f,line,length)!=length) _exit(125);
    close(f);errno=saved;
    return rc;
}

