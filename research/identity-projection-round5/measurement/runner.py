#!/usr/bin/env python3
"""Build and run one named, source-bound exploratory campaign serially.

This runner cannot certify physical exclusivity or PMU availability. It checks
source identity, raw row coverage, checksums and order; it never overwrites a
named campaign. No benchmark begins on import.
"""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import statistics
import subprocess
import sys
import time


ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
CRATE = ROOT / "prototype"
MAPS = ["joint", "node_role", "free_eager", "free_window", "swiss_node"]
PRESETS = {
    "first": MAPS,
    "split": ["free_eager", "free_window", "pointer_window", "explicit_window", "swiss_node", "swiss_lean"],
    "compiled": ["free_eager", "pointer_window", "pointer_compiled", "explicit_window", "swiss_lean"],
}


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def capture(command, **kwargs):
    return subprocess.check_output(command, text=True, **kwargs).strip()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def source_files():
    paths = [Path(__file__).resolve()]
    for path in CRATE.rglob("*"):
        if "target" in path.relative_to(CRATE).parts:
            continue
        if path.is_file() and path.suffix in {".rs", ".toml", ".lock"}:
            paths.append(path)
    return sorted(paths)


def bind_source(expected):
    actual = capture(["git", "rev-parse", "HEAD"], cwd=REPO)
    if actual != expected:
        raise RuntimeError(f"HEAD {actual} is not requested source {expected}")
    files = source_files()
    relative = [str(p.relative_to(REPO)) for p in files]
    tracked = set(capture(["git", "ls-files", "--", *relative], cwd=REPO).splitlines())
    if set(relative) != tracked:
        raise RuntimeError("source files must all be committed before timing")
    subprocess.run(["git", "diff", "--exit-code", expected, "--", *relative], cwd=REPO, check=True)
    return {str(p.relative_to(REPO)): sha(p) for p in files}


def environment():
    cpu = Path("/proc/cpuinfo").read_text()
    wanted = ("model name", "vendor_id", "flags")
    cpu_fields = {}
    for line in cpu.splitlines():
        if ":" not in line:
            continue
        key, val = (part.strip() for part in line.split(":", 1))
        if key in wanted and key not in cpu_fields:
            cpu_fields[key] = val
    return {
        "platform": platform.platform(),
        "machine": platform.machine(),
        "available_cpu_affinity": sorted(os.sched_getaffinity(0)),
        "cpu_fields": cpu_fields,
        "exclusive_physical_host": False,
        "pmu_counts": None,
        "scope": "shared-guest exploratory wall time; logical affinity is not physical reservation",
    }


def jobs(suite, maps=MAPS):
    all_scenarios = ["hit", "miss", "dependent", "churn", "grow"]
    if suite == "small":
        return [{"key": "u64", "sizes": [256, 16384, 262144], "ops": 262144,
                 "rounds": len(maps), "batch": 256, "scenarios": all_scenarios}]
    if suite == "large":
        return [{"key": "u64", "sizes": [2097152], "ops": 2097152,
                 "rounds": len(maps), "batch": 256, "scenarios": all_scenarios}]
    if suite == "long":
        return [{"key": key, "sizes": [16384], "ops": 32768,
                 "rounds": len(maps), "batch": 256, "scenarios": all_scenarios}
                for key in ["bytes64", "bytes256"]]
    if suite == "split":
        return [{"key": "u64", "sizes": [16384, 262144, 1048576], "ops": 1048576,
                 "rounds": len(maps), "batch": 256,
                 "scenarios": ["hit", "miss", "dependent", "churn", "split"]}]
    if suite == "compiled":
        return [{"key": "u64", "sizes": [16384, 262144], "ops": 262144,
                 "rounds": len(maps), "batch": 256,
                 "scenarios": ["reserved_build", "hit", "miss", "dependent", "churn", "split"]}]
    if suite == "smoke":
        return [{"key": key, "sizes": [256], "ops": 512,
                 "rounds": 1, "batch": 64, "scenarios": all_scenarios + ["split", "reserved_build"]}
                for key in ["u64", "bytes64"]]
    raise ValueError(suite)


