#!/usr/bin/env python3
"""Run paired strict Sync trials, AB/BA. Point --volume at the target filesystem."""
import argparse, csv, json, os, subprocess, sys, tempfile
from pathlib import Path
here=Path(__file__).resolve().parents[1]
p=argparse.ArgumentParser()
p.add_argument("--volume",type=Path,required=True)
p.add_argument("--rounds",type=int,default=4)
p.add_argument("--steps",type=int,default=512)
p.add_argument("--target-dir",type=Path)
args=p.parse_args()
args.volume.mkdir(parents=True,exist_ok=True)

def build(feature, target):
    command=["cargo","test","--release","--lib","--no-run","--message-format=json","--target-dir",str(target)]
    if feature:command.extend(["--features","group-sync"])
    proc=subprocess.run(command,cwd=here,check=True,stdout=subprocess.PIPE,text=True)
    bins=[j["executable"] for line in proc.stdout.splitlines() if (j:=json.loads(line)).get("executable")]
    return bins[-1]

with tempfile.TemporaryDirectory() as temp:
    target=args.target_dir or Path(temp)
    binary={f:build(f,target) for f in [False,True]}
    out=csv.writer(sys.stdout)
    out.writerow(["round","variant","threads","keys","calls","elapsed_ns","p99_ns","fsync_calls"])
    for r in range(args.rounds):
        for n,separate in [(1,True),(4,True),(4,False)]:
            for f in ([False,True] if r%2==0 else [True,False]):
                with tempfile.TemporaryDirectory(dir=args.volume) as d:
                    env=dict(os.environ,NAZO_GROUP_DIR=d,NAZO_GROUP_KEYS="separate" if separate else "hot",NAZO_GROUP_THREADS=str(n),NAZO_GROUP_STEPS=str(args.steps))
                    proc=subprocess.run([binary[f],"sync_study::compare_sync","--ignored","--exact","--nocapture"],check=True,capture_output=True,text=True,env=env)
                    data=next(s.split("SYNC_CSV,")[1].split(",") for s in proc.stdout.splitlines() if "SYNC_CSV," in s)
                    out.writerow([r,"group" if f else "serial",*data]);sys.stdout.flush()
