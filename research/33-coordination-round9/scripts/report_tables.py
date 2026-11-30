#!/usr/bin/env python3
"""Readable complete tables from the verified full summary; never reruns a job."""
import csv
import json
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parents[1]
summary = json.loads((HERE / "results/processed/summary.json").read_text())
assert summary["complete"] == summary["expected_jobs"] == 330
assert not any(summary[k] for k in ["missing", "incomplete_attempts", "failures"])
rows = summary["rows"]
cases = list(dict.fromkeys(r["case"] for r in rows))


def cell(values, scale=1):
    values = [v / scale for v in values if v is not None]
    if not values:
        return "—"
    assert len(values) == 3
    return f"{statistics.median(values):.6g} [{min(values):.6g}, {max(values):.6g}]"


lines = [
    "# Complete absolute observations and direct paired comparisons", "",
    "All cells are descriptive medians [minimum, maximum] of three observations. "
    "Absolute backend medians are not used to derive paired ratios. CPU/op is "
    "raw process CPU divided by complete public calls in the throughput pass. "
    "Latency comes only from the independent latency pass. A two-key or 256-key "
    "transaction counts as one public call, not as two or 256 point operations.", "",
    "One-worker durable P99.9 is unavailable (5,000 write samples per run). "
    "All nonempty normal roles and the other durable roles have at least "
    "100,000 latency samples per run. No missing quantile is replaced.", "",
]
for case in cases:
    lines += [f"## {case}", "",
              "| Backend | M calls/s | Process CPU ns/call | Read P99 / P99.9, µs | Write P99 / P99.9, µs |",
              "|---|---:|---:|---:|---:|"]
    for backend in ["f8", "reverse", "candidate", "kevy"]:
        ts = [r for r in rows if r["case"] == case and r["backend"] == backend and r["phase"] == "throughput"]
        ls = [r for r in rows if r["case"] == case and r["backend"] == backend and r["phase"] == "latency"]
        if not ts:
            continue
        assert len(ts) == len(ls) == 3
        metric = lambda rs, key, scale: cell([r["metrics"][key] for r in rs], scale)
        cpu_suffix = " †" if not all(r["cpu_qualified"] for r in ts) else ""
        cells = [backend, metric(ts, "throughput", 1e6), metric(ts, "cpu_ns_op", 1) + cpu_suffix]
        for role in ["read", "write"]:
            cells.append(" / ".join(metric(ls, f"{role}_{q}_ns", 1000) for q in ["p99", "p999"]))
        lines.append("| " + " | ".join(cells) + " |")
    lines += ["", "Direct matched-repeat ratios (numerator / denominator):", "",
              "| Pair | Throughput | CPU/op | Read P99 / P99.9 | Write P99 / P99.9 |",
              "|---|---:|---:|---:|---:|"]
    for other, base in [("candidate", "f8"), ("reverse", "f8"), ("candidate", "reverse"), ("kevy", "f8")]:
        cs = {c["metric"]: c for c in summary["comparisons"] if c["case"] == case and c["numerator"] == other and c["denominator"] == base}
        if not cs:
            continue
        def ratio(metric):
            c = cs.get(metric)
            if c is None:
                return "—"
            assert c["count"] == 3
            return cell([p["ratio"] for p in c["pairs"]])
        lines.append("| " + " | ".join([
            f"{other}/{base}", ratio("throughput"), ratio("cpu_ns_op"),
            ratio("read_p99_ns") + " / " + ratio("read_p999_ns"),
            ratio("write_p99_ns") + " / " + ratio("write_p999_ns"),
        ]) + " |")
    lines.append("")
lines += ["† At least one raw CPU observation failed the predeclared qualification. "
          "Its value remains visible and cannot support CPU adoption.", ""]
(HERE / "results/processed/TABLES.md").write_text("\n".join(lines))

with (HERE / "results/processed/observations.csv").open("w", newline="") as f:
    fields = ["id", "panel", "case", "repeat", "backend", "phase", "operations", "reads", "writes", "cpu_qualified"]
    metrics = sorted(set(k for r in rows for k in r["metrics"]))
    writer = csv.DictWriter(f, fieldnames=fields + metrics)
    writer.writeheader()
    for row in rows:
        writer.writerow({**{k: row[k] for k in fields}, **row["metrics"]})
print(json.dumps({"cases": len(cases), "observations": len(rows), "cpu_qualified": summary["cpu_qualified"]}))
