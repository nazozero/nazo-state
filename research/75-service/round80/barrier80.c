#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <time.h>
#include <unistd.h>
#include <sys/syscall.h>
static uint64_t ns(void) { struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return (uint64_t)t.tv_sec*1000000000+t.tv_nsec; }
int fdatasync(int fd) {
 const char *gate=getenv("NAZO80_GATE"), *log=getenv("NAZO80_LOG");
 int active=gate && access(gate,F_OK)==0;
 uint64_t begin=ns();
 if(active) {
  const char *delay=getenv("NAZO80_DELAY_US");long us=delay?atol(delay):0;
  if(us>0) { struct timespec t={us/1000000,(us%1000000)*1000};while(nanosleep(&t,&t)&&errno==EINTR){} }
 }
 uint64_t real=ns();int rc=syscall(SYS_fdatasync,fd), saved=errno, reported=rc;
 if(active && rc==0 && getenv("NAZO80_FAIL")) {reported=-1;saved=EIO;}
 uint64_t end=ns();
 if(active&&log) {
  int f=open(log,O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC,0600);
  if(f>=0) {char buf[200];int n=snprintf(buf,sizeof buf,"%llu,%llu,%llu,%d,%d\n",(unsigned long long)begin,(unsigned long long)real,(unsigned long long)end,rc,reported);(void)write(f,buf,n);close(f);}
 }
 errno=saved;return reported;
}

