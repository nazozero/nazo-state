#define _GNU_SOURCE
#include <stdatomic.h>
#include <stdlib.h>
#include <stdio.h>
#include <fcntl.h>
#include <stdint.h>
#include <unistd.h>
#include <sys/syscall.h>
#include <time.h>
#include <errno.h>
#include <malloc.h>
static atomic_int sequence;
static uint64_t ns(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC,&t); return (uint64_t)t.tv_sec*1000000000+t.tv_nsec; }
int fdatasync(int fd) {
    // Diagnostic only, armed after all stressed sockets have closed. Never a
    // production reclamation policy; the real sync below still executes.
    const char *trim=getenv("NAZO78_TRIM");
    if(trim && unlink(trim)==0) malloc_trim(0);
    const char *gate=getenv("NAZO78_GATE");
    int active=gate && access(gate,F_OK)==0;
    int ticket=active ? atomic_fetch_add(&sequence,1)+1 : 0;
    uint64_t start=ns();
    if(ticket==1) {
        const char *mark=getenv("NAZO78_ENTERED"),*release=getenv("NAZO78_RELEASE");
        int out=open(mark,O_WRONLY|O_CREAT|O_CLOEXEC,0600); if(out<0)_exit(91);close(out);
        while(access(release,F_OK)!=0) { struct timespec d={0,1000000};nanosleep(&d,0); }
    }
    uint64_t real=ns();
    int rc=syscall(SYS_fdatasync,fd),saved=errno;
    const char *failure=getenv("NAZO78_FAIL_AT");
    if(rc==0 && ticket && failure && ticket==atoi(failure)) {rc=-1;saved=EIO;}
    uint64_t end=ns();
    if(active) {
        int log=open(getenv("NAZO78_LOG"),O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC,0600);
        if(log<0)_exit(92);
        char line[192];int len=snprintf(line,sizeof line,"%d,%llu,%llu,%llu,%d\n",ticket,(unsigned long long)start,(unsigned long long)real,(unsigned long long)end,rc);
        if(write(log,line,len)!=len)_exit(93);close(log);
    }
    errno=saved;return rc;
}
