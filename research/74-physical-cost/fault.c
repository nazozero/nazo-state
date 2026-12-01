#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stddef.h>
#include <sys/types.h>
#include <unistd.h>

static int armed,observed;
void nazo74_arm(int mode) {observed=0;armed=mode;}
int nazo74_observed(void) {return observed;}

int fdatasync(int fd) {
    int (*real)(int)=dlsym(RTLD_NEXT,"fdatasync");
    if(armed==1 || armed==2){
        int mode=armed;
        armed=0;
        if(mode==2 && real(fd)!=0)return -1;
        observed=mode;
        errno=EIO;
        return -1;
    }
    return real(fd);
}

static ssize_t do_write(const char *symbol,int fd,const void *buf,size_t n,off64_t off){
    ssize_t(*real)(int,const void*,size_t,off64_t)=dlsym(RTLD_NEXT,symbol);
    if((armed==3 && off<8192)||(armed==4 && off>=8192)){
        int mode=armed;
        armed=0;
        if(mode==4 && real(fd,buf,n/2,off)!=(ssize_t)(n/2))return -1;
        observed=mode;
        errno=EIO;
        return -1;
    }
    return real(fd,buf,n,off);
}
ssize_t pwrite(int fd,const void *buf,size_t n,off_t off){
    return do_write("pwrite",fd,buf,n,off);
}
ssize_t pwrite64(int fd,const void *buf,size_t n,off64_t off){
    return do_write("pwrite64",fd,buf,n,off);
}

