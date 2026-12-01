#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <malloc.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/epoll.h>
#include <time.h>
#include <unistd.h>

/* Signal handlers set flags. Allocator queries run in the reactor thread,
   outside the allocator and outside the signal handler at an epoll boundary. */
static volatile sig_atomic_t request;
static int log_fd = -1;
static int (*next_wait)(int, struct epoll_event *, int, int);
static void mark(int sig) { request = sig; }

__attribute__((constructor)) static void init_probe(void) {
    next_wait = dlsym(RTLD_NEXT, "epoll_wait");
    const char *path = getenv("NAZO_LIFECYCLE_LOG");
    if (path == NULL || next_wait == NULL) _exit(90);
    log_fd = open(path, O_WRONLY | O_APPEND | O_CREAT | O_CLOEXEC, 0600);
    if (log_fd < 0) _exit(91);
    struct sigaction action = {.sa_handler = mark};
    sigemptyset(&action.sa_mask);
    if (sigaction(SIGUSR1, &action, NULL) || sigaction(SIGUSR2, &action, NULL)) _exit(92);
}

static void record(void) {
    int sig = request;
    if (!sig) return;
    request = 0;
    int saved = errno;
    struct timespec begin, end;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &begin);
    int trimmed = sig == SIGUSR1 ? malloc_trim(0) : -1;
    struct mallinfo2 m = mallinfo2();
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &end);
    long elapsed_ns = (end.tv_sec - begin.tv_sec) * 1000000000L + end.tv_nsec - begin.tv_nsec;
    char line[320];
    int n = snprintf(line, sizeof line, "%d %zu %zu %zu %zu %zu %ld\n",
                     trimmed, m.arena, m.uordblks, m.fordblks, m.hblkhd, m.keepcost, elapsed_ns);
    if (n < 1 || n >= (int)sizeof line || write(log_fd, line, n) != n) _exit(93);
    errno = saved;
}

int epoll_wait(int epfd, struct epoll_event *events, int maxevents, int timeout) {
    record();
    int result = next_wait(epfd, events, maxevents, timeout);
    record();
    return result;
}
