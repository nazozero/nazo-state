#!/usr/bin/env python3
"""No row exclusion: select the frozen Stage83 4 KiB depth32 control and tag observed CPU bands."""
import argparse,csv,hashlib,json,statistics
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("archive",type=Path)
p.add_argument("output",type=Path)
a=p.parse_args()
source=a.archive/"memory-rounds.csv"
claims=dict((f.removeprefix("./"),h) for h,f in [line.split("  ",1) for line in (a.archive/"SHA256SUMS").read_text().splitlines()])
digest=hashlib.sha256(source.read_bytes()).hexdigest()
assert digest==claims[source.name]
with source.open(newline="") as f:
    rows=[dict(r) for r in csv.DictReader(f) if r["case"]=="get4k_p32"]
assert len(rows)==40
keep=["pass_name","rep","arm","operations","warmup_operations","wall_seconds","ops_per_s","total_cpu_cores","server_ns_op","client_ns_op","total_ns_op","total_rss_kib","total_pss_kib","aggregate_samples","aggregate_p95_ns","aggregate_p99_ns","aggregate_p999_ns","expected_elf_sha256","raw_sha256"]
for row in rows:
    cores=float(row["total_cpu_cores"])
    row["descriptive_band"]="at_most_1.10" if cores<=1.10 else "at_least_1.40" if cores>=1.40 else "middle"
    assert abs(cores-float(row["ops_per_s"])*float(row["total_ns_op"])/1e9) < 1e-8
a.output.mkdir(exist_ok=True)
with (a.output/"inherited-stage83-p32.csv").open("w",newline="") as f:
    w=csv.DictWriter(f,keep+["descriptive_band"],extrasaction="ignore")
    w.writeheader()
    w.writerows(rows)
stat={}
for pass_name in ("throughput","latency"):
    for arm in ("candidate","legacy","redis","valkey"):
        here=[x for x in rows if x["pass_name"]==pass_name and x["arm"]==arm]
        q=[float(x["ops_per_s"]) for x in here]
        c=[float(x["total_ns_op"]) for x in here]
        stat[pass_name+":"+arm]={"n":len(here),"low_count":sum(x["descriptive_band"]=="at_most_1.10" for x in here),
            "upper_count":sum(x["descriptive_band"]=="at_least_1.40" for x in here),"qps_min_med_max":[min(q),statistics.median(q),max(q)],"cpu_ns_op_min_med_max":[min(c),statistics.median(c),max(c)]}
(a.output/"inherited-stage83-p32.json").write_text(json.dumps({"original_rows_sha256":digest,
    "note":"CPU band is descriptive and post hoc. All 40 rows are retained and the accounting identity is not a causal classifier.","groups":stat},indent=2)+"\n")

