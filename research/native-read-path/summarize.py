#!/usr/bin/env python3
"""Keep every run and report paired ratios, including ranges and win counts."""
from collections import defaultdict
from pathlib import Path
from statistics import median
import csv
import json
import sys

root = Path(sys.argv[1])
def read(name):
    return [json.loads(line) for line in (root / name).read_text().splitlines()]

cells = defaultdict(dict)
for row in read("runs.jsonl"):
    cell = (row["keys"], row["domain"], row["workers"], row["hit"], row["mode"])
    key = (row["block"], row["engine"])
    assert key not in cells[cell]
    cells[cell][key] = row
    assert row["ops"] == 2_097_152 * row["workers"]
    expected = row["ops"] // 16 if row["mode"] == "sampled" else 0
    assert row["samples"] == expected
    assert row["p999_ns"] is None if expected == 0 else row["p999_ns"] is not None

def metric(row):
    return {"ops_s": row["ops"] * 1e9 / row["wall_ns"],
            "cpu_ns": row["process_ns"] / row["ops"],
            "worker_cpu_ns": row["worker_ns"] / row["ops"],
            "active_cores": row["process_ns"] / row["wall_ns"],
            **{m: row[m] for m in ("p95_ns", "p99_ns", "p999_ns")}}

summary, ratios = [], []
for cell, arms in sorted(cells.items()):
    keys, domain, workers, hit, mode = cell
    identity = dict(keys=keys, domain=domain, workers=workers, hit=hit, mode=mode)
    blocks = [n for n in range(6) if all((n, e) in arms for e in ("nazo", "kevy", "filter"))]
    if not blocks:
        continue
    vals = {e: [metric(arms[(n, e)]) for n in blocks] for e in ("nazo", "kevy", "filter")}
    for e, rows in vals.items():
        entry = dict(identity, engine=e, pairs=len(blocks))
        for m in rows[0]:
            if rows[0][m] is not None:
                sample = [r[m] for r in rows]
                entry.update({m: median(sample), f"{m}_min": min(sample), f"{m}_max": max(sample)})
        summary.append(entry)
    for a, b in (("nazo", "kevy"), ("filter", "nazo")):
        entry = dict(identity, a=a, b=b, pairs=len(blocks))
        for m in vals[a][0]:
            if vals[a][0][m] is not None:
                sample = [x[m]/y[m] for x,y in zip(vals[a], vals[b], strict=True)]
                better = (lambda x: x > 1) if m == "ops_s" else (lambda x: x < 1)
                entry.update({m: median(sample), f"{m}_min": min(sample), f"{m}_max": max(sample),
                              f"{m}_wins": sum(better(x) for x in sample)})
        ratios.append(entry)
assert len(summary) == 48 and len(ratios) == 32 and all(r["pairs"] == 6 for r in ratios)

def save(name, rows):
    fields = dict.fromkeys(k for r in rows for k in r)
    with (root / name).open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)

save("absolute.csv", summary)
save("ratios.csv", ratios)
predicates = [{**r, "tag_false_eq_per_key": (r["candidates"] - r["matching_hashes"])/r["domain"]}
              for r in read("predicates.jsonl")]
assert len(predicates) == 30
save("predicates.csv", predicates)
for r in ratios:
    if (r["keys"], r["domain"], r["workers"], r["hit"]) == (65536, 65536, 4, True) or r["a"] == "filter":
        print(r["keys"], r["domain"], r["workers"], "hit" if r["hit"] else "miss", r["mode"],
              f'{r["a"]}/{r["b"]}', *(f'{m}={r[m]:.3f}[{r[m+"_min"]:.3f},{r[m+"_max"]:.3f}]/{r[m+"_wins"]}'
                for m in ("ops_s", "cpu_ns", "p999_ns") if m in r))
