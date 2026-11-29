#!/usr/bin/env python3
"""Run a committed, declarative single-map JSONL benchmark serially.

The plan controls the binary CLI, so the implementation need not depend on this
runner. Every map/round is a fresh process; all raw outcomes are preserved. No
benchmark runs on import. This script does not assert physical exclusivity.
"""
from __future__ import annotations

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
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
CARGO = Path("/home/agent/.cargo/bin/cargo")
RUSTC = Path("/home/agent/.cargo/bin/rustc")


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def capture(args: list[str], **kwargs) -> str:
    return subprocess.check_output(args, text=True, **kwargs).strip()


def save(path: Path, value) -> None:
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def tracked_source(plan_path: Path, manifest_path: Path, plan: dict) -> list[Path]:
    compiler = capture([str(RUSTC), "+1.100.0", "-Vv"])
    host = next(line.split(": ", 1)[1] for line in compiler.splitlines() if line.startswith("host: "))
    metadata = json.loads(capture([
        str(CARGO), "+1.100.0", "metadata", "--format-version", "1", "--offline",
        "--locked", "--filter-platform", host, "--manifest-path", str(manifest_path),
    ], cwd=REPO))
    paths = {Path(__file__).resolve(), plan_path}
    for package in metadata["packages"]:
        if package["source"] is not None:
            continue
        directory = Path(package["manifest_path"]).parent.resolve()
        directory.relative_to(REPO)
        for name in ["Cargo.toml", "Cargo.lock", "build.rs", "rust-toolchain", "rust-toolchain.toml"]:
            path = directory / name
            if path.is_file():
                paths.add(path)
        source = directory / "src"
        if source.is_dir():
            paths.update(path for path in source.rglob("*") if path.is_file())
        for target in package["targets"]:
            path = Path(target["src_path"]).resolve()
            paths.add(path)
    for name in plan.get("extra_sources", []):
        path = (REPO / name).resolve()
        path.relative_to(REPO)
        if path.is_dir():
            paths.update(p for p in path.rglob("*") if p.is_file())
        elif path.is_file():
            paths.add(path)
        else:
            raise RuntimeError(f"missing explicit source {name}")
    # Workspace-level settings can affect every nested local crate.
    for base in [REPO, manifest_path.parent]:
        for name in ["Cargo.toml", "Cargo.lock", ".cargo/config", ".cargo/config.toml"]:
            path = base / name
            if path.is_file():
                paths.add(path)
    return sorted(paths)


def bind(paths: list[Path], commit: str) -> dict[str, str]:
    if capture(["git", "rev-parse", "HEAD"], cwd=REPO) != commit:
        raise RuntimeError("HEAD is not the exact requested source commit")
    result = {}
    for path in paths:
        relative = str(path.relative_to(REPO))
        recorded = subprocess.check_output(["git", "show", f"{commit}:{relative}"], cwd=REPO)
        if recorded != path.read_bytes():
            raise RuntimeError(f"uncommitted or changed measured source {relative}")
        result[relative] = hashlib.sha256(recorded).hexdigest()
    return result


def unchanged(binding: dict[str, str]) -> None:
    for name, expected in binding.items():
        if digest(REPO / name) != expected:
            raise RuntimeError(f"measured source changed: {name}")


def resolve_count(value, context: dict) -> int:
    result = context[value] if isinstance(value, str) else value
    if isinstance(result, bool) or not isinstance(result, int) or result < 0:
        raise RuntimeError(f"invalid declared count {value!r}: {result!r}")
    return result


