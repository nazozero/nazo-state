#define _GNU_SOURCE
#include <sys/socket.h>
#include <sys/uio.h>
#include <dlfcn.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
// Diagnostic only: log syscall sizes, never the contents. One connection.
static void logsend(char kind,size_t n,ssize_t result,size_t payload) {
 if(n<4096) return;
 char buf[112];int len=snprintf(buf,sizeof buf,"%c %zu %zd %zu\n",kind,n,result,payload);
 (void)write(STDERR_FILENO,buf,len);
}
ssize_t send(int fd,const void *b,size_t n,int flags){
 static ssize_t (*real)(int,const void*,size_t,int);
 if(!real) real=dlsym(RTLD_NEXT,"send");
 ssize_t ret=real(fd,b,n,flags);logsend('s',n,ret,0);return ret;
}
ssize_t sendmsg(int fd,const struct msghdr *m,int flags){
 static ssize_t (*real)(int,const struct msghdr*,int);
 if(!real) real=dlsym(RTLD_NEXT,"sendmsg");
 size_t total=0;for(size_t i=0;i<m->msg_iovlen;i++)total+=m->msg_iov[i].iov_len;
 ssize_t ret=real(fd,m,flags);logsend('v',total,ret,m->msg_iovlen>=2?m->msg_iov[m->msg_iovlen-2].iov_len:0);return ret;
}
ssize_t writev(int fd,const struct iovec *iov,int count){
 static ssize_t (*real)(int,const struct iovec*,int);
 if(!real) real=dlsym(RTLD_NEXT,"writev");
 size_t total=0;for(int i=0;i<count;i++)total+=iov[i].iov_len;
 ssize_t ret=real(fd,iov,count);logsend('v',total,ret,count>=2?iov[count-2].iov_len:0);return ret;
}

