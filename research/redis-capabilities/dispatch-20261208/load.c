#define _GNU_SOURCE
#include <arpa/inet.h>
#include <assert.h>
#include <errno.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>
enum { N=4, PIPE=16, KEYS=1024, BATCH=128, SAMPLES=1000000 };
struct wire { char cmd[2048], reply[2048]; int to, from; };
struct result { uint64_t *ns; size_t n; unsigned id; };
static const char v[]="xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
static struct result r[N];
static pthread_barrier_t gate;
static uint64_t start, end;
static int port, workload;
static uint64_t now(void) {
 struct timespec t; assert(!clock_gettime(CLOCK_MONOTONIC,&t)); return (uint64_t)t.tv_sec*1000000000+t.tv_nsec;
}
static void transfer(int fd,char *b,size_t n,int send_it) {
 while(n) { ssize_t k=send_it?send(fd,b,n,MSG_NOSIGNAL):recv(fd,b,n,0); if(k<0&&errno==EINTR)continue; assert(k>0);b+=k;n-=k; }
}
static int set(char *p,unsigned id,unsigned key) { return sprintf(p,"*3\r\n$3\r\nSET\r\n$5\r\n%01u%04u\r\n$64\r\n%s\r\n",id,key,v); }
static void *worker(void *arg) {
 struct result *s=arg; struct wire *w=calloc(BATCH,sizeof *w);assert(w);
 char cmd[2048],reply[2048]; unsigned rng=(s->id+1)*6361;
 for(unsigned i=0;i<BATCH;i++) for(unsigned j=0;j<PIPE;j++){
  rng=rng*1664525+1013904223;unsigned key=(rng>>12)%KEYS;
  if(workload==1 || (workload==2 && ((i*PIPE+j)%5==0))){
   w[i].to+=set(w[i].cmd+w[i].to,s->id,key); w[i].from+=sprintf(w[i].reply+w[i].from,"+OK\r\n");
  } else {
   w[i].to+=sprintf(w[i].cmd+w[i].to,"*2\r\n$3\r\nGET\r\n$5\r\n%01u%04u\r\n",s->id,key);
   w[i].from+=sprintf(w[i].reply+w[i].from,"$64\r\n%s\r\n",v);
  }
 }
 struct sockaddr_in a={.sin_family=AF_INET,.sin_port=htons(port),.sin_addr.s_addr=htonl(INADDR_LOOPBACK)};
 int fd=socket(AF_INET,SOCK_STREAM,0);assert(fd>=0);int one=1;
 struct timeval tv={.tv_sec=10};
 assert(!setsockopt(fd,IPPROTO_TCP,TCP_NODELAY,&one,sizeof(one)));
 assert(!setsockopt(fd,SOL_SOCKET,SO_RCVTIMEO,&tv,sizeof(tv)));
 assert(!connect(fd,(struct sockaddr*)&a,sizeof(a)));
 for(unsigned i=0;i<KEYS;i+=PIPE) {
  int n=0;for(unsigned j=0;j<PIPE;j++)n+=set(cmd+n,s->id,i+j);
  transfer(fd,cmd,n,1);transfer(fd,reply,PIPE*5,0);
  for(int j=0;j<PIPE;j++)assert(!memcmp(reply+5*j,"+OK\r\n",5));
 }
 pthread_barrier_wait(&gate);pthread_barrier_wait(&gate);
 for(size_t i=0;;i=(i+1)%BATCH) {
  uint64_t t=now();if(t>=end)break;
  transfer(fd,w[i].cmd,w[i].to,1);transfer(fd,reply,w[i].from,0);
  uint64_t done=now();assert(!memcmp(reply,w[i].reply,w[i].from));
  if(t>=start&&done<=end){assert(s->n<SAMPLES);s->ns[s->n++]=done-t;}
 }
 close(fd);free(w);return NULL;
}
static int cmp(const void *a,const void *b){uint64_t x=*(const uint64_t*)a,y=*(const uint64_t*)b;return(x>y)-(x<y);}
static unsigned long long ticks(int pid) {
 char path[128],line[4096];snprintf(path,sizeof path,"/proc/%d/stat",pid);
 FILE *f=fopen(path,"r");assert(f);assert(fgets(line,sizeof line,f));fclose(f);
 char *p=strrchr(line,')');assert(p);p+=2;
 for(int field=3;field<14;field++){p=strchr(p,' ');assert(p);p++;}
 unsigned long long a,b;assert(sscanf(p,"%llu %llu",&a,&b)==2);return a+b;
}
static void sleep_until(uint64_t t) {
 struct timespec ts={.tv_sec=(time_t)(t/1000000000),.tv_nsec=(long)(t%1000000000)};
 int rc; do {rc=clock_nanosleep(CLOCK_MONOTONIC,TIMER_ABSTIME,&ts,NULL);} while(rc==EINTR);assert(!rc);
}
int main(int argc,char **argv) {
 assert(argc==5); port=atoi(argv[1]);workload=atoi(argv[2]);int ms=atoi(argv[3]),pid=atoi(argv[4]);
 assert(ms>0);assert(!pthread_barrier_init(&gate,NULL,N+1));pthread_t threads[N];
 for(int i=0;i<N;i++){r[i].id=i;r[i].ns=malloc(SAMPLES*sizeof(uint64_t));assert(r[i].ns);assert(!pthread_create(&threads[i],NULL,worker,&r[i]));}
 pthread_barrier_wait(&gate);start=now()+500000000;end=start+(uint64_t)ms*1000000;
 pthread_barrier_wait(&gate);sleep_until(start);unsigned long long a=ticks(pid);sleep_until(end);unsigned long long b=ticks(pid);
 size_t n=0;for(int i=0;i<N;i++){assert(!pthread_join(threads[i],NULL));n+=r[i].n;}assert(n);
 uint64_t *q=malloc(n*sizeof(uint64_t));assert(q);
 size_t at=0;for(int i=0;i<N;i++){memcpy(q+at,r[i].ns,r[i].n*sizeof(uint64_t));at+=r[i].n;free(r[i].ns);}
 qsort(q,n,sizeof(uint64_t),cmp);
 printf("{\"cmd_s\":%.3f,\"batches\":%zu,\"p50_us\":%.3f,\"p99_us\":%.3f,\"p999_us\":%.3f,\"server_cpu_ns_op\":%.3f}\n",
 n*(double)PIPE*1000/ms,n,q[(n-1)/2]/1000.,q[(n-1)*99/100]/1000.,q[(n-1)*999/1000]/1000.,(b-a)*1e9/sysconf(_SC_CLK_TCK)/(n*PIPE));
 free(q);return 0;
}
