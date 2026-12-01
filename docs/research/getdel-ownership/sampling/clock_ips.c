// LD_PRELOAD diagnostic for the exact #71 worker boundaries in iface.rs.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/perf_event.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static uint64_t period;
__attribute__((constructor)) static void init_maps(void) {
    char path[4096],line[4096],exe[4096];
    ssize_t l=readlink("/proc/self/exe",exe,sizeof(exe)-1);
    if (l<0) abort();
    exe[l]=0;
    const char *expected=getenv("CLOCK_IP_EXE");
    if (!expected || strcmp(exe,expected)!=0) return;
    const char *dir=getenv("CLOCK_IP_DIR");
    if (!dir) abort();
    const char *p=getenv("CLOCK_IP_PERIOD_NS");
    period=p?strtoull(p,NULL,10):100000;
    int n=snprintf(path,sizeof(path),"%s/maps",dir);
    if (n<0 || (size_t)n>=sizeof(path)) abort();
    FILE *in=fopen("/proc/self/maps","r"),*out=fopen(path,"w");
    if (!in || !out) abort();
    while (fgets(line,sizeof(line),in)) fputs(line,out);
    fclose(in); fclose(out);
}
static __thread int phase, fd;
static __thread void *ring;
static __thread size_t length, page;
static __thread char fail_op[32];
static __thread int fail_errno;
static inline void fail(const char *op) { fail_errno = errno; snprintf(fail_op,sizeof(fail_op),"%s",op); }

static void start_event(void) {
    struct perf_event_attr a = {
        .type = PERF_TYPE_SOFTWARE, .size = PERF_ATTR_SIZE_VER0,
        .config = PERF_COUNT_SW_TASK_CLOCK, .sample_period = period,
        .sample_type = PERF_SAMPLE_IP, .disabled = 1,
        .exclude_kernel = 1, .exclude_hv = 1, .wakeup_events = 1
    };
    fd = syscall(__NR_perf_event_open, &a, 0, -1, -1, PERF_FLAG_FD_CLOEXEC);
    if (fd < 0) { fail("perf_event_open"); return; }
    page = sysconf(_SC_PAGESIZE); length=page*129;
    ring=mmap(NULL,length,PROT_READ|PROT_WRITE,MAP_SHARED,fd,0);
    if (ring==MAP_FAILED) { fail("mmap"); return; }
    if (ioctl(fd,PERF_EVENT_IOC_ENABLE,0)<0) fail("enable");
}

static void stop_event(void) {
    uint64_t count=0,head=0,tail=0,items=0,lost=0,other=0;
    if (!fail_errno && ioctl(fd,PERF_EVENT_IOC_DISABLE,0)<0) fail("disable");
    if (fd>=0 && read(fd,&count,sizeof(count))!=sizeof(count) && !fail_errno) fail("read");
    char file[4096]; const char *dir=getenv("CLOCK_IP_DIR");
    int n=snprintf(file,sizeof(file),"%s/%ld.csv",dir,(long)syscall(SYS_gettid));
    if(n<0||(size_t)n>=sizeof(file)) abort();
    FILE *out=fopen(file,"w"); if(!out) abort();
    if(!fail_errno){
        struct perf_event_mmap_page *p=ring;
        head=__atomic_load_n(&p->data_head,__ATOMIC_ACQUIRE); tail=p->data_tail;
        size_t len=p->data_size; char *data=(char*)p+p->data_offset;
        if (len==0 && head>tail) { errno=EINVAL; fail("ring_size"); }
        while(!fail_errno && tail<head){
            struct perf_event_header h;
            for(size_t i=0;i<sizeof(h);++i) ((char*)&h)[i]=data[(tail+i)%len];
            if(h.size<sizeof(h) || tail+h.size>head) { errno=EINVAL; fail("record_size"); break; }
            if(h.type==PERF_RECORD_SAMPLE && h.size>=sizeof(h)+8){
                uint64_t ip; for(size_t i=0;i<sizeof(ip);++i)((char*)&ip)[i]=data[(tail+sizeof(h)+i)%len];
                fprintf(out,"ip,%llx\n",(unsigned long long)ip); ++items;
            } else if(h.type==PERF_RECORD_LOST) { ++lost; } else { ++other; }
            tail+=h.size;
        }
    }
    fprintf(out,"summary,%s,%d,%llu,%llu,%llu,%llu,%llu\n",fail_op,fail_errno,
        (unsigned long long)count,(unsigned long long)head,(unsigned long long)items,
        (unsigned long long)lost,(unsigned long long)other);
    fclose(out);
    if(ring && ring!=MAP_FAILED) munmap(ring,length);
    if(fd>=0) close(fd);
}

int clock_gettime(clockid_t clk, struct timespec *ts) {
    static __thread int (*next)(clockid_t, struct timespec*);
    if(!next) next=dlsym(RTLD_NEXT,"clock_gettime");
    if(period && clk==CLOCK_THREAD_CPUTIME_ID && phase==0){phase=1;start_event();}
    else if(clk==CLOCK_THREAD_CPUTIME_ID && phase==1){phase=2;stop_event();}
    return next(clk,ts);
}