def validate_rows(path: Path, plan: dict, context: dict) -> list[dict]:
    rows = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    selected = plan["map_phases"].get(context["map"], plan["map_phases"].get("default"))
    if not selected:
        raise RuntimeError(f"no declared phases for {context['map']}")
    observed = set()
    for row in rows:
        scenario = row["scenario"]
        if row.get("kind") != "timing" or scenario not in selected or scenario in observed:
            raise RuntimeError(f"unexpected/duplicate timing row {scenario}")
        observed.add(scenario)
        for key in ["map", "key", "n"]:
            if row[key] != context[key]:
                raise RuntimeError(f"row {key} disagrees with the requested case")
        spec = plan["phases"][scenario]
        if row["unit"] != spec["unit"]:
            raise RuntimeError(f"wrong unit for {scenario}")
        if row["ops"] != resolve_count(spec["ops"], context) or row["ops"] <= 0:
            raise RuntimeError(f"wrong operation count for {scenario}")
        if row["len"] != resolve_count(spec["len"], context):
            raise RuntimeError(f"wrong final resident count for {scenario}")
        if row["checksum"] != row["expected"]:
            raise RuntimeError(f"semantic checksum mismatch for {scenario}")
        elapsed = row["elapsed_ns"]
        if not isinstance(elapsed, int) or isinstance(elapsed, bool) or elapsed <= 0:
            raise RuntimeError(f"invalid elapsed time for {scenario}")
        if "ns_per_op" in row:
            value = row["ns_per_op"]
            if not math.isfinite(value) or abs(value - elapsed / row["ops"]) > 0.000001:
                raise RuntimeError(f"elapsed ratio mismatch for {scenario}")
        if "main_records" in row and "overflow_records" in row:
            if row["main_records"] + row["overflow_records"] != row["len"]:
                raise RuntimeError(f"bad main/overflow accounting for {scenario}")
    if observed != set(selected):
        raise RuntimeError(f"missing phases {sorted(set(selected) - observed)}")
    return rows


def summarize(records: list[dict]) -> list[dict]:
    groups = {}
    checksums = {}
    for record in records:
        context, row = record["context"], record["row"]
        ckey = (context["job_index"], context["seed"], row["scenario"])
        if ckey in checksums and checksums[ckey] != row["checksum"]:
            raise RuntimeError(f"cross-control/round checksum mismatch: {ckey}")
        checksums[ckey] = row["checksum"]
        key = (context["job_index"], row["key"], row["n"], row["map"], row["scenario"])
        groups.setdefault(key, []).append(record)
    result = []
    for (job, key, n, name, scenario), group in sorted(groups.items()):
        group.sort(key=lambda item: item["context"]["round"])
        values = [item["row"]["elapsed_ns"] / item["row"]["ops"] for item in group]
        result.append({
            "job_index": job, "key": key, "n": n, "map": name, "scenario": scenario,
            "unit": group[0]["row"]["unit"], "round_ns_per_op": values,
            "median_ns_per_op": statistics.median(values), "min_ns_per_op": min(values),
            "max_ns_per_op": max(values),
        })
    return result


