"""taskset -c 2,3 python3 close_cost.py BASE_WAL_CONSUMER CANDIDATE EXT4_SCRATCH"""
import csv
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HOOK = r'''
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <stdio.h>
#include <errno.h>
static long long ns(clockid_t c){struct timespec t;clock_gettime(c,&t);return (long long)t.tv_sec*1000000000+t.tv_nsec;}
int close(int fd) {
 static int (*real)(int);
 if(!real)real=dlsym(RTLD_NEXT,"close");
 char p[64],name[4096]; snprintf(p,sizeof p,"/proc/self/fd/%d",fd);
 int saved=errno; ssize_t n=readlink(p,name,sizeof(name)-1);
 const char *suffix="/state.wal (deleted)";
 if(n<0 || n<(ssize_t)strlen(suffix) || memcmp(name+n-strlen(suffix),suffix,strlen(suffix))){errno=saved;return real(fd);}
 struct stat st; if(fstat(fd,&st))_exit(88);
 long long start=ns(CLOCK_MONOTONIC),cpu=ns(CLOCK_THREAD_CPUTIME_ID);
 errno=saved; int r=real(fd);saved=errno; cpu=ns(CLOCK_THREAD_CPUTIME_ID)-cpu;
 long long span=ns(CLOCK_MONOTONIC)-start;
 dprintf(2,"%lu,%lu,%lld,%lld,%lld,%lld\n",(unsigned long)st.st_ino,(unsigned long)st.st_nlink,(long long)st.st_size,(long long)st.st_blocks*512,span,cpu);
 errno=saved;return r;
}
'''
base, candidate, disk = map(lambda p: Path(p).resolve(), sys.argv[1:])
writer = csv.writer(sys.stdout)
writer.writerow('round arm MiB mode ino nlink len allocated close_wall_ns close_cpu_ns'.split())
with tempfile.TemporaryDirectory() as tool:
    probe = Path(tool) / 'close.so'
    subprocess.run(['cc', '-O2', '-shared', '-fPIC', '-x', 'c', '-', '-ldl', '-o', probe],
                   input=HOOK, text=True, check=True)
    for i in range(4):
        for size in ([1, 16, 128] if i % 2 == 0 else [128, 16, 1]):
            for mode in ('sync', 'write'):
                for arm in ('ab' if i % 2 == 0 else 'ba'):
                    binary, other = (base, candidate) if arm == 'a' else (candidate, base)
                    with tempfile.TemporaryDirectory(dir=disk) as work:
                        db = Path(work) / 'db'
                        subprocess.run([base, 'seed', db, str(size)], check=True)
                        r = subprocess.run([binary, 'measure', db, mode], check=True, text=True,
                                           capture_output=True, env=dict(os.environ, LD_PRELOAD=str(probe)))
                        fields = r.stderr.strip().split(',')
                        assert len(fields) == 6 and fields[1] == '0'
                        subprocess.run([other, 'verify', db, str(size)], check=True)
                        writer.writerow([i, arm, size, mode, *fields])
                        sys.stdout.flush()
