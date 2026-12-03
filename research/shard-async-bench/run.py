#!/usr/bin/env python3
"""Run each cell in a new process and directory. Output is exclusive."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("exe",type=Path)
parser.add_argument("data",type=Path)
parser.add_argument("output",type=Path)
parser.add_argument("--rounds",type=int,default=5)
args=parser.parse_args()
assert "NAZO_BENCH_OS_ONLY" not in os.environ, "scored runs require the explicit sync checkpoint"
exe=args.exe.resolve()
args.data.mkdir(exist_ok=True,parents=True)
identity=hashlib.sha256(exe.read_bytes()).hexdigest()
env={"kernel":platform.platform(),"cpus":sorted(os.sched_getaffinity(0)),
     "volume":subprocess.check_output(["stat","-f","-c","%T",args.data],text=True).strip(),
     "cpu_model":next((s.split(':',1)[1].strip() for s in Path('/proc/cpuinfo').read_text().splitlines() if s.startswith('model name')),None)}
with args.output.open("x",buffering=1) as out:
    for rnd in range(args.rounds):
        for pi,profile in enumerate(("hot","rotate","sparse","pressure","paced")):
            arms=["default","rotate","snapshot","disabled","memory","write"] if profile!="pressure" else ["rotate","pressure","shared"]
            if profile=="paced":
                arms=["default","rotate","disabled","memory"]
                if rnd >= 3:
                    continue
            for timed in (("yes",) if profile=="paced" else ("no","yes")):
                shift=(rnd+pi+int(timed=="yes"))%len(arms)
                order=arms[shift:]+arms[:shift]
                for arm in order:
                    with tempfile.TemporaryDirectory(dir=args.data) as root:
                        cmd=[str(exe),arm,profile,str(Path(root)/"db"),str(814507+37*rnd),timed]
                        start=time.time_ns()
                        p=subprocess.run(cmd,capture_output=True,text=True,timeout=120)
                        row={"round":rnd,"profile":profile,"arm":arm,"timed":timed,
                             "seed":814507+37*rnd,"order":order.index(arm),"start_ns":start,
                             "elf":identity,"environment":env,"status":p.returncode}
                        if p.returncode:
                            row.update(stdout=p.stdout,stderr=p.stderr)
                        else:
                            row["metrics"]={k:int(v) for k,v in (l.split("\t") for l in p.stdout.splitlines())}
                        out.write(json.dumps(row,separators=(",",":"))+"\n")
                        if p.returncode:
                            raise RuntimeError(str(cmd)+"\n"+p.stderr)
