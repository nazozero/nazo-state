#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

static _Atomic int active;
static _Atomic uint64_t data_calls, metadata_calls, errors;
static const char *receipt;

static void mark(int signal)
{
    uint64_t counts[3] = {0, 0, 0};
    if (signal == SIGRTMIN + 6) {
        atomic_store(&data_calls, 0);
        atomic_store(&metadata_calls, 0);
        atomic_store(&errors, 0);
        atomic_store(&active, 1);
    } else {
        atomic_store(&active, 0);
        counts[0] = atomic_load(&data_calls);
        counts[1] = atomic_load(&metadata_calls);
        counts[2] = atomic_load(&errors);
    }
    int fd = open(receipt, O_WRONLY | O_CREAT | O_EXCL, 0600);
    if (fd >= 0) {
        ssize_t n = write(fd, counts, sizeof counts);
        (void)n;
        close(fd);
    }
}

__attribute__((constructor))
static void install(void)
{
    const char *path = getenv("NAZO_ATOMIC_SYNC_RECEIPT");
    if (!path)
        return;
    receipt = strdup(path);
    if (!receipt)
        _exit(89);
    struct sigaction handler = {.sa_handler = mark, .sa_flags = SA_RESTART};
    sigemptyset(&handler.sa_mask);
    if (sigaction(SIGRTMIN + 6, &handler, NULL) || sigaction(SIGRTMIN + 7, &handler, NULL))
        _exit(90);
}

static int counted_sync(int fd, long number, _Atomic uint64_t *counter)
{
    int entered = atomic_load(&active);
    if (entered)
        atomic_fetch_add(counter, 1);
    int result = syscall(number, fd);
    if (entered && result < 0)
        atomic_fetch_add(&errors, 1);
    return result;
}

int fdatasync(int fd)
{
    return counted_sync(fd, SYS_fdatasync, &data_calls);
}

int fsync(int fd)
{
    return counted_sync(fd, SYS_fsync, &metadata_calls);
}

