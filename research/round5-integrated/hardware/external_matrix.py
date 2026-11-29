#!/usr/bin/env python3
"""Source-frozen, serial exploratory external-reference matrix.

Build after a source checkpoint. This never upgrades guest timing to physical
admission. Raw wrapper receipts stay in scratch; compact rows retain every run.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
EXTERNAL = HERE / "external"
BINARY = EXTERNAL / "target/release/integrated-reference-bench"


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def source_manifest():
    roots = [REPO / "src", REPO / "benchmarks/src", HERE.parent / "prototype",
             HERE.parent / "arena", EXTERNAL]
    sources = [REPO / "Cargo.toml", REPO / "Cargo.lock", Path(__file__), HERE / "run_observed.py"]
    for root in roots:
        sources.extend(p for p in root.rglob("*") if p.is_file() and "target" not in p.parts
                       and p.suffix in {".rs", ".toml", ".lock"})
    return {str(p.relative_to(REPO)): digest(p) for p in sorted(set(sources))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--cpus", default="0,1,2,3,4")
    parser.add_argument("--threads", default="1,4")
    parser.add_argument("--workloads", default="read,mixed50,write,ttl_read")
    parser.add_argument("--engines", default="baseline,joint,joint-cached,route-cached,kevy,valkey")
    parser.add_argument("--ops", type=int, default=200_000)
    parser.add_argument("--valkey-ops", type=int, help="explicit deployment-tier count; defaults to --ops")
    parser.add_argument("--warmup-ops", type=int, default=20_000)
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--latency", action="store_true")
    parser.add_argument("--keys", type=int, default=4096)
    parser.add_argument("--shards", type=int, default=16)
    parser.add_argument("--payload", type=int, default=64)
    parser.add_argument("--seed", type=int, default=20261129)
    parser.add_argument("--cargo-home", type=Path, required=True)
    parser.add_argument("--valkey", type=Path, required=True)
    args = parser.parse_args()
    cpus = [int(value) for value in args.cpus.split(",")]
    threads = [int(value) for value in args.threads.split(",")]
    engines = args.engines.split(",")
    candidates = {"joint", "joint-cached", "route-cached", "single", "packed",
                  "inline-eager", "inline-lazy", "side-eager", "side-lazy",
                  "arena-inline", "arena-side"}
    if not set(engines) <= candidates | {"baseline", "kevy", "valkey", "generator"}:
        raise SystemExit("unknown engine; refusing to mislabel a baseline run")
    if len(cpus) != len(set(cpus)) or not threads or min(threads) < 1 or max(threads) > len(cpus):
        raise SystemExit("supply distinct CPUs and enough logical CPUs for each worker-count case")
    if args.ops <= 0 or (args.valkey_ops is not None and args.valkey_ops <= 0) or args.repetitions < 1:
        raise SystemExit("operation counts and repetitions must be positive")
    before = source_manifest()
    # A clean exact source checkpoint is necessary before retained measurement.
    status = subprocess.check_output(["git", "status", "--porcelain", "--", *before], cwd=REPO, text=True)
    if status.strip():
        raise SystemExit("commit the measured source before this matrix:\n" + status)
    if args.output.exists() and any(args.output.iterdir()):
        raise SystemExit("output directory must be empty; retained observations are not overwritten")
    args.output.mkdir(parents=True, exist_ok=True)
    args.scratch.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env["CARGO_HOME"] = str(args.cargo_home)
    build = ["/home/agent/.cargo/bin/cargo", "+1.100.0", "build", "--release", "--offline",
             "--manifest-path", str(EXTERNAL / "Cargo.toml")]
    subprocess.run(build, cwd=REPO, env=env, check=True)
    if before != source_manifest():
        raise SystemExit("measured sources changed during build")
    rust = subprocess.check_output(["/home/agent/.cargo/bin/rustc", "+1.100.0", "-Vv"], text=True)
    if "release: 1.100.0\n" not in rust:
        raise SystemExit("exact compiler mismatch")
    binary = digest(BINARY)
    valkey = digest(args.valkey)
    cases = []
    for rep in range(args.repetitions):
        group = [{"repetition": rep, "engine": engine, "threads": workers, "workload": workload,
                  "ops_per_worker": args.valkey_ops if engine == "valkey" and args.valkey_ops is not None else args.ops,
                  "logical_cpu_mask": cpus[:workers]}
                 for engine in engines for workers in threads
                 for workload in args.workloads.split(",")]
        random.Random(args.seed + rep).shuffle(group)
        cases.extend(group)
    manifest = {"schema_version": 1, "classification": "exploratory; physical admission blocked",
                "git_head": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip(),
                "sources": before, "binary_sha256": binary, "valkey_sha256": valkey,
                "rustc": rust, "build_command": build, "build_cargo_home": str(args.cargo_home),
                "argv": sys.argv, "run_order": cases,
                "logical_cpu_budget": "first N supplied logical CPUs for N-worker case; Valkey server shares same budget",
                "pmu_receipt_sha256": digest(HERE / "admission.json"),
                "compact_rows_preserve_all_runs": True}
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    with (args.output / "runs.jsonl").open("w") as rows:
        for ordinal, case in enumerate(cases):
            receipt = args.scratch / f"receipt-{ordinal:04d}.json"
            engine = case["engine"]
            env["ROUND5_VARIANT"] = engine if engine in candidates else "baseline"
            env["ROUND5_OPS"] = str(case["ops_per_worker"])
            env["ROUND5_WARMUP_OPS"] = str(args.warmup_ops)
            env["ROUND5_LATENCY"] = "1" if args.latency else "0"
            invoked = engine if engine in {"kevy", "valkey", "generator"} else "nazo"
            command = [sys.executable, str(HERE / "run_observed.py"), "--cpus", ",".join(map(str, case["logical_cpu_mask"])),
                       "--repo", str(REPO), "--output", str(receipt), "--", str(BINARY),
                       "--engine", invoked, "--workload", case["workload"], "--mode", "memory",
                       "--threads", str(case["threads"]), "--keys", str(args.keys),
                       "--shards", str(args.shards), "--payload", str(args.payload),
                       "--seed", str(args.seed + case["repetition"]), "--sample-every", "1",
                       "--repetitions", "1", "--maintenance-ms", "0", "--pipeline", "1",
                       "--directory", str(args.scratch / "server-data"), "--valkey-server", str(args.valkey)]
            executed = subprocess.run(command, cwd=REPO, env=env, capture_output=True, text=True)
            if not receipt.exists():
                rows.write(json.dumps({"order": ordinal, **case, "execution_error": executed.stderr,
                                       "exit_code": executed.returncode}) + "\n")
                rows.flush()
                raise SystemExit("wrapper failed before receipt; retained failure row")
            raw = json.loads(receipt.read_text())
            try:
                report = json.loads(raw["stdout"])
            except json.JSONDecodeError:
                report = {"invalid_stdout": raw["stdout"], "stderr": raw["stderr"]}
            keep = ["whole_process_wall_seconds", "whole_process_user_cpu_seconds",
                    "whole_process_system_cpu_seconds", "process_tree_rss_peak_observed_kib",
                    "process_tree_pss_peak_observed_kib", "wait4_maxrss_kib", "minor_faults",
                    "major_faults", "voluntary_context_switches", "involuntary_context_switches",
                    "exit_code", "timed_out", "initial_observed_affinity", "resource_samples"]
            rows.write(json.dumps({"order": ordinal, **case, "report": report,
                                   "resources": {key: raw[key] for key in keep},
                                   "resource_scope": "use report.measurement explicit client+server endpoints; wrapper descendants may be incomplete",
                                   "wrapper_memory_accepted_as_total": False,
                                   "binary_binding_ok": raw["binary_sha256_before"] == binary == raw["binary_sha256_after"]}) + "\n")
            rows.flush()
            if executed.returncode:
                raise SystemExit("measured invocation failed; failure retained and matrix stopped")
            print(json.dumps({"completed": ordinal + 1, "total": len(cases), **case}), flush=True)
    unchanged = before == source_manifest() and binary == digest(BINARY) and valkey == digest(args.valkey)
    (args.output / "completion.json").write_text(json.dumps({"all_bindings_unchanged": unchanged,
        "completed_runs": len(cases), "hardware_admission": "blocked"}, indent=2) + "\n")
    if not unchanged:
        raise SystemExit("source or binary changed during matrix; rows not accepted")


if __name__ == "__main__":
    main()
