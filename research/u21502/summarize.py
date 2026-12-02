"""Reconcile independent receipts, pairing within run/seed before any median. Standard library only."""
import csv
import gzip
import hashlib
import json
import statistics as stats
import struct
import sys
import zipfile
from pathlib import Path

root, target = map(Path,sys.argv[1:])
def lines(data):
    return [json.loads(x) for x in data.splitlines()]
def sha(data):
    return hashlib.sha256(data).hexdigest()
def summarize(values):
    return dict(median=stats.median(values),min=min(values),max=max(values),values=values)
def metrics(d):
    return dict(ops_s=d["ops"]*1e9/d["elapsed_ns"],cpu_ns_op=d["cpu_ns"]/d["ops"],rss_kib=d["rss_kib"],pss_kib=d["pss_kib"],
                p95_us=d["p95_ns"]/1000,p99_us=d["p99_ns"]/1000,p999_us=d["p999_ns"]/1000)
groups={}
out={"runs":{},"pairs":{},"write":{},"cycles":{},"p50_witnesses":[]}
for panel,n in (("primary",56),("long",12)):
    raw=(root/(panel+"-raw.zip")).read_bytes()
    with zipfile.ZipFile(root/(panel+"-raw.zip")) as z:
        assert z.testzip() is None
        plan=json.loads(z.read("plan.json"))
        ident=json.loads(z.read("identity.json"))
        attempts=lines(z.read("attempts.jsonl"))
        res=lines(z.read("processes.jsonl"))
    assert len(plan)==len(attempts)==len(res)==len(set(r["id"] for r in res))==n
    out["runs"][panel]=dict(sha256=sha(raw),planned=n,attempted=len(attempts),valid=len(res),host=ident["host"],cpus=ident["cpus"],mount=ident["mount"],base=ident["main"],candidate=ident["candidate"])
    for p,a,r in zip(plan,attempts,res):
        assert p["id"]==a["id"]==r["id"] and r["exit"]==0 and not r["stderr"]
        d=r["data"]
        assert a["binary"]==p["binary"]==ident["main" if p["arm"]=="A" else "candidate"]
        assert (p["threads"],p["size"],p["ops"],p["seed"],p["mode"])==(d["callers"],d["bytes"],d["ops"],d["seed"],d["mode"])
        assert d["work"]=="write" and d["cycles"]==1 and not d["maintenance"]
        assert d["samples"]==(p["ops"] if p["pass_name"]=="latency" else 0)
        if d["samples"]: assert d["samples"]>=100000
        groups.setdefault(p["group"],{}).setdefault((p["arm"],p["pass_name"]),[]).append((p,r))
for label,g,num,den,obs in (("short","memory","B1","A","throughput"),("same_elf_short","memory","B2","B1","throughput"),
                            ("second_short_label","memory","B2","A","throughput"),("long","memory-long","B1","A","throughput"),
                            ("sync1","sync1","B1","A","latency"),("sync4","sync4","B1","A","latency")):
    left=groups[g][den,obs];right=groups[g][num,obs]
    assert len(left)==len(right)==6
    output={}
    for (p,a),(q,b) in zip(left,right):
        assert all(p[k]==q[k] for k in ("rep","seed","ops","mode","threads","size","pass_name"))
        assert p["rep"]==left.index((p,a))
        if label=="same_elf_short":assert p["binary"]==q["binary"]
        for k,v in metrics(a["data"]).items():
            if not v:continue
            w=metrics(b["data"])[k]
            field=output.setdefault(k,{"reference":[],"candidate":[]})
            field["reference"].append(v); field["candidate"].append(w)
    for k, field in output.items():
        ratios=[b/a for a,b in zip(field["reference"],field["candidate"])]
        limit=.95 if k=="ops_s" else 1.10 if k.startswith("p9") else 1.05
        def adverse(v,t): return v<t if k=="ops_s" else v>t
        field["ratios"]=summarize(ratios)
        field["reference_median"]=stats.median(field["reference"])
        field["candidate_median"]=stats.median(field["candidate"])
        field["adverse_reps_zero_based"]=[i for i,x in enumerate(ratios) if adverse(x,1)]
        field["threshold_reps_zero_based"]=[i for i,x in enumerate(ratios) if adverse(x,limit)]
        field["median_breaches"]=adverse(stats.median(ratios),limit)
    out["pairs"][label]=output
for k in metrics(groups["write"]["B1","latency"][0][1]["data"]):
    obs="latency" if k.startswith("p9") else "throughput"
    out["write"][k]=summarize([metrics(r["data"])[k] for p,r in groups["write"]["B1",obs]])
for k in ("elapsed_ns","barrier_ns","wal_bytes","allocated_disk_bytes","drop_ns","reopen_ns","process_wall_ns"):
    out["write"][k]=summarize([(r if k=="process_wall_ns" else r["data"])[k] for p,r in groups["write"]["B1","throughput"]])
d=groups["allocation"]["B1","alloc"][0][1]["data"]
out["write"]["allocation"]={k:d[k] for k in ["ops","allocations","allocated_bytes"]}
for mode in ["before","direct"]:
    rows=[r for r in lines((root/"local/costs.jsonl").read_bytes()) if r["mode"]==mode]
    assert len(rows)==6
    point={}
    for r in rows:
        assert r["exit"]==0 and not r["stderr"]
        c,f=r["stdout"].splitlines()
        ctag,*c=c.split();ftag,*f=f.split()
        assert ctag=="cost" and ftag=="final" and f[-1]=="1024" and c[4]=="5120"
        fields=dict(zip(["setup_ns","write_ns","barrier_ns","checkpoint_ns","sequence","before_logical","before_allocated"],map(int,c)))
        fields.update(dict(zip(["after_logical","after_allocated","drop_ns","open_ns","open_verify_ns","verified_keys"],map(int,f))))
        fields.update(process_wall_ns=r["process_wall_ns"],process_cpu_us=r["process_cpu_us"])
        for k,v in fields.items():point.setdefault(k,[]).append(v)
    out["cycles"][mode]={k:summarize(v) for k,v in point.items()}
dist=root/"distribution"
for d in lines((dist/"witnesses.jsonl").read_bytes()):
    hist=dist/d["histogram"]
    assert sha(hist.read_bytes())==d["histogram_sha256"]
    n=0;previous=-1;quant={};n_expected=d["n"];digest=hashlib.sha256()
    with gzip.open(hist,'rt',newline='') as h:
        for row in csv.DictReader(h):
            value,count=map(int,(row["latency_ns"],row["count"]))
            assert value>previous and count>0
            previous=value
            for key,rank in (("p50_ns",500),("p95_ns",950),("p99_ns",990),("p999_ns",999)):
                aim=(n_expected*rank+999)//1000
                if n<aim<=n+count:quant[key]=value
            n+=count
            digest.update(struct.pack("<Q",value)*count)
    assert n==d["n"]==d["data"]["samples"] and quant==d["quantiles"] and digest.hexdigest()==d["sorted_vector_sha256"]
    out["p50_witnesses"].append({k:d[k] for k in ("mode","threads","size","n","arm","seed","elf","quantiles")})
target.write_text(json.dumps(out,indent=2)+"\n")
