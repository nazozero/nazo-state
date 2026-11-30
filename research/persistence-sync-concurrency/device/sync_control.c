#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

/* Device experiment only: four controls isolate file topology and sync overlap.
 * This is not a WAL implementation and provides no recovery or transaction API.
 * Payload allocation, file creation, initial file/directory sync and verification
 * are outside the measured write+fdatasync window. Each write must be complete.
 */
enum mode { SAME_SERIAL, SAME_PARALLEL, SPLIT_SERIAL, SPLIT_PARALLEL };
struct worker {
    unsigned id;
    int fd, cpu, err;
    size_t size, count;
    unsigned char *payload;
    uint64_t *latencies;
    uint64_t sync_ns, end_ns;
};
static enum mode mode;
static int timed;
static pthread_barrier_t ready, go;
static pthread_mutex_t serialize = PTHREAD_MUTEX_INITIALIZER;

static void die(const char *what) { perror(what); exit(1); }
static uint64_t ns(clockid_t clock) {
    struct timespec t;
    if (clock_gettime(clock, &t)) die("clock_gettime");
    return (uint64_t)t.tv_sec * UINT64_C(1000000000) + (uint64_t)t.tv_nsec;
}
static void pattern(unsigned char *dst, size_t size, unsigned worker, uint64_t index) {
    uint64_t head[] = { UINT64_C(0x534E5953434F4E54), worker, index };
    memset(dst, (int)((worker * 17 + index) % 256), size);
    memcpy(dst, head, sizeof head);
}
static void *run(void *arg) {
    struct worker *w = arg;
    cpu_set_t mask;
    CPU_ZERO(&mask); CPU_SET(w->cpu, &mask);
    if (pthread_setaffinity_np(pthread_self(), sizeof mask, &mask)) w->err = EINVAL;
    pthread_barrier_wait(&ready);
    pthread_barrier_wait(&go);
    for (size_t i = 0; i < w->count && !w->err; i++) {
        uint64_t start = timed ? ns(CLOCK_MONOTONIC) : 0;
        int locked = mode != SPLIT_PARALLEL;
        if (locked) pthread_mutex_lock(&serialize);
        ssize_t n;
        do { n = write(w->fd, w->payload + i * w->size, w->size); } while (n < 0 && errno == EINTR);
        if (n != (ssize_t)w->size) w->err = n < 0 ? errno : EIO;
        if (mode == SAME_PARALLEL) { pthread_mutex_unlock(&serialize); locked = 0; }
        if (!w->err) {
            uint64_t s = timed ? ns(CLOCK_MONOTONIC) : 0;
            int rc;
            do { rc = fdatasync(w->fd); } while (rc && errno == EINTR);
            if (rc) w->err = errno;
            if (timed) w->sync_ns += ns(CLOCK_MONOTONIC) - s;
        }
        if (locked) pthread_mutex_unlock(&serialize);
        if (timed) w->latencies[i] = ns(CLOCK_MONOTONIC) - start;
    }
    w->end_ns = ns(CLOCK_MONOTONIC);
    return NULL;
}
static int cmp(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a, y = *(const uint64_t *)b;
    return (x > y) - (x < y);
}
static uint64_t quantile(uint64_t *x, size_t n, size_t num, size_t den) {
    return x[(n * num + den - 1) / den - 1];
}
static void memory_kib(uint64_t *rss, uint64_t *pss) {
    FILE *f = fopen("/proc/self/smaps_rollup", "r");
    if (!f) return;
    char line[512];
    while (fgets(line, sizeof line, f)) {
        if (!strncmp(line, "Rss:", 4)) (void)sscanf(line + 4, "%" SCNu64, rss);
        if (!strncmp(line, "Pss:", 4)) (void)sscanf(line + 4, "%" SCNu64, pss);
    }
    fclose(f);
}
int main(int argc, char **argv) {
    if (argc != 8) {
        fprintf(stderr, "usage: %s MODE NEW_DIR WORKERS SIZE OPS_PER_WORKER CPU_LIST TIMED\n", argv[0]);
        return 2;
    }
    const char *names[] = {"same_serial", "same_parallel", "split_serial", "split_parallel"};
    for (mode = SAME_SERIAL; mode <= SPLIT_PARALLEL; mode++) if (!strcmp(argv[1], names[mode])) break;
    if (mode > SPLIT_PARALLEL) return 2;
    unsigned workers = (unsigned)strtoul(argv[3], NULL, 10);
    size_t size = strtoull(argv[4], NULL, 10), count = strtoull(argv[5], NULL, 10);
    timed = atoi(argv[7]);
    if ((workers != 1 && workers != 4) || (size != 64 && size != 4096) || !count || count > 1000000 || (timed != 0 && timed != 1)) return 2;
    int cpus[4];
    char *cpu_arg = strdup(argv[6]), *save = NULL, *tok = strtok_r(cpu_arg, ",", &save);
    for (unsigned i = 0; i < workers; i++) {
        if (!tok) return 2;
        cpus[i] = atoi(tok); if (cpus[i] < 0 || cpus[i] >= CPU_SETSIZE) return 2;
        tok = strtok_r(NULL, ",", &save);
    }
    free(cpu_arg);
    if (mkdir(argv[2], 0700)) die("mkdir new test directory");
    int dirfd = open(argv[2], O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    if (dirfd < 0) die("open test directory");
    int split = mode >= SPLIT_SERIAL;
    int fds[4];
    unsigned files = split ? workers : 1;
    for (unsigned i = 0; i < workers; i++) {
        char name[32]; snprintf(name, sizeof name, "lane-%u", split ? i : 0);
        int flags = O_RDWR | O_APPEND | O_CLOEXEC;
        if (split || i == 0) flags |= O_CREAT | O_EXCL;
        /* Independent open file descriptions, not dup: each sync observer has
         * its own Linux writeback-error cursor even when the inode is shared. */
        fds[i] = openat(dirfd, name, flags, 0600);
        if (fds[i] < 0) die("create file");
        if (fsync(fds[i])) die("initial file fsync");
    }
    if (fsync(dirfd)) die("initial directory fsync");
    int parentfd = openat(dirfd, "..", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    if (parentfd < 0 || fsync(parentfd)) die("initial parent fsync");
    close(parentfd);
    struct worker ws[4] = {0}; pthread_t threads[4];
    for (unsigned i = 0; i < workers; i++) {
        ws[i] = (struct worker){.id=i, .fd=fds[i], .cpu=cpus[i], .size=size, .count=count};
        ws[i].payload = malloc(count * size);
        ws[i].latencies = timed ? malloc(count * sizeof(uint64_t)) : NULL;
        if (!ws[i].payload || (timed && !ws[i].latencies)) die("allocate");
        for (size_t j = 0; j < count; j++) pattern(ws[i].payload + j * size, size, i, j);
    }
    pthread_barrier_init(&ready, NULL, workers + 1);
    pthread_barrier_init(&go, NULL, workers + 1);
    for (unsigned i = 0; i < workers; i++) if (pthread_create(&threads[i], NULL, run, &ws[i])) die("pthread_create");
    pthread_barrier_wait(&ready);
    uint64_t rss_start=0, pss_start=0, rss_end=0, pss_end=0;
    memory_kib(&rss_start, &pss_start);
    uint64_t cpu_start = ns(CLOCK_PROCESS_CPUTIME_ID), wall_start = ns(CLOCK_MONOTONIC);
    pthread_barrier_wait(&go);
    for (unsigned i = 0; i < workers; i++) pthread_join(threads[i], NULL);
    uint64_t cpu = ns(CLOCK_PROCESS_CPUTIME_ID) - cpu_start, end = 0, sync_ns = 0;
    memory_kib(&rss_end, &pss_end);
    for (unsigned i = 0; i < workers; i++) {
        if (ws[i].err) { errno = ws[i].err; die("worker"); }
        if (ws[i].end_ns > end) end = ws[i].end_ns;
        sync_ns += ws[i].sync_ns;
    }
    uint64_t wall = end - wall_start;
    /* Verify every whole record and per-worker ordering outside measurement. */
    unsigned char *actual = malloc(size); size_t seen[4] = {0};
    if (!actual) die("verification allocation");
    for (unsigned i = 0; i < files; i++) {
        struct stat st; if (fstat(fds[i], &st)) die("fstat");
        size_t records = count * (split ? 1 : workers);
        if (st.st_size != (off_t)(records * size)) { errno=EIO; die("length verification"); }
        for (size_t j = 0; j < records; j++) {
            if (pread(fds[i], actual, size, (off_t)(j * size)) != (ssize_t)size) die("verification read");
            uint64_t head[3]; memcpy(head, actual, sizeof head);
            if (head[0] != UINT64_C(0x534E5953434F4E54) || head[1] >= workers || head[2] != seen[head[1]] || head[2] >= count || (split && head[1] != i)) { errno=EIO; die("record identity/order"); }
            if (memcmp(actual, ws[head[1]].payload + head[2] * size, size)) { errno=EIO; die("payload mismatch"); }
            seen[head[1]]++;
        }
    }
    for (unsigned i=0;i<workers;i++) if(seen[i]!=count) { errno=EIO; die("missing records"); }
    size_t operations = workers * count;
    uint64_t *latencies = timed ? malloc(operations * sizeof(uint64_t)) : NULL;
    if (timed) {
        if (!latencies) die("latency allocation");
        for (unsigned i=0;i<workers;i++) memcpy(latencies+i*count,ws[i].latencies,count*sizeof(uint64_t));
        qsort(latencies, operations, sizeof(uint64_t), cmp);
    }
    struct rusage ru; getrusage(RUSAGE_SELF, &ru);
    printf("{\"mode\":\"%s\",\"workers\":%u,\"payload\":%zu,\"operations\":%zu,\"timed\":%s,\"wall_ns\":%" PRIu64 ",\"ops_s\":%.9f,\"cpu_ns_op\":%.9f,\"sync_calls\":%zu,\"verified_records\":%zu,\"rss_start_kib\":%" PRIu64 ",\"pss_start_kib\":%" PRIu64 ",\"rss_end_kib\":%" PRIu64 ",\"pss_end_kib\":%" PRIu64 ",\"process_peak_rss_kib\":%ld", names[mode], workers, size, operations, timed ? "true":"false", wall, operations*1e9/wall, (double)cpu/operations, operations, operations,rss_start,pss_start,rss_end,pss_end,ru.ru_maxrss);
    if(timed) {
        printf(",\"mean_sync_in_flight\":%.9f,\"p95_ns\":%" PRIu64 ",\"p99_ns\":%" PRIu64 ",\"p999_ns\":", (double)sync_ns/wall,quantile(latencies,operations,95,100),quantile(latencies,operations,99,100));
        if(operations>=100000)printf("%" PRIu64,quantile(latencies,operations,999,1000));else printf("null");
    }
    printf("}\n");
    for (unsigned i=0;i<workers;i++) close(fds[i]);
    for (unsigned i=0;i<files;i++) {
        char name[32];snprintf(name,sizeof name,"lane-%u",i);
        if(unlinkat(dirfd,name,0))die("cleanup file");
    }
    if(fsync(dirfd))die("cleanup directory fsync");
    close(dirfd);
    return 0;
}