def environment() -> dict:
    cpu = {}
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if ":" in line:
            key, value = (part.strip() for part in line.split(":", 1))
            if key in {"model name", "vendor_id", "clflush size", "cache_alignment", "flags"}:
                cpu.setdefault(key, value)
    return {
        "platform": platform.platform(), "machine": platform.machine(), "cpu": cpu,
        "logical_affinity": sorted(os.sched_getaffinity(0)), "physical_exclusivity": False,
        "pmu_measurement": None,
        "classification": "shared-guest exploratory elapsed time; no service-tail or PMU inference",
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True)
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--cpu", type=int)
    parser.add_argument("--target", choices=["native", "default"], default="native")
    parser.add_argument("--timeout", type=int, default=900, help="per-process seconds; failures retained")
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", args.name):
        parser.error("name must be a simple file-safe identifier")
    if args.timeout < 1:
        parser.error("timeout must be positive")
    plan_path = args.plan.resolve()
    plan_path.relative_to(REPO)
    plan = json.loads(plan_path.read_text())
    if plan.get("schema") != 1 or not plan["maps"] or len(set(plan["maps"])) != len(plan["maps"]):
        parser.error("invalid plan schema or duplicate controls")
    allowed = sorted(os.sched_getaffinity(0))
    cpu = allowed[0] if args.cpu is None else args.cpu
    if cpu not in allowed:
        parser.error("requested CPU is outside process affinity")
    destination = ROOT / "results" / args.name
    if destination.exists():
        parser.error("campaign exists; prior raw outcomes will not be overwritten")
    manifest_path = (REPO / plan["manifest"]).resolve()
    manifest_path.relative_to(REPO)
    sources = tracked_source(plan_path, manifest_path, plan)
    binding = bind(sources, args.source)
    compiler = capture([str(RUSTC), "+1.100.0", "-Vv"])
    if not compiler.startswith("rustc 1.100.0 "):
        raise RuntimeError("wrong compiler")
    destination.mkdir(parents=True)
    env = os.environ.copy()
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    env["RUSTFLAGS"] = "-C target-cpu=native" if args.target == "native" else ""
    target = manifest_path.parent / "target" / f"round6-{args.target}"
    env["CARGO_TARGET_DIR"] = str(target)
    binary = target / "release" / plan["binary"]
    build = [str(CARGO), "+1.100.0", "build", "--release", "--offline", "--locked",
             "--manifest-path", str(manifest_path), "--bin", plan["binary"]]
    manifest = {
        "schema": 1, "status": "building", "accepted": False, "name": args.name,
        "source_commit": args.source, "source_sha256": binding, "compiler": compiler,
        "rustflags": env["RUSTFLAGS"], "environment": environment(), "cpu": cpu,
        "plan": plan, "plan_path": str(plan_path.relative_to(REPO)), "build_command": build,
        "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "runs": [],
        "notes": ["Every map/round is a fresh pinned process, not a reserved physical core.",
                  "All complete-run averages are retained; no per-request percentiles are inferred.",
                  "Unsupported phases are explicit in the plan capability matrix."],
    }
    receipt = destination / "manifest.json"
    save(receipt, manifest)
    records = []
    try:
        with (destination / "build.log").open("w") as out:
            subprocess.run(build, cwd=REPO, env=env, stdout=out, stderr=subprocess.STDOUT, check=True)
        unchanged(binding)
        binary_hash = digest(binary)
        manifest.update(status="running", binary_sha256=binary_hash,
                        binary_path=str(binary.relative_to(REPO)))
        save(receipt, manifest)
        for job_index, job in enumerate(plan["jobs"]):
            maps = job.get("maps", plan["maps"])
            if len(set(maps)) != len(maps) or not maps or any(m not in plan["maps"] for m in maps):
                raise RuntimeError("invalid per-job map selection")
            rounds = job.get("rounds", len(maps))
            if not isinstance(rounds, int) or rounds <= 0 or rounds % len(maps):
                raise RuntimeError("rounds must be a multiple of selected control count")
            for round_index in range(rounds):
                order = maps[round_index % len(maps):] + maps[:round_index % len(maps)]
                for position, name in enumerate(order):
                    context = dict(job, map=name, round=round_index, position=position,
                                   job_index=job_index)
                    context.setdefault("seed", 7)
                    command = ["taskset", "-c", str(cpu), str(binary)] + [
                        str(argument).format_map(context) for argument in plan["arguments"]]
                    tag = f"j{job_index}-r{round_index}-p{position}-{name}"
                    stdout, stderr = destination / f"{tag}.jsonl", destination / f"{tag}.stderr"
                    run = {"context": context, "command": command, "status": "running",
                           "accepted": False, "stdout": stdout.name, "stderr": stderr.name}
                    manifest["runs"].append(run)
                    save(receipt, manifest)
                    print(f"Running {tag}", flush=True)
                    start = time.monotonic()
                    try:
                        with stdout.open("w") as out, stderr.open("w") as err:
                            process = subprocess.run(command, cwd=REPO, stdout=out, stderr=err,
                                                     timeout=args.timeout)
                        run["exit_code"] = process.returncode
                    finally:
                        run["process_seconds"] = time.monotonic() - start
                        run["stdout_sha256"] = digest(stdout)
                        run["stderr_sha256"] = digest(stderr)
                        save(receipt, manifest)
                    if process.returncode:
                        raise RuntimeError(f"benchmark failed: {tag}; preserved stderr")
                    unchanged(binding)
                    if digest(binary) != binary_hash:
                        raise RuntimeError("measured executable changed during campaign")
                    rows = validate_rows(stdout, plan, context)
                    records.extend({"context": context, "row": row} for row in rows)
                    # Cross-control checks are evaluated as each successful run lands.
                    summarize(records)
                    run.update(status="completed", accepted=True, rows=len(rows))
                    save(receipt, manifest)
        summary = destination / "summary.json"
        save(summary, summarize(records))
        manifest.update(status="completed", accepted=True, timing_rows=len(records),
                        summary_sha256=digest(summary),
                        completed_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
        save(receipt, manifest)
        print(f"Accepted {len(records)} complete-run timing rows", flush=True)
    except BaseException as error:
        for run in manifest["runs"]:
            if run["status"] == "running":
                run.update(status="failed", accepted=False)
        manifest.update(status="failed", accepted=False, error=repr(error))
        save(receipt, manifest)
        raise


if __name__ == "__main__":
    main()
