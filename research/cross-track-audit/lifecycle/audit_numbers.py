#!/usr/bin/env python3
"""Recompute retained data; never run a benchmark or import its summarizer."""
import argparse
from collections import defaultdict
import csv
import gzip
import hashlib
import json
from pathlib import Path
from statistics import median
import subprocess


def rows(path):
    with path.open(newline="") as f:
        return list(csv.DictReader(f))


def group(data, fields):
    out = defaultdict(list)
    for r in data:
        out[tuple(r[k] for k in fields)].append(r)
    return out


def shas(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--frozen", type=Path, required=True)
    ap.add_argument("--repo", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    result = {"checker_sha256": shas(Path(__file__)), "classification": "retained-data arithmetic audit; no timing reruns", "files": {}}

    def record(path, count):
        result["files"][str(path.relative_to(args.frozen))] = {"sha256": shas(path), "rows": count}

    hash_checks = []
    for rel, commitkey, hasheskey, prefix in [
        ("2/research/concurrency/results/matrix-1/environment.json", "research_commit", "source_sha256", ""),
        ("2/research/concurrency/results/matrix-2/environment.json", "research_commit", "source_sha256", ""),
        ("4/research/independent-state-model/results/round1/environment.json", "source_sha", "source_hashes", "research/independent-state-model/deadline-lab/"),
        ("4/research/independent-state-model/results/round2/environment.json", "source_sha", "source_hashes", "research/independent-state-model/deadline-lab/"),
        ("17/research/math-physics-round2/results/initial/manifest.json", "source_commit", "source_sha256", ""),
        ("17/research/math-physics-round2/results/strengthened/manifest.json", "source_commit", "source_sha256", ""),
    ]:
        d = json.loads((args.frozen / rel).read_text())
        for path, expected in d.get(hasheskey, {}).items():
            actual = hashlib.sha256(subprocess.check_output(["git", "show", d[commitkey] + ":" + prefix + path], cwd=args.repo)).hexdigest()
            assert actual == expected, (rel, path)
            hash_checks.append({"commit": d[commitkey], "path": prefix + path, "sha256": actual})
    result["source_hash_checks"] = hash_checks

    all_concurrency = []
    for batch in ("matrix-1", "matrix-2"):
        path = args.frozen / "2/research/concurrency/results" / batch / "runs.csv"
        rs = rows(path); record(path, len(rs)); all_concurrency += rs
        for r in rs:
            assert abs(int(r["operations"]) / float(r["seconds"]) - float(r["ops_per_second"])) <= 0.002
            assert int(r["writes"]) <= int(r["operations"])
            assert int(r["min_worker_ops"]) * int(r["threads"]) <= int(r["operations"]) <= int(r["max_worker_ops"]) * int(r["threads"])
            qs = [int(r[k]) for k in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "sampled_max_ns")]
            assert qs == sorted(qs)
        groups = group(rs, ("backend", "scenario", "threads"))
        assert all(len(v) == 3 for v in groups.values())
        if batch == "matrix-2":
            pairs = []
            for scenario in sorted(set(r["scenario"] for r in rs)):
                mids = {b: median(float(r["ops_per_second"]) for r in groups[(b, scenario, "8")])
                        for b in sorted(set(r["backend"] for r in rs))}
                control = max(mids[b] for b in ("pair-rwlock", "pair-mutex"))
                pairs.append({"scenario": scenario, "median_ops_per_second": mids,
                              "packed_over_best_pair": mids["packed-sc"] / control,
                              "split_over_best_pair": mids["split-sc"] / control})
            result["concurrency"] = {"rows": len(all_concurrency), "matrix2_ratios": pairs,
                "raw_latency_samples": "not retained upstream; quantiles cannot be independently reconstructed"}

    coverage_results = []
    for batch in ("round1", "round2"):
        base = args.frozen / "4/research/independent-state-model/results" / batch
        ts, ws = rows(base / "timings.csv"), rows(base / "work.csv")
        record(base / "timings.csv", len(ts)); record(base / "work.csv", len(ws))
        for r in ts:
            assert int(r["lifecycle_ns"]) == int(r["elapsed_ns"]) + int(r["drain_ns"])
            assert min(int(r[k]) for k in ("setup_ns", "elapsed_ns", "set_ns", "cleanup_ns", "drain_ns")) >= 0
        groups = group(ts, ("scenario", "n", "kind"))
        assert all(len(v) == (9 if batch == "round1" else 11) for v in groups.values())
        for _, rs in group(ws, ("scenario", "n")).items():
            for name in ("trace_digest", "output_digest", "drain_digest", "removed", "drain_removed"):
                assert len(set(r[name] for r in rs)) == 1
        kinds = sorted(set(r["kind"] for r in ts))
        comparisons = []
        for scenario, n in sorted(set((r["scenario"], r["n"]) for r in ts)):
            variants = {}
            for kind in kinds:
                vs = groups[(scenario, n, kind)]
                variants[kind] = {
                    "active_ns": median(int(r["elapsed_ns"]) for r in vs),
                    "active_drain_ns": median(int(r["lifecycle_ns"]) for r in vs),
                    "setup_active_drain_ns": median(int(r["setup_ns"]) + int(r["lifecycle_ns"]) for r in vs),
                }
            candidate = variants["coverage_tree"]
            best = {cost: min((v[cost], k) for k, v in variants.items() if k != "coverage_tree")
                    for cost in candidate}
            comparisons.append({"scenario": scenario, "n": int(n), "coverage": candidate,
                                "best_controls": {k: {"time_ns": v[0], "kind": v[1]} for k, v in best.items()},
                                "all_phase_medians_ns": variants})
        coverage_results.append({"batch": batch, "timed_rows": len(ts), "work_rows": len(ws),
                                 "comparisons": comparisons,
                                 "coverage_strict_wins": {cost: sum(r["coverage"][cost] < r["best_controls"][cost]["time_ns"] for r in comparisons)
                                                          for cost in ("active_ns", "active_drain_ns", "setup_active_drain_ns")}})
    result["coverage"] = coverage_results

    space_results = []
    base = args.frozen / "5/research/spacetime/results"
    for batch in ("components", "strengthened", "cohorts", "strengthened-cohorts", "minimal-cohorts"):
        path = base / batch / "trials.csv"
        rs = rows(path); record(path, len(rs))
        if "engine" in rs[0]:
            for r in rs:
                assert abs(float(r["ns_per_op"]) - int(r["elapsed_ns"]) / int(r["timed_ops"])) <= 0.000051
            groups = group(rs, ("scenario", "partition", "n", "cells", "seed", "trial"))
            for vs in groups.values():
                for name in ("checksum", "removed", "resident", "timed_ops"):
                    assert len(set(v[name] for v in vs)) == 1
            for r in rs:
                if r["scenario"] == "renew_min_sweep" and r["engine"] in ("flat", "global", "tree"):
                    assert int(r["examined"]) == int(r["cycles"]) * int(r["n"])
                    assert int(r["removed"]) == 0
            keys = ("engine", "scenario", "partition", "n", "cells")
            medians = [{"key": key, "median_elapsed_ns": median(int(r["elapsed_ns"]) for r in vs),
                        "median_ns_per_op": median(int(r["elapsed_ns"]) / int(r["timed_ops"]) for r in vs)}
                       for key, vs in sorted(group(rs, keys).items())]
        else:
            groups = group(rs, ("n", "groups", "seed", "trial"))
            for vs in groups.values():
                for name in ("checksum", "read_ops", "renew_ops", "invalidate_ops", "resident_records_after_invalidation"):
                    assert len(set(v[name] for v in vs)) == 1
                assert all(v["boundary_and_no_revival_checks"] == "True" for v in vs)
            medians = [{"key": key,
                        **{cost: median(int(r[cost]) / int(r[den]) for r in vs)
                           for cost, den in (("read_ns", "read_ops"), ("renew_ns", "renew_ops"), ("invalidate_ns", "invalidate_ops"))}}
                       for key, vs in sorted(group(rs, ("name", "n", "groups")).items())]
        space_results.append({"batch": batch, "rows": len(rs), "matched_groups": len(groups), "medians": medians})
    assert sum(r["rows"] for r in space_results) == 1150
    result["spacetime"] = space_results

    physics = []
    for batch in ("smoke", "initial", "adaptive-smoke", "strengthened"):
        base = args.frozen / "17/research/math-physics-round2/results" / batch
        ts = rows(base / "trials.csv")
        with gzip.open(base / "raw.jsonl.gz", "rt") as f:
            raw = [json.loads(line) for line in f]
        record(base / "trials.csv", len(ts)); record(base / "raw.jsonl.gz", len(raw))
        assert len(ts) == len(raw)
        index = {int(r["ordinal"]): r for r in ts}
        assert len(index) == len(raw)
        sample_count = 0
        for d in raw:
            r = index[d["ordinal"]]
            for key in d.keys() & r.keys():
                assert str(d[key]) == r[key], (batch, key)
            latency = sorted(d["latency_ns"])
            sample_count += len(latency)
            assert int(r["latency_samples"]) == len(latency)
            for field, num, den in (("sample_p50_ns", 1, 2), ("sample_p99_ns", 99, 100), ("sample_p99.9_ns", 999, 1000)):
                q = latency[(len(latency) * num + den - 1) // den - 1] if latency else 0
                assert int(r[field] or 0) == q
            assert int(r["sample_max_ns"] or 0) == (max(latency) if latency else 0)
            assert int(r["maintenance_sample_max_ns"]) == max(d["maintenance_latency_ns"], default=0)
            assert int(r["lifecycle_ns"]) == d["foreground_ns"] + d["maintenance_ns"]
        medians = []
        for key, vs in sorted(group(ts, ("workload", "n", "workers", "variant")).items()):
            medians.append({"key": key,
                            "recorded_cycle_ns_per_completed": median(int(r["lifecycle_ns"]) / int(r["successful"]) for r in vs),
                            "population_reset_cycle_ns_per_completed": median((int(r["population_ns"]) + int(r["excluded_reset_ns"]) + int(r["lifecycle_ns"])) / int(r["successful"]) for r in vs)})
        physics.append({"batch": batch, "rows": len(ts), "samples_recomputed": sample_count, "medians": medians})
    result["physics"] = physics
    result["limits"] = [
        "These arithmetic checks cannot establish physical isolation or hardware causality.",
        "Inclusive sums charge every separately retained setup/reset/active/drain field; they are not complete wall-clock object lifetimes.",
        "Constructor/destructor, omitted setup or recovery work cannot be reconstructed from missing timers and are never assigned zero cost.",
        "No old measurement binary was replayed; source identities are checked against fixed Git objects.",
    ]
    args.out.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"concurrency_rows": len(all_concurrency), "coverage_timed_rows": sum(r["timed_rows"] for r in coverage_results),
                      "spacetime_rows": sum(r["rows"] for r in space_results), "physics_rows": sum(r["rows"] for r in physics),
                      "physics_samples_recomputed": sum(r["samples_recomputed"] for r in physics), "source_hashes_verified": len(hash_checks),
                      "coverage_wins": [(r["batch"], r["coverage_strict_wins"]) for r in coverage_results]}))


if __name__ == "__main__":
    main()
