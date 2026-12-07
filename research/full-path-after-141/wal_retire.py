"""usage: python3 wal_retire.py BASE_CONSUMER CANDIDATE_CONSUMER EXT4_SCRATCH"""
import csv
import itertools
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

exe = dict(zip("ab", map(lambda p: str(Path(p).resolve()), sys.argv[1:3])))
exe["x"] = exe["a"]
disk = Path(sys.argv[3]).resolve()
w = csv.writer(sys.stdout)
w.writerow("panel history_MiB mode round arm history_B cut_ns writer_ns ack_before_return".split())


def run(arm, phase, db, arg):
    return subprocess.check_output([exe[arm], phase, str(db), str(arg)], text=True).strip()


for panel, cases, orders in [
    ("ab", [1, 16, 128], ["ab", "ba"] * 4),
    ("axb", [128], list(itertools.permutations("axb"))),
]:
    for size in cases:
        for mode in ("write", "sync"):
            for i, order in enumerate(orders):
                for arm in order:
                    with tempfile.TemporaryDirectory(dir=disk) as temp:
                        db = Path(temp) / "db"
                        run("a", "seed", db, size)
                        row = run(arm, "measure", db, mode)
                        run("a" if arm == "b" else "b", "verify", db, size)
                        w.writerow([panel, size, mode, i, arm, *row.split(",")])
                        sys.stdout.flush()


def wait(path, timeout=5):
    deadline = time.monotonic() + timeout
    while not path.exists():
        if time.monotonic() > deadline:
            return False
        time.sleep(.001)
    return True


HOOK = r'''
#define _GNU_SOURCE
#include <unistd.h>
#include <fcntl.h>
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
#include <stdatomic.h>
#include <sys/syscall.h>
static atomic_int gated;
int close(int fd) {
    if (getenv("NAZO_CLOSE_GATE") && !atomic_load(&gated)) {
        char path[64],name[4096];
        snprintf(path,sizeof(path),"/proc/self/fd/%d",fd);
        ssize_t n=readlink(path,name,sizeof(name)-1);
        if (n>0) {
            name[n]=0;
            const char *tail="/state.wal (deleted)";
            if ((size_t)n>=strlen(tail) && !strcmp(name+n-strlen(tail),tail) && !atomic_exchange(&gated,1)) {
                int flag=open("reached",O_CREAT|O_WRONLY,0600);
                if (flag < 0) _exit(92);
                syscall(SYS_close,flag);
                while (access("release",F_OK)) usleep(500);
            }
        }
    }
    return syscall(SYS_close,fd);
}
'''

with tempfile.TemporaryDirectory() as scratch:
    hook = Path(scratch) / "gate.so"
    subprocess.run(["cc", "-O2", "-shared", "-fPIC", "-x", "c", "-", "-o", hook],
                   input=HOOK, text=True, check=True)
    for arm, kill in [("a", False), ("b", False), ("b", True)]:
        for mode in ("write", "sync"):
            with tempfile.TemporaryDirectory(dir=disk) as temp:
                d = Path(temp)
                db = d / "db"
                run("a", "seed", db, 1)
                proc = subprocess.Popen([exe[arm], "gate", db, mode], cwd=d,
                                        env=dict(os.environ, LD_PRELOAD=str(hook), NAZO_CLOSE_GATE="1"))
                try:
                    assert wait(d / "reached") and wait(d / "second_entered")
                    early = wait(d / "acked", .12 if arm == "a" else 5)
                    assert early == (arm == "b") and not (d / "second_done").exists()
                    if kill:
                        proc.kill()
                        assert proc.wait() == -9
                    else:
                        (d / "release").touch()
                        assert proc.wait(5) == 0 and (d / "second_done").exists()
                    run("b" if arm == "a" else "a", "verify-gate", db, mode)
                finally:
                    proc.kill()
                    proc.wait()
