"""Paired four-worker diagnostic. Raw CSV and harness stdout stay in the caller's local raw path."""
import argparse
import csv
import fcntl
import hashlib
import json
import os
import platform
import subprocess
import time
from pathlib import Path
from statistics import median
from summarize import analyze

def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def run():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["baseline", "instrumented", "data", "raw", "receipt"]:
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--cpus", required=True)
    args = parser.parse_args()
    if args.receipt.exists():
        raise ValueError("receipt exists")
    args.raw.mkdir(parents=True, exist_ok=False)
    args.data.mkdir(parents=True, exist_ok=False)
    mount = subprocess.check_output(["findmnt", "-no", "TARGET,SOURCE,FSTYPE,OPTIONS", "-T", args.data], text=True).strip()
    rows = []
    receipt = {"platform": platform.uname()._asdict(), "mount": mount, "cpus": args.cpus,
               "source": "af3f425c13d345e168eddb91dec60ee53baee237", "rustc": "1.100.0 (0ef1bc386)",
               "baseline_sha256":digest(args.baseline), "instrumented_sha256":digest(args.instrumented),
               "rounds":3, "arms":["quiet","off","on"], "n_per_cell":1, "order":"rotated by round",
               "lock":"/tmp/nazo-state-round5-timing.lock", "runs":rows}
    with open(receipt["lock"], "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for i in range(3):
            for arm in receipt["arms"][i:] + receipt["arms"][:i]:
                seed = 1123090432 + i
                base = args.raw / f"{i}-{arm}"
                env = dict(os.environ)
                env.pop("NAZO_BATCH_TRACE", None)
                env.pop("NAZO_TRACE_EVENTS", None)
                if arm == "on":
                    env["NAZO_BATCH_TRACE"] = str(base.with_suffix(".csv"))
                binary = args.baseline if arm == "quiet" else args.instrumented
                cmd = ["taskset", "-c", args.cpus, str(binary),
                       "--engine", "nazo", "--mode", "durable", "--workload", "changing_write",
                       "--pass", "throughput", "--threads","4","--shards","256","--keys","1024",
                       "--payload","4096","--pipeline","1","--seed",str(seed),"--seconds","5",
                       "--warmup","1","--directory",str(args.data)]
                start=time.time_ns()
                proc = subprocess.run(cmd, env=env, capture_output=True, check=True, timeout=300)
                finish=time.time_ns()
                stdout=base.with_suffix(".json")
                stdout.write_bytes(proc.stdout)
                obj=json.loads(proc.stdout)
                r=obj["result"]
                if not r["oracle"]["passed"] or not r["clean_reopen_oracle"]["passed"]:
                    raise ValueError("failed oracle")
                m=r["measurement"]
                row={"round":i,"arm":arm,"seed":seed,"start_ns":start,"end_ns":finish,
                     "argv":cmd, "driver_sha256":digest(stdout),"live_reopen":"passed",
                     "ops":m["operations"],"ops_s":m["operations_per_second"],
                     "cpu_ns_op":m["total_cpu_ns_per_operation"]}
                if arm == "on":
                    with base.with_suffix(".csv").open() as raw:
                        row["trace"]=analyze(raw,obj)
                    row["trace_sha256"]=digest(base.with_suffix(".csv"))
                rows.append(row)
                args.receipt.write_text(json.dumps(receipt,indent=2)+"\n")
                print(i,arm,row["ops"],flush=True)
    indexed={(r["round"],r["arm"]):r for r in rows}
    receipt["paired"]={}
    for a,b in [("on","quiet"),("off","quiet"),("on","off")]:
        for col in ["ops_s","cpu_ns_op"]:
            ratios=[indexed[i,a][col]/indexed[i,b][col] for i in range(3)]
            receipt["paired"][f"{a}/{b}_{col}"]={"all":ratios,"median":median(ratios)}
    args.receipt.write_text(json.dumps(receipt,indent=2)+"\n")

if __name__=="__main__":
    run()
