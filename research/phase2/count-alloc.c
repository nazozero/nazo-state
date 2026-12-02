#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stddef.h>
#include <time.h>
#include <stdatomic.h>
extern void *__libc_malloc(size_t);
extern void *__libc_realloc(void *,size_t);
extern void *__libc_calloc(size_t,size_t);
extern void __libc_free(void *);
#ifdef PROCESS
#define LOCAL
#define CLOCK_MARK CLOCK_PROCESS_CPUTIME_ID
#else
#define LOCAL _Thread_local
#define CLOCK_MARK CLOCK_THREAD_CPUTIME_ID
#endif
static LOCAL _Atomic unsigned marks;
static LOCAL _Atomic uint64_t mallocs,reallocs,callocs,frees,bytes;
static int (*real_clock)(clockid_t,struct timespec *);
__attribute__((constructor)) static void init(void){real_clock=dlsym(RTLD_NEXT,"clock_gettime");}
int clock_gettime(clockid_t id,struct timespec *t){
    if(id==CLOCK_MARK && marks==1){
        marks=2;
        fprintf(stderr,"ALLOC %llu %llu %llu %llu %llu\n",(unsigned long long)mallocs,
            (unsigned long long)reallocs,(unsigned long long)callocs,(unsigned long long)frees,(unsigned long long)bytes);
        return real_clock(id,t);
    }
    int rc=real_clock(id,t);
    if(id==CLOCK_MARK && marks==0 && !rc) marks=1;
    return rc;
}
void *malloc(size_t n){if(marks==1){mallocs++;bytes+=n;}return __libc_malloc(n);}
void *realloc(void *p,size_t n){if(marks==1){reallocs++;bytes+=n;}return __libc_realloc(p,n);}
void *calloc(size_t n,size_t m){if(marks==1){callocs++;bytes+=n*m;}return __libc_calloc(n,m);}
void free(void *p){if(marks==1 && p)frees++;__libc_free(p);}
