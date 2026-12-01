#!/usr/bin/env python3
"""Run paired serial controls; every raw row is emitted by a fresh process."""
import argparse
import fcntl
import itertools
import json
import os
import platform
import subprocess
import sys
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument("--workdir", type=Path, required=True, help="empty/reusable directory on the device under study")
p.add_argument("--output", type=Path, required=True)
p.add_argument("--cpu", type=int, default=None)
p.add_argument("--rounds", type=int, default=6)
args = p.parse_args()
args.workdir.mkdir(exist_ok=True, parents=True)
if args.cpu is not None:
    os.sched_setaffinity(0,{args.cpu})
script = Path(__file__).with_name("record_control.py")
orders = list(itertools.permutations(("direct","aligned","packed")))
profiles = [(64,128,128,512),(4096,128,128,512),(64,8192,16,512),(64,128,128,8192)]
with args.output.open("x", buffering=1) as output, open("/tmp/nazo-state-round5-timing.lock","a") as lock:
    for round_ in range(args.rounds):
        for profile_num,(width,groups,active,gc) in enumerate(profiles):
            order = orders[(round_+profile_num)%len(orders)]
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for position,kind in enumerate(order):
                    work = args.workdir/f"r{round_}-p{profile_num}-{kind}"
                    cmd = [sys.executable,str(script),"--width",str(width),"--groups",str(groups),
                           "--active",str(active),"--ops","2048","--gc-interval",str(gc),
                           "--seed",str(81+round_),"--kind",kind,"--directory",str(work)]
                    row = json.loads(subprocess.check_output(cmd))
                    row.update(round=round_, position=position)
                    print(json.dumps(row,separators=(",",":")),file=output)
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
