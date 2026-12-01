#!/usr/bin/env python3
"""Latin-square order; one new tmpfs DB and receipt per process."""
import argparse
import bisect
import csv
import gzip
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

ORDER = (("keep","fold","rewrite"), ("fold","rewrite","keep"), ("rewrite","keep","fold"))

def dist(ns):
    a=sorted(ns)
    def q(n): return a[len(a) - len(a)//n - 1] if len(a)>=n else None
    return {"n":len(a),"p50_ns":a[(len(a)-1)//2] if a else None, "p95_ns":q(20),
            "p99_ns":q(100), "p999_ns":q(1000), "max_ns":max(a,default=None), "sum_ns":sum(a)}

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("traces",type=Path)
    parser.add_argument("--n",type=int,default=4096)
    parser.add_argument("--period",type=int,default=200000)
    args=parser.parse_args()
    args.traces.mkdir(parents=True,exist_ok=True)
    binary=args.probe.resolve(strict=True)
    mount=subprocess.check_output(["stat","-f","-c","%T","/dev/shm"],text=True).strip()
    assert mount=="tmpfs"
    report={"n":args.n,"period_ns":args.period,"tmpfs":mount,"orders":ORDER,
            "cpu_affinity":sorted(os.sched_getaffinity(0)),
            "binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),"runs":[]}
    for round_id, order in enumerate(ORDER,1):
        for arm in order:
            name=f"r{round_id}-{arm}"
            with tempfile.TemporaryDirectory(dir="/dev/shm",prefix="fold-open-") as tmp:
                raw=subprocess.check_output([binary,Path(tmp)/"db",arm,str(args.n),str(args.period)])
            with (args.traces/(name+".csv.gz")).open("wb") as f:
                with gzip.GzipFile(fileobj=f,mode="wb",filename="",mtime=0) as g:
                    g.write(raw)
            rows=[tuple(map(int,r)) for r in list(csv.reader(raw.decode("ascii").splitlines()))[1:]]
            assert len(rows)==args.n
            windows=[(lo,hi) for *_,lo,hi in rows if hi]
            ends=[hi for _,hi in windows]
            assert ends==sorted(ends)
            queued=[]
            due_in=0
            for i,due,send,returned,start,ack,lo,hi in rows:
                assert due==i*args.period and due<=send<=returned and send<=start<=ack
                assert (lo==hi==0) or ack<=lo<=hi
                j=bisect.bisect_right(ends,send)
                if j<len(windows) and windows[j][0]<=send<=returned<=ends[j]<=start:
                    queued.append(ack-due)
                j=bisect.bisect_right(ends,due)
                if j<len(windows) and windows[j][0]<=due<ends[j]: due_in+=1
            drained=max(rows[-1][5],rows[-1][7])
            report["runs"].append({"round":round_id,"arm":arm,"raw_file":name+".csv.gz",
                  "raw_csv_sha256":hashlib.sha256(raw).hexdigest(),
                  "due_to_send_begin":dist([r[2]-r[1] for r in rows]),
                  "send_begin_to_api":dist([r[4]-r[2] for r in rows]),
                  "api_to_ack":dist([r[5]-r[4] for r in rows]),
                  "due_to_ack":dist([r[5]-r[1] for r in rows]),
                  "maintenance":dist([hi-lo for lo,hi in windows]),
                  "due_inside_maintenance":due_in,
                  "arrived_within_maintenance_to_ack":dist(queued),
                  "drain_ns":drained,"completion_rate":args.n*1e9/drained,
                  "missed_due_by_one_period":sum(r[2]-r[1]>=args.period for r in rows)})
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,indent=2)+"\n")

if __name__=="__main__":
    main()
