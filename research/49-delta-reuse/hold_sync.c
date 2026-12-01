#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <sys/syscall.h>
#include <unistd.h>

/* One thread arms its next fdatasync. All other callers issue the real syscall. */
static _Thread_local int mode;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static int paused, released, entered, completed_while_paused;

void hold_reset(void) {
    pthread_mutex_lock(&lock);
    paused = released = entered = completed_while_paused = 0;
    pthread_mutex_unlock(&lock);
}

void hold_arm(int fail_with_eio) {
    mode = fail_with_eio ? 1 : 2;
}

int hold_paused(void) {
    pthread_mutex_lock(&lock);
    int result = paused;
    pthread_mutex_unlock(&lock);
    return result;
}

int hold_entries(void) {
    pthread_mutex_lock(&lock);
    int result = entered;
    pthread_mutex_unlock(&lock);
    return result;
}

int hold_other_successes(void) {
    pthread_mutex_lock(&lock);
    int result = completed_while_paused;
    pthread_mutex_unlock(&lock);
    return result;
}

void hold_release(void) {
    pthread_mutex_lock(&lock);
    released = 1;
    pthread_cond_broadcast(&changed);
    pthread_mutex_unlock(&lock);
}

int fdatasync(int fd) {
    int action = mode;
    mode = 0;
    if (action) {
        pthread_mutex_lock(&lock);
        ++entered;
        paused = 1;
        pthread_cond_broadcast(&changed);
        while (!released)
            pthread_cond_wait(&changed, &lock);
        paused = 0;
        pthread_mutex_unlock(&lock);
        if (action == 1) {
            errno = EIO;
            return -1;
        }
    }
    int result = syscall(SYS_fdatasync, fd);
    if (!action && result == 0) {
        pthread_mutex_lock(&lock);
        if (paused && !released)
            ++completed_while_paused;
        pthread_mutex_unlock(&lock);
    }
    return result;
}
