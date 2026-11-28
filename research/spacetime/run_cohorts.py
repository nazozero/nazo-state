#!/usr/bin/env python3
"""Measure restricted shared-lease groups with a materialized equivalent."""
import argparse
import collections
import csv
import datetime
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import sys

from run import CARGO, HERE, MANIFEST, ROOT, git


def summarize(rows, directory):
    groups = collections.defaultdict(list)
    for row in rows:
        groups[(row["n"], row["groups"], row["name"])].append(row)
    output = ["# Shared lifetime domain measurements", "",
              "Static, contiguous groups with exactly shared leases; sequential, volatile semantics.",
              "Values remain resident after logical invalidation. These mechanisms are established prior art.", "",
              "Each number is the median across trials. Read/renew/invalidate times are ns per API operation.",
              "Construction is reported separately in the retained per-trial CSV. Member-write counts are logical work, not CPU stores.", "",
              "| Records | Groups | Engine | Read ns | Renew ns | Invalidate ns/group | Renewal member writes | Invalidation member writes |",
              "| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: |"]
    for (n, count, name), values in sorted(groups.items()):
        timings = [statistics.median(row[field+"_ns"] / row[field+"_ops"] for row in values)
                   for field in ["read", "renew", "invalidate"]]
        writes = [statistics.median(row[field] for row in values)
                  for field in ["renew_member_writes", "invalidate_member_writes"]]
        output.append(f"| {n:,} | {count:,} | {name} | {timings[0]:,.2f} | {timings[1]:,.2f} | {timings[2]:,.2f} | {writes[0]:,} | {writes[1]:,} |")
    output += ["", "The groups=records rows are the independent-lifetime countercase: there is one member per lease, so no member-update multiplicity can be removed.",
               "The shared representation adds a group lookup on a live record read. Neither representation implements concurrent group publication, WAL recovery, member rebinding, or physical collection.", ""]
    (directory / "summary.md").write_text("\n".join(output))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--trials", type=int, default=5)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--suite", choices=["initial", "strengthened"], default="initial")
    parser.add_argument("--cpu", type=int)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    args.out.mkdir(parents=True, exist_ok=True)
    if (args.out / "trials.csv").exists():
        parser.error("output already exists; choose another directory")
    dirty = git("status", "--porcelain", "--untracked-files=all", "--",
                "research/spacetime/prototype/src", "research/spacetime/prototype/tests",
                "research/spacetime/prototype/Cargo.toml", "research/spacetime/prototype/Cargo.lock",
                "research/spacetime/run.py", "research/spacetime/run_cohorts.py")
    if dirty and not args.smoke:
        parser.error("save and publish a source checkpoint before measured trials")
    subprocess.run([str(CARGO), "+1.100.0", "build", "--release", "--locked",
                    "--manifest-path", str(MANIFEST), "--bin", "cohort-bench"], check=True)
    metadata = json.loads(subprocess.check_output(
        [str(CARGO), "+1.100.0", "metadata", "--no-deps", "--format-version", "1",
         "--manifest-path", str(MANIFEST)], text=True))
    executable = Path(metadata["target_directory"]) / "release" / "cohort-bench"
    affinity = sorted(os.sched_getaffinity(0))
    cpu = args.cpu if args.cpu is not None else affinity[0]
    if cpu not in affinity:
        parser.error("chosen CPU unavailable")
    os.sched_setaffinity(0, {cpu})
    shapes = [(16, 4), (16, 16)] if args.smoke else [(65_536, 256), (65_536, 65_536), (262_144, 256), (262_144, 262_144)]
    cases = []
    for n, groups in shapes:
        engines = ["shared", "materialized"]
        if args.suite == "strengthened" and n == groups:
            engines.append("singleton")
        for engine, trial in itertools.product(engines, range(args.trials)):
            cases.append(dict(n=n, groups=groups, engine=engine, trial=trial,
                              seed=0x5EED+trial, reads=128 if args.smoke else 500_000,
                              renews=32 if args.smoke else 2000))
    random.Random(20261129).shuffle(cases)
    manifest = dict(schema=1, experiment="fixed_membership_lifetime_domains",
                    source_commit=git("rev-parse", "HEAD"), source_dirty=bool(dirty),
                    started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                    smoke=args.smoke, suite=args.suite, trials_per_case=args.trials,
                    selected_cpu=cpu, original_affinity=affinity,
                    case_count=len(cases), randomized_order_seed=20261129,
                    executable_sha256=hashlib.sha256(executable.read_bytes()).hexdigest(),
                    environment=json.loads(subprocess.check_output(
                        [sys.executable, str(HERE / "capture_environment.py")], text=True)),
                    command=[sys.executable, str(Path(__file__).relative_to(ROOT)), *sys.argv[1:]])
    manifest_path = args.out / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    rows = []
    with (args.out / "trials.csv").open("w", newline="") as file:
        writer = None
        for sequence, case in enumerate(cases):
            command = [str(executable)]
            for name, value in case.items():
                command += ["--" + name, str(value)]
            result = subprocess.run(command, capture_output=True, text=True, check=True)
            value = json.loads(result.stdout)
            assert value["equivalent_visible_results"] and len(value["runs"]) == 1
            row = {key: value[key] for key in ["n", "groups", "seed", "trial", "workload_setup_ns", "warmup_reads"]}
            row.update(value["runs"][0])
            row["sequence"] = sequence
            rows.append(row)
            if writer is None:
                writer = csv.DictWriter(file, fieldnames=list(row), lineterminator="\n")
                writer.writeheader()
            writer.writerow(row)
            file.flush()
    manifest["finished_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    manifest["completed_cases"] = len(rows)
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    summarize(rows, args.out)
    print(f"Completed {len(rows)} shared-domain trials", flush=True)


if __name__ == "__main__":
    main()
