#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

/* Test process only. Select explicit publication boundaries by private DB path. */
static int root_ready, root_renamed;
static int fail(const char *stage) {
    const char *target = getenv("EPOCH_FAULT");
    if (target && !strcmp(target,stage)) {
        fprintf(stderr,"fault=%s\n",stage);
        errno=EIO;
        return 1;
    }
    return 0;
}
int fsync(int fd) {
    int (*real_fsync)(int) = dlsym(RTLD_NEXT,"fsync");
    char fdpath[64], dest[4096];
    snprintf(fdpath,sizeof(fdpath),"/proc/self/fd/%d",fd);
    ssize_t n=readlink(fdpath,dest,sizeof(dest)-1);
    const char *dir=getenv("EPOCH_DIR");
    if (n >= 0 && dir) {
        dest[n]=0;
        size_t prefix=strlen(dir);
        if (!strncmp(dest,dir,prefix) && dest[prefix]=='/') {
            const char *name=dest+prefix+1;
            if (!strcmp(name,"epoch.root.next")) {
                root_ready=1;
                if (fail("root-file-sync")) return -1;
            } else if (!strncmp(name,"epoch.",6) && fail("data-file-sync")) return -1;
        } else if (!strcmp(dest,dir) && root_ready) {
            if (fail(root_renamed ? "directory-post-rename-sync":"directory-pre-rename-sync")) return -1;
        }
    }
    return real_fsync(fd);
}
int rename(const char *from, const char *to) {
    int (*real_rename)(const char*, const char*)=dlsym(RTLD_NEXT,"rename");
    if (root_ready && fail("root-rename")) return -1;
    int rc=real_rename(from,to);
    if (rc == 0 && root_ready) root_renamed=1;
    return rc;
}
