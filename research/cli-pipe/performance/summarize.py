#!/usr/bin/env python3
"""Verify original records and publish only compact seven-metric rows and paired ranges."""
import argparse,csv,gzip,json,statistics
from collections import defaultdict
from pathlib import Path

from network import sha,evaluate

parser=argparse.ArgumentParser()
parser.add_argument("--complete",action="store_true")
a=parser.parse_args()
out=Path("/work/pipe80/out")
plan_file=out/"plan.json"
plan=json.loads(plan_file.read_text())
pid=sha(plan_file)
rows=[json.loads(line) for line in (out/"rounds.jsonl").read_text().splitlines()]
if a.complete:
    assert len(rows)==len(plan["jobs"])==96
BASE_METRICS=["ops_per_s","total_ns_op","server_ns_op","client_ns_op","total_rss_kib","total_pss_kib","p95_ns","p99_ns","p999_ns"]
def write(file, rows):
    fields=list(dict.fromkeys(k for row in rows for k in row))
    with (out/file).open("w",newline="") as f:
        w=csv.DictWriter(f,fields)
        w.writeheader()
        w.writerows(rows)
def ratios_for(records,group_cols,metrics,thresholds):
    arms=defaultdict(list)
    paired={}
    for r in records:
        key=tuple(r[k] for k in group_cols)
        arms[key+(r["arm"],)].append(r)
        ident=key+(r["rep"],r["arm"])
        assert ident not in paired
        paired[ident]=r
    levels=[]
    for key,group in arms.items():
        row=dict(zip([*group_cols,"arm"],key,strict=True))
        row["n"]=len(group)
        for m in metrics:
            vals=[r[m] for r in group if r.get(m) is not None]
            if len(vals)==len(group):
                row[m]=statistics.median(vals)
        levels.append(row)
    pairs=[]
    for key in dict.fromkeys(k[:-1] for k in arms):
        vals={m:[] for m in metrics}
        for rep in range(1,7):
            c=paired.get(key+(rep,"candidate"))
            b=paired.get(key+(rep,"baseline"))
            if c is None or b is None:
                continue
            for m in metrics:
                if c.get(m) is not None and b.get(m) not in (None,0):
                    vals[m].append((rep,c[m]/b[m]))
        for kind,data in vals.items():
            if not data:
                continue
            ar=[q for _,q in data]
            median=statistics.median(ar)
            lower_is_adverse=kind=="ops_per_s"
            n_bad=sum(x<1 if lower_is_adverse else x>1 for x in ar)
            flagged=False
            if kind in thresholds and len(ar)==6:
                flagged=median<thresholds[kind] if lower_is_adverse else median>thresholds[kind]
            row=dict(zip(group_cols,key,strict=True))
            row.update(metric=kind,complete_pairs=len(ar),median_ratio=median,low=min(ar),high=max(ar),
                adverse_pairs=n_bad,guard_crossed=flagged,
                consistent_guard_crossing=flagged and n_bad>=5,
                per_rep=" ".join(f"{rep}:{q:.9f}" for rep,q in data))
            pairs.append(row)
    return levels,pairs

checked=[]
for row,job in zip(rows,plan["jobs"],strict=a.complete):
    assert all(row[k]==v for k,v in job.items())
    assert row["plan_sha256"]==pid and row["server_elf_sha256"]==plan["server_elfs"][job["arm"]]
    assert row["client_elf_sha256"]==plan["harness_elf"]
    assert row["errors"]==0 and row["returncode"]==0 and row["correct"]
    src=out/"raw"/(row["id"]+".json")
    l=src.with_suffix(".log")
    assert row["raw_sha256"]==sha(src) and row["stderr_sha256"]==sha(l)
    check=evaluate(json.loads(src.read_text()),job)
    assert all(row[k]==v for k,v in check.items())
    val={k:row[k] for k in ["id","cell","rep","arm","pass_name","workers","pipeline","correct","errors","verified_keys",
        "operations","read_commands","write_commands","warmup_operations","wall_seconds","ops_per_s","total_ns_op","server_ns_op",
        "client_ns_op","lifecycle_ns_op","total_cpu_cores","server_elf_sha256","client_elf_sha256",
        "plan_sha256","raw_sha256","stderr_sha256"]}
    for kind,data in row["memory_peaks"].items():
        val.update({f"{kind}_{n}":v for n,v in data.items()})
    for role,data in row["latency"].items():
        safe=["samples","p95_ns","p99_ns","p999_ns"]
        val.update({("" if role=="aggregate" else f"{role}_")+k:data[k] for k in safe})
    checked.append(val)
limits={"ops_per_s":.95,"total_ns_op":1.05,"server_ns_op":1.05,"total_rss_kib":1.05,"total_pss_kib":1.05,
        "p95_ns":1.10,"p99_ns":1.10,"p999_ns":1.10}
ext=["lifecycle_ns_op","total_cpu_cores","client_rss_kib","client_pss_kib","server_rss_kib","server_pss_kib"]
lev,ratios=ratios_for(checked,["cell","pass_name"],BASE_METRICS+ext,limits)
write("network.csv",checked)
write("network-medians.csv",lev)
write("network-ratios.csv",ratios)
for row in ratios:
    if row["complete_pairs"]==6 and row["metric"] in ["ops_per_s","total_ns_op","server_ns_op","p999_ns"]:
        print(row["cell"],row["pass_name"],row["metric"],f"{row['median_ratio']:.4f} [{row['low']:.4f},{row['high']:.4f}]",row["adverse_pairs"])
if a.complete:
    def read(path):
        return [json.loads(line) for line in path.read_text().splitlines()]
    diag=out/"diag-plan.json"
    dp=json.loads(diag.read_text())
    did=sha(diag)
    p_rows=read(out/"parse.jsonl")
    c_rows=read(out/"calls.jsonl")
    assert len(p_rows)==len(c_rows)==24
    for row in p_rows:
        assert row["plan_sha256"]==did and row["parser_elf_sha256"]==dp["parse"]["image"]
        assert row["ops"]==3_200_000 and row["alias_validation"]
        if row["observer"]=="latency":
            assert row["batch_samples"]==100000
        else:
            assert row["batch_samples"]==0 and row["p999_ns"] is None
        assert not any(row[k] for k in ["allocator_calls","allocator_frees","allocator_reallocs","requested_allocator_bytes"])
    for row in c_rows:
        assert row["plan_sha256"]==did and row["elf_sha256"]==dp["syscalls"]["server_elfs"][row["arm"]]
        assert row["interposer_sha256"]==dp["syscalls"]["interposer"]
        assert row["commands"]==8192 and row["full_wire_verified"]
        assert row["count"]["fdatasync"]==0
    write("parse.csv",p_rows)
    lev,rat=ratios_for(p_rows,["observer"],["ops_per_s","cpu_ns_op","endpoint_rss_kib","endpoint_pss_kib","p95_ns","p99_ns","p999_ns"],{})
    write("parse-medians.csv",lev)
    write("parse-ratios.csv",rat)
    c_flat=[{k:v for k,v in row.items() if k!="count"}|row["count"] for row in c_rows]
    write("calls.csv",c_flat)
    (out/"plan.json.gz").write_bytes(gzip.compress(plan_file.read_bytes(),mtime=0))
    (out/"audit.json").write_text(json.dumps({"network_rows":len(rows),"parser_rows":len(p_rows),"call_count_rows":len(c_rows),
        "network_plan_sha256":pid,"diag_plan_sha256":did,"closed_raw_receipts_verified":True,
        "server_elfs":plan["server_elfs"],"harness":plan["harness_elf"]},indent=2)+"\n")

