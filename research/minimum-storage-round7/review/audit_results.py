#!/usr/bin/env python3
"""Independent audit of a completed round-seven timing campaign.

This file does not import or execute measurement/run.py. The operation model,
trace/checksum reconstruction, weighted quantiles, geometry checks and summary
aggregation below are separately implemented from the declared Rust semantics.
It runs no benchmark or compiler. Run only after measurement has completed.
"""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from functools import lru_cache
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tarfile


ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
MASK = (1 << 64) - 1
HEX_SHA = re.compile(r"[0-9a-f]{64}")
MAP_PHASES = (
    "reserved_build", "hit", "miss", "hash_only", "replace", "churn_new",
    "hit_after_churn", "miss_after_churn", "reserve", "delete_7of8", "shrink",
    "destroy", "natural_build", "natural_destroy",
)
ENGINE_PHASES = (
    "engine_build", "clock_control", "read_hit", "read_miss", "mixed95",
    "mixed50", "tx2", "prepared_total", "churn_owned", "ttl_live",
    "ttl_expired", "sweep", "engine_destroy",
)
TAIL_PHASES = frozenset((
    "clock_control", "read_hit", "read_miss", "mixed95", "mixed50", "tx2",
    "churn_owned", "ttl_live", "ttl_expired",
))


class AuditFailure(Exception):
    pass


def require(condition: bool, message: str) -> None:
    if not condition:
        raise AuditFailure(message)


def equal(actual, expected, message: str) -> None:
    require(actual == expected, f"{message}: actual={actual!r}, expected={expected!r}")


def natural(value, message: str, *, positive: bool = False) -> int:
    require(type(value) is int and value >= int(positive), message)
    return value


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def file_digest(path: Path) -> str:
    result = hashlib.sha256()
    with path.open("rb") as handle:
        for data in iter(lambda: handle.read(1024 * 1024), b""):
            result.update(data)
    return result.hexdigest()


def decode(data: bytes):
    def invalid(value):
        raise AuditFailure(f"nonfinite JSON token {value}")
    return json.loads(data, parse_constant=invalid)


def mix64(value: int) -> int:
    value = ((value ^ (value >> 30)) * 0xBF58476D1CE4E5B9) & MASK
    value = ((value ^ (value >> 27)) * 0x94D049BB133111EB) & MASK
    return value ^ (value >> 31)


def payload_word(identity: int) -> int:
    return identity ^ mix64(identity)


@lru_cache(maxsize=16)
def resident_sums(n: int) -> tuple[int, int, int]:
    """Initial identities, next identities, and next identities after 7/8 delete."""
    initial = following = following_late = 0
    for identity in range(n):
        initial += payload_word(identity)
        next_word = payload_word(n + identity)
        following += next_word
        if identity >= n // 8:
            following_late += next_word
    return initial & MASK, following & MASK, following_late & MASK


