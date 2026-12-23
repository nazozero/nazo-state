#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Restrict injection to the armed test child's exact WAL inode. */
static int target(int fd) {
    const char *wal = getenv("NAZO_OWNED_WAL");
    const char *armed = getenv("NAZO_OWNED_ARMED");
    struct stat expected, actual;
    return wal && armed && access(armed, F_OK) == 0 && stat(wal, &expected) == 0 &&
           fstat(fd, &actual) == 0 && expected.st_dev == actual.st_dev && expected.st_ino == actual.st_ino;
}

static void event(const char *text) {
    int out = open(getenv("NAZO_OWNED_EVENTS"), O_WRONLY | O_APPEND | O_CREAT | O_CLOEXEC, 0600);
    if (out < 0 || syscall(SYS_write, out, text, strlen(text)) != (ssize_t)strlen(text)) _exit(107);
    if (close(out) != 0) _exit(108);
}

ssize_t write(int fd, const void *data, size_t len) {
    static uint64_t end, written;
    static int started, cut;
    const size_t header = 20;
    if (target(fd)) {
        const char *mode = getenv("NAZO_OWNED_PHASE");
        if (!started) {
            started = 1;
            if (len < header) _exit(109);
            const unsigned char *bytes = data;
            uint64_t payload = 0;
            for (unsigned i = 0; i < 8; ++i) payload |= (uint64_t)bytes[i] << (8 * i);
            end = header + payload;
            if (strcmp(mode, "enospc-header") == 0) {
                event("header-enospc\n");
                errno = ENOSPC;
                return -1;
            }
        }
        int partial = strcmp(mode, "enospc-partial") == 0 || strcmp(mode, "kill-partial") == 0;
        uint64_t offset = header + (end - header) / 2;
        if (!cut && partial && written < offset && len >= offset - written) {
            size_t part = (size_t)(offset - written);
            ssize_t result = syscall(SYS_write, fd, data, part);
            if (result != (ssize_t)part) _exit(110);
            written += (uint64_t)result;
            cut = 1;
            event("payload-partial\n");
            if (strcmp(mode, "kill-partial") == 0) raise(SIGSTOP);
            return result;
        }
        if (cut && strcmp(mode, "enospc-partial") == 0) {
            event("payload-enospc\n");
            errno = ENOSPC;
            return -1;
        }
        ssize_t result = syscall(SYS_write, fd, data, len);
        if (result > 0) written += (uint64_t)result;
        return result;
    }
    return syscall(SYS_write, fd, data, len);
}

int fdatasync(int fd) {
    int result = (int)syscall(SYS_fdatasync, fd);
    if (result != 0 || !target(fd)) return result;
    const char *mode = getenv("NAZO_OWNED_PHASE");
    event("real-sync-ok\n");
    if (strcmp(mode, "eio-postsync") == 0) {
        event("postsync-eio\n");
        errno = EIO;
        return -1;
    }
    if (strcmp(mode, "kill-postsync") == 0) raise(SIGSTOP);
    return result;
}
