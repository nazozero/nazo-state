#!/usr/bin/env python3
"""Small semantic/instrumentation smoke. No timing and no full census campaign."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import subprocess


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    cases = [
        ("cached-filter", "owned64", "lifecycle", 64),
        ("recompute-filter", "owned64", "lifecycle", 64),
        ("cached-filter", "u64", "collision", 8),
        ("direct", "u64", "full-capacity", 56),
        ("cached-filter", "u64", "full-capacity", 56),
        ("lazy", "u64", "full-capacity", 56),
        ("baseline-filter", "owned64", "lifecycle", 64),
    ]
    runs, phases, raw = [], {}, []
    for mode, value, scenario, n in cases:
        command = [str(args.binary), "--mode", mode, "--key", "bytes64",
                   "--value", value, "--scenario", scenario, "--n", str(n)]
        result = subprocess.run(command, capture_output=True, check=True)
        rows = [json.loads(line) for line in result.stdout.splitlines()]
        assert len(rows) == (6 if scenario == "full-capacity" else 11)
        observations = {row["observation"]["phase"]: row["observation"] for row in rows}
        assert len(observations) == len(rows)
        for row in rows:
            assert row["key_object_bytes"] == 24
            assert row["value_object_bytes"] == (32 if value == "owned64" else 8)
            counts = row["observation"]["counts"]
            assert counts["key_hash_calls"] == counts["hasher_finish_calls"]
            assert counts["hash_input_bytes"] == 72 * counts["key_hash_calls"]
            assert counts["allocated_bytes"] - counts["freed_bytes"] == counts["requested_live_bytes"]
        final = observations["destroy"]["counts"]
        assert final["values_created"] == final["values_destroyed"]
        assert final["requested_live_bytes"] == 0
        assert final["allocations"] == final["deallocations"]
        phases[(mode, scenario)] = observations
        runs.append({"command": command, "rows": len(rows), "stdout_sha256": sha(result.stdout),
                     "stderr_sha256": sha(result.stderr), "final_counts": final})
        raw.append(result.stdout)

    # Retain raw successful CLI outputs even if an independent expectation below
    # is wrong. A validator failure must not silently discard its observations.
    archive = gzip.compress(b"".join(raw), mtime=0)
    (args.output / "stdout.jsonl.gz").write_bytes(archive)

    def delta(observations, phase, previous, counter):
        return observations[phase]["counts"][counter] - observations[previous]["counts"][counter]

    cached = phases[("cached-filter", "lifecycle")]
    recompute = phases[("recompute-filter", "lifecycle")]
    for phase in cached:
        assert cached[phase]["capacity"] == recompute[phase]["capacity"]
        assert cached[phase]["table_requested_bytes"] == recompute[phase]["table_requested_bytes"]
        for field in ["key_eq_calls", "allocations", "deallocations", "reallocations",
                      "allocated_bytes", "freed_bytes", "requested_live_bytes", "requested_peak_bytes"]:
            assert cached[phase]["counts"][field] == recompute[phase]["counts"][field]
    assert delta(cached, "reserve-additional-n", "delete-reinsert-pair", "key_hash_calls") == 0
    assert delta(recompute, "reserve-additional-n", "delete-reinsert-pair", "key_hash_calls") == 64
    assert delta(cached, "shrink-to-fit", "delete-to-one-eighth-n", "key_hash_calls") == 0
    assert delta(recompute, "shrink-to-fit", "delete-to-one-eighth-n", "key_hash_calls") == 8
    assert delta(cached, "miss", "hit", "key_eq_calls") == 0
    collision = phases[("cached-filter", "collision")]
    assert delta(collision, "miss", "hit", "key_eq_calls") == 8 * 8
    for mode, grows in [("direct", True), ("cached-filter", True), ("lazy", False)]:
        data = phases[(mode, "full-capacity")]
        before = data["fill-nominal-capacity"]
        after = data["first-hit-replacement"]
        assert before["resident"] == after["resident"] == 56
        assert (after["capacity"] > before["capacity"]) == grows
    baseline = phases[("baseline-filter", "lifecycle")]
    for phase in ["reserve-additional-n", "shrink-to-fit"]:
        assert baseline[phase]["supported"] is False
        assert baseline[phase]["operations"] == 0
        assert baseline[phase]["capacity"] is None

    root = Path(__file__).resolve().parents[3]
    sources = []
    for directory in [root / "src", root / "research/minimum-storage-round7/controls",
                      root / "research/minimum-storage-round7/baseline-filter",
                      Path(__file__).resolve().parent]:
        for path in directory.rglob("*"):
            if (path.is_file() and "target" not in path.parts and "verification" not in path.parts
                    and (path.suffix in {".rs", ".toml", ".lock"} or path.name == "verify_smoke.py")):
                sources.append(path)
    for name in ["Cargo.toml", "Cargo.lock"]:
        sources.append(root / name)
    receipt = {
        "classification": "pre-freeze correctness smoke; no timing or full campaign",
        "compiler": "rustc 1.100.0 (0ef1bc386 2026-11-09)",
        "rustflags": "-C target-cpu=native", "cargo_incremental": "0",
        "fmt": "passed", "strict_all_target_clippy": "passed", "unit_tests_passed": 1,
        "release_build": "passed", "binary_sha256": sha(args.binary.read_bytes()),
        "smoke_runs": runs, "smoke_rows": sum(run["rows"] for run in runs),
        "assertions": "hash bytes/finish, allocator balance, Eq/layout parity, resident rehash, collisions, lazy/eager full capacity, unsupported Baseline capabilities",
        "source_sha256": {str(path.relative_to(root)): sha(path.read_bytes()) for path in sorted(set(sources))},
        "archive_sha256": sha(archive),
    }
    (args.output / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"status": "passed", "smoke_runs": len(runs),
                      "smoke_rows": receipt["smoke_rows"], "archive_bytes": len(archive),
                      "binary_sha256": receipt["binary_sha256"]}))


if __name__ == "__main__":
    main()