@lru_cache(maxsize=64)
def trace_sums(n: int, operations: int, seed: int) -> dict[str, int]:
    """Reconstruct Fisher-Yates, then evaluate whole cycles plus exact prefix."""
    order = list(range(n))
    generator = seed
    for remaining in range(n, 1, -1):
        generator = mix64((generator + 0x9E3779B97F4A7C15) & MASK)
        selected = generator % remaining
        order[remaining - 1], order[selected] = order[selected], order[remaining - 1]
    initial, following, following_late = resident_sums(n)
    cycles, prefix = divmod(operations, n)
    old_prefix = new_prefix = live_prefix = 0
    for identity in order[:prefix]:
        old_prefix += payload_word(identity)
        value = payload_word(n + identity)
        new_prefix += value
        if identity >= n // 8:
            live_prefix += value
    tx_reads = 2 * (operations // 4)
    tx_cycles, tx_prefix = divmod(tx_reads, n)
    tx_sum = initial * tx_cycles + sum(payload_word(i) for i in order[:tx_prefix])
    return {
        "initial": initial,
        "following": following,
        "following_late": following_late,
        "hit": (initial * cycles + old_prefix) & MASK,
        "next_hit": (following * cycles + new_prefix) & MASK,
        "expired": (following_late * cycles + live_prefix) & MASK,
        "tx": tx_sum & MASK,
    }


def expected_rows(job: dict, seed: int) -> dict[str, tuple[int, int, int | None]]:
    """Phase -> (operation count, resident count, checksum). None is hash_only."""
    n, operations = job["n"], job["ops"]
    sums = trace_sums(n, operations, seed)
    keep = n // 8
    if job["kind"] == "map":
        return {
            "reserved_build": (n, n, sums["initial"]),
            "hit": (operations, n, sums["hit"]),
            "miss": (operations, n, 0),
            "hash_only": (operations, n, None),
            "replace": (n, n, sums["initial"]),
            "churn_new": (n, n, sums["initial"]),
            "hit_after_churn": (operations, n, sums["next_hit"]),
            "miss_after_churn": (operations, n, 0),
            "reserve": (1, n, n),
            "delete_7of8": (n - keep, keep, sums["following_late"]),
            "shrink": (1, keep, keep),
            "destroy": (keep, 0, keep),
            "natural_build": (n, n, sums["initial"]),
            "natural_destroy": (n, 0, n),
        }
    return {
        "engine_build": (n, n, n),
        "clock_control": (operations, n, (operations * (operations - 1) // 2) & MASK),
        "read_hit": (operations, n, sums["hit"]),
        "read_miss": (operations, n, 0),
        "mixed95": (operations, n, sums["hit"]),
        "mixed50": (operations, n, sums["hit"]),
        "tx2": (operations // 4, n, sums["tx"]),
        "prepared_total": (operations, n, sums["hit"]),
        "churn_owned": (n, n, sums["initial"]),
        "ttl_live": (operations, n, sums["next_hit"]),
        "ttl_expired": (operations, n, sums["expired"]),
        "sweep": (n, n - keep, keep),
        "engine_destroy": (n - keep, 0, n - keep),
    }


def capacity_buckets(elements: int) -> int:
    # Campaign objects are >= 8 bytes and all requested populations >= 8.
    if elements < 4:
        return 4
    if elements < 8:
        return 8
    if elements < 15:
        return 16
    adjusted = elements * 8 // 7
    return 1 << (adjusted - 1).bit_length()


def maximum_live(buckets: int) -> int:
    return buckets - 1 if buckets < 8 else buckets // 8 * 7


def inspect_geometry(job: dict, mode: str, rows: list[dict]) -> dict[str, tuple[int, int, int]]:
    """Infer actual power-of-two buckets from the SSE2 table allocation."""
    layout = rows[0]
    key_size = 8 if job["key"] == "u64" else 24
    value_size = {"owned64": 32, "inline256": 256, "boxed256": 8}[job["value"]]
    stride = key_size + value_size + (0 if mode in {"direct", "lean"} else 8)
    equal(layout, {"kind": "layout", "record_size": stride,
                   "key_size": key_size, "value_size": value_size}, "native layout")
    batches = {r["phase"]: r for r in rows if r["kind"] == "batch"}
    physical: dict[str, int] = {}
    geometry = {}
    for phase, row in batches.items():
        cap = natural(row["capacity"], f"{phase} logical capacity")
        size = natural(row["table_bytes"], f"{phase} table bytes")
        if phase in {"destroy", "natural_destroy"}:
            equal((cap, size), (0, 0), f"{phase} destroyed geometry")
            physical[phase] = 0
        else:
            require(size >= 16, f"{phase} insufficient control allocation")
            buckets, remainder = divmod(size - 16, stride + 1)
            equal(remainder, 0, f"{phase} allocation stride/control arithmetic")
            require(buckets >= 16 and buckets & (buckets - 1) == 0,
                    f"{phase} physical bucket count is not a power of two")
            require(row["len"] <= cap <= maximum_live(buckets), f"{phase} capacity bounds")
            physical[phase] = buckets
        geometry[phase] = (cap, size, physical[phase])

    initial = capacity_buckets(job["n"])
    for phase in ("reserved_build", "hit", "miss", "hash_only", "natural_build"):
        equal(physical[phase], initial, f"{phase} reserved/natural bucket geometry")
        equal(batches[phase]["capacity"], maximum_live(initial), f"{phase} fresh logical capacity")
    replacement = initial * (2 if mode != "lazy" and job["n"] == maximum_live(initial) else 1)
    equal(physical["replace"], replacement, "occupied replacement growth boundary")
    equal(batches["replace"]["capacity"], maximum_live(replacement), "replacement logical capacity")
    require(physical["churn_new"] >= replacement, "churn cannot shrink a table")
    for phase in ("hit_after_churn", "miss_after_churn"):
        equal(geometry[phase], geometry["churn_new"], f"{phase} read-only geometry")

    request = next(r for r in rows if r["kind"] == "reserve_request")
    prior = batches["miss_after_churn"]
    equal(request, {"kind": "reserve_request", "additional": prior["capacity"] + 1,
                    "before_capacity": prior["capacity"], "before_table_bytes": prior["table_bytes"]},
          "reserve request binds actual pre-state")
    required = job["n"] + request["additional"]
    before_buckets = physical["miss_after_churn"]
    old_limit = maximum_live(before_buckets)
    # Pinned hashbrown reserve: clear tombstones in place only below half its
    # full logical capacity; otherwise grow to max(new_items, full_capacity+1).
    target_buckets = before_buckets if required <= old_limit // 2 else capacity_buckets(max(required, old_limit + 1))
    equal(physical["reserve"], target_buckets, "reserve physical transformation")
    equal(batches["reserve"]["capacity"], maximum_live(target_buckets), "reserve clears tombstone debt")
    require(batches["reserve"]["capacity"] >= required, "reserve result does not fit requested additions")
    equal(physical["delete_7of8"], target_buckets, "delete does not shrink allocated table")
    desired = capacity_buckets(job["n"] // 8)
    equal(physical["shrink"], desired, "shrink-to-fit bucket geometry")
    equal(batches["shrink"]["capacity"], maximum_live(desired), "shrink fresh capacity")
    return geometry


def weighted_rank(histogram: list[list[int]], target: int) -> int:
    for latency, multiplicity in histogram:
        target -= multiplicity
        if target <= 0:
            return latency
    raise AuditFailure("rank exceeds histogram population")


def inspect_histogram(row: dict, batch: dict, operations: int) -> tuple[int, int]:
    equal(row["samples"], operations, "individual-operation sample count")
    histogram = row["histogram_ns"]
    require(type(histogram) is list and histogram, "missing exact latency histogram")
    previous = -1
    total = measured_ns = 0
    for bin_ in histogram:
        require(type(bin_) is list and len(bin_) == 2, "histogram bin shape")
        latency = natural(bin_[0], "integer nanosecond bin")
        frequency = natural(bin_[1], "positive histogram count", positive=True)
        require(latency > previous, "histogram bins must be strictly ordered")
        previous = latency
        total += frequency
        measured_ns += latency * frequency
    equal(total, operations, "histogram exact sample conservation")
    for label, numerator, denominator in (
        ("p50_ns", 1, 2), ("p95_ns", 95, 100), ("p99_ns", 99, 100), ("p999_ns", 999, 1000),
    ):
        rank = (operations * numerator + denominator - 1) // denominator
        equal(row[label], weighted_rank(histogram, rank), f"nearest-rank {label}")
    equal(row["max_ns"], previous, "histogram maximum")
    require(measured_ns <= batch["elapsed_ns"], "disjoint sampled intervals exceed enclosing batch time")
    return len(histogram), total


def inspect_rows(job: dict, mode: str, seed: int, rows: list[dict]) -> tuple[dict, int, int]:
    expected = expected_rows(job, seed)
    sequence = []
    if job["kind"] == "map":
        sequence.append(("layout", None))
    for phase in expected:
        if phase == "reserve":
            sequence.append(("reserve_request", None))
        sequence.append(("batch", phase))
        if job["sampling"] == "tail" and phase in TAIL_PHASES:
            sequence.append(("tail", phase))
    equal([(r.get("kind"), r.get("phase")) for r in rows], sequence, "exact row order/phase count")
    require(tuple(expected) == (MAP_PHASES if job["kind"] == "map" else ENGINE_PHASES), "auditor phase model")
    common = {k: job[k] for k in ("hasher", "key", "value", "n", "shards", "sampling")}
    common.update(map=mode, seed=seed)
    batches = {}
    for row in rows:
        if row["kind"] != "batch":
            continue
        phase = row["phase"]
        for key, value in common.items():
            equal(row[key], value, f"{phase} context {key}")
        operations, resident, checksum = expected[phase]
        equal(row["ops"], operations, f"{phase} exact unit count")
        equal(row["len"], resident, f"{phase} exact resident count")
        natural(row["checksum"], f"{phase} checksum integer")
        require(row["checksum"] <= MASK, f"{phase} checksum u64")
        if checksum is not None:
            equal(row["checksum"], checksum, f"{phase} independently reconstructed checksum")
        for field in ("elapsed_ns", "cpu_ns"):
            natural(row[field], f"{phase} positive {field}", positive=True)
        rss = natural(row["rss_bytes"], "RSS snapshot")
        pss = natural(row["pss_bytes"], "PSS snapshot")
        require(pss <= rss, "PSS exceeds RSS")
        if job["kind"] == "engine":
            missing = 0 if phase == "engine_destroy" else None
            equal(row["capacity"], missing, f"{phase} unexposed engine capacity")
            equal(row["table_bytes"], missing, f"{phase} unexposed engine table bytes")
        batches[phase] = row
    geometry = inspect_geometry(job, mode, rows) if job["kind"] == "map" else {}
    bins = samples = 0
    for row in rows:
        if row["kind"] == "tail":
            a, b = inspect_histogram(row, batches[row["phase"]], expected[row["phase"]][0])
            bins += a
            samples += b
    return geometry, bins, samples


def middle(values: list[int | float]) -> int | float:
    ordered = sorted(values)
    center, parity = divmod(len(ordered), 2)
    return ordered[center] if parity else (ordered[center - 1] + ordered[center]) / 2


def summarize(groups: dict) -> list[dict]:
    result = []
    for (job, kind, mode, phase), rounds in sorted(groups.items()):
        rows = [row for _, row in sorted(rounds.items())]
        item = {"job": job, "kind": kind, "map": mode, "phase": phase, "runs": len(rows)}
        if kind == "batch":
            observations = {
                "ns_per_op": [r["elapsed_ns"] / r["ops"] for r in rows],
                "cpu_ns_per_op": [r["cpu_ns"] / r["ops"] for r in rows],
            }
            observations.update({k: [r[k] for r in rows] for k in ("rss_bytes", "pss_bytes", "table_bytes", "capacity")})
        else:
            observations = {k: [r[k] for r in rows] for k in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns")}
        for name, values in observations.items():
            if any(v is None for v in values):
                require(all(v is None for v in values), f"mixed unavailable summary field {name}")
                item[name] = None
            else:
                item[name] = {"median": middle(values), "min": min(values), "max": max(values), "rounds": values}
        result.append(item)
    return result


def frozen_sources(manifest: dict, repository: Path) -> int:
    commit = manifest["source"]
    require(re.fullmatch(r"[0-9a-f]{40}", commit) is not None, "exact frozen Git commit required")
    paths = manifest["source_sha256"]
    require(type(paths) is dict and paths, "missing frozen source bindings")
    for name, wanted in paths.items():
        rel = PurePosixPath(name)
        require(not rel.is_absolute() and ".." not in rel.parts, "nonlocal source binding")
        require(HEX_SHA.fullmatch(wanted) is not None, "malformed source SHA-256")
        snapshot = subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=repository)
        equal(digest(snapshot), wanted, f"frozen source {name}")
        equal(file_digest(repository / name), wanted, f"current measured source {name}")
        if name.endswith("/measurement/plan.json"):
            equal(decode(snapshot), manifest["plan"], "manifest plan equals frozen plan")
    return len(paths)


def planned_runs(plan: dict) -> list[tuple[dict, dict]]:
    equal(plan["seed_formula"], "7 + 17 * round_index", "declared seed rule")
    natural(plan["cpu"], "affinity CPU index")
    identifiers = set()
    schedule = []
    for job in plan["jobs"]:
        require(job["id"] not in identifiers, "duplicate declared job")
        identifiers.add(job["id"])
        require(job["kind"] in {"map", "engine"}, "unknown plan kind")
        require(job["sampling"] in {"batch", "tail"}, "unknown sampling stratum")
        require(job["kind"] != "map" or job["sampling"] == "batch", "map tail unsupported")
        n = natural(job["n"], "positive population", positive=True)
        require(n >= 8, "population below supported trace domain")
        require(natural(job["ops"], "positive operation count", positive=True) >= 4, "operation count too short")
        modes = job["maps"]
        require(modes and len(set(modes)) == len(modes), "empty/duplicate controls")
        rounds = natural(job["rounds"], "positive rounds", positive=True)
        equal(rounds % len(modes), 0, "whole cyclic position balance")
        position_counts = Counter()
        for round_index in range(rounds):
            for position in range(len(modes)):
                mode = modes[(round_index + position) % len(modes)]
                position_counts[(mode, position)] += 1
                schedule.append((job, {"job": job["id"], "map": mode, "round": round_index,
                                       "position": position, "seed": 7 + 17 * round_index}))
        equal(set(position_counts.values()), {rounds // len(modes)}, "exact mode/position balance")
    return schedule


def audit(campaign: Path, repository: Path, binary_dir: Path | None) -> dict:
    manifest_path = campaign / "manifest.json"
    raw_path = campaign / "raw.tar.gz"
    summary_path = campaign / "summary.json"
    manifest = decode(manifest_path.read_bytes())
    equal(manifest["status"], "complete", "campaign must be complete before audit")
    equal(manifest["accepted"], True, "runner acceptance")
    require(manifest["compiler"].startswith("rustc 1.100.0 "), "compiler version")
    equal(manifest["rustflags"], "-C target-cpu=native", "declared codegen flags")
    equal(manifest["environment"]["physical_exclusivity"], False, "shared-guest classification")
    equal(manifest["environment"]["pmu_counters"], None, "no inferred PMU measurements")
    source_count = frozen_sources(manifest, repository)
    equal(file_digest(raw_path), manifest["raw_sha256"], "complete raw archive hash")
    schedule = planned_runs(manifest["plan"])
    equal(len(manifest["runs"]), len(schedule), "all declared processes retained")

    groups = defaultdict(dict)
    all_hash_checksums = defaultdict(dict)
    all_geometry = defaultdict(dict)
    binaries: dict[str, set[Path]] = defaultdict(set)
    seen_contexts = set()
    row_count = histogram_bins = histogram_samples = nonempty_stderr = 0
    with tarfile.open(raw_path, mode="r:gz") as archive:
        members = archive.getmembers()
        names = [m.name for m in members]
        equal(len(set(names)), len(names), "unique raw archive members")
        require(all(m.isfile() for m in members), "raw archive contains non-file entries")
        wanted_members = set()
        for index, ((job, context), run) in enumerate(zip(schedule, manifest["runs"], strict=True)):
            equal(run["context"], context, f"process {index} complete scheduled context/order")
            unique = (context["job"], context["round"], context["map"])
            require(unique not in seen_contexts, "duplicate job/round/control process")
            seen_contexts.add(unique)
            equal(run["exit_code"], 0, f"process {index} successful exit")
            binary = "mapbench" if job["kind"] == "map" else "enginebench"
            command = run["command"]
            require(len(command) >= 11, "truncated command receipt")
            equal(command[:3], ["taskset", "-c", str(manifest["plan"]["cpu"])], "exact affinity command")
            equal(Path(command[3]).name, binary, "selected executable")
            binaries[binary].add(Path(command[3]))
            arguments = [context["map"], job["hasher"], job["key"], job["value"],
                         str(job["n"]), str(job["ops"]), str(context["seed"])]
            if job["kind"] == "engine":
                arguments.extend((str(job["shards"]), job["sampling"]))
            equal(command[4:], arguments, "exact launched workload arguments")
            prefix = f"{index:04d}-{job['id']}-{context['map']}-r{context['round']}"
            streams = {}
            for stream in ("stdout", "stderr"):
                name = prefix + "." + stream
                equal(run[f"{stream}_member"], name, "canonical per-process stream identity")
                wanted_members.add(name)
                handle = archive.extractfile(name)
                require(handle is not None, f"missing archive member {name}")
                data = handle.read()
                equal(digest(data), run[f"{stream}_sha256"], f"original {stream} hash {name}")
                streams[stream] = data
            nonempty_stderr += bool(streams["stderr"])
            rows = [decode(line) for line in streams["stdout"].splitlines() if line.strip()]
            geometry, bins, samples = inspect_rows(job, context["map"], context["seed"], rows)
            histogram_bins += bins
            histogram_samples += samples
            row_count += len(rows)
            if geometry:
                all_geometry[(job["id"], context["round"])][context["map"]] = geometry
            for row in rows:
                if row["kind"] not in {"batch", "tail"}:
                    continue
                key = (job["id"], row["kind"], context["map"], row["phase"])
                require(context["round"] not in groups[key], "duplicate summary observation")
                groups[key][context["round"]] = row
                if row.get("phase") == "hash_only":
                    all_hash_checksums[(job["id"], context["round"])][context["map"]] = row["checksum"]
        equal(set(names), wanted_members, "archive contains exactly every planned stdout/stderr")

    hash_comparisons = geometry_comparisons = 0
    for context, values in all_hash_checksums.items():
        require(len(values) >= 2, f"hash-only checksum has no independent control: {context}")
        equal(len(set(values.values())), 1, f"hash-only cross-control exact checksum {context}")
        hash_comparisons += len(values) - 1
    for context, controls in all_geometry.items():
        if "recompute" in controls and "filtered" in controls:
            equal(controls["recompute"], controls["filtered"], f"same-layout rehash pair exact geometry {context}")
            geometry_comparisons += len(controls["filtered"])
        if "cached" in controls and "filtered" in controls:
            equal(controls["cached"], controls["filtered"], f"prefilter pair exact geometry {context}")
            geometry_comparisons += len(controls["filtered"])

    by_job = {job["id"]: job for job in manifest["plan"]["jobs"]}
    for (job, _, _, _), rounds in groups.items():
        equal(sorted(rounds), list(range(by_job[job]["rounds"])), "all rounds in each summary cell")
    computed = summarize(groups)
    stored = decode(summary_path.read_bytes())
    equal(len(stored), len(computed), "summary cell count")
    for actual, expected in zip(stored, computed, strict=True):
        equal(actual, expected, "independently reconstructed summary cell")
    equal(row_count, manifest["observations"], "complete raw observation count")

    binary_receipts = []
    for name, paths in sorted(binaries.items()):
        equal(len(paths), 1, "one frozen executable per benchmark kind")
        path = binary_dir / name if binary_dir is not None else next(iter(paths))
        require(path.is_file(), f"actual executable unavailable for verification: {path}")
        observed = file_digest(path)
        equal(observed, manifest["binary_sha256"][name], f"actual benchmark ELF {name}")
        binary_receipts.append({"name": name, "path": str(path), "sha256": observed})

    return {
        "schema": 1,
        "passed": True,
        "audit_kind": "independent trace, geometry, artifact and numerical audit; no benchmark execution",
        "campaign": str(campaign),
        "source": manifest["source"],
        "manifest_sha256": file_digest(manifest_path),
        "raw_sha256": file_digest(raw_path),
        "summary_sha256": file_digest(summary_path),
        "audit_script_sha256": file_digest(Path(__file__)),
        "source_bindings_verified_against_git_and_worktree": source_count,
        "jobs": len(by_job),
        "processes": len(schedule),
        "stdout_stderr_streams": 2 * len(schedule),
        "nonempty_stderr_streams": nonempty_stderr,
        "observations": row_count,
        "summary_cells": len(computed),
        "histogram_bins": histogram_bins,
        "histogram_samples": histogram_samples,
        "hash_only_cross_control_comparisons": hash_comparisons,
        "same_layout_geometry_phase_comparisons": geometry_comparisons,
        "binaries": binary_receipts,
        "verified": [
            "every declared job/round/control exactly once in cyclic balanced order and fixed seed rule",
            "every original stdout/stderr member hash and entire archive membership/hash",
            "all operation counts, resident counts and payload checksums from independent mix/trace model",
            "hash-only result equality across controls, not an independent foldhash implementation",
            "native record sizes and physical SwissTable bucket/allocation/capacity transitions",
            "recompute/filtered and cached/filtered exact capacity/table-byte geometry per round",
            "every integer histogram sample count and nearest-rank P50/P95/P99/P99.9/max",
            "every summary median/min/max/all-round value with batch/tail strata separated",
            "frozen Git and current source bindings, declared compiler and actual benchmark ELF hashes",
        ],
        "limits": [
            "source/ELF hashes establish consistency, not an independent compiler or hardware measurement",
            "no PMU or physical-core exclusivity is inferred",
            "RSS/PSS are process snapshots and table_bytes is requested table allocation",
            "tails include clocks and refer to single-thread native operations, not service latency",
            "this scoped component/API campaign establishes no global engine superiority or durability result",
        ],
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path)
    parser.add_argument("--repo", type=Path, default=REPO)
    parser.add_argument("--binary-dir", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = audit(args.campaign.resolve(), args.repo.resolve(), args.binary_dir)
    except Exception as error:
        report = {"schema": 1, "passed": False, "campaign": str(args.campaign),
                  "audit_script_sha256": file_digest(Path(__file__)),
                  "failure": f"{type(error).__name__}: {error}"}
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
        print(json.dumps(report), file=sys.stderr)
        raise SystemExit(1) from error
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(json.dumps({key: report[key] for key in ("passed", "jobs", "processes", "observations", "summary_cells", "histogram_samples")}))


if __name__ == "__main__":
    main()