def command(binary, cpu, job, census=False, maps=MAPS):
    result = ["taskset", "-c", str(cpu), str(binary), "--key", job["key"],
              "--sizes", ",".join(map(str, job["sizes"])),
              "--ops", str(job["ops"]), "--rounds", str(job["rounds"]),
              "--batch", str(job["batch"]), "--filter", ",".join(maps),
              "--scenarios", ",".join(job["scenarios"])]
    if census:
        result.append("--census")
    return result


def phases(job):
    result = [s for s in job["scenarios"] if s not in {"grow", "split"}]
    if "grow" in job["scenarios"]:
        result += ["grow", "grown_hit", "grown_miss", "grown_dependent"]
    if "split" in job["scenarios"]:
        result += ["split", "split_hit", "split_miss", "split_dependent"]
    return result


def verify_timing(path, job, maps=MAPS):
    rows = [json.loads(line) for line in Path(path).read_text().splitlines() if line.strip()]
    expected = {(job["key"], n, r, m, s)
                for n in job["sizes"] for r in range(job["rounds"])
                for m in maps for s in phases(job)}
    observed = set()
    checksums = {}
    for row in rows:
        key = (row["key"], row["n"], row["round"], row["map"], row["scenario"])
        if row["kind"] != "timing" or key not in expected or key in observed:
            raise RuntimeError(f"unexpected/duplicate row {key}")
        observed.add(key)
        if row["position"] != (maps.index(row["map"]) - row["round"]) % len(maps):
            raise RuntimeError(f"unbalanced selected-map order {key}")
        ops = 1 if row["scenario"] == "split" else row["n"] if row["scenario"] in {"grow", "reserved_build"} else math.ceil(job["ops"] / row["n"]) * row["n"]
        unit = "reserve_call" if row["scenario"] == "split" else "insert" if row["scenario"] == "grow" else "insert_including_reservation" if row["scenario"] == "reserved_build" else "delete_insert_pair" if row["scenario"] == "churn" else "lookup"
        if row["ops"] != ops or row["unit"] != unit:
            raise RuntimeError(f"wrong operation contract {key}")
        if row["checksum"] != row["expected"]:
            raise RuntimeError(f"checksum mismatch {key}")
        ckey = (row["key"], row["n"], row["round"], row["scenario"])
        if ckey in checksums and checksums[ckey] != row["checksum"]:
            raise RuntimeError(f"cross-map checksum mismatch {key}")
        checksums[ckey] = row["checksum"]
        if row["main_records"] + row["overflow_records"] != row["n"]:
            raise RuntimeError(f"record accounting mismatch {key}")
        if row["samples"] != math.ceil(ops / job["batch"]) or row["elapsed_ns"] <= 0:
            raise RuntimeError(f"invalid timing samples {key}")
        if abs(row["ns_per_op"] - row["elapsed_ns"] / ops) > 0.00000051:
            raise RuntimeError(f"elapsed ratio mismatch {key}")
        q = [row[f"batch_p{p}_ns_per_op"] for p in [50, 95, 99, 999]]
        if not all(math.isfinite(x) and x >= 0 for x in q) or q != sorted(q):
            raise RuntimeError(f"invalid batch quantiles {key}")
    if observed != expected:
        raise RuntimeError(f"missing timing rows: {sorted(expected - observed)[:5]}")
    return rows


