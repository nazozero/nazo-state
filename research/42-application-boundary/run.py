"""Run matched Rust public-API controls. Usage: python3 run.py ELF OUTPUT [options]."""
import argparse
import csv
import fcntl
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import random
import subprocess

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("elf", type=Path)
p.add_argument("output", type=Path)
p.add_argument("--workers", default="2,3,4,5")
p.add_argument("--aux", type=int, default=0)
p.add_argument("--seed-base", type=lambda x: int(x, 0), default=0xa7317700)
p.add_argument("--rounds", type=int, default=6)
p.add_argument("--families", default="dispatch,history,tail,arena")
args = p.parse_args()
workers = [int(i) for i in args.workers.split(",")]
assert len(set(workers)) == 4 and args.aux not in workers
assert set(workers+[args.aux]) <= os.sched_getaffinity(0)
elf = args.elf.resolve()
elf_sha = hashlib.sha256(elf.read_bytes()).hexdigest()
families = set(args.families.split(","))
assert families <= {"dispatch", "history", "tail", "arena", "previous"}
conditions = {"dispatch":["generic-none","single-none"], "tail":["generic-none","single-none"],
              "previous":["single-target","single-other","single-independent_target","single-independent_other","single-none"],
              "history":["single-target","single-other","single-none"], "arena":["generic-none"]}
def check_hist(h, count):
    assert h["samples"] == count == sum(n for _,n in h["bins"])
    for q,field in [(0.95,"p95"),(0.99,"p99"),(0.999,"p999")]:
        if count == 0 or (count < 100000 and field=="p999"):
            assert h[field] is None
            continue
        threshold = math.ceil(count*q)
        acc = 0
        for v,n in h["bins"]:
            acc += n
            if acc>=threshold:
                assert v == h[field]
                break
def run(fam,work,n,keys,e,arena,rep):
    cond = conditions[fam].copy()
    if fam == "previous":
        # Ten Williams sequences for five treatments, balanced for position and previous arm.
        positions = [(r+rep)%5 for r in (0,1,4,2,3)]
        if (rep//5)%2:
            positions.reverse()
        cond = [cond[i] for i in positions]
    elif fam == "history":
        cond = list(itertools.permutations(cond))[rep % 6]
    elif rep % 2:
        cond.reverse()
    sample = int(fam=="tail")
    cmd = [str(elf),e,work,"4",str(keys),"64",str(n//4),str(sample),"uniform",
           str(args.seed_base+rep),args.workers,"256","-","0",",".join(cond),
           str(int(fam in ("history","previous"))),str(rep%2)]
    env = dict(os.environ,APP_AUX=str(args.aux))
    env.pop("MALLOC_ARENA_MAX",None)
    if arena=="one":
        env["MALLOC_ARENA_MAX"]="1"
    with open("/tmp/nazo-state-round5-timing.lock","a") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        res = subprocess.run(cmd,env=env,text=True,capture_output=True,timeout=180,check=True)
    rows = [json.loads(line) for line in res.stdout.splitlines()]
    assert [r["path"]+"-"+r["history"] for r in rows]==list(cond)
    assert len({r["mapping"] for r in rows}) == 1
    for pos,r in enumerate(rows):
        assert r["oracle_passed"] and r["errors"]==0 and r["oracle_keys"]==keys
        assert r["operations"]==r["checked_calls"]==n and r["seed"]==args.seed_base+rep
        assert r["worker_cpu_ns"]==sum(w["cpu_ns"] for w in r["diag"])
        assert r["wall_ns"]==max(w["wall_ns"] for w in r["diag"])
        row = dict(family=fam,rep=rep,position=pos,arena=arena,elf_sha256=elf_sha,
                   workers=args.workers,aux=args.aux)
        for k in ("engine","work","keys","operations","path","history","seed","mapping","dual",
                  "shadow_first","sample_every","wall_ns","cpu_ns","worker_cpu_ns","case_wall_ns",
                  "case_cpu_ns","open_ns","preload_ns","warm_gate_ns","oracle_keys","checked_calls","errors"):
            row[k] = r[k]
        row.update(r["peak"])
        for name in ["api","request"]:
            h = r[name]
            check_hist(h,sample*n)
            for k in ["samples","p95","p99","p999"]:
                row[name+"_"+k] = h[k]
        for k in r["diag"][0]:
            if k!="thread":
                row["workers_"+k] = "/".join(str(w[k]) for w in r["diag"])
        if out.tell()==0:
            csv.DictWriter(out,fieldnames=row,lineterminator="\n").writeheader()
        csv.DictWriter(out,fieldnames=row,lineterminator="\n").writerow(row)
    out.flush()

with args.output.open("x") as out:
    for rep in range(args.rounds):
        cells = []
        for work in ("read","mix20"):
            if "previous" in families:
                cells.append(("previous",work,131072,65536))
            if "dispatch" in families:
                for n in (131072,6400000):
                    cells.append(("dispatch",work,n,65536))
            if "history" in families:
                for keys in (8192,65536):
                    cells.append(("history",work,131072,keys))
            if "tail" in families:
                cells.append(("tail",work,131072,65536))
            if "arena" in families:
                cells.append(("arena",work,131072,65536))
        order = random.Random(args.seed_base+rep)
        order.shuffle(cells)
        for cell in cells:
            engines=["nazo","kevy"] if rep%2==0 else ["kevy","nazo"]
            arenas=(["default","one"] if rep%2==0 else ["one","default"]) if cell[0]=="arena" else ["default"]
            for a in arenas:
                for e in engines:
                    run(*cell,e,a,rep)
        print("completed round", rep,flush=True)
