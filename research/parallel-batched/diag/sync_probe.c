/* Separate diagnostic derived from #64/#65's real-sync CPU endpoint probe
 * and #66's worker-scoped, per-thread frame/batch accounting.
 * No syscall is skipped, coalesced or delayed. Original return/errno survives.
 * This client has exactly two main-thread process CPU clock calls: before go
 * and after worker joins. Thus those two snapshots never race a writer slot.
 * Worker slots are activated by their two THREAD_CPUTIME_ID calls, excluding
 * preload, setup and clean recovery. Only slot allocation uses a shared atomic.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

enum { MAX_THREADS = 32, MAX_FDS = 16, MAX_BATCH = 256 };
struct fd_frames {
    int fd;
    uint64_t frames, pending, remaining;
};
struct lane {
    long tid;
    uint64_t start, end, cpu_before, cpu_after;
    uint64_t writes, bytes, frames, writewall, writeerrors, parseerrors, unclassified;
    uint64_t syncs[2], syncwall[2], syncerrors[2], batch[MAX_BATCH + 1];
    uint64_t overflow_batches, overflow_frames;
    unsigned files;
    struct fd_frames fd[MAX_FDS];
} __attribute__((aligned(128)));
static struct lane lanes[MAX_THREADS];
static _Atomic unsigned lane_count;
static __thread struct lane *me;
static __thread unsigned thread_marks, busy;
static unsigned process_marks;
static int output_fd = -1, frames_enabled;
static int (*real_clock)(clockid_t, struct timespec *);
static int (*real_sync[2])(int);
static ssize_t (*real_write)(int, const void *, size_t);
static ssize_t (*real_writev)(int, const struct iovec *, int);

static uint64_t as_ns(const struct timespec *t) {
    return (uint64_t)t->tv_sec * 1000000000ULL + (uint64_t)t->tv_nsec;
}
static uint64_t now(void) {
    struct timespec t;
    int rc = real_clock ? real_clock(CLOCK_MONOTONIC, &t)
                        : (int)syscall(SYS_clock_gettime, CLOCK_MONOTONIC, &t);
    if (rc) _exit(120);
    return as_ns(&t);
}
static uint64_t little64(const unsigned char *p) {
    uint64_t v = 0;
    for (unsigned i = 0; i < 8; ++i) v |= (uint64_t)p[i] << (8 * i);
    return v;
}
static struct fd_frames *file_slot(int fd) {
    for (unsigned i = 0; i < me->files; ++i)
        if (me->fd[i].fd == fd) return &me->fd[i];
    if (me->files == MAX_FDS) _exit(121);
    struct fd_frames *f = &me->fd[me->files++];
    f->fd = fd;
    return f;
}

__attribute__((constructor)) static void init(void) {
    real_clock = dlsym(RTLD_NEXT, "clock_gettime");
    real_sync[0] = dlsym(RTLD_NEXT, "fdatasync");
    real_sync[1] = dlsym(RTLD_NEXT, "fsync");
    real_write = dlsym(RTLD_NEXT, "write");
    real_writev = dlsym(RTLD_NEXT, "writev");
    const char *output = getenv("NAZO_PROBE_OUTPUT");
    if (!output) return;
    if (!real_clock || !real_sync[0] || !real_sync[1] || !real_write || !real_writev)
        _exit(122);
    frames_enabled = getenv("NAZO_PROBE_FRAMES") && atoi(getenv("NAZO_PROBE_FRAMES"));
    output_fd = open(output, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    if (output_fd < 0) _exit(123);
}

static void process_snapshot(uint64_t cpu, uint64_t mono) {
    /* Only the harness main thread calls process CPU time. Its first call is
     * before worker go; its second is after all joins. No active slot can race
     * these snapshots. An unexpected third marker makes the diagnostic fail. */
    if (++process_marks > 2) _exit(124);
    uint64_t c[2] = {0}, w[2] = {0}, e[2] = {0};
    uint64_t writes = 0, bytes = 0, frames = 0, writeerrors = 0, parseerrors = 0;
    unsigned count = atomic_load_explicit(&lane_count, memory_order_relaxed);
    for (unsigned i = 0; i < count; ++i) {
        struct lane *p = &lanes[i];
        for (unsigned j = 0; j < 2; ++j) {
            c[j] += p->syncs[j]; w[j] += p->syncwall[j]; e[j] += p->syncerrors[j];
        }
        writes += p->writes; bytes += p->bytes; frames += p->frames;
        writeerrors += p->writeerrors; parseerrors += p->parseerrors;
    }
    dprintf(output_fd, "P %ld %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64
            " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64
            " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 "\n",
            (long)getpid(), cpu, mono, c[0], c[1], w[0], w[1], e[0], e[1],
            writes, bytes, frames, writeerrors, parseerrors);
}

int clock_gettime(clockid_t id, struct timespec *t) {
    int rc = real_clock ? real_clock(id, t) : (int)syscall(SYS_clock_gettime, id, t);
    if (rc || output_fd < 0) return rc;
    int saved = errno;
    if (id == CLOCK_THREAD_CPUTIME_ID) {
        if (thread_marks++ == 0) {
            unsigned index = atomic_fetch_add_explicit(&lane_count, 1, memory_order_relaxed);
            if (index >= MAX_THREADS) _exit(125);
            me = &lanes[index];
            me->tid = syscall(SYS_gettid);
            me->cpu_before = as_ns(t);
            me->start = now();
        } else if (thread_marks == 2 && me) {
            me->end = now();
            me->cpu_after = as_ns(t);
            me = NULL;
        } else {
            _exit(126);
        }
    } else if (id == CLOCK_PROCESS_CPUTIME_ID) {
        if (syscall(SYS_gettid) != getpid()) _exit(127);
        process_snapshot(as_ns(t), now());
    }
    errno = saved;
    return rc;
}

