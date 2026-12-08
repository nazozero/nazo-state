"""Usage: python3 typed_windows.py BASELINE CANDIDATE DISK_DIR OUT.csv [rounds]."""
import csv
import hashlib
import itertools
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

before, after, disk, output = map(lambda s: Path(s).resolve(), sys.argv[1:5])
rounds = int(sys.argv[5]) if len(sys.argv) > 5 else 6
assert 1 <= rounds <= 6
assert hashlib.sha256(before.read_bytes()).digest() != hashlib.sha256(after.read_bytes()).digest()
disk.mkdir(parents=True, exist_ok=True)
# Same CLOCK_MONOTONIC as the consumer. Record entry/exit around the real syscall.
shim = r"""
#define _GNU_SOURCE
#include <stdint.h>
#include <stdatomic.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <time.h>
#include <stdlib.h>
#include <stdio.h>
#include <errno.h>
static _Atomic unsigned count;
static uint64_t times[16384][2];
static uint64_t now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC,&t);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
int fdatasync(int fd) {
    uint64_t a = now();
    int r = syscall(SYS_fdatasync,fd), saved = errno;
    uint64_t b = now();
    unsigned i = atomic_fetch_add(&count,1);
    if (i >= 16384) _exit(125);
    times[i][0] = a; times[i][1] = b;
    errno = saved;
    return r;
}
__attribute__((destructor)) static void dump(void) {
    FILE *out = fopen(getenv("NAZO_TYPED_FLUSH"),"wb");
    if (!out || fwrite(times,sizeof(times[0]),count,out) != count || fclose(out)) _exit(126);
}
"""
cases = [
    ('sync','inline','hot',4,160,8),
    ('sync','inline','hot',4,2048,8),
    ('sync','inline','hot',4,80,16384),
    ('sync','inline','hot',1,160,8),
    ('sync','inline','partition',4,160,8),
    ('sync','vec','hot',4,120,8),
    ('sync','borrowed','hot',4,120,8),
    ('extent','inline','hot',4,120,8),
    ('extent','inline','hot',4,80,16384),
    ('write','inline','hot',4,500,8),
    ('memory','inline','hot',1,500000,8),
    ('memory','inline','hot',2,180000,8),
    ('memory','inline','hot',1,12000,16384),
    ('counter','-','-',2,160000,8),
    ('million','-','-',1,240000,8)
]
if os.environ.get('TYPED_ATTRIBUTION') == '1':
    cases = [c for c in cases if c[0]=='sync' and (c[1]=='borrowed' or (c[1]=='inline' and c[3]==4))]
with tempfile.TemporaryDirectory() as build, open(output,'w',newline='',buffering=1) as out:
    build = Path(build)
    src = build/'trace.c'
    src.write_text(shim)
    so = build/'trace.so'
    subprocess.run(['cc','-O2','-shared','-fPIC',src,'-o',so],check=True)
    writer = csv.writer(out)
    writer.writerow('round arm mode repr geometry threads calls_per_thread width rate cpu_ns p99_ns p999_ns fdatasync wal_bytes'.split())
    for i,order in enumerate(itertools.islice(itertools.permutations('AXB'),rounds)):
        for case in cases[::1 if i % 2 == 0 else -1]:
            for arm in order:
                with tempfile.TemporaryDirectory(dir=disk) as path:
                    trace = build/'trace.bin'
                    env = dict(os.environ)
                    if case[0] in ('sync','extent'):
                        trace.unlink(missing_ok=True)
                        env.update(LD_PRELOAD=str(so),NAZO_TYPED_FLUSH=str(trace))
                    run = subprocess.run([after if arm=='B' else before,*map(str,case),path],
                                         env=env,text=True,stdout=subprocess.PIPE,check=True)
                    rate,cpu,p99,p999,start,end,wal = run.stdout.strip().split(',')
                    flushes = 0
                    if case[0] in ('sync','extent'):
                        flushes = sum(int(start)<=a<=b<=int(end) for a,b in
                                      struct.iter_unpack('=QQ',trace.read_bytes()))
                    writer.writerow([i,arm,*case,rate,cpu,p99,p999,flushes,wal])
