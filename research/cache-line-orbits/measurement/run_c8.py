#!/usr/bin/env python3
"""Focused equivalent-getter experiment; no unrelated mutation rerun."""
import argparse
import csv
import json
import os
import subprocess
import time

from run_c7 import ROOT, RESULTS, digest, cpu_stat, usage


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--source-checkpoint", required=True)
    parser.add_argument("--cpu", type=int, default=0)
    args = parser.parse_args()
    assert len(args.source_checkpoint) == 40 and all(c in "0123456789abcdef" for c in args.source_checkpoint)
    for name, expected in json.loads((RESULTS / "c8-source.json").read_text())["source_sha256"].items():
        assert digest(ROOT / name) == expected, f"C8 source changed: {name}"
    assert args.cpu in os.sched_getaffinity(0)
    controls = "word_certificate,word_certificate_two,word_certificate_side,word_explicit,hashbrown_boxed"
    common = ["--rounds", "5", "--filter", controls, "--scenarios", "hit,miss,dependent"]
    manifest = {
        "source_checkpoint": args.source_checkpoint,
        "runner_sha256": digest(__file__),
        "rust": "1.100.0", "edition": 2024,
        "driver_RUSTFLAGS": os.environ.get("RUSTFLAGS", ""),
        "source_hash_gate": "c8-source.json: every listed source matched before all runs",
        "scope": "Only successful, negative and dependent reads; physical layout and mutation controller unchanged",
        "order_policy": "five active structures, five rounds; each occupies every order position once",
        "affinity_is_not_isolation": True,
        "target_interpretation": "Compare structures within each target. Separate default/native runs do not isolate cross-run drift as a compiler causal effect.",
        "runs": [],
    }
    jobs = [
        ("c8-word-small.csv", "default", "", ROOT / "prototype/target/release/word_bench", ["--sizes", "128,16384,262144", "--ops", "262144", *common], 225),
        ("c8-word-large.csv", "default", "", ROOT / "prototype/target/release/word_bench", ["--sizes", "8388608", "--ops", "8388608", *common], 75),
        ("c8-native-word-small.csv", "native", "-C target-cpu=native", ROOT / "prototype/target/c8-native/release/word_bench", ["--sizes", "128,16384,262144", "--ops", "262144", *common], 225),
        ("c8-native-word-large.csv", "native", "-C target-cpu=native", ROOT / "prototype/target/c8-native/release/word_bench", ["--sizes", "8388608", "--ops", "8388608", *common], 75),
    ]
    binaries = json.loads((RESULTS / "c8-source.json").read_text())["word_bench_binaries"]
    for filename, target, rustflags, binary, arguments, expected_rows in jobs:
        assert digest(binary) == binaries[target]["sha256"], f"binary changed: {target}"
        command = [str(binary), *arguments]
        record = {"file": filename, "binary": "word_bench", "binary_sha256": digest(binary), "target": target, "RUSTFLAGS": rustflags, "command": command, "affinity": [args.cpu], "cpu_stat_before": cpu_stat()}
        before = usage()
        started = time.time()
        print(f"starting {filename}", flush=True)
        with (RESULTS / filename).open("w") as output, (RESULTS / (filename + ".log")).open("w") as error:
            result = subprocess.run(command, stdout=output, stderr=error, preexec_fn=lambda: os.sched_setaffinity(0, {args.cpu}))
        record.update({"exit": result.returncode, "seconds": time.time() - started, "csv_sha256": digest(RESULTS / filename), "cpu_stat_after": cpu_stat()})
        after = usage()
        record["child_resource_delta"] = {k: after[k] - before[k] for k in before}
        with (RESULTS / filename).open() as f:
            rows = list(csv.DictReader(f))
        record["csv_rows"] = len(rows)
        assert result.returncode == 0 and len(rows) == expected_rows
        assert all(None not in row and row["checksum"] == row["expected_checksum"] for row in rows)
        manifest["runs"].append(record)
        (RESULTS / "c8-runs.json").write_text(json.dumps(manifest, indent=2) + "\n")
        print(f"finished {filename}: rows={len(rows)}, seconds={record['seconds']:.3f}", flush=True)


if __name__ == "__main__":
    main()