static void frame_write(int fd, const void *buffer, size_t requested, ssize_t result) {
    if (!frames_enabled || result <= 0) return;
    struct fd_frames *f = file_slot(fd);
    uint64_t used = (uint64_t)result;
    if (f->remaining) {
        if (used > f->remaining) { me->parseerrors++; return; }
        f->remaining -= used;
        if (!f->remaining) { f->frames++; f->pending++; me->frames++; }
        return;
    }
    if (requested == 20 && result == 20) {
        const unsigned char *b = buffer;
        uint64_t length = little64(b), complement = little64(b + 8);
        if (length == ~complement) {
            f->remaining = length;
            if (!length) { f->frames++; f->pending++; me->frames++; }
            return;
        }
    }
    me->unclassified++;
    if (requested == 20 && result != 20) me->parseerrors++;
}

ssize_t write(int fd, const void *buffer, size_t requested) {
    if (!real_write) return syscall(SYS_write, fd, buffer, requested);
    if (!me || busy) return real_write(fd, buffer, requested);
    ++busy;
    uint64_t start = now();
    ssize_t rc = real_write(fd, buffer, requested);
    int saved = errno;
    me->writewall += now() - start; me->writes++;
    if (rc < 0 || (requested && rc == 0)) me->writeerrors++;
    else me->bytes += (uint64_t)rc;
    frame_write(fd, buffer, requested, rc);
    --busy; errno = saved;
    return rc;
}

ssize_t writev(int fd, const struct iovec *v, int count) {
    if (!real_writev) return syscall(SYS_writev, fd, v, count);
    if (!me || busy) return real_writev(fd, v, count);
    ++busy;
    uint64_t start = now();
    ssize_t rc = real_writev(fd, v, count);
    int saved = errno;
    me->writewall += now() - start; me->writes++;
    if (rc < 0) me->writeerrors++;
    else me->bytes += (uint64_t)rc;
    /* A new vectored implementation needs its own validated parser. */
    if (frames_enabled) me->unclassified++;
    --busy; errno = saved;
    return rc;
}

static int observe_sync(int which, int fd) {
    if (!real_sync[which]) return (int)syscall(which ? SYS_fsync : SYS_fdatasync, fd);
    if (!me || busy) return real_sync[which](fd);
    ++busy;
    uint64_t start = now();
    int rc = real_sync[which](fd), saved = errno;
    me->syncs[which]++; me->syncwall[which] += now() - start;
    if (rc) me->syncerrors[which]++;
    uint64_t pending = 0;
    if (frames_enabled) {
        struct fd_frames *f = file_slot(fd);
        pending = f->pending;
        if (f->remaining) me->parseerrors++;
        f->pending = 0;
    }
    if (pending <= MAX_BATCH) me->batch[pending]++;
    else { me->overflow_batches++; me->overflow_frames += pending; }
    --busy; errno = saved;
    return rc;
}
int fdatasync(int fd) { return observe_sync(0, fd); }
int fsync(int fd) { return observe_sync(1, fd); }

__attribute__((destructor)) static void finish(void) {
    if (output_fd < 0) return;
    dprintf(output_fd, "# P pid cpu_ns monotonic_ns fdatasync fsync datawall syncwall dataerrors syncerrors writes bytes frames writeerrors parseerrors\n");
    dprintf(output_fd, "# L id tid start end cpu_before cpu_after writes bytes frames writewall writeerrors parseerrors unclassified fdatasync fsync datawall syncwall dataerrors syncerrors overflow_batches overflow_frames\n");
    unsigned count = atomic_load_explicit(&lane_count, memory_order_relaxed);
    for (unsigned i = 0; i < count; ++i) {
        struct lane *p = &lanes[i];
        dprintf(output_fd, "L %u %ld %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64
                " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64
                " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64
                " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 " %" PRIu64 "\n",
                i, p->tid, p->start, p->end, p->cpu_before, p->cpu_after,
                p->writes, p->bytes, p->frames, p->writewall, p->writeerrors,
                p->parseerrors, p->unclassified, p->syncs[0], p->syncs[1],
                p->syncwall[0], p->syncwall[1], p->syncerrors[0], p->syncerrors[1],
                p->overflow_batches, p->overflow_frames);
        for (unsigned b = 0; b <= MAX_BATCH; ++b)
            if (p->batch[b]) dprintf(output_fd, "B %u %u %" PRIu64 "\n", i, b, p->batch[b]);
        for (unsigned f = 0; f < p->files; ++f)
            dprintf(output_fd, "F %u %d %" PRIu64 " %" PRIu64 " %" PRIu64 "\n",
                    i, p->fd[f].fd, p->fd[f].frames, p->fd[f].pending, p->fd[f].remaining);
    }
    dprintf(output_fd, "Z %u %u\n", process_marks, count);
    if (close(output_fd)) _exit(128);
}