def verify_census(path, job, maps=MAPS):
    rows = [json.loads(line) for line in Path(path).read_text().splitlines() if line.strip()]
    names = ["built", "after_reads"]
    if "churn" in job["scenarios"]:
        names.append("after_churn")
    if "grow" in job["scenarios"]:
        names += ["after_grow", "after_grown_reads"]
    if "split" in job["scenarios"]:
        names += ["before_split", "after_split", "after_split_reads"]
    query_names = ["reserved"]
    if "grow" in job["scenarios"]:
        query_names.append("grown")
    if "split" in job["scenarios"]:
        query_names += ["before_split", "after_split"]
    expected = {(kind, job["key"], n, m, p)
                for kind, phases in [("census", names), ("query_census", query_names)]
                for n in job["sizes"] for m in maps for p in phases}
    seen = set()
    for row in rows:
        key = (row["kind"], row["key"], row["n"], row["map"], row["scenario"])
        if key not in expected or key in seen:
            raise RuntimeError(f"unexpected/duplicate census {key}")
        if row["kind"] == "census":
            if row["main_records"] + row["overflow_records"] != row["n"]:
                raise RuntimeError(f"invalid census record accounting {key}")
        else:
            if row["queries_per_kind"] != row["n"] or row["hit_found"] != row["n"] or row["miss_found"] != 0:
                raise RuntimeError(f"invalid query census coverage {key}")
            costs = [row[f"{kind}_{region}_candidates"]
                     for kind in ["hit", "miss"] for region in ["main", "spill"]]
            if not all(isinstance(value, int) and value >= 0 for value in costs):
                raise RuntimeError(f"invalid query candidate costs {key}")
            if row["hit_main_candidates"] + row["hit_spill_candidates"] < row["n"]:
                raise RuntimeError(f"hit census omitted native equality candidates {key}")
        seen.add(key)
    if seen != expected:
        raise RuntimeError("incomplete structural census")
    return rows


