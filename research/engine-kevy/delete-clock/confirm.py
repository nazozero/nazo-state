"""Six balanced permutations per TTL shape, dynamic candidate against actual parent and same-ELF static."""
import argparse, hashlib, importlib.util,itertools,json,os
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument("f",type=Path);p.add_argument("bin",type=Path);p.add_argument("out",type=Path);a=p.parse_args()
def digest(p):
    with Path(p).open("rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
spec=importlib.util.spec_from_file_location("panel",a.f/"panel.py");panel=importlib.util.module_from_spec(spec);spec.loader.exec_module(panel)
jobs=[]
for every in (0,1,8):
    for arity in (2,64):
        for r,arms in enumerate(itertools.permutations(("parent","candidate","static"))):
            for obs in ("throughput","latency"):
                for arm in arms:
                    elf=("final1" if arm=="parent" else "delclock")+("-finite" if every else "-common")
                    path=a.bin/elf;query="static" if arm=="static" else "dynamic"
                    n=131072
                    jobs.append(dict(id=f"{every}-{arity}-{r}-{obs}-{arm}",arm=arm,op="delete",arity=arity,rep=r,observer=obs,work=n,
                                     command=["taskset","-c","20",str(path),"delete",str(arity),str(n),obs,query],finite_every=every))
a.out.mkdir();os.sched_setaffinity(0,{21})
(a.out/"plan.json").write_text(json.dumps({"elfs":{name:digest(Path(name)) for name in sorted({j["command"][3] for j in jobs})},"jobs":jobs,"driver":digest(a.f/"native.rs"),"collector":digest(__file__)},separators=(",",":"))+"\n")
with (a.out/"rounds.jsonl").open("x") as log:
    for j in jobs:
        os.environ["FINITE_EVERY"]=str(j["finite_every"] or 1)
        row=panel.child(j);bins=row.pop("bins");mem=row.pop("memory_samples")
        if mem:row["rss_pss_kib"]=list(map(max,zip(*mem)))
        if bins:
            c=0;targets=[(j["work"]*q+999)//1000 for q in (950,990,999)];tails=[]
            for v,m in bins:
                c+=m
                while len(tails)<3 and c>=targets[len(tails)]:tails.append(v)
            assert len(tails)==3;row["tail_ns"]=tails
        print(json.dumps(dict(id=j["id"],**row),separators=(",",":")),file=log,flush=True)
