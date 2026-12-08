#define _GNU_SOURCE
#include <pthread.h>
#include <stdatomic.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <immintrin.h>
#include <limits.h>
#define N 300000
static _Alignas(128) atomic_int marker, ready, go, mode;
static _Alignas(128) atomic_int ack;
static _Alignas(128) uint64_t after[N+1],last[N+1];
static void cpu(int n){cpu_set_t s;CPU_ZERO(&s);CPU_SET(n,&s); if(pthread_setaffinity_np(pthread_self(),sizeof s,&s)){perror("affinity");abort();}}
static inline uint64_t now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC, &t);return (uint64_t)t.tv_sec*1000000000+t.tv_nsec;}
static void* reader(void *arg){cpu((int)(long)arg);for(int i=1;i<=N;i++){
  while(atomic_load_explicit(&go,memory_order_acquire)!=i) _mm_pause();
  atomic_store_explicit(&ready,i,memory_order_release);
  uint64_t old=0;
  for(;;){uint64_t t=now(); if(atomic_load_explicit(&marker,memory_order_acquire)==i)break; old=t;}
  last[i]=old;atomic_store_explicit(&ack,i,memory_order_release);
} return NULL;}
int main(int ac,char**av){int m=ac>1?atoi(av[1]):0; cpu(ac>2?atoi(av[2]):1); pthread_t t;pthread_create(&t,NULL,reader,(void*)(long)(ac>3?atoi(av[3]):5));
for(int i=1;i<=N;i++){atomic_store_explicit(&go,i,memory_order_release);
 while(atomic_load_explicit(&ready,memory_order_acquire)!=i)_mm_pause();
 if(m&2){_mm_clflush((void*)&marker);_mm_mfence();}
 if(m&1){atomic_exchange_explicit(&marker,i,memory_order_acq_rel);}else{atomic_store_explicit(&marker,i,memory_order_release);}
 after[i]=now();
 while(atomic_load_explicit(&ack,memory_order_acquire)!=i)_mm_pause();
}
pthread_join(t,NULL); int count=0,beyond[5]={0};int64_t max=INT64_MIN;int hit=0;
for(int i=1;i<=N;i++){if(last[i]==0)continue;int64_t d=(int64_t)last[i]-(int64_t)after[i];
if(d>max){max=d;hit=i;}if(d>0){count++;int thresholds[]={5,10,25,50,100};for(int j=0;j<5;j++)beyond[j]+=d>thresholds[j];}}
printf("mode=%d; rounds=%d; old observed after publisher CLOCK_MONOTONIC=%d; above 5/10/25/50/100 ns=%d/%d/%d/%d/%d; max=%ld ns; last old reader t/writer time=%lu/%lu\n",m,N,count,beyond[0],beyond[1],beyond[2],beyond[3],beyond[4],max,last[hit],after[hit]); }
