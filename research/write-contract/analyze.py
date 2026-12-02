#!/usr/bin/env python3
"""Recompute every displayed median/pair from retained child JSON, without reruns."""
import collections
import json
from pathlib import Path
import statistics as st

ROOT=Path(__file__).resolve().parent
metric={"ops/s":lambda r:r["ops"]*1e9/r["elapsed_ns"],"CPU ns/op":lambda r:r["cpu_ns"]/r["ops"],
        "RSS KiB":lambda r:r["rss_kib"],"PSS KiB":lambda r:r["pss_kib"],
        "P95 us":lambda r:r["p95_ns"]/1000,"P99 us":lambda r:r["p99_ns"]/1000,"P99.9 us":lambda r:r["p999_ns"]/1000}
summary={};text=["# Recorded performance", "", "Four paired rounds; medians of independent processes. Throughput/CPU/RSS/PSS use untimed passes; percentiles use separate timed passes. No cross-host ranking. Raw observations remain in results/.", ""]
for panel,expected in [("baseline",112),("write",80),("maintenance",16),("counts",12)]:
    rows=[json.loads(l) for l in (ROOT/"results"/(panel+".jsonl")).read_text().splitlines()]
    assert len(rows)==expected and all(r["exit"]==0 for r in rows)
    assert len({(r["round"],r["source"],r["mode"],r["work"],r["callers"],r["bytes"],r["observation"]) for r in rows})==len(rows)
    if panel=="counts":
        summary[panel]={"rows":len(rows),"allocation_counts":[]}
        text += ["## Allocation counting", "", "Separate instrumented passes, including driver allocations; these are counts, not uninstrumented performance.", "", "| Source / mode | Callers | Allocations/op | Allocated bytes/op |", "|---|---:|---:|---:|"]
        for r in rows:
            if r["observation"]!="alloc":continue
            row={"source":r["source"],"mode":r["mode"],"callers":r["callers"],"allocations_per_op":r["allocations"]/r["ops"],"allocated_bytes_per_op":r["allocated_bytes"]/r["ops"]}
            summary[panel]["allocation_counts"].append(row)
            text.append(f"| {r['source']} / {r['mode']} | {r['callers']} | {row['allocations_per_op']:.4f} | {row['allocated_bytes_per_op']:.3f} |")
        text.append("")
        continue
    groups=collections.defaultdict(list)
    for r in rows:groups[r["work"],r["callers"],r["bytes"],r["source"],r["mode"],r["observation"]].append(r)
    stats=[]
    text += [f"## {panel}","", "| Work / callers / B | Source / mode | "+" | ".join(metric)+" |", "|"+"---|"*(2+len(metric))]
    for cell in sorted({k[:-1] for k in groups}):
        row={"cell":cell}
        for name,fn in metric.items():
            rs=groups[cell+("latency" if name.startswith("P9") else "throughput",)]
            assert len(rs)==4
            values=[fn(r) for r in rs]
            row[name]={"median":st.median(values),"min":min(values),"max":max(values)}
        stats.append(row)
        work,callers,size,source,mode=cell
        text.append(f"| {work} / {callers} / {size} | {source} / {mode} | "+" | ".join(f"{row[m]['median']:,.3f}" for m in metric)+" |")
    summary[panel]={"rows":len(rows),"cells":stats,"pairs":[]}
    text += ["", "Paired candidate/reference ratios: throughput >1 is faster; CPU and tail <1 are lower. These are contract-specific comparisons, not a common reliability ranking.","", "| Work / callers / B | Metric | Median | Range | Favorable pairs |", "|---|---|---:|---|---:|"]
    for work,callers,size,contract in sorted({k[:3]+(k[4] if panel=="baseline" else "compare",) for k in groups}):
        modes=sorted({(k[3],k[4]) for k in groups if k[:3]==(work,callers,size)})
        if panel=="baseline":
            mode=contract;ref=("main",mode);cand=("candidate",mode)
        elif panel=="write":ref=("a2","a2");cand=("candidate","write")
        else:ref=("candidate","sync");cand=("candidate","write")
        for name in ["ops/s","CPU ns/op","P99.9 us"]:
            obs="latency" if name.startswith("P9") else "throughput"
            left=sorted(groups[(work,callers,size)+ref+(obs,)],key=lambda r:r["round"])
            right=sorted(groups[(work,callers,size)+cand+(obs,)],key=lambda r:r["round"])
            ratios=[]
            for a,b in zip(left,right):
                assert all(a[k]==b[k] for k in ["ops","seed","cycles","maintenance","round"])
                ratios.append(metric[name](b)/metric[name](a))
            favorable=sum(v>1 if name=="ops/s" else v<1 for v in ratios)
            pair={"cell":[work,contract,callers,size],"metric":name,"ratios":ratios,"median":st.median(ratios),"min":min(ratios),"max":max(ratios),"favorable":favorable}
            summary[panel]["pairs"].append(pair)
            text.append(f"| {work} {contract} / {callers} / {size} | {name} | {pair['median']:.3f} | {min(ratios):.3f}–{max(ratios):.3f} | {favorable}/4 |")
    text.append("")
    if panel=="maintenance":
        fields={"barrier ms":("barrier_ns",1e6),"checkpoint ms":("checkpoint_ns",1e6),"max checkpoint ms":("checkpoint_max_ns",1e6),"logical WAL B":("wal_bytes",1),"cycle high WAL B":("wal_peak_bytes",1),"allocated disk B":("allocated_disk_bytes",1),"Drop ms":("drop_ns",1e6),"reopen + verify ms":("reopen_ns",1e6)}
        text += ["Maintenance costs, untimed-pass medians. Eight cycles per process; these costs are included in the execution window except Drop/reopen. Disk allocation is not encoded-byte efficiency.", "", "| Mode | "+" | ".join(fields)+" |", "|"+"---|"*(1+len(fields))]
        summary[panel]["lifecycle"]={}
        for mode in ["sync","write"]:
            rs=[r for r in rows if r["mode"]==mode and r["observation"]=="throughput"]
            values={label:st.median(r[key]/scale for r in rs) for label,(key,scale) in fields.items()}
            summary[panel]["lifecycle"][mode]=values
            text.append(f"| {mode} | "+" | ".join(f"{v:,.3f}" for v in values.values())+" |")
        text.append("")