def summarize(rows):
    groups = {}
    for row in rows:
        k = (row["key"], row["n"], row["scenario"], row["map"])
        groups.setdefault(k, []).append(row)
    result = []
    for (key, n, scenario, name), group in sorted(groups.items()):
        group.sort(key=lambda row: row["round"])
        samples = [r["ns_per_op"] for r in group]
        result.append({"key": key, "n": n, "scenario": scenario, "map": name,
                       "unit": group[0]["unit"], "round_ns_per_op": samples,
                       "median_ns_per_op": statistics.median(samples),
                       "min_ns_per_op": min(samples), "max_ns_per_op": max(samples)})
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--name", required=True)
    parser.add_argument("--source", required=True, help="exact committed source SHA")
    parser.add_argument("--suite", choices=["small", "large", "long", "split", "compiled", "smoke"], required=True)
    parser.add_argument("--controls", choices=PRESETS, default="first")
    parser.add_argument("--target", choices=["native", "default"], default="native")
    parser.add_argument("--cpu", type=int)
    args = parser.parse_args()
    maps = PRESETS[args.controls]
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]*", args.name):
        parser.error("name must be a simple file-safe identifier")
    result_dir = ROOT / "results" / args.name
    if result_dir.exists():
        parser.error("campaign name already exists; preserved evidence is not overwritten")
    binding = bind_source(args.source)
    allowed = sorted(os.sched_getaffinity(0))
    cpu = min(allowed) if args.cpu is None else args.cpu
    if cpu not in allowed:
        parser.error("requested CPU not in process affinity")
    result_dir.mkdir(parents=True)
    manifest_path = result_dir / "manifest.json"
    cargo = str(Path.home() / ".cargo/bin/cargo")
    rustc = str(Path.home() / ".cargo/bin/rustc")
    version = capture([rustc, "+1.100.0", "-Vv"])
    if not version.startswith("rustc 1.100.0 "):
        raise RuntimeError("wrong compiler")
    env = os.environ.copy()
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    env["RUSTFLAGS"] = "-C target-cpu=native" if args.target == "native" else ""
    target = CRATE / "target" / f"campaign-{args.target}"
    env["CARGO_TARGET_DIR"] = str(target)
    binary = target / "release/bench"
    build = [cargo, "+1.100.0", "build", "--manifest-path", str(CRATE / "Cargo.toml"),
             "--release", "--offline", "--bin", "bench"]
    manifest = {
        "schema": 2, "name": args.name, "status": "building", "accepted": False,
        "source_commit": args.source, "source_sha256": binding,
        "compiler": version, "rustflags": env["RUSTFLAGS"], "target": args.target,
        "environment": environment(), "cpu": cpu, "suite": args.suite,
        "control_preset": args.controls, "selected_maps": maps,
        "classification": "validation smoke" if args.suite == "smoke" else "exploratory wall-time campaign",
        "build_command": build, "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "runs": [],
        "notes": [
            "Timing uses COUNT=false; structural census uses COUNT=true in separate later processes.",
            "Query candidate census is a separate diagnostic traversal, not a PMU miss counter or production lookup instrumentation.",
            "Split is one reserve(n) call on n preallocated residents; its sample quantiles are not a latency distribution.",
            "reserved_build includes directory reservation and all native-node allocations; input key/value construction is staged outside its clock.",
            "Batch quantiles are per-batch average time, not individual service latency; per-batch samples are not archived.",
            "Raw rounds retain all outcomes; source-bound checks recompute round summary cells, not archived-free batch quantiles.",
            "Requested node/key bytes exclude allocator metadata and retained RSS/PSS.",
        ],
    }
    write_json(manifest_path, manifest)
    all_rows = []
    try:
        print(f"Building frozen source {args.source}", flush=True)
        with (result_dir / "build.log").open("w") as out:
            subprocess.run(build, env=env, cwd=REPO, stdout=out, stderr=subprocess.STDOUT, check=True)
        if bind_source(args.source) != binding:
            raise RuntimeError("source changed during compilation")
        manifest["binary_sha256"] = sha(binary)
        manifest["binary_path"] = str(binary.relative_to(REPO))
        manifest["status"] = "running"
        write_json(manifest_path, manifest)
        selected_jobs = jobs(args.suite, maps)
        # All timing processes finish before any instrumented census process.
        for census in [False, True]:
            for index, job in enumerate(selected_jobs):
                stage = "census" if census else "timing"
                stdout = result_dir / f"{index}-{job['key']}-{stage}.jsonl"
                stderr = result_dir / f"{index}-{job['key']}-{stage}.stderr"
                cmd = command(binary, cpu, job, census, maps)
                run = {"stage": stage, "job": job, "command": cmd,
                       "stdout": str(stdout.relative_to(ROOT)), "stderr": str(stderr.relative_to(ROOT)),
                       "status": "running", "accepted": False}
                manifest["runs"].append(run)
                write_json(manifest_path, manifest)
                print(f"Running {stage}: {job['key']} {job['sizes']}", flush=True)
                start = time.monotonic()
                with stdout.open("w") as out, stderr.open("w") as err:
                    process = subprocess.run(cmd, cwd=REPO, stdout=out, stderr=err)
                run["seconds"] = time.monotonic() - start
                run["exit_code"] = process.returncode
                run["stdout_sha256"] = sha(stdout)
                run["stderr_sha256"] = sha(stderr)
                if process.returncode:
                    raise RuntimeError(f"{stage} subprocess failed; see {stderr}")
                if bind_source(args.source) != binding or sha(binary) != manifest["binary_sha256"]:
                    raise RuntimeError("source or binary changed during campaign")
                rows = verify_census(stdout, job, maps) if census else verify_timing(stdout, job, maps)
                if not census:
                    all_rows.extend(rows)
                run.update(status="completed", accepted=True, rows=len(rows))
                write_json(manifest_path, manifest)
                print(f"Accepted {len(rows)} {stage} rows in {run['seconds']:.3f}s", flush=True)
        summary_path = result_dir / "summary.json"
        write_json(summary_path, summarize(all_rows))
        manifest.update(status="completed", accepted=True,
                        timing_rows=len(all_rows), summary_sha256=sha(summary_path),
                        completed_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
        write_json(manifest_path, manifest)
        print(f"Completed {args.name}: {len(all_rows)} timing rows", flush=True)
    except BaseException as error:
        manifest.update(status="failed", accepted=False, error=repr(error))
        write_json(manifest_path, manifest)
        raise


if __name__ == "__main__":
    main()
