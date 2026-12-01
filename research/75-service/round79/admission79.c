#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/socket.h>
#include <sys/epoll.h>
static int injected(const char *kind) {
 const char *path=getenv("NAZO79_ARM"), *log=getenv("NAZO79_LOG");if(!path)return 0;
 FILE *f=fopen(path,"r");if(!f)return 0;
 char mode[20];int error=0,count=1;int n=fscanf(f,"%19s %d %d",mode,&error,&count);fclose(f);
 if(n<2 || strcmp(kind,mode))return 0;
 if(count>1){f=fopen(path,"w");if(f){fprintf(f,"%s %d %d",mode,error,count-1);fclose(f);}}
 else unlink(path);
 if(log){f=fopen(log,"a");if(f){fprintf(f,"%s %d\n",kind,error);fclose(f);}}
 errno=error;return 1;
}
int accept4(int fd,struct sockaddr *a,socklen_t *n,int flags) {
 static int(*real)(int,struct sockaddr*,socklen_t*,int);if(!real)real=dlsym(RTLD_NEXT,"accept4");
 if(injected("accept"))return -1;return real(fd,a,n,flags);
}
int accept(int fd,struct sockaddr *a,socklen_t *n) {
 static int(*real)(int,struct sockaddr*,socklen_t*);if(!real)real=dlsym(RTLD_NEXT,"accept");
 if(injected("accept"))return -1;return real(fd,a,n);
}
int epoll_ctl(int ep,int op,int fd,struct epoll_event *event) {
 static int(*real)(int,int,int,struct epoll_event*);if(!real)real=dlsym(RTLD_NEXT,"epoll_ctl");
 if(op==EPOLL_CTL_ADD&&injected("add"))return -1;
 if(op==EPOLL_CTL_MOD&&injected("mod"))return -1;
 return real(ep,op,fd,event);
}

