// Linux diagnostic for libc synchronization calls. Forwards to the kernel.
#define _GNU_SOURCE
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

static _Atomic unsigned long counts[3][2];

static int forward_sync(int fd, bool data) {
    char name[16] = {0};
    prctl(PR_GET_NAME, name);
    unsigned int role = strncmp(name,"app-write-",10) == 0 ? 0 :
                        strncmp(name,"shard-io-",9) == 0 ? 1 : 2;
    atomic_fetch_add_explicit(&counts[role][data], 1, memory_order_relaxed);
    return (int)syscall(data ? SYS_fdatasync : SYS_fsync, fd);
}

int fsync(int fd) {return forward_sync(fd,false);}
int fdatasync(int fd) {return forward_sync(fd,true);}

__attribute__((destructor))
static void report(void) {
    for (unsigned int r=0; r<3; r++) {
        const char *label = r==0 ? "foreground" : r==1 ? "shard_worker" : "other";
        fprintf(stderr,"sync_probe %s %lu %lu\n",label,
                atomic_load(&counts[r][0]),atomic_load(&counts[r][1]));
    }
}
