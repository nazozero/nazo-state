#!/usr/bin/env python3
"""Validate downloaded CI stability artifacts without running a measurement.

Run from the repository root after all four artifacts have been downloaded:
  taskset -c 8 python3 benchmarks/scripts/summarize_ci_stability.py

Each profile directory contains its original ZIP, artifact.json from GitHub,
provenance.json, observations.jsonl, status.json and stderr.txt. source-tree.json
records the actual checkout's commit/tree metadata retrieved through GitHub.
This produces JSON and CSV evidence, never a cross-host engine ranking.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import statistics
import zipfile

from summarize_stability import (
    CHECKPOINT_FIELDS, WINDOW_FIELDS, checkpoints, csv_file, require, soak,
)


PROFILES = ("nazo", "kevy", "valkey", "checkpoint")
EXPECTED_RUN = 46158723643
EXPECTED_BRANCH = "c4dc4793df4daab015da12c5ff258301a5bdf5e1"
EXPECTED_MEASUREMENT = "41c99b45d80a5611ce38c6999885c15463cc3c12"
CORE_MANIFESTS = {
    "Cargo.toml", "Cargo.lock", "benchmarks/Cargo.toml", "benchmarks/Cargo.lock",
    "benchmarks/build.rs",
}


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def git_blob_sha(data):
    return hashlib.sha1(b"blob " + str(len(data)).encode() + b"\0" + data).hexdigest()


def source_scope(path):
    return path.startswith(("src/", "benchmarks/src/")) or path in CORE_MANIFESTS


def verify_archive(directory):
    artifact = read_json(directory / "artifact.json")
    require(artifact["workflow_run"]["id"] == EXPECTED_RUN, "artifact run differs")
    require(artifact["workflow_run"]["head_sha"] == EXPECTED_BRANCH, "artifact branch differs")
    archives = list(directory.glob("*.zip"))
    require(len(archives) == 1, f"{directory}: expected exactly one original archive")
    archive = archives[0]
    digest = sha256(archive.read_bytes())
    api_digest = artifact.get("digest")
    if api_digest is not None:
        require(api_digest == f"sha256:{digest}", f"{archive}: GitHub artifact digest mismatch")
    require(archive.stat().st_size == artifact["size_in_bytes"], f"{archive}: archive size differs")
    with zipfile.ZipFile(archive) as zipped:
        require(zipped.testzip() is None, f"{archive}: ZIP CRC check failed")
        for name in ("provenance.json", "observations.jsonl", "status.json", "stderr.txt"):
            require(zipped.read(name) == (directory / name).read_bytes(),
                    f"{directory / name}: extracted file differs from original archive")
    return {
        "id": artifact["id"], "name": artifact["name"],
        "archive": archive.name, "sha256": digest, "size_in_bytes": archive.stat().st_size,
        "github_digest_matched": api_digest is not None,
    }


def verify_source(provenance, freeze, source_tree, repository):
    require(provenance["git_head"] == source_tree["commit_sha"], "CI checkout SHA differs")
    require(provenance["git_tree"] == source_tree["tree_sha"], "CI checkout tree differs")
    require(source_tree["branch_sha"] == EXPECTED_BRANCH, "CI branch SHA differs")
    require(not source_tree["truncated"], "remote source tree was truncated")
    actual = provenance["source_files_sha256"]
    expected = {path: digest for path, digest in freeze["source_files_sha256"].items()
                if source_scope(path)}
    require(set(expected) == {path for path in actual if source_scope(path)},
            "CI and local measurement source inventories differ")
    for path, digest in expected.items():
        require(actual[path] == digest, f"{path}: CI source differs from local measurement")
        data = (repository / path).read_bytes()
        require(sha256(data) == digest, f"{path}: current measurement source changed")
        require(git_blob_sha(data) == source_tree["files"][path],
                f"{path}: remote checkout tree differs from measured source")
    return sorted(expected)


def hardware(provenance):
    cpu = {row["field"].rstrip(":"): row["data"] for row in provenance["cpu"]["lscpu"]}
    wanted = ("Architecture", "CPU(s)", "On-line CPU(s) list", "Vendor ID", "Model name",
              "Thread(s) per core", "Core(s) per socket", "Socket(s)",
              "Hypervisor vendor", "Virtualization type")
    return {
        "cpu": {key: cpu[key] for key in wanted if key in cpu},
        "uname": provenance["uname"], "affinity": provenance["cpus_entire_process_tree"],
        "filesystem": provenance["filesystem"], "rustc": provenance["rustc"],
        "build_environment": provenance["build_environment"],
        "binary_sha256": provenance["binary_sha256"],
    }


def movement(values):
    present = [value for value in values if value is not None]
    first, last = values[0], values[-1]
    delta = last - first if first is not None and last is not None else None
    return {
        "first": first, "last": last, "min": min(present) if present else None,
        "max": max(present) if present else None, "last_minus_first": delta,
        "percent_change": delta / first * 100 if delta is not None and first else None,
        "available_windows": len(present),
    }


def memory_windows(path, profile, status):
    settings = {
        "workload": "churn", "threads": 8, "shards": 1024, "keys": 65536,
        "payload": 64, "ttl_ms": 20, "maintenance_ms": 100, "sample_every": 64,
        "seconds_per_window": 30, "windows": 60,
    }
    windows, config = soak(path, profile, settings)
    require(config["warmup"] == 1 and config["io_threads"] == 4,
            f"{profile}: initial warmup or I/O thread configuration differs")
    require(all(window["measured_seconds"] >= 30 - 1e-6 for window in windows),
            f"{profile}: a measured window is shorter than requested")
    completed = sum(row["operations"] for row in windows)
    measured = sum(row["measured_seconds"] for row in windows)
    observed = windows[-1]["observed_end_seconds"]
    require(measured >= 1800 - 1e-6 and observed >= measured,
            f"{profile}: insufficient total coverage")
    require(status["windows"] == 60 and status["completed_pairs"] == completed,
            f"{profile}: status disagrees with raw data")
    require(status["elapsed_seconds"] >= observed, f"{profile}: process duration is too short")
    metrics = {field: movement([row[field] for row in windows]) for field in
               ("tps", "sampled_peak_pss_kib", "sampled_peak_rss_kib", "cpu_cores",
                "p95_us", "p99_us", "p999_us", "latency_samples")}
    return windows, {
        "windows": len(windows), "completed_pairs": completed,
        "measured_seconds": measured, "observed_seconds": observed,
        "observation_minus_measured_seconds": observed - measured,
        "config_first_window": config, "metrics": metrics,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--results-dir", type=Path, default=Path("benchmarks/results/ci-stability"))
    parser.add_argument("--freeze", type=Path, default=Path("benchmarks/results/full-study-freeze.json"))
    args = parser.parse_args()
    repository = Path(__file__).resolve().parents[2]
    freeze = read_json(args.freeze)
    source_tree = read_json(args.results_dir / "source-tree.json")
    require(freeze["git_head"] == EXPECTED_MEASUREMENT, "unexpected local study source")
    summary = {
        "run_id": EXPECTED_RUN, "branch_sha": EXPECTED_BRANCH,
        "actual_checkout_sha": source_tree["commit_sha"], "actual_tree": source_tree["tree_sha"],
        "measurement_source_sha": freeze["git_head"],
        "checked_at_utc": datetime.now(timezone.utc).isoformat(),
        "interpretation": "finite within-job chronological observations; independent CI hosts are not engine performance repeats",
        "profiles": {},
    }
    all_windows = []
    maintenance = []
    for profile in PROFILES:
        directory = args.results_dir / profile
        archive = verify_archive(directory)
        provenance, status = read_json(directory / "provenance.json"), read_json(directory / "status.json")
        require(provenance["profile"] == profile and status["returncode"] == 0
                and status["verified"] is True, f"{profile}: producer did not verify successfully")
        sources = verify_source(provenance, freeze, source_tree, repository)
        detail = {
            "archive": archive, "hardware": hardware(provenance), "status": status,
            "source_files_matched_to_local_measurement": sources,
            "recorded_command": provenance["command"],
        }
        if profile == "checkpoint":
            start, maintenance, final = checkpoints(directory / "observations.jsonl", {
                "seconds": 1800, "threads": 8, "keys": 1024, "checkpoint_ms": 5000,
            })
            require(final["elapsed_seconds"] >= 1800 - 1e-6
                    and status["elapsed_seconds"] >= final["elapsed_seconds"],
                    "checkpoint: insufficient actual duration")
            require(status["committed_ops"] == final["committed_ops"]
                    and status["checkpoints"] == final["checkpoints"], "checkpoint: status disagrees")
            durations = [event["checkpoint_ms"] for event in maintenance]
            detail["observation"] = {
                "start": start, "final": final,
                "checkpoint_ms": {"min": min(durations), "median": statistics.median(durations),
                                  "max": max(durations), "sum": sum(durations)},
                "wal_bytes_before": movement([event["wal_bytes_before"] for event in maintenance]),
                "wal_bytes_after": movement([event["wal_bytes_after"] for event in maintenance]),
            }
        else:
            windows, detail["observation"] = memory_windows(directory / "observations.jsonl", profile, status)
            all_windows.extend(windows)
        summary["profiles"][profile] = detail
    # Write derived files only after all four archives and observations validate.
    csv_file(args.results_dir / "windows.csv", WINDOW_FIELDS, all_windows)
    csv_file(args.results_dir / "checkpoints.csv", CHECKPOINT_FIELDS, maintenance)
    (args.results_dir / "verification.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"validated_profiles": list(summary["profiles"]),
                      "windows": len(all_windows), "checkpoints": len(maintenance)}))


if __name__ == "__main__":
    main()
