"""Run interleaved full-consumer counter and unchanged read comparisons on Linux."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("baseline", type=Path)
parser.add_argument("candidate", type=Path)
parser.add_argument("device", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
cpus = sorted(os.sched_getaffinity(0))
assert len(cpus) >= 2
bins = {"A": (args.baseline, "nazo"), "B-raw": (args.candidate, "nazo"),
        "B-decimal": (args.candidate, "decimal"), "Kevy": (args.candidate, "kevy")}
out = args.output
out.mkdir(parents=True, exist_ok=True)
args.device.mkdir(parents=True, exist_ok=True)
sha = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
(out / "identity.json").write_text(json.dumps({
    "binaries": {name: sha(path) for name, (path, _) in bins.items()},
    "allowed_cpus": cpus, "filesystem": subprocess.check_output(["df", "-PT", args.device], text=True),
    "rustc": subprocess.check_output(["rustc", "-Vv"], text=True),
}, indent=2) + "\n")
assert sha(args.baseline) != sha(args.candidate)
cases = [("memory", "atomic-incr", 1, 1048576, 32),
         ("memory", "atomic-incr", 2, 1048576, 32),
         ("memory", "atomic-incr", 2, 524288, 1),
         ("write", "atomic-incr", 1, 16384, 32),
         ("sync", "atomic-incr", 1, 1024, 32),
         ("memory", "borrow", 1, 524288, 32768)]
results = []
with (out / "windows.jsonl").open("w", buffering=1) as stream:
    for r in range(8):
        for j, (mode, work, callers, count, keys) in enumerate(cases):
            order = list(bins)
            offset = (r + j) % len(order)
            order = order[offset:] + order[:offset]
            if r // len(order): order.reverse()
            for position, arm in enumerate(order):
                binary, engine = bins[arm]
                affinity = ",".join(map(str, [cpus[0], cpus[-1]][:callers]))
                with tempfile.TemporaryDirectory(dir=args.device) as db:
                    cmd = ["taskset", "-c", affinity, str(binary.resolve()), engine, mode, work,
                           "64", str(callers), str(count), str(keys), str(0x33C0FFEE+313*r), db]
                    row = json.loads(subprocess.check_output(cmd, text=True, timeout=180))
                assert row["verified_rows"] == keys and row["ops"] == count
                assert (row["reopen_ms"] is not None) == (mode != "memory")
                row.update(arm=arm, round=r+1, position=position, case=j)
                results.append(row)
                print(json.dumps(row), file=stream)
with (out / "summary.csv").open("w") as stream:
    fields = ["qps", "cpu_ns_op", "p99_us", "p999_us", "pss_kib"]
    writer = csv.writer(stream)
    writer.writerow(["mode","work","callers","keys","arm",*fields])
    for j,(mode,work,callers,_,keys) in enumerate(cases):
        for arm in bins:
            group = [r for r in results if r["case"] == j and r["arm"] == arm]
            writer.writerow([mode,work,callers,keys,arm,*[statistics.median(r[f] for r in group) for f in fields]])
