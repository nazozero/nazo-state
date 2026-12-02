#!/usr/bin/env python3
"""Aggregate component diagnostics without dropping any process."""
import csv
import json
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

path, study = Path(sys.argv[1]), sys.argv[2]
arms = {"components": ("prepared", "explicit"), "cmac": ("cmac",)}[study]
cells = defaultdict(dict)
for line in (path / "runs.jsonl").read_text().splitlines():
    row = json.loads(line)
    key = (row["keys"], row["domain"], row["workers"], row["hit"], row["mode"])
    record = (row["block"], row["engine"])
    assert record not in cells[key]
    assert row["ops"] == 2_097_152 * row["workers"]
    assert row["samples"] == (row["ops"] // 16 if row["mode"] == "sampled" else 0)
    assert (row["p999_ns"] is not None) == (row["samples"] >= 100_000)
    metrics = {
        "ops_s": row["ops"] * 1e9 / row["wall_ns"],
        "cpu_ns": row["process_ns"] / row["ops"],
        "worker_cpu_ns": row["worker_ns"] / row["ops"],
        "active_cores": row["process_ns"] / row["wall_ns"],
    }
    for m in ("p95_ns", "p99_ns", "p999_ns"):
        metrics[m] = row[m]
    cells[key][record] = metrics

result = []
assert len(cells) == (6 if study == "components" else 8)
for (keys, domain, workers, hit, mode), groups in sorted(cells.items()):
    assert len(groups) == (1 + len(arms)) * 6
    for arm in arms:
        summary = dict(arm=arm, keys=keys, domain=domain, workers=workers, hit=hit, mode=mode)
        for m, v in groups[(0, "stock")].items():
            if v is None:
                continue
            stock = [groups[(i, "stock")][m] for i in range(6)]
            other = [groups[(i, arm)][m] for i in range(6)]
            pair = [a/b for a,b in zip(other,stock,strict=True)]
            summary.update({m: median(pair), f"{m}_min": min(pair), f"{m}_max": max(pair),
                            f"{m}_wins": sum(n > 1 if m == "ops_s" else n < 1 for n in pair),
                            f"{m}_stock": median(stock), f"{m}_arm": median(other),
                            f"{m}_delta": median(a-b for a,b in zip(other,stock,strict=True))})
        result.append(summary)
        print(arm, keys, domain, workers, mode, "hit" if hit else "miss",
              " ".join(f"{m}={summary[m]:.3f}[{summary[m+'_min']:.3f},{summary[m+'_max']:.3f}]/{summary[m+'_wins']}"
                  for m in ("ops_s","cpu_ns","p999_ns") if m in summary),
              f"cpu_delta={summary['cpu_ns_delta']:.2f}")
fields = dict.fromkeys(k for row in result for k in row)
with (path / "ratios.csv").open("w", newline="") as f:
    table = csv.DictWriter(f, fieldnames=fields)
    table.writeheader()
    table.writerows(result)
