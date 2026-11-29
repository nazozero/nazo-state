#!/usr/bin/env python3
"""Read-only independent audit of a completed round-six timing campaign.

Does not import the runner, compile Rust, execute a benchmark, or update raw
results. The audit receipt is written only after every validation succeeds.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import tarfile
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
MASK = (1 << 64) - 1
COMMON = ["reserved_build", "hit", "miss", "dependent", "churn", "grow", "grown_hit", "grown_miss", "grown_dependent"]
FULL = COMMON + ["reserve2", "reserve2_hit", "reserve2_miss", "reserve2_dependent", "reserve4", "reserve4_hit", "reserve4_miss", "reserve4_dependent", "remove_half", "shrink", "shrink_hit", "shrink_miss"]
MOVABLE = {"swiss_hashmap", "swiss_inline", "baseline_inline"}
BASELINES = {"baseline_inline", "baseline_native"}
CANDIDATES = {"color_address", "color_explicit", "color_eager", "uniform_eager"}


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def demand(condition, message):
    if not condition:
        raise AssertionError(message)


def mix(x):
    x ^= x >> 30
    x = (x * 0xbf58476d1ce4e5b9) & MASK
    x ^= x >> 27
    x = (x * 0x94d049bb133111eb) & MASK
    return x ^ (x >> 31)


class RawRuns:
    """Verify and read exact original bytes, with optional deterministic packing."""
    def __init__(self, directory, runs):
        self.directory = directory
        self.expected = {}
        for run in runs:
            for field in ("stdout", "stderr"):
                name = run[field]
                demand(Path(name).name == name, "raw filename is not a plain member name")
                demand(name not in self.expected, "duplicate raw artifact name")
                self.expected[name] = run[field + "_sha256"]
        self.packed = {}
        self.archive_sha256 = None
        self.archive_member_count = 0
        self.archive_descriptor_sha256 = None
        archive = directory / "raw-runs.tar.gz"
        if archive.exists():
            self.archive_sha256 = sha(archive)
            with tarfile.open(archive, "r:gz") as source:
                members = source.getmembers()
                demand(len({member.name for member in members}) == len(members), "duplicate archive member")
                demand({member.name for member in members} == set(self.expected), "archive member coverage differs from manifest")
                for member in members:
                    demand(member.isfile(), "non-file raw archive member")
                    content = source.extractfile(member).read()
                    demand(hashlib.sha256(content).hexdigest() == self.expected[member.name], "packed raw bytes disagree with original manifest hash")
                    self.packed[member.name] = content
                self.archive_member_count = len(members)
            descriptor_path = directory / "ARCHIVE.json"
            descriptor = json.loads(descriptor_path.read_text())
            demand(descriptor["archive"] == archive.name, "archive descriptor filename mismatch")
            demand(descriptor["archive_sha256"] == self.archive_sha256, "archive descriptor hash mismatch")
            demand(descriptor["manifest_sha256"] == sha(directory / "manifest.json"), "archive changed original manifest")
            demand(descriptor["members"] == self.expected, "archive descriptor member hashes mismatch")
            demand(descriptor["member_count"] == self.archive_member_count, "archive descriptor member count mismatch")
            demand(descriptor["uncompressed_bytes"] == sum(map(len, self.packed.values())), "archive byte total mismatch")
            demand(descriptor["archive_bytes"] == archive.stat().st_size, "compressed byte total mismatch")
            self.archive_descriptor_sha256 = sha(descriptor_path)

    def read(self, name):
        path = self.directory / name
        if path.is_file():
            content = path.read_bytes()
        else:
            demand(name in self.packed, f"missing raw artifact: {name}")
            content = self.packed[name]
        demand(hashlib.sha256(content).hexdigest() == self.expected[name], "raw artifact hash mismatch")
        return content


def trace_answers(job):
    """Reconstruct the declared data values rather than trusting row.expected."""
    n, requested, seed = job["n"], job["ops"], job["seed"]
    order = list(range(n))
    state = seed
    for index in range(n - 1, 0, -1):
        state = mix(state ^ index)
        other = state % (index + 1)
        order[index], order[other] = order[other], order[index]
    following = [0] * n
    for index, current in enumerate(order):
        following[current] = order[(index + 1) % n]

    def word(identifier, index):
        return (identifier * 17 + following[index] + mix(identifier) + mix(identifier ^ 0xa9c3)) & MASK

    def population(base):
        return sum(word(base + index, index) for index in range(n)) & MASK

    initial = population(0)
    passes = (requested + n - 1) // n
    churn_passes = max(passes, 2)
    churn = initial
    # Each intermediate full population is inserted then removed once.
    for generation in range(2, churn_passes + 1):
        churn = (churn + 2 * population(generation * n)) & MASK
    churn = (churn + population((churn_passes + 1) * n)) & MASK
    removed = n // 2
    live = n - removed
    removed_sum = sum(word(i, i) for i in range(removed)) & MASK
    survivor_sum = (initial - removed_sum) & MASK
    result = {}
    for phase in FULL:
        if phase in {"reserved_build", "grow"}:
            result[phase] = (n, n, "insert_including_reservation" if phase == "reserved_build" else "insert", initial)
        elif phase == "churn":
            result[phase] = (churn_passes * n, n, "delete_insert_pair", churn)
        elif phase in {"reserve2", "reserve4"}:
            result[phase] = (1, n, "reserve_call", n)
        elif phase == "remove_half":
            result[phase] = (removed, live, "remove", removed_sum)
        elif phase == "shrink":
            result[phase] = (1, live, "shrink_call", live)
        elif phase == "shrink_hit":
            k = (requested + live - 1) // live
            result[phase] = (k * live, live, "lookup", (survivor_sum * k) & MASK)
        elif phase == "shrink_miss":
            result[phase] = (((requested + removed - 1) // removed) * removed, live, "lookup", 0)
        elif phase.endswith("miss"):
            result[phase] = (passes * n, n, "lookup", 0)
        else:
            result[phase] = (passes * n, n, "lookup", (initial * passes) & MASK)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign")
    parser.add_argument("--receipt", default="MEASUREMENT_AUDIT.json")
    args = parser.parse_args()
    directory = ROOT / "results" / args.campaign
    manifest_path = directory / "manifest.json"
    m = json.loads(manifest_path.read_text())
    demand(m["status"] == "completed" and m["accepted"] is True, "campaign not completed/accepted; no final receipt")
    p = m["plan"]
    source = m["source_commit"]
    demand(len(source) == 40, "source is not a full SHA")
    for path, expected in m["source_sha256"].items():
        recorded = subprocess.check_output(["git", "show", f"{source}:{path}"], cwd=REPO)
        demand(hashlib.sha256(recorded).hexdigest() == expected, f"commit/source mismatch: {path}")
        demand(sha(REPO / path) == expected, f"working/source mismatch: {path}")
    bound_plan = json.loads(subprocess.check_output(["git", "show", f"{source}:{m['plan_path']}"], cwd=REPO))
    demand(bound_plan == p, "manifest plan differs from committed plan")
    demand(sha(REPO / m["binary_path"]) == m["binary_sha256"], "actual executable hash mismatch")
    demand(m["compiler"].startswith("rustc 1.100.0 "), "compiler mismatch")
    demand(m["rustflags"] == "-C target-cpu=native", "unexpected target flags")
    demand(p["manifest"] == "research/observation-round6/prototype/Cargo.toml" and p["binary"] == "bench", "unexpected binary/package")
    raw = RawRuns(directory, m["runs"])
    groups = {}
    visited = set()
    expected_runs = []
    ideal = {}
    for job_index, job in enumerate(p["jobs"]):
        ideal[job_index] = trace_answers(job)
        maps = job.get("maps", p["maps"])
        rounds = job.get("rounds", len(maps))
        demand(rounds > 0 and rounds % len(maps) == 0, "unbalanced round count")
        for round_index in range(rounds):
            for position in range(len(maps)):
                name = maps[(round_index + position) % len(maps)]
                expected_runs.append((job_index, round_index, position, name))
    demand(len(expected_runs) == len(m["runs"]), "run matrix size mismatch")
    rows_total = 0
    for run, expected_run in zip(m["runs"], expected_runs):
        c = run["context"]
        actual_run = (c["job_index"], c["round"], c["position"], c["map"])
        demand(actual_run == expected_run, f"run ordering/rotation mismatch: {actual_run}")
        demand(run["accepted"] and run["status"] == "completed" and run["exit_code"] == 0, "unaccepted subprocess")
        job_index, round_index, _, name = actual_run
        job = p["jobs"][job_index]
        for key, value in job.items():
            demand(c[key] == value, f"run context changed {key}")
        expected_command = ["taskset", "-c", str(m["cpu"]), str(REPO / m["binary_path"])] + [str(v).format_map(c) for v in p["arguments"]]
        demand(run["command"] == expected_command, "recorded command differs from declared invocation")
        stdout = raw.read(run["stdout"])
        raw.read(run["stderr"])
        rows = [json.loads(line) for line in stdout.decode("utf-8").splitlines() if line.strip()]
        phases = COMMON if name in BASELINES else FULL
        declared = p["map_phases"].get(name, p["map_phases"]["default"])
        demand(phases == declared, "plan capabilities differ from executable contract")
        demand([row["scenario"] for row in rows] == phases, "phase ordering/coverage mismatch")
        demand(len(rows) == run["rows"], "per-run row count mismatch")
        rows_total += len(rows)
        for row in rows:
            phase = row["scenario"]
            key = (job_index, round_index, name, phase)
            demand(key not in visited, "duplicate data cell")
            visited.add(key)
            demand(row["kind"] == "timing" and row["map"] == name and row["key"] == job["key"] and row["n"] == job["n"], "row identity mismatch")
            operations, live, unit, checksum = ideal[job_index][phase]
            demand((row["ops"], row["len"], row["unit"]) == (operations, live, unit), "operation/length/unit mismatch")
            demand(row["checksum"] == checksum and row["expected"] == checksum, f"independent trace checksum mismatch: {key}")
            demand(isinstance(row["elapsed_ns"], int) and row["elapsed_ns"] > 0, "invalid elapsed time")
            demand(row["stable_address"] == (name not in MOVABLE), "native semantics tier mismatch")
            demand(row["key_heap_bytes"] == (64 if job["key"] == "bytes64" else 0) * live, "key byte accounting mismatch")
            if name in CANDIDATES:
                demand(sum(row["color_counts"]) == live, "color population accounting mismatch")
                demand(row["arena_bytes"] == row["slab_count"] * 512 * row["stride"], "slab byte accounting mismatch")
                demand(row["directory_bytes"] == row["tile_count"] * 192, "tile byte accounting mismatch")
            elif name in {"swiss_inline", "swiss_hashmap", "baseline_inline"}:
                demand(row["arena_bytes"] == 0, "inline control has charged native Box arena")
            elif name == "baseline_native":
                demand(row["arena_bytes"] == 32 * live, "boxed baseline value byte accounting mismatch")
            if name in BASELINES:
                demand(row["directory_bytes"] is None, "baseline internal directory is not observable")
            group_key = (job_index, row["key"], row["n"], name, phase)
            groups.setdefault(group_key, []).append((round_index, row["elapsed_ns"] / row["ops"]))
    demand(rows_total == m["timing_rows"], "manifest total row count mismatch")
    summary_path = directory / "summary.json"
    demand(sha(summary_path) == m["summary_sha256"], "summary file hash mismatch")
    summary = json.loads(summary_path.read_text())
    seen_summary = set()
    for cell in summary:
        key = (cell["job_index"], cell["key"], cell["n"], cell["map"], cell["scenario"])
        demand(key not in seen_summary and key in groups, "unexpected/duplicate summary cell")
        seen_summary.add(key)
        data = [value for _, value in sorted(groups[key])]
        demand(cell["round_ns_per_op"] == data, "summary rounds differ from raw data")
        demand(cell["median_ns_per_op"] == statistics.median(data), "summary median mismatch")
        demand(cell["min_ns_per_op"] == min(data) and cell["max_ns_per_op"] == max(data), "summary range mismatch")
        demand(cell["unit"] == ideal[key[0]][key[-1]][2], "summary unit mismatch")
    demand(seen_summary == set(groups), "summary coverage mismatch")
    receipt = {
        "schema": 1, "campaign": args.campaign, "accepted": True,
        "source_commit": source, "source_files_checked": len(m["source_sha256"]),
        "actual_binary_sha256": m["binary_sha256"], "raw_runs_checked": len(m["runs"]),
        "raw_timing_rows_checked": rows_total, "summary_cells_recomputed": len(summary),
        "manifest_sha256": sha(manifest_path), "summary_sha256": sha(summary_path),
        "raw_archive_sha256": raw.archive_sha256,
        "raw_archive_member_count": raw.archive_member_count,
        "raw_archive_descriptor_sha256": raw.archive_descriptor_sha256,
        "independent_trace_checksum_reconstruction": True,
        "round_order_and_position_balance_checked": True,
        "source_and_actual_executable_checked": True,
        "hardware_claim": "exploratory shared-guest wall time only",
        "authorship": "Audit author also wrote benchmark/runner; separate implementation is an internal cross-check, not external independent review.",
        "completed_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "auditor_source_sha256": sha(Path(__file__)),
    }
    destination = ROOT / "review" / args.receipt
    destination.write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
