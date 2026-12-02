#define _GNU_SOURCE
#include <errno.h>
#include <inttypes.h>
#include <linux/perf_event.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <unistd.h>

int main(void) {
    struct perf_event_attr attr = {
        .type = PERF_TYPE_HARDWARE,
        .size = sizeof(attr),
        .config = PERF_COUNT_HW_CPU_CYCLES,
        .disabled = 1,
        .exclude_kernel = 1,
        .exclude_hv = 1,
    };
    int fd = syscall(SYS_perf_event_open, &attr, 0, -1, -1, 0);
    if (fd < 0) {
        printf("userspace hardware CPU cycles: errno=%d %s\n", errno, strerror(errno));
        return 0;
    }
    if (ioctl(fd, PERF_EVENT_IOC_ENABLE, 0) != 0) {
        perror("PERF_EVENT_IOC_ENABLE");
        return 1;
    }
    volatile uint64_t n = 1;
    for (uint64_t i = 0; i < 100000; i++)
        n = n * 31 + i;
    if (ioctl(fd, PERF_EVENT_IOC_DISABLE, 0) != 0) {
        perror("PERF_EVENT_IOC_DISABLE");
        return 1;
    }
    uint64_t cycles = 0;
    if (read(fd, &cycles, sizeof(cycles)) != sizeof(cycles)) {
        perror("read");
        return 1;
    }
    printf("userspace hardware CPU cycles=%" PRIu64 " check=%" PRIu64 "\n", cycles, n);
    close(fd);
    return 0;
}