rows=[json.loads(l) for l in (ROOT/"results/memory-isolation.jsonl").read_text().splitlines()]
assert len(rows)==18 and all(r["exit"]==0 for r in rows)
assert len({(r["round"],r["source"]) for r in rows})==18
groups={source:sorted([r for r in rows if r["source"]==source],key=lambda r:r["round"]) for source in {r["source"] for r in rows}}
assert all(len(rs)==6 for rs in groups.values())
summary["memory_isolation"]={"rows":18,"cells":{},"pairs":{}}
text += ["## Memory follow-up control", "", "Six balanced orders, 1,048,576 operations, same retained ELF and public API; an additional build omits Write adapter monomorphizations. Diagnostic only: it does not discard or replace the original short-panel regression. Untimed passes provide no latency samples.", "", "| Source | ops/s | CPU ns/op | RSS KiB | PSS KiB |", "|---|---:|---:|---:|---:|"]
for source,rs in sorted(groups.items()):
    values={name:st.median(metric[name](r) for r in rs) for name in ["ops/s","CPU ns/op","RSS KiB","PSS KiB"]}
    summary["memory_isolation"]["cells"][source]=values
    text.append(f"| {source} | "+" | ".join(f"{v:,.3f}" for v in values.values())+" |")
text += ["", "| Candidate / main | Metric | Paired median | Range | Favorable pairs |", "|---|---|---:|---|---:|"]
for source in ["candidate_all","candidate_no_write_adapter"]:
    summary["memory_isolation"]["pairs"][source]={}
    for name in ["ops/s","CPU ns/op"]:
        ratios=[]
        for a,b in zip(groups["main"],groups[source]):
            assert all(a[k]==b[k] for k in ["ops","seed","cycles","maintenance","round"])
            ratios.append(metric[name](b)/metric[name](a))
        pair={"ratios":ratios,"median":st.median(ratios),"min":min(ratios),"max":max(ratios),"favorable":sum(v>1 if name=="ops/s" else v<1 for v in ratios)}
        summary["memory_isolation"]["pairs"][source][name]=pair
        text.append(f"| {source} | {name} | {pair['median']:.3f} | {pair['min']:.3f}–{pair['max']:.3f} | {pair['favorable']}/6 |")
text.append("")
(ROOT/"results/summary.json").write_text(json.dumps(summary,indent=2)+"\n")
(ROOT/"TABLES.md").write_text("\n".join(text).rstrip()+"\n")
print("220 original + 18 diagnostic processes: all present, unique, successful; pair contracts agree")
