#!/usr/bin/env python3
"""Validate the closed wire study and emit measured pairs."""
import hashlib
import json
from pathlib import Path
import statistics as st

Q=Path(__file__).resolve().parent
sha=lambda p:hashlib.file_digest(p.open("rb"),"sha256").hexdigest()
p=Q/"PLAN.json"
plan=json.loads(p.read_text())
r=[json.loads(line) for line in (Q/"rows.jsonl").read_text().splitlines()]
assert len(r)==len(plan["rows"])==50
assert plan["study_patch_sha256"]==sha(Q/"service-bytes-study.patch")
assert plan["wrapper_sha256"]==sha(Q/"wire-bytes.py")
for given,row in zip(plan["rows"],r):
    assert all(row[k]==v for k,v in given.items())
    assert row["plan_sha256"]==sha(p)
    assert row["elf_sha256"]==plan["bins"][row["arm"]]["sha256"]
    assert row["status"]=="recorded"
    assert row["errors"]==0 and row["completed"]==row["ops"]
    assert row["combined_cpu_ns"]==row["client_cpu_ns"]+row["server_cpu_ns"]
    assert row["lifecycle_total_cpu_ns"]==row["lifecycle_service_cpu_ns"]+row["lifecycle_client_cpu_ns"]
    assert row["verification_keys"]==row["key_count"]
    if row["mode"]=="sync":
        assert row["reopen_oracle_keys"]==row["key_count"] and row["arm"]!=row["reopened_by"]
    n=row["ops"] if row["pass_name"]=="latency" else 0
    assert row["metrics"]["samples"]==n
    assert (row["metrics"]["p999_ns"] is not None)==(n>=100000)
assert plan["bins"]["vec"]["sha256"]==plan["bins"]["bytes"]["sha256"]
compat=json.loads((Q/"compat.json").read_text())
assert compat["complete_wal_bytes_equal"]
assert len({x["full_wal_sha256"] for x in compat["fixture_wal"].values()})==1
assert {tuple(x["direction"]) for x in compat["cross_open"]}=={("frozen","bytes","frozen"),("bytes","frozen","bytes")}
counts=json.loads((Q/"counts.json").read_text())
assert len({x["calls"]["wal_write"]["bytes"] for x in counts.values()})==1
assert all(x["calls"]["wal_sync"]["calls"]==768 and x["calls"]["wal_write"]["calls"]==1536 for x in counts.values())
metrics=dict(throughput=lambda z:z["throughput"],
             server=lambda z:z["server_cpu_ns"]/z["ops"],
             client=lambda z:z["client_cpu_ns"]/z["ops"],
             total=lambda z:z["combined_cpu_ns"]/z["ops"],
             rss=lambda z:z["memory"]["combined_rss_kib"],
             pss=lambda z:z["memory"]["combined_pss_kib"],
             server_rss=lambda z:z["memory"]["server_rss_kib"],
             server_pss=lambda z:z["memory"]["server_pss_kib"],
             p95=lambda z:z["metrics"]["p95_ns"],
             p99=lambda z:z["metrics"]["p99_ns"],
             p999=lambda z:z["metrics"]["p999_ns"],
             lifecycle=lambda z:z["lifecycle_total_cpu_ns"]/z["ops"])
print("# Service binary value serialization. Fixed workload\n")
print("All 50 immutable plan rows are recorded with exact responses and identities. Sync compares the same ELF across two startup modes. Memory compares the original ELF with the study ELF, with Store<Vec<u8>, Vec<u8>> in both. No sync count is borrowed from instrumented performance rows. Sync P99.9 is unavailable with 1,536 samples per process; the read control uses 131,072. Combined memory is sampled peak client plus service, not an engine allocation estimate.\n")
print("| Cell | Arm | ops/s | Server/client/total CPU ns/op | Server RSS/PSS KiB | Combined RSS/PSS KiB | P95/P99/P99.9 µs | Lifecycle total CPU ns/op |")
print("|---|---|---:|---:|---:|---:|---:|---:|")
pairs={}
for cell in range(5):
    rr=[z for z in r if z["cell"]==cell]
    first=rr[0]
    label=f"{first['mode']} {first['clients']}×{first['value']}B {first['work']} {first['pass_name']}"
    base,new=("vec","bytes") if first["mode"]=="sync" else ("frozen-memory","study-memory")
    for arm in (base,new):
        xs=[z for z in rr if z["arm"]==arm]
        assert len(xs)==5
        d={k:st.median(fn(z) for z in xs) if fn(xs[0]) is not None else None for k,fn in metrics.items()}
        cpu="/".join(f"{d[k]:.0f}" for k in ("server","client","total"))
        sr=f"{d['server_rss']:.0f}/{d['server_pss']:.0f}"
        srp=f"{d['rss']:.0f}/{d['pss']:.0f}"
        tail="/".join(f"{d[k]/1000:.3f}" if d[k] is not None else "—" for k in ("p95","p99","p999"))
        print(f"| {label} | {arm} | {d['throughput']:.1f} | {cpu} | {sr} | {srp} | {tail} | {d['lifecycle']:.0f} |")
    p={}
    for k,fn in metrics.items():
        repeats=[]
        for rep in range(5):
            z={x["arm"]:x for x in rr if x["rep"]==rep}
            a,b=fn(z[new]),fn(z[base])
            if a is not None and b is not None:
                repeats.append(a/b)
        if repeats:
            p[k]=dict(median=st.median(repeats),low=min(repeats),high=max(repeats),
                      favorable=sum(x>1 if k=="throughput" else x<1 for x in repeats),all=repeats)
    pairs[label]=p
print("\n| Cell | Throughput | Server CPU | Total CPU | TCP P95 | TCP P99 | TCP P99.9 | Lifecycle total CPU |")
print("|---|---:|---:|---:|---:|---:|---:|---:|")
for label,d in pairs.items():
    def fmt(k):
        t=d.get(k)
        return f"{t['median']:.3f} [{t['low']:.3f},{t['high']:.3f}] {t['favorable']}/5" if t else "—"
    print("| "+label+" | "+" | ".join(fmt(k) for k in ("throughput","server","total","p95","p99","p999","lifecycle"))+" |")
print("\nPaired ratios are new/control. Lower is favorable except throughput. Initialization, complete oracle, cross-reopen verification, and process shutdown are all charged in lifecycle CPU. The common old seed creation is outside each process’s lifecycle, and its individual copy and reload are included. A separate control verifies identical frame bytes and actual successful sync/write counts.")
(Q/"pairs.json").write_text(json.dumps(pairs,indent=2)+"\n")

