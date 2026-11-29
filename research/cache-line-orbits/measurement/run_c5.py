#!/usr/bin/env python3
"""Run the frozen C5 decoder and contention comparison, sequentially.

The source hash gate excludes subsequent, unrelated research files. Affinity
limits placement, not host interference. Child CPU time and context switches
are recorded for the whole subprocess, not attributed to individual CSV rows.
"""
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
SOURCE = "374bf7acaf5e5fa81a69294442eda2a94e32c712"


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def cpu_stat():
    try:
        return [s for s in Path("/proc/stat").read_text().splitlines() if s.startswith("cpu")]
    except OSError:
        return []


def usage():
    u = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {k: getattr(u, k) for k in ("ru_utime", "ru_stime", "ru_minflt", "ru_majflt", "ru_nvcsw", "ru_nivcsw")}


def main():
    for name, expected in json.loads((RESULTS / "c5-source.json").read_text())["source_sha256"].items():
        assert digest(ROOT / name) == expected, f"C5 source changed: {name}"
    allowed = sorted(os.sched_getaffinity(0))
    single = min(allowed)
    multi = [x for x in allowed if x != single] or allowed
    manifest = {
        "source_checkpoint": SOURCE,
        "runner_sha256": digest(__file__),
        "rust": "1.100.0", "edition": 2024,
        "RUSTFLAGS": os.environ.get("RUSTFLAGS", ""),
        "source_hash_gate": "c5-source.json: every listed source matched before all runs",
        "affinity_is_not_isolation": True,
        "runs": [],
    }
    jobs = [
        ("c5-word-small.csv", "word_bench", ["--sizes", "128,16384,262144", "--rounds", "3", "--ops", "262144"], [single]),
        ("c5-cell-small.csv", "cell_bench", ["--cells=64", "--rounds=3", "--iterations=1000000"], [single]),
        ("c5-cell-medium.csv", "cell_bench", ["--cells=16384", "--rounds=3", "--iterations=1000000"], [single]),
        ("c5-word-large.csv", "word_bench", ["--sizes", "8388608", "--rounds", "3", "--ops", "8388608", "--filter", "word_orbit,word_compact,word_query,word_explicit,hashbrown_boxed", "--scenarios", "hit,miss,dependent,replace,churn,grow"], [single]),
        ("contention.csv", "contention", ["--threads", "1,4,8", "--ops-per-thread", "131072", "--keys", "16384", "--rounds", "3", "--sample-every", "0"], multi),
    ]
    for filename, name, arguments, affinity in jobs:
        binary = ROOT / "prototype/target/release" / name
        command = [str(binary), *arguments]
        record = {"file": filename, "binary": name, "binary_sha256": digest(binary), "command": command, "affinity": affinity, "cpu_stat_before": cpu_stat()}
        before = usage()
        started = time.time()
        print(f"starting {filename}", flush=True)
        with (RESULTS / filename).open("w") as output, (RESULTS / (filename + ".log")).open("w") as error:
            result = subprocess.run(command, stdout=output, stderr=error, preexec_fn=lambda: os.sched_setaffinity(0, set(affinity)))
        record.update({"exit": result.returncode, "seconds": time.time() - started, "csv_sha256": digest(RESULTS / filename), "cpu_stat_after": cpu_stat()})
        after = usage()
        record["child_resource_delta"] = {k: after[k] - before[k] for k in before}
        with (RESULTS / filename).open() as f:
            record["csv_rows"] = sum(1 for _ in csv.DictReader(f))
        manifest["runs"].append(record)
        (RESULTS / "c5-runs.json").write_text(json.dumps(manifest, indent=2) + "\n")
        print(f"finished {filename}: exit={result.returncode}, rows={record['csv_rows']}, seconds={record['seconds']:.3f}", flush=True)
        if result.returncode:
            raise SystemExit(result.returncode)


if __name__ == "__main__":
    main()
