#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

static int match(int fd, const char *suffix) {
    char path[4096];
    struct stat actual, expected;
    const char *root = getenv("NAZO_LANE_FAULT_DIR");
    if (!root || snprintf(path,sizeof path,"%s/armed",root) >= (int)sizeof path ||
        access(path,F_OK) || fstat(fd,&actual)) return 0;
    if (suffix) {
        if (snprintf(path,sizeof path,"%s%s",root,suffix) >= (int)sizeof path) _exit(91);
        return !stat(path,&expected) && actual.st_dev==expected.st_dev && actual.st_ino==expected.st_ino;
    }
    for (int i=0;i<4;++i) {
        if (snprintf(path,sizeof path,"%s/lane-%d/state.wal",root,i) >= (int)sizeof path) _exit(92);
        if (!stat(path,&expected) && actual.st_dev==expected.st_dev && actual.st_ino==expected.st_ino) return 1;
    }
    return 0;
}

static void observed(const char *note) {
    char path[4096];
    if (snprintf(path,sizeof path,"%s/event",getenv("NAZO_LANE_FAULT_DIR")) >= (int)sizeof path) _exit(93);
    int fd=open(path,O_CREAT|O_EXCL|O_WRONLY|O_CLOEXEC,0600);
    if (fd<0 || syscall(SYS_write,fd,note,strlen(note)) != (ssize_t)strlen(note) || close(fd)) _exit(94);
}

ssize_t write(int fd, const void *buffer, size_t size) {
    const char *phase=getenv("NAZO_LANE_FAULT_PHASE");
    static unsigned target_writes;
    if (phase && !strcmp(phase,"partial") && match(fd,NULL) && ++target_writes==2) {
        ssize_t n=syscall(SYS_write,fd,buffer,size/2);
        if (n!=(ssize_t)(size/2) || n==0) _exit(95);
        observed("real partial payload\n");
        raise(SIGSTOP);
        return n;
    }
    return syscall(SYS_write,fd,buffer,size);
}

int fdatasync(int fd) {
    int result=(int)syscall(SYS_fdatasync,fd);
    const char *phase=getenv("NAZO_LANE_FAULT_PHASE");
    if (!result && phase && !strcmp(phase,"eio") && match(fd,NULL)) {
        observed("real fdatasync then injected EIO\n");
        errno=EIO;
        return -1;
    }
    return result;
}

int fsync(int fd) {
    int result=(int)syscall(SYS_fsync,fd);
    const char *phase=getenv("NAZO_LANE_FAULT_PHASE");
    if (!result && phase && ((!strcmp(phase,"root") && match(fd,"")) ||
                             (!strcmp(phase,"lane2") && match(fd,"/lane-2")))) {
        observed("real checkpoint directory fsync\n");
        raise(SIGSTOP);
    }
    return result;
}

