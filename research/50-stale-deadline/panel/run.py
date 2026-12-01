"""Paired serial execution. Linux wait4 accounts for the complete child including exit."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("baseline", type=Path)
parser.add_argument("candidate", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("--reps", type=int, default=4)
parser.add_argument("--keys", type=int, default=131072)
parser.add_argument("--ops", type=int, default=262144)
parser.add_argument("--workers", default="1,4")
parser.add_argument("--modes", default="read,write,mix,ttl-mix,renew,cancel-rearm,dynamic,future,stale-renew,stale-cancel,sparse,burst,stagger,far-majority")
args = parser.parse_args()
exes = {"baseline": args.baseline.resolve(), "candidate": args.candidate.resolve()}
digests = {k: hashlib.sha256(p.read_bytes()).hexdigest() for k,p in exes.items()}
assert args.reps>0
rows = [(mode, int(w)) for mode in args.modes.split(",") for w in args.workers.split(",")]
with args.output.open("x", buffering=1) as log:
    for rep in range(args.reps):
        order = rows.copy()
        random.Random(501312 + rep).shuffle(order)
        for mode, workers in order:
            idx = rows.index((mode, workers))
            labels = list(exes)
            if (idx + rep) % 2: labels.reverse()
            for label in labels:
                seed = 5000 + rep
                cmd = [str(exes[label]), mode, str(workers), str(args.keys), str(args.ops), str(seed)]
                with tempfile.TemporaryFile() as stdout:
                    start = time.monotonic_ns()
                    child = subprocess.Popen(cmd, stdout=stdout)
                    _, status, ru = os.wait4(child.pid, 0)
                    child.returncode = os.waitstatus_to_exitcode(status)
                    wall = time.monotonic_ns() - start
                    stdout.seek(0)
                    if child.returncode:
                        rec = dict(variant=label,rep=rep,mode=mode,workers=workers,returncode=child.returncode)
                        print(json.dumps(rec),file=log)
                        raise SystemExit(f"{cmd} exited {child.returncode}")
                    row = json.load(stdout)
                row.update(variant=label,rep=rep,elf_sha256=digests[label],
                           proc_user_us=round(ru.ru_utime*1e6),proc_sys_us=round(ru.ru_stime*1e6),
                           proc_wall_ns=wall,peak_rss_kib=ru.ru_maxrss,
                           voluntary_switches=ru.ru_nvcsw,involuntary_switches=ru.ru_nivcsw,
                           allowed_cpus=sorted(os.sched_getaffinity(0)))
                print(json.dumps(row, separators=(",",":")),file=log)
