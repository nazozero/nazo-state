#!/usr/bin/env python3
"""Verify every original receipt and its HDR buckets; recompute the frozen pairs."""
import argparse
import csv
import hashlib
import json
import math
import statistics
import sys
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("output", type=Path, help="contains plan.json, rounds.jsonl and raw/")
parser.add_argument("--verify-dir", type=Path, required=True, help="ce961375/acceptance")
parser.add_argument("--stock", type=Path, required=True, help="directory containing #79 memory_panel.py")
args = parser.parse_args()
sys.path[:0] = [str(args.verify_dir), str(args.stock)]
import verify
import memory_panel

out = args.output
plan_path = out / "plan.json"
plan = json.loads(plan_path.read_bytes())
memory_panel.CPUS = plan["environment"]["job_affinity"]
plan_hash = hashlib.sha256(plan_path.read_bytes()).hexdigest()
records = [json.loads(line) for line in (out / "rounds.jsonl").read_text().splitlines()]
jobs = plan["jobs"]
assert len(records) == len(jobs) == 48
assert len(set(j["id"] for j in jobs)) == 48
assert plan["servers"]["baseline"]["sha"] == "ce9613752e4dcde5eaca050302e612e53300a7e2"
assert plan["servers"]["candidate"]["sha"] == "89df60b57653f0ac139e5770e752e524cf85a49d"
assert plan["servers"]["baseline"]["elf_sha256"] != plan["servers"]["candidate"]["elf_sha256"]
assert plan["servers"]["baseline"]["files"]["Cargo.lock"] == plan["servers"]["candidate"]["files"]["Cargo.lock"]
source_checks = plan["harness_inputs"]
for suffix, mod in [("/acceptance/verify.py", verify), ("/memory_panel.py", memory_panel)]:
    assert [h for path,h in source_checks.items() if path.endswith(suffix)] == [verify.sha(mod.__file__)]
summary = []
for row, job in zip(records, jobs, strict=True):
    assert all(row[k] == v for k, v in job.items())
    assert row["plan_sha256"] == plan_hash
    assert row["client_elf_sha256"] == plan["client_elf_sha256"]
    assert row["server_elf_sha256"] == plan["servers"][job["arm"]]["elf_sha256"]
    src = out / "raw" / (job["id"] + ".json")
    assert verify.sha(src) == row["raw_sha256"] and verify.sha(src.with_suffix(".log")) == row["stderr_sha256"]
    raw = json.loads(src.read_bytes())
    verify.finite(raw)
    validated = memory_panel.evaluate(raw, job)
    assert all(row[k] == v for k,v in validated.items())
    assert row["correct"] and row["errors"] == row["returncode"] == 0 and row["verified_keys"] == 8192
    assert row["warmup_operations"] == 4096 and row["operations"] == 114688
    assert row["config"]["engine"] == "nazo-wire" and row["effective_config"]["mode"] == "Memory"
    assert row["effective_config"]["exe"] == plan["servers"][job["arm"]]["elf"]
    assert (row["effective_config"]["shards"], row["effective_config"]["io_threads"], row["config"]["threads"], row["config"]["pipeline"]) == (64,1,1,1)
    m = raw["result"]["measurement"]
    assert len(m["workers"]) == 1 and m["workers"][0]["operations"] == 114688
    assert m["maintenance_calls"] == m["maintenance_completion_seconds"] == 0
    duration = m["workers"][0]["elapsed_seconds"]
    clipped = duration < row["config"]["seconds"]
    assert row["wall_seconds"] == max(row["config"]["seconds"], duration)
    assert math.isclose(row["ops_per_s"], row["operations"] / row["wall_seconds"])
    role = "read" if job["cell"] == "get64" else "write"
    assert (row["read_commands"], row["write_commands"]) == ((114688,0) if role == "read" else (0,114688))
    h = row["latency"]["aggregate"]
    assert h == row["latency"][role]
    assert h["samples"] == (114688 if job["pass_name"] == "latency" else 0)
    assert row["config"]["seed"] == 0x805100 + job["rep"]
    summary.append({"id":row["id"], "cell":job["cell"], "pass_name":job["pass_name"], "rep":job["rep"], "arm":job["arm"],
                    "operations": row["operations"], "warmup":row["warmup_operations"], "verified_keys": row["verified_keys"],
                    "oracle_changed_keys":raw["result"]["oracle"]["changed_keys"], "checksum":m["checksum"], "role":role,
                    "elapsed_worker_s":duration, "elapsed_stock_s":row["wall_seconds"], "stock_floor_active":clipped,
                    "ops_per_s_actual":row["operations"]/duration, "ops_per_s_stock":row["ops_per_s"],
                    "ops_per_s_cpu_window":row["operations"]*1e9/row["cpu_window_ns"],
                    "total_cpu_ns_op":row["total_ns_op"], "server_cpu_ns_op":row["server_ns_op"], "client_cpu_ns_op":row["client_ns_op"],
                    "client_rss_kib":row["memory_peaks"]["client"]["rss_kib"], "server_rss_kib":row["memory_peaks"]["server"]["rss_kib"],
                    "client_pss_kib":row["memory_peaks"]["client"]["pss_kib"], "server_pss_kib":row["memory_peaks"]["server"]["pss_kib"],
                    "total_rss_kib":row["memory_peaks"]["total"]["rss_kib"], "total_pss_kib":row["memory_peaks"]["total"]["pss_kib"],
                    "samples":h["samples"], "p95_ns":h["p95_ns"], "p99_ns":h["p99_ns"], "p999_ns":h["p999_ns"]})

