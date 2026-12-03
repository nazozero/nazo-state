/* Audit fixture: pause one successful state.wal read before handing bytes to the caller. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
ssize_t read(int fd, void *buf, size_t len) {
    static ssize_t (*actual)(int,void*,size_t);
    static int signalled;
    if (!actual) actual = dlsym(RTLD_NEXT,"read");
    ssize_t n=actual(fd,buf,len);
    if (n>0 && !signalled && getenv("V_READY")) {
        char proc[48],path[4096];
        snprintf(proc,sizeof proc,"/proc/self/fd/%d",fd);
        ssize_t k=readlink(proc,path,sizeof(path)-1);
        if(k>0){path[k]=0; const char *tail=strrchr(path,'/');
            if(tail && !strcmp(tail,"/state.wal")){
                signalled=1;
                FILE *f=fopen(getenv("V_READY"),"w");
                if(!f)_exit(81);
                fclose(f);
                for(int i=0;i<10000;i++){if(!access(getenv("V_GO"),F_OK))return n;usleep(1000);}
                _exit(82);
            }}
    }
    return n;
}

