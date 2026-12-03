#define _GNU_SOURCE
#include <dlfcn.h>
#include <unistd.h>
#include <stdlib.h>
#include <errno.h>
static void record(const char *method, size_t n) {
 const int save=errno;
 const char *gate=getenv("SHARD_SYNC_GATE");
 if(gate && !access(gate,F_OK)) write(1,method,n);
 errno=save;
}
int fsync(int fd) {
 int (*f)(int)=dlsym(RTLD_NEXT,"fsync");
 record("fsync\n",6); return f(fd);
}
int fdatasync(int fd) {
 int (*f)(int)=dlsym(RTLD_NEXT,"fdatasync");
 record("fdatasync\n",10); return f(fd);
}
