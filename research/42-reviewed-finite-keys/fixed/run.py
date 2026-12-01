#!/usr/bin/env python3
"""Run #70's fixed-work closed diagnostic on A, reviewed B, and DL with a common external flock."""
import argparse
import csv
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
from datetime import datetime, timezone

ARMS = ("A", "B", "DL")
PINS = {"A":"42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053",
        "B":"f0a06434f79b2bcf31ba13dc3f07dc88a058766e71fc257f6f1a84735f6ecef5",
        "DL":"efd3f062a27033f980435421afb53f2b95dac986dc147b0dcf63b8022914d46a"}
def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()
def dump(path, data):
    path.write_text(json.dumps(data, indent=2)+"\n")

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for k in ("work","out","sources"):
        p.add_argument("--"+k,required=True,type=Path)
    p.add_argument("--cpus",required=True)
    args=p.parse_args()
    stamp=args.work.resolve()/"fixed-work"
    args.out.mkdir(parents=True,exist_ok=True)
    raw=stamp/"raw"
    raw.mkdir(exist_ok=False)
    cpus=list(map(int,args.cpus.split(",")))
    assert len(set(cpus))==len(cpus)==4 and set(cpus)<=set(os.sched_getaffinity(0))
    elfs={a:digest(stamp/"elf"/a) for a in ARMS}
    assert len(set(elfs.values()))==3 and all(digest(args.sources/(a+".rs"))==PINS[a] for a in ARMS)
    assert digest(stamp/"driver-fixed.rs")=="cfd25eaa7f9ccb29ddde11fe7cf1ae68559936611d0e0817553ca405f9c03d48"
    orders=list(itertools.permutations(ARMS))
    jobs=[]
    for r in range(6):
        cells=("tx2","changing_write") if r%2==0 else ("changing_write","tx2")
        for cell in cells:
            perm=orders[(r+(3 if cell=="changing_write" else 0))%6]
            for slot,arm in enumerate(perm):
                jobs.append({"round":r,"work":cell,"arm":arm,"slot":slot,"seed":42+17*r})
    dump(args.out/"plan.json",{"created_utc":datetime.now(timezone.utc).isoformat(),"source_store_sha256":PINS,
         "driver_sha256":digest(stamp/"driver-fixed.rs"), "base_driver_sha256":digest(stamp/"pre-fixed-main.rs"),
         "cargo_lock":digest(args.work/"snapshot/Cargo.lock"),"acceptance_lock":digest(args.work/"snapshot/acceptance/Cargo.lock"),
         "rustc":subprocess.check_output(["rustc","+1.100.0","-vV"],text=True),"elf_sha256":elfs,
         "cpus":cpus, "host_affinity":sorted(os.sched_getaffinity(0)),"exclusive_cores":"unverified",
         "lock":"/tmp/nazo-state-round5-timing.lock","raw_dir":str(raw),
         "per_worker_warmup":256000,"per_worker_measurement":8000000,"jobs":jobs})
    rows=[]
    for job in jobs:
        arm,cell,r=job["arm"],job["work"],job["round"]
        key=f'{r}-{cell}-{arm}'
        cmd=["taskset","-c",args.cpus,str(stamp/"elf"/arm),"--engine","nazo","--workload",cell,
             "--mode","memory","--pass","throughput","--threads","4","--shards","256","--keys","65536",
             "--payload","64","--seconds","2","--warmup","0.25","--pipeline","1","--io-threads","1",
             "--seed",str(job["seed"]),"--directory",str(raw/"unused")]
        stdout=raw/(key+".json")
        with stdout.open("xb") as dst, (raw/(key+".stderr")).open("xb") as err:
            subprocess.run(cmd,env=dict(os.environ,AUDIT_STEPS="8000000",AUDIT_CPUS=args.cpus),stdout=dst,stderr=err,
                           check=True,timeout=90)
        result=json.loads(stdout.read_bytes())["result"]
        warm,m,oracle=result["warmup"],result["measurement"],result["oracle"]
        assert warm["operations"]==1024000 and m["operations"]==32000000 and m["latency"]["samples"]==0
        assert sorted(w["worker_id"] for w in m["workers"])==[0,1,2,3]
        assert [w["operations"] for w in m["workers"]]==[8000000]*4
        assert [w["operations"] for w in warm["workers"]]==[256000]*4
        assert oracle["passed"] and oracle["verified_keys"]==65536 and m["errors"]==warm["errors"]==0
        assert oracle["kind"]==("exact_per_key_net_delta" if cell=="tx2" else "exact_key_and_version_full_payload")
        assert m["transactions" if cell=="tx2" else "write_operations"]==m["operations"]
        wall=max(w["elapsed_seconds"] for w in m["workers"])
        assert m["process_cpu_after_ns"]-m["process_cpu_before_ns"]==m["client_cpu_ns"]
        n=m["operations"]
        assert math.isclose(m["total_cpu_ns_per_operation"],m["client_cpu_ns"]/n)
        assert math.isclose(m["elapsed_seconds"],max(2.0,wall)) and wall>0
        rss=m["total_sampled_peak"]["rss_kib"]
        pss=m["total_sampled_peak"]["pss_kib"]
        assert rss>=pss>0
        row=dict(job,ops=n,warmup_ops=warm["operations"],warmup_errors=warm["errors"],errors=m["errors"],
                 oracle=oracle["kind"],verified_keys=oracle["verified_keys"],latency_samples=m["latency"]["samples"],
                 max_worker_wall_s=wall,elapsed_field_s=m["elapsed_seconds"],ops_s=n/wall,process_cpu_ns=m["client_cpu_ns"],
                 cpu_ns_op=m["client_cpu_ns"]/n,worker_cpu_ns_op=m["worker_cpu_ns"]/n,
                 rss_peak_kib=rss,pss_peak_kib=pss,elf_sha256=elfs[arm],output_sha256=digest(stdout))
        rows.append(row)
        with (args.out/"rows.csv").open("a" if len(rows)>1 else "x",newline="") as f:
            writer=csv.DictWriter(f,fieldnames=list(row))
            if len(rows)==1:writer.writeheader()
            writer.writerow(row)
        print(f'{len(rows)}/36 {key}',flush=True)
    by={(r["round"],r["work"],r["arm"]):r for r in rows}
    assert len(by)==36
    paired={}
    for cell in ("tx2","changing_write"):
        paired[cell]={}
        for a,b in [("B","A"),("DL","A"),("DL","B")]:
            group={}
            for field in ("ops_s","cpu_ns_op","worker_cpu_ns_op","rss_peak_kib","pss_peak_kib"):
                ratios=[by[r,cell,a][field]/by[r,cell,b][field] for r in range(6)]
                group[field]={"median":statistics.median(ratios),"ratios":ratios,"favorable":sum(v>1 if field=="ops_s" else v<1 for v in ratios)}
            paired[cell][f"{a}/{b}"]=group
    dump(args.out/"summary.json",dict(processes=len(rows),operations=sum(x["ops"] for x in rows),
         worker_time_below_two_s=sum(x["max_worker_wall_s"]<2 for x in rows),
         rows_sha256=digest(args.out/"rows.csv"),paired=paired))

if __name__=="__main__":
    main()
