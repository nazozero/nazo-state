#!/usr/bin/env python3
"""Validate common result signatures and summarize trial medians, not request tails."""

import argparse
import csv
import hashlib
import json
from collections import defaultdict
from pathlib import Path
from statistics import median
import sys

from run import make_jobs, read_validated_rows


def optional_median(rows, field):
    values = [int(row[field]) for row in rows if row[field] != ""]
    return median(values) if values else ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", nargs="+", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    groups = defaultdict(list)
    signatures = {}
    compatible = None
    coverage = defaultdict(lambda: defaultdict(set))
    for path in args.inputs:
        manifest = json.loads(path.with_suffix(path.suffix + ".manifest.json").read_text())
        parameters = manifest["parameters"]
        configuration = {
            key: manifest[key]
            for key in ["binary_sha256", "source_sha256", "compiler", "semantics", "memory_scope", "growth_semantics"]
        }
        configuration["measurement_parameters"] = {
            key: parameters[key]
            for key in ["cpu", "minimum_iterations", "passes", "warmup_passes", "order_seed"]
        }
        if compatible is None:
            compatible = configuration
        elif compatible != configuration:
            raise ValueError(f"{path}: differing binary, sources, compiler or measurement settings; summarize separately")
        jobs = make_jobs(parameters)
        if len(jobs) != manifest["job_count"]:
            raise ValueError(f"{path}: manifest job count differs from its parameters")
        rows = read_validated_rows(path, jobs, parameters["cpu"])
        if len(rows) != len(jobs):
            raise ValueError(f"{path}: incomplete run ({len(rows)}/{len(jobs)}); resume before producing final summary")
        for row in rows:
            contract = tuple(row[key] for key in ["scenario", "n", "seed", "iterations", "warmup_iterations"])
            signature = tuple(row[key] for key in ["checksum", "present", "absent", "final_len", "operations"])
            if contract in signatures and signatures[contract] != signature:
                raise ValueError(f"backend or repeat result mismatch: {contract}")
            signatures[contract] = signature
            cell = coverage[(row["scenario"], int(row["n"]))][row["backend"]]
            trial = (int(row["seed"]), int(row["repeat"]))
            if trial in cell:
                raise ValueError(f"duplicate seed/repeat trial across inputs: {row['backend']}, {contract}, {trial}")
            cell.add(trial)
            groups[(row["tier"], row["backend"], row["scenario"], int(row["n"]))].append(row)
    for cell, backends in coverage.items():
        expected = next(iter(backends.values()))
        if any(observed != expected for observed in backends.values()):
            raise ValueError(f"unequal seed/repeat coverage among compared backends: {cell}")
    config_id = hashlib.sha256(json.dumps(compatible, sort_keys=True).encode()).hexdigest()[:16]
    summaries = []
    for (tier, backend, scenario, n), rows in sorted(groups.items(), key=lambda item: (item[0][2], item[0][3], item[0][0], item[0][1])):
        timings = [float(row["ns_per_op"]) for row in rows]
        summaries.append({
            "config_id": config_id,
            "tier": tier, "backend": backend, "scenario": scenario, "n": n,
            "iterations": int(rows[0]["iterations"]), "warmup_iterations": int(rows[0]["warmup_iterations"]), "cpu": int(rows[0]["cpu"]),
            "trials": len(rows), "seeds": len({row["seed"] for row in rows}),
            "median_ns_per_op": median(timings), "min_trial_ns_per_op": min(timings), "max_trial_ns_per_op": max(timings),
            "median_initial_reserved_bytes": optional_median(rows, "initial_reserved_bytes"),
            "median_reserved_bytes": optional_median(rows, "reserved_bytes"),
            "median_overflow_len": optional_median(rows, "overflow_len"),
            "median_borrowed_len": optional_median(rows, "borrowed_len"),
            "primary_slots": optional_median(rows, "primary_slots"),
        })
    if not summaries:
        raise ValueError("no trials found")
    stream = args.output.open("w", newline="") if args.output else sys.stdout
    try:
        writer = csv.DictWriter(stream, fieldnames=list(summaries[0]))
        writer.writeheader()
        writer.writerows(summaries)
    finally:
        if args.output:
            stream.close()
    if args.output:
        args.output.with_suffix(args.output.suffix + ".manifest.json").write_text(json.dumps({"config_id": config_id, "configuration": compatible, "inputs": [str(path) for path in args.inputs]}, indent=2) + "\n")


if __name__ == "__main__":
    main()
