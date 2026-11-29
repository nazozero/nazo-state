#!/usr/bin/env python3
"""Source-gated certificate comparison; rotated selected controls, serial runs."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import time

ROOT = Path(__file__).resolve().parent.parent
RESULTS = ROOT / "results"


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def cpu_stat():
    try:
        return [line for line in Path("/proc/stat").read_text().splitlines() if line.startswith("cpu")]
    except OSError:
        return []


def usage():
    u = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {k: getattr(u, k) for k in ("ru_utime", "ru_stime", "ru_minflt", "ru_majflt", "ru_nvcsw", "ru_nivcsw")}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--source-checkpoint", required=True)
    parser.add_argument("--cpu", type=int, default=0)
    args = parser.parse_args()
    assert len(args.source_checkpoint) == 40 and all(c in "0123456789abcdef" for c in args.source_checkpoint)
    for name, expected in json.loads((RESULTS / "c7-source.json").read_text())["source_sha256"].items():
        assert digest(ROOT / name) == expected, f"C7 source changed: {name}"
    assert args.cpu in os.sched_getaffinity(0)
    binary = ROOT / "prototype/target/release/word_bench"
    manifest = {
        "source_checkpoint": args.source_checkpoint,
        "runner_sha256": digest(__file__),
        "rust": "1.100.0", "edition": 2024,
        "RUSTFLAGS": os.environ.get("RUSTFLAGS", ""),
        "source_hash_gate": "c7-source.json: every listed source matched before all runs",
        "affinity_is_not_isolation": True,
        "large_order_policy": "five selected structures, five rounds; each occupies every order position once",
        "runs": [],
    }
    jobs = [
        ("c7-word-small.csv", ["--sizes", "128,16384,262144", "--rounds", "3", "--ops", "262144"]),
        ("c7-word-large.csv", ["--sizes", "8388608", "--rounds", "5", "--ops", "8388608", "--filter", "word_query,word_certificate,word_certificate_side,word_explicit,hashbrown_boxed", "--scenarios", "hit,miss,dependent,replace,churn,grow"]),
    ]
    for filename, arguments in jobs:
        command = [str(binary), *arguments]
        record = {"file": filename, "binary": "word_bench", "binary_sha256": digest(binary), "command": command, "affinity": [args.cpu], "cpu_stat_before": cpu_stat()}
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
        assert all(None not in row and row["checksum"] == row["expected_checksum"] for row in rows)
        manifest["runs"].append(record)
        (RESULTS / "c7-runs.json").write_text(json.dumps(manifest, indent=2) + "\n")
        print(f"finished {filename}: exit={result.returncode}, rows={record['csv_rows']}, seconds={record['seconds']:.3f}", flush=True)
        if result.returncode:
            raise SystemExit(result.returncode)


if __name__ == "__main__":
    main()
