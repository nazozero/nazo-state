#!/usr/bin/env python3
"""Serial source-bound experiments; retain every run, including failures.

Tail runs are a separate plan stratum and never pooled with batch throughput.
Exact integer histograms preserve percentile reproducibility without retaining
giant ordered operation vectors. Timings do not assert physical exclusivity.
"""
from __future__ import annotations
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import tarfile
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def capture(command: list[str]) -> str:
    return subprocess.check_output(command, cwd=REPO, text=True).strip()


def save(path: Path, obj) -> None:
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2, sort_keys=True) + "\n")


def sources(commit: str) -> dict:
    selected = [REPO / n for n in ["Cargo.toml", "Cargo.lock", "tests/state.rs"]]
    selected += list((REPO / "src").glob("*.rs"))
    for folder in ["harness", "controls", "baseline-filter", "census", "measurement"]:
        for p in (ROOT / folder).rglob("*"):
            if p.is_file() and "target" not in p.parts and "__pycache__" not in p.parts:
                if p.suffix in {".rs", ".toml", ".lock", ".py"} or p.name in {"plan.json", "PLAN.json"}:
                    selected.append(p)
    bound = {}
    for path in sorted(set(selected)):
        rel = str(path.relative_to(REPO))
        old = subprocess.check_output(["git", "show", f"{commit}:{rel}"], cwd=REPO)
        if old != path.read_bytes():
            raise RuntimeError(f"source differs from frozen commit: {rel}")
        bound[rel] = sha(old)
    return bound


def unchanged(bound: dict) -> None:
    for name, digest in bound.items():
        if sha((REPO / name).read_bytes()) != digest:
            raise RuntimeError(f"measured source changed: {name}")


def environment() -> dict:
    cpu = {}
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if ":" in line:
            key, value = [s.strip() for s in line.split(":", 1)]
            if key in {"model name", "vendor_id", "cache size", "flags", "clflush size", "cache_alignment"}:
                cpu.setdefault(key, value)
    return dict(platform=platform.platform(), cpu=cpu,
                affinity=sorted(os.sched_getaffinity(0)),
                physical_exclusivity=False, pmu_counters=None,
                classification="shared-guest exploration; single-thread complete APIs, not durable service benchmark")


def validate(rows: list[dict], job: dict, mode: str, seed: int) -> None:
    batches = [r for r in rows if r["kind"] == "batch"]
    phases = [r["phase"] for r in batches]
    expected = (
        ["reserved_build", "hit", "miss", "hash_only", "replace", "churn_new", "hit_after_churn", "miss_after_churn", "reserve", "delete_7of8", "shrink", "destroy", "natural_build", "natural_destroy"]
        if job["kind"] == "map" else
        ["engine_build", "clock_control", "read_hit", "read_miss", "mixed95", "mixed50", "tx2", "prepared_total", "churn_owned", "ttl_live", "ttl_expired", "sweep", "engine_destroy"]
    )
    assert phases == expected, (job["id"], mode, phases)
    for row in batches:
        for name in ["hasher", "key", "value", "n", "shards", "sampling"]:
            assert row[name] == job[name], (name, row, job)
        assert row["map"] == mode and row["seed"] == seed
        assert row["ops"] > 0 and row["elapsed_ns"] > 0 and row["cpu_ns"] > 0
        assert row["rss_bytes"] >= row["pss_bytes"] >= 0
    tails = [r for r in rows if r["kind"] == "tail"]
    if job["sampling"] == "batch":
        assert not tails
    else:
        assert [r["phase"] for r in tails] == ["clock_control", "read_hit", "read_miss", "mixed95", "mixed50", "tx2", "churn_owned", "ttl_live", "ttl_expired"]
    for row in tails:
        hist = row["histogram_ns"]
        assert all(t >= 0 and c > 0 for t, c in hist)
        assert all(a[0] < b[0] for a, b in zip(hist, hist[1:]))
        assert sum(c for t, c in hist) == row["samples"]
        for field, a, b in [("p50_ns", 1, 2), ("p95_ns", 95, 100), ("p99_ns", 99, 100), ("p999_ns", 999, 1000)]:
            target = (row["samples"] * a + b - 1) // b
            count = 0
            for value, amount in hist:
                count += amount
                if count >= target:
                    assert row[field] == value
                    break
        assert row["max_ns"] == hist[-1][0]


