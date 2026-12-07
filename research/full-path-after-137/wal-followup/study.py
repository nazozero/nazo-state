"""Run from the repository root on a dedicated Linux runner with Rust 1.100.
Usage: python3 research/full-path-after-137/wal-followup/study.py OUTPUT
"""
import csv
import hashlib
import math
import os
from pathlib import Path
import platform
import random
import shutil
from statistics import median
import struct
import subprocess
import sys
import tarfile
import tempfile
import zlib

HERE = Path(__file__).resolve().parent
ROOT = Path.cwd()
REF = "dbfa80008352e31cea75b6faea7345abd93a4205"
OUT = Path(sys.argv[1]).resolve()
OUT.mkdir(exist_ok=True, parents=True)
MASK = sorted(os.sched_getaffinity(0))[:4]
ARMS = ["A", "AA", "C", "V", "CV"]
RNG = random.Random(138)
RESULTS = []

def run(args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()

def ordered(rounds):
    orders = []
    for _ in range(0, rounds, len(ARMS)):
        labels = ARMS.copy()
        RNG.shuffle(labels)
        orders.extend(labels[k:] + labels[:k] for k in range(len(labels)))
    return orders[:rounds]

def table(name, columns):
    f = (OUT / name).open("w", buffering=1)
    w = csv.DictWriter(f, columns)
    w.writeheader()
    return f, w

def probe(arm, name, *args, single=False):
    binary = work / ("A" if arm == "AA" else arm) / "target/release/examples" / name
    mask = MASK[:1] if single else MASK
    return run(["taskset", "-c", ",".join(map(str, mask)), binary, *map(str, args)])

def measure(w, group, shape, order, arm, index, r, metrics):
    row = dict(panel=group, shape=shape, round=r, order=index, arm=arm, **metrics)
    w.writerow(row)
    RESULTS.append(row)

def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def build():
    with tarfile.open(HERE.parent / "receipts/durability.tar.gz") as archive:
        targets = [m for m in archive.getmembers() if m.isfile() and Path(m.name).name == "recover.rs"]
        member = min(targets, key=lambda m: len(m.name))
        recover = archive.extractfile(member).read()
    embedded = (ROOT / "research/encoded-engine/persistence/embedded.rs").read_text()
    with (OUT / "identities.txt").open("w", buffering=1) as identities:
        print(run(["git","rev-parse","HEAD",REF,REF+":src",REF+":crates"]), file=identities)
        print(run(["rustc","-Vv"]), run(["cargo","-V"]), platform.platform(), MASK, file=identities)
        print(run(["df","-PT",work,"/dev/shm"]),file=identities)
        for arm, changes in {"A":[], "C":["chain"], "V":["verify"], "CV":["chain","verify"]}.items():
            tree = work / arm
            tree.mkdir()
            blob = tree / "source.tar"
            with blob.open("wb") as out:
                subprocess.run(["git","archive",REF,"Cargo.lock","Cargo.toml","README.md","src","crates","examples"], stdout=out,check=True)
            with tarfile.open(blob) as archive:
                archive.extractall(tree, filter="data")
            blob.unlink()
            for change in changes:
                run(["git","apply",str(HERE / (change+".patch"))],cwd=tree)
            print(arm, "src/prefix.rs", digest(tree/"src/prefix.rs"),file=identities)
            examples = tree / "examples"
            (examples/"wal_recover.rs").write_bytes(recover)
            (examples/"wal_update.rs").write_text(embedded)
            short = embedded.replace("16384", "64").replace("16383", "63")
            assert short != embedded
            (examples/"wal_update_small.rs").write_text(short)
            cmd = ["cargo","build","--release","--locked","-p","nazo-state","--features","fixed-clock"]
            for example in ("wal_recover","wal_update","wal_update_small"):
                cmd.extend(["--example",example])
            subprocess.run(cmd,cwd=tree,check=True,env={**os.environ,"CARGO_PROFILE_RELEASE_DEBUG":"0","CARGO_INCREMENTAL":"0"})
            for name in ("wal_recover","wal_update","wal_update_small"):
                exe=tree/"target/release/examples"/name
                section=tree/(name+".text")
                run(["objcopy","--dump-section",".text="+str(section),str(exe)])
                print(arm,name,digest(exe),digest(section),file=identities)
                section.unlink()
            if arm == "A":
                (OUT/"driver").mkdir(exist_ok=True)
                for name in ("wal_recover","wal_update","wal_update_small"):
                    shutil.copyfile(examples/(name+".rs"),OUT/"driver"/(name+".rs"))

def mutate(path, mode, field):
    if field=="snapshot-kind":
        p=path/"state.wal"; b=bytearray(p.read_bytes()); b[16]^=1; p.write_bytes(b)
        return
    p=next(p for p in sorted(path.glob("*."+mode)) if p.stat().st_size)
    b=bytearray(p.read_bytes())
    offset={"generation":0,"sequence":8,"length":16,"complement":24,"payload-crc":32,"prior":36,"checksum":40,"seal":44}[field]
    b[offset]^=1
    if field not in {"checksum","seal"}:
        struct.pack_into("<I",b,40,zlib.crc32(b[:40],0 if mode=="data" else 5))
    p.write_bytes(b)

def media_checks():
    f,w=table("media.csv","producer opener shape field expect unchanged".split())
    real=[a for a in ARMS if a!="AA"]
    with f, tempfile.TemporaryDirectory(dir="/dev/shm") as root:
        root=Path(root)
        for producer in real:
            seed=root/producer
            probe(producer,"wal_recover","seed",seed,64,1)
            for opener in real:
                probe(opener,"wal_recover","verify",seed,64,1)
                w.writerow(dict(producer=producer,opener=opener,shape="single-lane",field="valid",expect="accept",unchanged=""))
        for mode in ("data","proof"):
            for field in ("generation","sequence","length","complement","payload-crc","prior","checksum","seal","snapshot-kind"):
                if mode=="proof" and field=="snapshot-kind":
                    continue
                expect="verify" if mode=="proof" and field=="prior" else "reject"
                for arm in real:
                    target=root/"case"
                    shutil.copytree(root/"A",target)
                    mutate(target,mode,field)
                    before={p.name:digest(p) for p in target.iterdir() if p.is_file()}
                    probe(arm,"wal_recover",expect,target,64,1)
                    after={p.name:digest(p) for p in target.iterdir() if p.is_file()}
                    assert before==after
                    w.writerow(dict(producer="A",opener=arm,shape=mode,field=field,expect=expect,unchanged=True))
                    shutil.rmtree(target)

def panels():
    columns="panel shape round order arm wall_ns cpu_ns p99_ns p999_ns pss_kib rss_high_kib".split()
    f,w=table("windows.csv",columns)
    with f:
        for n,workers in ((0,1),(128,1),(32768,1),(16384,4),(131072,1)):
            with tempfile.TemporaryDirectory(dir="/dev/shm") as td, tempfile.TemporaryDirectory(dir=work) as dest:
                seed=Path(td)/"db"
                sample=Path(dest)/"db"
                probe("A","wal_recover","seed",seed,n,workers)
                shutil.copytree(seed,sample)
                for r,order in enumerate(ordered(10)):
                    for i,arm in enumerate(order):
                        wall,cpu,rss,pss=map(int,probe(arm,"wal_recover","verify",sample,n,workers,single=True).split(","))
                        measure(w,"reopen",f"{n}x{workers}",order,arm,i,r,dict(wall_ns=wall,cpu_ns=cpu,rss_high_kib=rss,pss_kib=pss))
        for mode,width,keys,pattern in [
            ("write-extent",64,"independent","changing"),("write-legacy",64,"independent","changing"),
            ("sync",64,"shared","changing"),
            ("sync",16384,"shared","same"),("sync",16384,"shared","changing"),
            ("sync",16384,"independent","changing")
        ]:
            for r,order in enumerate(ordered(5)):
                for i,arm in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=work) as target:
                        db=Path(target)/"db"
                        if mode=="write-extent":
                            probe("A","wal_recover","seed",db,0,1)
                        workload_mode="write" if mode.startswith("write-") else mode
                        output=probe(arm, "wal_update_small" if width==64 else "wal_update", "puts",db,workload_mode,"default",keys,pattern).split(",")
                        assert bool(list(db.glob("*.data")))==(mode!="write-legacy"),(mode,sorted(p.name for p in db.iterdir()))
                        assert output[:2]==["puts","1024"]
                        wall,cpu,_,p99,p999,pss,rss=map(int,output[2:])
                        measure(w,mode,f"{width}-{keys}-{pattern}",order,arm,i,r,dict(wall_ns=wall,cpu_ns=cpu,p99_ns=p99,p999_ns=p999,pss_kib=pss,rss_high_kib=rss))

def reduce_results():
    f,w=table("paired.csv","panel shape arm metric value median_ratio lower rounds".split())
    with f:
        for panel,shape in sorted({(r["panel"],r["shape"]) for r in RESULTS}):
            sample={(r["round"],r["arm"]):r for r in RESULTS if r["panel"]==panel and r["shape"]==shape}
            rounds=sorted({r for r,a in sample})
            for arm in ARMS:
                for metric in ("wall_ns","cpu_ns","p99_ns","p999_ns","pss_kib","rss_high_kib"):
                    if metric not in sample[0,arm]:
                        continue
                    ratios=[sample[r,arm][metric]/math.sqrt(sample[r,"A"][metric]*sample[r,"AA"][metric]) for r in rounds]
                    vals=[sample[r,arm][metric] for r in rounds]
                    w.writerow(dict(panel=panel,shape=shape,arm=arm,metric=metric,value=median(vals),median_ratio=median(ratios),lower=sum(v<1 for v in ratios),rounds=len(vals)))
with tempfile.TemporaryDirectory() as temp:
    work=Path(temp)
    build()
    media_checks()
    panels()
    reduce_results()
