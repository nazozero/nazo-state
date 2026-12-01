#!/usr/bin/env python3
"""Predeclared admission and a continuous one-hour trial on a fresh runner."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import time

here = Path(__file__).resolve().parent

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("candidate", "load", "out"):
        parser.add_argument("--"+flag, type=Path, required=True)
    parser.add_argument("--source", required=True)
    parser.add_argument("--mode", choices=("memory","sync"), required=True)
    parser.add_argument("--data-root", type=Path)
    parser.add_argument("--only-admission", action="store_true")
    args = parser.parse_args()
    if (args.mode == "sync") != bool(args.data_root):
        parser.error("use a unique new --data-root for Sync only")
    args.out.mkdir(parents=True, exist_ok=False)
    if args.data_root:
        args.data_root.mkdir(parents=True, exist_ok=False)
    allowed = sorted(os.sched_getaffinity(0))
    if len(allowed) < 4:
        parser.error("the inherited panel requires four allowed guest CPUs")
    cpus = allowed[:4]
    # The historical host used an observer sharing the available four CPUs.
    os.sched_setaffinity(0, cpus)
    rates = [40000,20000,10000,5000] if args.mode=="memory" else [250,125]
    seconds = 5 if args.mode=="memory" else 30
    sha = {str(f): digest(f) for f in (args.candidate,args.load,here/"hour.py",here/"observe.py",Path(__file__))}
    contract = dict(source=args.source,mode=args.mode,allowed=allowed,process_tree_cpus=cpus,
                    rates=rates,admission_repeats=2,admission_seconds=seconds,duration_seconds=3600,
                    selection="first rate with both independent admissions passing; retain earlier failures; no repeated hour",
                    sha256=sha,argv=sys.argv,uname=platform.uname()._asdict(),utc_epoch=time.time())
    (args.out/"preregistration.json").write_text(json.dumps(contract,indent=2)+"\n")
    def run(label,rate,short):
        target=args.out/label
        cmd=[sys.executable,str(here/"hour.py"),"--candidate",str(args.candidate.resolve()),
             "--load",str(args.load.resolve()),"--mode",args.mode,"--source",args.source,
             "--server-core",str(cpus[0]),"--producer",str(cpus[1]),"--workers",",".join(map(str,cpus[2:])),
             "--rate",str(rate),"--out",str(target.resolve())]
        if short:
            cmd.extend(["--admission-seconds",str(seconds)])
        if args.data_root:
            cmd.extend(["--durable-dir",str((args.data_root/label).resolve())])
        return subprocess.run(cmd).returncode
    for rate in rates:
        statuses=[run(f"admission-{rate}-{rep}",rate,True) for rep in (1,2)]
        if all(s==0 for s in statuses):
            (args.out/"selection.json").write_text(json.dumps(dict(rate=rate,seconds=3600))+"\n")
            return 0 if args.only_admission else run("hour",rate,False)
    return 2

if __name__=="__main__":
    sys.exit(main())
