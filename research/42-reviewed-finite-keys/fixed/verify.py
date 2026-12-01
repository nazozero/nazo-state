#!/usr/bin/env python3
"""Verify original process receipts, and export the independent wall/CPU accounting windows."""
import csv
import hashlib
import itertools
import json
import math
from fractions import Fraction
from pathlib import Path
import statistics
import sys

folder=Path(sys.argv[1])
raw=Path(sys.argv[2])
plan=json.loads((folder/"plan.json").read_text())
summary=json.loads((folder/"summary.json").read_text())
rows=list(csv.DictReader((folder/"rows.csv").open()))
assert summary["rows_sha256"]==hashlib.sha256((folder/"rows.csv").read_bytes()).hexdigest()
assert len(rows)==36 and len(set(plan["elf_sha256"].values()))==3
seen={}
windows=[]
for row,j in zip(rows,plan["jobs"],strict=True):
    r,work,arm=int(row["round"]),row["work"],row["arm"]
    assert (r,work,arm,int(row["slot"]),int(row["seed"]))==(j["round"],j["work"],j["arm"],j["slot"],42+17*r)
    assert row["elf_sha256"]==plan["elf_sha256"][arm]
    data=(raw/f"{r}-{work}-{arm}.json").read_bytes()
    assert hashlib.sha256(data).hexdigest()==row["output_sha256"]
    res=json.loads(data)["result"]
    m,w=res["measurement"],res["warmup"]
    assert res["oracle"]["passed"] and res["oracle"]["verified_keys"]==65536
    assert m["errors"]==w["errors"]==m["latency"]["samples"]==0 and m["operations"]==32000000
    assert [elem["operations"] for elem in w["workers"]]==[256000]*4
    assert [elem["operations"] for elem in m["workers"]]==[8000000]*4
    longest=max(elem["elapsed_seconds"] for elem in m["workers"])
    n=m["operations"]
    assert math.isclose(float(row["ops_s"]),n/longest,rel_tol=1e-13)
    assert math.isclose(m["operations_per_second"],n/max(longest,2),rel_tol=1e-13)
    assert int(row["process_cpu_ns"])==m["process_cpu_after_ns"]-m["process_cpu_before_ns"]
    cpu=m["client_cpu_ns"]/n
    assert cpu==float(row["cpu_ns_op"])
    seen[r,work,arm]=row
    windows.append(dict(round=r,work=work,arm=arm,max_worker_wall_s=longest,
        raw_elapsed_s=m["elapsed_seconds"],raw_driver_ops_s=m["operations_per_second"],
        fixed_work_ops_s=n/longest,process_cpu_wall_window_ns=m["process_cpu_wall_window_ns"],
        process_cpu_before_ns=m["process_cpu_before_ns"],process_cpu_after_ns=m["process_cpu_after_ns"],
        process_cpu_ns_op=cpu))
for cell in ["tx2","changing_write"]:
    seq=[tuple(row["arm"] for row in rows if row["work"]==cell and row["round"]==str(r)) for r in range(6)]
    assert set(seq)==set(itertools.permutations(("A","B","DL")))
    for comp,fields in summary["paired"][cell].items():
        a,b=comp.split("/")
        for name,model in fields.items():
            ratios=[Fraction(seen[r,cell,a][name])/Fraction(seen[r,cell,b][name]) for r in range(6)]
            assert all(math.isclose(float(x),y,rel_tol=1e-13) for x,y in zip(ratios,model["ratios"],strict=True))
            assert math.isclose(float(statistics.median(ratios)),model["median"],rel_tol=1e-13)
            assert sum(x>1 if name=="ops_s" else x<1 for x in ratios)==model["favorable"]
with (folder/"windows.csv").open("w",newline="") as f:
    wr=csv.DictWriter(f,fieldnames=tuple(windows[0]))
    wr.writeheader()
    wr.writerows(windows)
assert summary["worker_time_below_two_s"]==sum(row["max_worker_wall_s"]<2 for row in windows)
print("36 process receipts, input schedule, all CPU/wall windows and ratios passed")
