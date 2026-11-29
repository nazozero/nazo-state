#!/usr/bin/env python3
"""Source-bound local representation fixture; not a global dictionary test."""

import argparse
import csv
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import time

from runner import REPO, ROOT, capture, environment, sha, write_json

SOURCE = ROOT / "theory/permutation_window.rs"
SIZES = [128, 4096]
ROUNDS = 6
STRUCTURES = ["permutation3", "grouped40"]
PHASES = ["build", "decode", "churn"]
UNITS = {"build": "insert", "decode": "routed_record", "churn": "delete_insert_pair"}
FACTORS = {"build": 1, "decode": 32, "churn": 2}


def bind_source(expected):
    if capture(["git", "rev-parse", "HEAD"], cwd=REPO) != expected:
        raise RuntimeError("HEAD differs from requested committed source")
    binding = {}
    for path in [SOURCE, Path(__file__).resolve(), ROOT / "measurement/runner.py"]:
        relative = str(path.relative_to(REPO))
        committed = subprocess.check_output(["git", "show", f"{expected}:{relative}"], cwd=REPO)
        if path.read_bytes() != committed:
            raise RuntimeError(f"source is not committed: {relative}")
        binding[relative] = sha(path)
    return binding


def verify(path):
    with Path(path).open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    expected = [(tiles, round_, structure, phase)
                for tiles in SIZES for round_ in range(ROUNDS)
                for structure in (STRUCTURES if round_ % 2 == 0 else STRUCTURES[::-1])
                for phase in PHASES]
    if len(rows) != len(expected):
        raise RuntimeError("incomplete local timing matrix")
    checksums, groups = {}, {}
    for row, contract in zip(rows, expected):
        key = (int(row["tiles"]), int(row["round"]), row["structure"], row["scenario"])
        if key != contract:
            raise RuntimeError(f"unexpected row/order: {key}")
        tiles, _, structure, phase = key
        if row["unit"] != UNITS[phase] or int(row["operations"]) != tiles * 24 * FACTORS[phase]:
            raise RuntimeError(f"wrong unit/count: {key}")
        elapsed = float(row["ns_per_operation"])
        if not math.isfinite(elapsed) or elapsed <= 0:
            raise RuntimeError(f"invalid elapsed time: {key}")
        checksum = int(row["checksum"])
        if phase != "decode":
            check_key = (tiles, phase)
            if check_key in checksums and checksums[check_key] != checksum:
                raise RuntimeError(f"cross-structure/round semantic mismatch: {key}")
            checksums[check_key] = checksum
        groups.setdefault((tiles, structure, phase), []).append(elapsed)
    summary = [{"tiles": tiles, "native_records": tiles * 24, "structure": structure,
                "scenario": phase, "unit": UNITS[phase], "round_ns_per_operation": values,
                "median_ns_per_operation": statistics.median(values),
                "min_ns_per_operation": min(values), "max_ns_per_operation": max(values)}
               for (tiles, structure, phase), values in sorted(groups.items())]
    return rows, summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True)
    parser.add_argument("--cpu", type=int, default=0)
    args = parser.parse_args()
    binding = bind_source(args.source)
    if args.cpu not in os.sched_getaffinity(0):
        parser.error("requested logical CPU is not available")
    destination = ROOT / "results/c3-local-three-bit"
    destination.mkdir(parents=True, exist_ok=False)
    binary = ROOT / "prototype/target/local-three-bit"
    binary.parent.mkdir(parents=True, exist_ok=True)
    rustc = str(Path.home() / ".cargo/bin/rustc")
    version = capture([rustc, "+1.100.0", "-Vv"])
    if not version.startswith("rustc 1.100.0 "):
        raise RuntimeError("wrong compiler")
    build = [rustc, "+1.100.0", "--edition=2024", "-O", "-C", "target-cpu=native",
             "-C", "codegen-units=1", "-C", "lto=thin", str(SOURCE), "-o", str(binary)]
    manifest_path = destination / "manifest.json"
    manifest = {"schema": 1, "status": "building", "accepted": False,
                "source_commit": args.source, "source_sha256": binding,
                "compiler": version, "build_command": build, "cpu": args.cpu,
                "environment": environment(), "sizes": SIZES, "rounds": ROUNDS,
                "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                "classification": "local representation wall-time fixture",
                "notes": [
                    "Each native Box is 64 bytes; each tile occupies 256 aligned bytes.",
                    "Build includes reservation, allocation and local maintenance; final destruction is outside.",
                    "Decode reads all owner addresses/classes without native fields; this is not a full resize.",
                    "Churn includes lookup, equality, destruction, allocation and local maintenance.",
                    "An independent future class changes on reinsertion of a serial key: local retagging, not deterministic-hash map churn.",
                    "Build/churn checksums agree across controls/rounds; decode digests contain allocation addresses.",
                    "No global directory, overflow, concurrency, service-latency or PMU claim.",
                ], "runs": []}
    write_json(manifest_path, manifest)
    try:
        print("Building frozen local source", flush=True)
        with (destination / "build.log").open("w") as stream:
            subprocess.run(build, cwd=REPO, stdout=stream, stderr=subprocess.STDOUT, check=True)
        if bind_source(args.source) != binding:
            raise RuntimeError("source changed during build")
        manifest.update(binary_sha256=sha(binary), binary_path=str(binary.relative_to(REPO)), status="running")
        for phase, arguments, filename in [("oracle", [], "oracle.json"),
                                           ("timing", ["--bench", "128,4096", "6"], "timing.csv")]:
            command = ["taskset", "-c", str(args.cpu), str(binary), *arguments]
            output, error = destination / filename, destination / f"{phase}.stderr"
            run = {"stage": phase, "command": command, "accepted": False}
            manifest["runs"].append(run)
            write_json(manifest_path, manifest)
            print(f"Running local {phase}", flush=True)
            begin = time.monotonic()
            with output.open("w") as out, error.open("w") as err:
                process = subprocess.run(command, cwd=REPO, stdout=out, stderr=err)
            run.update(seconds=time.monotonic() - begin, exit_code=process.returncode,
                       stdout=str(output.relative_to(ROOT)), stdout_sha256=sha(output),
                       stderr=str(error.relative_to(ROOT)), stderr_sha256=sha(error))
            if process.returncode:
                raise RuntimeError(f"local {phase} failed; see {error}")
            if bind_source(args.source) != binding or sha(binary) != manifest["binary_sha256"]:
                raise RuntimeError("source or binary changed during experiment")
            if phase == "oracle":
                if json.loads(output.read_text())["status"] != "passed":
                    raise RuntimeError("oracle did not pass")
            else:
                rows, summary = verify(output)
                summary_path = destination / "summary.json"
                write_json(summary_path, summary)
                manifest.update(timing_rows=len(rows), summary_sha256=sha(summary_path))
            run["accepted"] = True
            print(f"Accepted local {phase} in {run['seconds']:.3f}s", flush=True)
        manifest.update(status="completed", accepted=True,
                        completed_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
        write_json(manifest_path, manifest)
    except BaseException as error:
        manifest.update(status="failed", accepted=False, error=repr(error))
        write_json(manifest_path, manifest)
        raise


if __name__ == "__main__":
    main()
