#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
#include <stdio.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/epoll.h>
static int injected(const char *kind) {
 const char *path=getenv("NAZO79_ARM");
 if(!path) return 0;
 FILE *f=fopen(path,"r"); if(!f) return 0;
 char mode[20]; int error=0; int n=fscanf(f,"%19s %d",mode,&error); fclose(f);
 if(n!=2 || __builtin_strcmp(kind,mode)) return 0;
 unlink(path); errno=error; return 1;
}
int accept4(int fd, struct sockaddr *a, socklen_t *n, int flags) {
 static int (*real)(int,struct sockaddr*,socklen_t*,int);
 if(!real) real=dlsym(RTLD_NEXT,"accept4");
 if(injected("accept")) return -1;
 return real(fd,a,n,flags);
}
int accept(int fd, struct sockaddr *a, socklen_t *n) {
 static int (*real)(int,struct sockaddr*,socklen_t*);
 if(!real) real=dlsym(RTLD_NEXT,"accept");
 if(injected("accept")) return -1;
 return real(fd,a,n);
}
int epoll_ctl(int ep,int op,int fd,struct epoll_event *event) {
 static int (*real)(int,int,int,struct epoll_event*);
 if(!real) real=dlsym(RTLD_NEXT,"epoll_ctl");
 if(op==EPOLL_CTL_ADD && injected("epoll")) return -1;
 return real(ep,op,fd,event);
}

