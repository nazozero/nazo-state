"""12 counterbalanced rounds of the original 16 KiB same-key Sync consumer on one hosted Linux device."""
import csv
import hashlib
import io
import itertools
import math
import os
from pathlib import Path
import random
from statistics import median
import struct
import subprocess
import sys
import tarfile
import tempfile
from collections import Counter

BASE="73510f489343fdeea676553da01ef499e09e3566"
FINAL="b8c1a6ee4ffde7a4759fd5a151e344e34ee3af74"
repo=Path.cwd()
out=Path(sys.argv[1]).resolve()
out.mkdir(parents=True,exist_ok=True)
mask=",".join(map(str,sorted(os.sched_getaffinity(0))[:4]))
sys.path.insert(0,str(repo/"research/encoded-engine/persistence"))
from compile_bench import build

def prep(t,arm,sha):
    src=t/arm
    src.mkdir()
    data=subprocess.check_output(["git","archive",sha,"Cargo.toml","Cargo.lock","README.md","src","crates"])
    with tarfile.open(fileobj=io.BytesIO(data)) as arc:
        arc.extractall(src,filter="data")
    subprocess.run(["cargo","build","--release","--locked","-p","nazo-state-server"],cwd=src,check=True)
    exe=t/("probe-"+arm)
    build(repo/"research/encoded-engine/persistence/embedded.rs",exe,src/"target/release",False)
    with (out/"identity.txt").open("a") as f:
        f.write(f"{arm} {sha}\n")
        subprocess.run(["git","ls-tree",sha,"src","crates"],check=True,stdout=f)
        f.write(f"binary SHA-256 {hashlib.sha256(exe.read_bytes()).hexdigest()}\n")
    return exe

def group_histogram(db):
    tickets=[]
    for p in sorted(db.glob("*.proof")):
        b=p.read_bytes()
        for off in range(0,len(b)-44,45):
            if b[off+44]==0:
                break
            assert b[off+44]==165
            tickets.append(struct.unpack_from("<Q",b,off+8)[0])
    tickets.sort()
    assert tickets[0]==1 and tickets[-1]==1025 and len(set(tickets))==len(tickets)
    # Measure the ticket span between successive durable certificates. This fixture
    # serializes one key and has at most four simultaneously outstanding puts. A
    # span of k covers k tickets; it does not identify queue membership or lock waits.
    delta=[b-a for a,b in zip(tickets,tickets[1:])]
    assert sum(delta)==1024 and min(delta)>=1 and max(delta)<=4
    return Counter(delta)

def launch(db,exe,pattern):
    args=["taskset","-c",mask,exe,"puts",db,"sync","default","shared",pattern]
    data=subprocess.check_output(args,text=True,timeout=120).strip().split(",")
    assert data[:2]==["puts","1024"]
    groups=group_histogram(db)
    return list(map(int,data[2:]))+[sum(groups.values())]+[groups[i] for i in range(1,5)]

with tempfile.TemporaryDirectory() as td:
    root=Path(td)
    with (out/"identity.txt").open("w") as f:
        print("CPUs "+mask,file=f)
        subprocess.run(["uname","-a"],stdout=f,check=True)
        subprocess.run(["df","-PT",root],stdout=f,check=True)
        subprocess.run(["rustc","-Vv"],stdout=f,check=True)
    bins={"A":prep(root,"A",BASE),"B":prep(root,"B",FINAL)}
    bins["AA"]=bins["A"]
    names=["wall_ns","cpu_ns","p50_ns","p99_ns","p999_ns","pss_kib","rss_high_kib","proofs","groups1","groups2","groups3","groups4"]
    samples={}
    with (out/"rounds.csv").open("w",buffering=1) as f:
        w=csv.writer(f)
        w.writerow(["round","position","pattern","arm","ack",*names])
        for block in range(2):
            rng=random.Random(138+block)
            orders={}
            for pat in ("same","changing"):
                orders[pat]=list(itertools.permutations(["A","AA","B"]))
                rng.shuffle(orders[pat])
            for i in range(6):
                r=block*6+i
                for pat in (["changing","same"] if r%2 else ["same","changing"]):
                    for pos,arm in enumerate(orders[pat][i]):
                        with tempfile.TemporaryDirectory(dir=root) as sample:
                            metrics=launch(Path(sample)/"db",bins[arm],pat)
                        samples[pat,r,arm]=metrics
                        w.writerow([r,pos,pat,arm,1024,*metrics])
    with (out/"paired.csv").open("w") as f:
        w=csv.writer(f);w.writerow(["pattern","metric","A","AA","B","B_over_geo","B_above_both","B_below_both","AA_over_A","min_B_ratio","max_B_ratio"])
        for pat in ("same","changing"):
            for idx,metric in enumerate(names):
                vals={a:[samples[pat,r,a][idx] for r in range(12)] for a in bins}
                abc=list(zip(vals["A"],vals["AA"],vals["B"]))
                ratios=[b/math.sqrt(a*c) for a,c,b in abc if a>0 and c>0]
                controls=[c/a for a,c,b in abc if a>0]
                w.writerow([pat,metric,*[median(vals[a]) for a in ("A","AA","B")],median(ratios) if ratios else "",sum(b>max(a,c) for a,c,b in abc),sum(b<min(a,c) for a,c,b in abc),median(controls) if controls else "",min(ratios,default=""),max(ratios,default="")])