def summary(records: list[dict]) -> list[dict]:
    groups = {}
    checksums = {}
    for record in records:
        context, row = record["context"], record["row"]
        if row["kind"] not in {"batch", "tail"}:
            continue
        group = (context["job"], row["kind"], context["map"], row["phase"])
        groups.setdefault(group, []).append(record)
        if row["kind"] == "batch":
            key = (context["job"], context["round"], row["phase"])
            old = checksums.setdefault(key, (row["checksum"], row["len"], row["ops"]))
            assert old == (row["checksum"], row["len"], row["ops"]), key
    result = []
    for (job, kind, mode, phase), values in sorted(groups.items()):
        values.sort(key=lambda r: r["context"]["round"])
        item = dict(job=job, kind=kind, map=mode, phase=phase, runs=len(values))
        fields = ["p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns"] if kind == "tail" else ["ns_per_op", "cpu_ns_per_op", "rss_bytes", "pss_bytes", "table_bytes", "capacity"]
        for field in fields:
            observed = []
            for r in values:
                row = r["row"]
                value = row["elapsed_ns"] / row["ops"] if field == "ns_per_op" else row["cpu_ns"] / row["ops"] if field == "cpu_ns_per_op" else row[field]
                observed.append(value)
            if all(v is not None for v in observed):
                item[field] = dict(median=statistics.median(observed), min=min(observed), max=max(observed), rounds=observed)
            else:
                item[field] = None
        result.append(item)
    return result


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True)
    parser.add_argument("--binary-dir", type=Path, required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--plan", type=Path, default=ROOT / "measurement/plan.json")
    parser.add_argument("--rustc", type=Path, required=True)
    args = parser.parse_args()
    assert args.name.replace("-", "").replace("_", "").isalnum()
    destination = ROOT / "results" / args.name
    if destination.exists():
        raise RuntimeError("campaign exists; never overwrite prior runs")
    assert capture(["git", "rev-parse", "HEAD"]) == args.source
    bound = sources(args.source)
    compiler = capture([str(args.rustc), "-Vv"])
    assert compiler.startswith("rustc 1.100.0 ")
    plan = json.loads(args.plan.read_text())
    cpu = plan["cpu"]
    assert cpu in os.sched_getaffinity(0)
    binaries = {name: args.binary_dir / name for name in ["mapbench", "enginebench"]}
    binary_hashes = {name: sha(path.read_bytes()) for name, path in binaries.items()}
    destination.mkdir(parents=True)
    manifest = dict(schema=1, status="running", source=args.source, source_sha256=bound,
                    compiler=compiler, rustflags="-C target-cpu=native", plan=plan,
                    binary_sha256=binary_hashes, environment=environment(), runs=[],
                    started_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
    save(destination / "manifest.json", manifest)
    records = []
    total = sum(len(job["maps"]) * job["rounds"] for job in plan["jobs"])
    count = 0
    try:
        with tarfile.open(destination / "raw.tar.gz", "w:gz", compresslevel=9) as archive:
            for job in plan["jobs"]:
                maps = job["maps"]
                assert job["rounds"] % len(maps) == 0
                for round_index in range(job["rounds"]):
                    seed = 7 + 17 * round_index
                    start = round_index % len(maps)
                    order = maps[start:] + maps[:start]
                    for position, mode in enumerate(order):
                        unchanged(bound)
                        binary = binaries["mapbench" if job["kind"] == "map" else "enginebench"]
                        argv = [mode, job["hasher"], job["key"], job["value"], str(job["n"]), str(job["ops"]), str(seed)]
                        if job["kind"] == "engine":
                            argv += [str(job["shards"]), job["sampling"]]
                        command = ["taskset", "-c", str(cpu), str(binary), *argv]
                        context = dict(job=job["id"], map=mode, round=round_index, position=position, seed=seed)
                        name = f"{count:04d}-{job['id']}-{mode}-r{round_index}"
                        run = subprocess.run(command, cwd=REPO, capture_output=True, timeout=240)
                        for suffix, data in [("stdout", run.stdout), ("stderr", run.stderr)]:
                            info = tarfile.TarInfo(name + "." + suffix)
                            info.size = len(data)
                            archive.addfile(info, io.BytesIO(data))
                        receipt = dict(context=context, command=command, exit_code=run.returncode,
                                       stdout_member=name+".stdout", stdout_sha256=sha(run.stdout),
                                       stderr_member=name+".stderr", stderr_sha256=sha(run.stderr))
                        manifest["runs"].append(receipt)
                        save(destination / "manifest.json", manifest)
                        if run.returncode:
                            raise RuntimeError(f"failed {name}: {run.stderr.decode()[-2000:]}")
                        rows = [json.loads(line) for line in run.stdout.splitlines() if line]
                        validate(rows, job, mode, seed)
                        records += [dict(context=context, row=row) for row in rows]
                        count += 1
                        if count % 10 == 0 or count == total:
                            print(f"completed {count}/{total}: {job['id']}", flush=True)
        unchanged(bound)
        assert {name: sha(path.read_bytes()) for name, path in binaries.items()} == binary_hashes
        save(destination / "summary.json", summary(records))
        manifest.update(status="complete", accepted=True, observations=len(records),
                        raw_sha256=sha((destination / "raw.tar.gz").read_bytes()),
                        finished_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
        save(destination / "manifest.json", manifest)
        print(f"complete: {count} processes, {len(records)} rows", flush=True)
    except BaseException as error:
        manifest.update(status="failed", accepted=False, error=repr(error))
        save(destination / "manifest.json", manifest)
        raise


if __name__ == "__main__":
    main()
