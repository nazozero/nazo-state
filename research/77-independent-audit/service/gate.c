/* Linux test fixture. Observe a blocked sender and explicitly gate one real data sync. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <sys/epoll.h>
#include <sys/syscall.h>
#include <unistd.h>

static void touch_marker(const char *name) {
    if (name != NULL) {
        int fd = open(name, O_CREAT | O_WRONLY | O_CLOEXEC, 0600);
        if (fd >= 0) close(fd);
    }
}

int fdatasync(int fd) {
    const char *arm = getenv("V42_ARM");
    if (arm != NULL && unlink(arm) == 0) {
        touch_marker(getenv("V42_ENTER"));
        const char *release = getenv("V42_RELEASE");
        for (int step = 0; step < 10000 && access(release, F_OK) != 0; ++step) {
            usleep(1000);
        }
        if (access(release, F_OK) != 0) {
            errno = ETIMEDOUT;
            return -1;
        }
        int rc = syscall(SYS_fdatasync, fd);
        if (rc == 0) touch_marker(getenv("V42_SYNC_OK"));
        return rc;
    }
    return syscall(SYS_fdatasync, fd);
}

int epoll_ctl(int epfd, int op, int fd, struct epoll_event *event) {
    int rc = syscall(SYS_epoll_ctl, epfd, op, fd, event);
    if (rc == 0 && op == EPOLL_CTL_MOD && event && (event->events & EPOLLOUT)) {
        touch_marker(getenv("V42_BLOCKED"));
    }
    return rc;
}
