/* Test-only Linux syscall fault injection, armed by the controlling process. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/socket.h>
#include <unistd.h>

static int inject(const char *operation) {
    const char *path = getenv("NAZO_TEST_ARM");
    if (!path) return 0;
    FILE *file = fopen(path, "r");
    if (!file) return 0;
    char name[20];
    int error, remaining;
    int scanned = fscanf(file, "%19s %d %d", name, &error, &remaining);
    fclose(file);
    if (scanned != 3 || strcmp(operation, name) || remaining < 1) return 0;

    if (remaining == 1) {
        if (unlink(path)) abort();
    } else {
        file = fopen(path, "w");
        if (!file) abort();
        fprintf(file, "%s %d %d", name, error, remaining - 1);
        fclose(file);
    }
    /* Also check that the expected call, errno and count actually fired. */
    file = fopen(getenv("NAZO_TEST_HITS"), "a");
    if (!file) abort();
    fprintf(file, "%s %d\n", name, error);
    fclose(file);
    errno = error;
    return 1;
}

int accept4(int fd, struct sockaddr *addr, socklen_t *len, int flags) {
    static int (*next)(int, struct sockaddr *, socklen_t *, int);
    if (!next) next = dlsym(RTLD_NEXT, "accept4");
    if (inject("accept")) return -1;
    return next(fd, addr, len, flags);
}

int accept(int fd, struct sockaddr *addr, socklen_t *len) {
    static int (*next)(int, struct sockaddr *, socklen_t *);
    if (!next) next = dlsym(RTLD_NEXT, "accept");
    if (inject("accept")) return -1;
    return next(fd, addr, len);
}

int epoll_ctl(int ep, int operation, int fd, struct epoll_event *event) {
    static int (*next)(int, int, int, struct epoll_event *);
    if (!next) next = dlsym(RTLD_NEXT, "epoll_ctl");
    if (operation == EPOLL_CTL_ADD) {
        /* The reactor reserves token 1 for shared wake notifications. */
        if (event->data.u64 == 1 && inject("wake-add")) return -1;
        if (inject("add")) return -1;
    }
    if (operation == EPOLL_CTL_MOD && inject("mod")) return -1;
    return next(ep, operation, fd, event);
}
