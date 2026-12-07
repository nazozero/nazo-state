"""Compare ownership of follower replies after the same durable group is complete."""
import csv
import hashlib
import io
import math
import os
from pathlib import Path
import random
import re
import shutil
from statistics import median
import subprocess
import sys
import tarfile
import tempfile

REF = "dbfa80008352e31cea75b6faea7345abd93a4205"
ROOT = Path.cwd()
HERE = Path(__file__).resolve().parent
OUT = Path(sys.argv[1]).resolve()
OUT.mkdir(parents=True, exist_ok=True)
mask = ",".join(map(str, sorted(os.sched_getaffinity(0))[:4]))
env = dict(os.environ, CARGO_PROFILE_RELEASE_DEBUG="0", CARGO_INCREMENTAL="0")
arms = ["A", "AA", "K", "R"]
rng = random.Random(138)
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
def run(args, **kw):
    return subprocess.run(args, check=True, **kw)
def table(name, header):
    f = (OUT / name).open("w", buffering=1)
    w = csv.writer(f)
    w.writerow(header.split())
    return f, w
def build(temp, arm):
    tree=temp/arm
    tree.mkdir()
    archive=subprocess.check_output(["git","archive",REF,"Cargo.toml","Cargo.lock","README.md","src","crates","examples","tests"])
    with tarfile.open(fileobj=io.BytesIO(archive)) as t:
        t.extractall(tree, filter="data")
    path=tree/"src/durable/overlap.rs"
    if arm in ["K","R"]:
        patch="reuse-same-release.patch" if arm=="K" else "reuse.patch"
        run(["git","apply",str(HERE/patch)],cwd=tree)
    if arm=="G":
        text=path.read_text()
        point="        let (hash, mut table) = locked;"
        assert text.count(point)==1
        counter='        eprintln!("GROUP {} {}", others.len(), others.iter().map(|w| w.put.frame.capacity()).sum::<usize>());'
        path.write_text(text.replace(point,point+"\n"+counter))
    consumer=(ROOT/"research/encoded-engine/persistence/embedded.rs").read_text()
    widths=[64,16384,65536]
    for width in widths:
        (tree/f"examples/put{width}.rs").write_text(consumer.replace("16384",str(width)).replace("16383",str(width-1)))
    args=["cargo","build","--locked","--release","-p","nazo-state","--features","fixed-clock"]
    for w in widths:
        args.extend(["--example",f"put{w}"])
    run(args,cwd=tree,env=env)
    if arm in ["K","R"]:
        run(["cargo","test","--release","--locked","-p","nazo-state","--features","fixed-clock","--test","sync_overlap","--test","parallel_prefix"],cwd=tree,env=env)
    with (OUT/"identity.txt").open("a") as out:
        print(arm,sha(path),file=out)
        for w in widths:
            exe=tree/f"target/release/examples/put{w}"
            cs=tree/"probe.text"
            run(["objcopy","--dump-section",".text="+str(cs),str(exe)])
            print(arm,w,sha(exe),sha(cs),file=out)
            cs.unlink()

def call(temp, location, arm, width, keys, values):
    with tempfile.TemporaryDirectory(dir=location) as folder:
        exe=temp/("A" if arm=="AA" else arm)/f"target/release/examples/put{width}"
        p=run(["taskset","-c",mask,exe,"puts",Path(folder)/"db","sync","default",keys,values],capture_output=True,text=True,timeout=120)
        fields=p.stdout.strip().split(",")
        assert fields[:2]==["puts","1024"]
        return list(map(int,fields[2:])),p.stderr

def panels(temp):
    output,w=table("windows.csv","medium width keys pattern round position arm ack wall_ns cpu_ns p50_ns p99_ns p999_ns pss_kib rss_high_kib")
    diag,g=table("groups.csv","medium width keys pattern trace group_followers calls sum_frame_capacity max_group_frame_capacity")
    rows=[]
    with output,diag:
        for medium,where in [("runner",temp),("tmpfs",Path("/dev/shm"))]:
            for width,keys,values in [(64,"shared","changing"),(16384,"shared","same"),(16384,"shared","changing"),(16384,"independent","changing"),(65536,"shared","changing")]:
                for trace in range(2):
                    _,log=call(temp,where,"G",width,keys,values)
                    groups={}
                    for n,capacity in re.findall(r"^GROUP (\d+) (\d+)$",log,re.M):
                        groups.setdefault(int(n),[]).append(int(capacity))
                    for n,capacities in sorted(groups.items()):
                        g.writerow([medium,width,keys,values,trace,n,len(capacities),sum(capacities),max(capacities)])
                    if not groups:
                        g.writerow([medium,width,keys,values,trace,-1,0,0,0])
                # Each arm occurs in each execution position twice. A and AA share an executable.
                for block in range(2):
                    order=arms.copy()
                    rng.shuffle(order)
                    for slot in range(4):
                        r=4*block+slot
                        for p,arm in enumerate(order[slot:]+order[:slot]):
                            metrics,_=call(temp,where,arm,width,keys,values)
                            key=(medium,width,keys,values)
                            w.writerow([*key,r,p,arm,1024,*metrics])
                            rows.append((key,r,arm,metrics))
    f,w=table("paired.csv","medium width keys pattern arm metric value median_ratio lower rounds")
    with f:
        for key in sorted({k for k,r,a,m in rows}):
            values={(r,a):m for k,r,a,m in rows if k==key}
            for arm in arms:
                for j,metric in enumerate(("wall_ns","cpu_ns","p50_ns","p99_ns","p999_ns","pss_kib","rss_high_kib")):
                    v=[values[r,arm][j] for r in range(8)]
                    ratios=[v[r]/math.sqrt(values[r,"A"][j]*values[r,"AA"][j]) for r in range(8)]
                    w.writerow([*key,arm,metric,median(v),median(ratios),sum(x<1 for x in ratios),len(v)])
with tempfile.TemporaryDirectory() as td:
    temp=Path(td)
    with (OUT/"identity.txt").open("w") as out:
        for cmd in [["git","rev-parse","HEAD",REF,REF+":src"],["rustc","-Vv"],["df","-PT",temp,"/dev/shm"]]:
            run(cmd,stdout=out)
        print("CPU mask",mask,file=out)
    for arm in ("A","K","R","G"):
        build(temp,arm)
    panels(temp)
