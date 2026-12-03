#!/usr/bin/env python3
"""Recheck the same dispersed 4 KiB workload against a specific Git tree."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
BENCH = HERE.relative_to(REPO)
ARMS = ("default", "rotate", "write")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def capture(command):
    return subprocess.check_output(command, text=True).strip()


def measure(exe, data):
    rows = []
    for round_number in range(3):
        seed = 814507 + 37 * round_number
        for timed in ("no", "yes"):
            shift = (1 + round_number + int(timed == "yes")) % len(ARMS)
            order = ARMS[shift:] + ARMS[:shift]
            for position, arm in enumerate(order):
                with tempfile.TemporaryDirectory(dir=data) as directory:
                    command = [exe, arm, "rotate", Path(directory) / "db", str(seed), timed]
                    output = subprocess.check_output(command, text=True, timeout=120)
                m = {key: int(value) for key, value in (line.split("\t") for line in output.splitlines())}
                assert m["operations"] == 32768 and m["shards"] == 8 and m["value_bytes"] == 4096
                assert m["keys_checked"] == m["reopened_keys_checked"] == 4096
                if arm == "write":
                    assert m["writer_syscw"] > 0 and m["writer_wchar"] > 0
                else:
                    assert m["writer_syscw"] == m["writer_wchar"] == 0
                    assert m["wal_records"] == m["operations"]
                if timed == "yes":
                    assert m["e2e_n"] == m["operations"]
                rows.append({"round": round_number, "seed": seed, "arm": arm, "timed": timed,
                             "order": position, "metrics": m})
    return rows


def medians(rows):
    result = {}
    for arm in ARMS:
        unclocked = [r["metrics"] for r in rows if r["arm"] == arm and r["timed"] == "no"]
        clocked = [r["metrics"] for r in rows if r["arm"] == arm and r["timed"] == "yes"]
        result[arm] = {
            "os_drain_ops_s": statistics.median(m["operations"] * 1e9 / m["through_drain_ns"] for m in unclocked),
            "e2e_p99_us": statistics.median(m["e2e_p99_ns"] / 1000 for m in clocked),
        }
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("revision", help="local Git revision to archive and build")
    parser.add_argument("data", type=Path, help="directory on the filesystem to measure")
    parser.add_argument("output", type=Path, help="new JSON receipt")
    parser.add_argument("--public-revision", help="published commit with the same tree")
    parser.add_argument("--expected-tree", help="independently observed Git tree of the published commit")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("choose a new output path")
    if bool(args.public_revision) != bool(args.expected_tree):
        parser.error("--public-revision and --expected-tree must be supplied together")
    if "NAZO_BENCH_OS_ONLY" in os.environ:
        parser.error("unset NAZO_BENCH_OS_ONLY for scored runs")
    commit = capture(["git", "-C", REPO, "rev-parse", "--verify", args.revision + "^{commit}"])
    tree = capture(["git", "-C", REPO, "rev-parse", commit + "^{tree}"])
    if args.expected_tree and tree != args.expected_tree:
        raise ValueError(f"Git tree mismatch: got {tree}, expected {args.expected_tree}")
    args.data.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        source = Path(temp) / "source"
        source.mkdir()
        with tempfile.TemporaryFile() as archive:
            subprocess.run(["git", "-C", REPO, "archive", commit], stdout=archive, check=True)
            archive.seek(0)
            subprocess.run(["tar", "-x", "-C", source], stdin=archive, check=True)
        bench = source / BENCH
        history = json.loads((bench / "evidence/identity.json").read_text())
        sources = {name: digest(source / name) for name in history["sources"]}
        for name in ("src/main.rs", "src/candidate.rs", "Cargo.toml", "Cargo.lock"):
            path = str(BENCH / name)
            assert sources[path] == history["sources"][path], f"driver changed: {name}"
        target = Path(temp) / "target"
        subprocess.run(["cargo", "build", "--release", "--locked", "--manifest-path", bench / "Cargo.toml",
                        "--target-dir", target], check=True)
        exe = target / "release/shard-async-bench"
        rows = measure(exe, args.data)
        old_rows = [json.loads(line) for line in (bench / "evidence/rows.jsonl").read_text().splitlines()]
        old_rows = [r for r in old_rows if r["profile"] == "rotate" and r["arm"] in ARMS]
        info = {
            "local_commit": commit, "public_commit": args.public_revision or commit, "git_tree": tree,
            "historical_public_commit": history["public_runtime_commit"],
            "matching_driver_sha256": sources[str(BENCH / "src/main.rs")],
            "source_files_changed_since_history": {
                name: value for name, value in sources.items() if value != history["sources"][name]
            },
            "elf_sha256": digest(exe), "rustc": capture(["rustc", "-vV"]), "cargo": capture(["cargo", "-V"]),
            "kernel": platform.release(), "cpus": sorted(os.sched_getaffinity(0)),
            "filesystem": capture(["findmnt", "-no", "FSTYPE", "-T", args.data]),
            "new_three_round_medians": medians(rows), "historical_five_round_medians": medians(old_rows),
            "rows": rows,
        }
    with args.output.open("x") as file:
        json.dump(info, file, separators=(",", ":"), indent=2)
        file.write("\n")


if __name__ == "__main__":
    main()
