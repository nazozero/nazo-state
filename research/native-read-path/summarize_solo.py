#!/usr/bin/env python3
"""Summarize the one-engine-per-process seven-metric hotspot control."""
import csv
import json
import sys
from pathlib import Path
from statistics import median

root = Path(sys.argv[1])
rows = {}
for line in (root / "runs.jsonl").read_text().splitlines():
    r = json.loads(line)
    assert (r["keys"], r["domain"], r["workers"], r["hit"], r["payload"]) == (65536,64,4,True,64)
    index = (r["engine"], r["mode"], r["block"])
    assert index not in rows
    assert r["ops"] == 8_388_608
    assert r["samples"] == (524_288 if r["mode"] == "sampled" else 0)
    assert (r["p999_ns"] is not None) == (r["samples"] >= 100_000)
    rows[index] = r
assert len(rows) == 24

metrics = {
    "Mops_s": lambda r: 1e3*r["ops"]/r["wall_ns"],
    "CPU_ns_op": lambda r: r["process_ns"]/r["ops"],
    "RSS_KiB": lambda r: r["rss_kib"],
    "PSS_KiB": lambda r: r["pss_kib"],
    "P95_ns": lambda r: r["p95_ns"],
    "P99_ns": lambda r: r["p99_ns"],
    "P999_ns": lambda r: r["p999_ns"],
}
data = []
for metric, value in metrics.items():
    mode = "sampled" if metric.startswith("P9") else "none"
    nazo = [value(rows[("nazo",mode,i)]) for i in range(6)]
    kevy = [value(rows[("kevy",mode,i)]) for i in range(6)]
    ratios = [n/k for n,k in zip(nazo,kevy,strict=True)]
    result = {"metric":metric,"mode":mode, "nazo_median":median(nazo),"kevy_median":median(kevy),
              "ratio_median":median(ratios),"ratio_min":min(ratios),"ratio_max":max(ratios),
              "nazo_wins":sum(r>1 if metric=="Mops_s" else r<1 for r in ratios)}
    data.append(result)
    print(metric, mode, *(f"{v:.4f}" if isinstance(v,float) else str(v) for v in list(result.values())[2:]))

with (root/"seven.csv").open("w",newline="") as f:
    output=csv.DictWriter(f,fieldnames=data[0].keys())
    output.writeheader()
    output.writerows(data)