def save_csv(name, rows):
    with (out/name).open("w", newline="") as dst:
        w = csv.DictWriter(dst, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)

save_csv("network-processes.csv", summary)
reduced = []
cells = ["get64", "set64"]
for cell in cells:
    for observer in ["throughput", "latency"]:
        sub = [r for r in summary if (r["cell"], r["pass_name"]) == (cell, observer)]
        assert len(sub) == 12 and [r["arm"] for r in sub[::2]].count("baseline") == 3
        pairs = [(next(r for r in sub if r["rep"] == rep and r["arm"] == "baseline"),
                  next(r for r in sub if r["rep"] == rep and r["arm"] == "candidate")) for rep in range(1,7)]
        for b,c in pairs:
            assert (b["checksum"], b["oracle_changed_keys"]) == (c["checksum"], c["oracle_changed_keys"])
        metrics = (["ops_per_s_actual", "total_cpu_ns_op", "total_rss_kib", "total_pss_kib", "server_cpu_ns_op",
                    "client_cpu_ns_op", "server_rss_kib", "server_pss_kib", "client_rss_kib", "client_pss_kib",
                    "ops_per_s_stock", "ops_per_s_cpu_window"] if observer == "throughput" else ["p95_ns", "p99_ns", "p999_ns"])
        for metric in metrics:
            actual = [c[metric]/b[metric] for b,c in pairs]
            med = statistics.median(actual)
            higher_better = metric.startswith("ops_per_s")
            guard = 0.95 if higher_better else (1.1 if metric.startswith("p9") else 1.05)
            reduced.append({"cell":cell, "observer":observer, "metric":metric,
                            "baseline_level_median":statistics.median(b[metric] for b,c in pairs),
                            "candidate_level_median":statistics.median(c[metric] for b,c in pairs),
                            "paired_median":med, "min":min(actual), "max":max(actual),
                            "adverse_of_6":sum(v < 1 if higher_better else v > 1 for v in actual),
                            "threshold":guard, "median_crossed":med < guard if higher_better else med > guard,
                            **{f"pair_{i}":v for i,v in enumerate(actual,1)}})
save_csv("network-ratios.csv", reduced)
print("Verified original rows, zero errors and exact fixed work:", len(summary))
print("Eligible individual single-request HDR samples:", sum(r["samples"] for r in summary))
print("Stock 1-second floor active:", [r["id"] for r in summary if r["stock_floor_active"]])
print("Same complete signatures and final change counts in every two-arm pair.")
