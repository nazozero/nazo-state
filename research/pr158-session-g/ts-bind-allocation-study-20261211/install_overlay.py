#!/usr/bin/env python3
"""Install the declared private error-task allocator fixture; never build/run it."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
SOURCE = "crates/nazo-state-server/src/timeseries_cluster.rs"
COMMON = "crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs"
PREFIX = "research/pr158-session-g/ts-bind-20261211/"
COMMON_SHA256 = "50c430ede1f4f770b63aa96819c99c77fe19a7bf59b967e29f5502f7084ff380"
FROZEN = {
    "first_use_meter_v2.rs": "b7582318ea6d1456d8a4727b00ff54e0bffc58d0aef5037c93c13219c4608cc9",
    "full_first_use_fixture_v2.rs": "e8dda4d08ead17d34e47025c6f65aabf14ee9fd93770dbde0e43ec93b2725053",
    "instrumented_bind_tests.rs": "f41bd66ad72213bee9459b4ab35096055ca565b085b64f759fce3b5c19178121",
}


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args])


def digest(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--candidate-fixtures", type=Path, required=True)
    parser.add_argument("--arm", choices=["parent", "candidate"], required=True)
    parser.add_argument("--receipt", type=Path, required=True)
    args = parser.parse_args()
    source, fixtures, receipt = args.source.resolve(), args.candidate_fixtures.resolve(), args.receipt.resolve()
    bundle = Path(__file__).resolve().parent
    if source == fixtures or receipt.is_relative_to(source) or receipt.is_relative_to(fixtures):
        raise SystemExit("Use distinct source/fixture worktrees and an external receipt")
    if receipt.exists():
        raise SystemExit("Refusing to overwrite an installation receipt")
    for root, expected in ((source, BASE if args.arm == "parent" else CANDIDATE), (fixtures, CANDIDATE)):
        if git(root, "rev-parse", "HEAD").decode().strip() != expected:
            raise SystemExit("Exact original commit mismatch")
        if git(root, "status", "--porcelain=v1", "--untracked-files=all"):
            raise SystemExit("Require clean original source before this explicit test-only overlay")
    if git(fixtures, "rev-parse", "HEAD^").decode().strip() != BASE:
        raise SystemExit("Frozen direct parent mismatch")
    original_manifest = (source / "docs/convergence/source-manifest.json").read_bytes()
    original_source = (source / SOURCE).read_bytes()
    if original_source != git(source, "show", "HEAD:" + SOURCE):
        raise SystemExit("Original production module differs from exact Git bytes")
    common = (fixtures / COMMON).read_bytes()
    if hashlib.sha256(common).hexdigest() != COMMON_SHA256 or common != git(fixtures, "show", CANDIDATE + ":" + COMMON):
        raise SystemExit("Original common fixture identity changed")
    payloads = {}
    for name, expected in FROZEN.items():
        data = (bundle / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise SystemExit(f"Frozen instrument bytes changed: {name}")
        payloads[name] = data
    if args.arm == "parent":
        parent_receipt = receipt.with_name(receipt.stem + ".common-parent.json")
        subprocess.run([
            sys.executable, str(fixtures / (PREFIX + "prepare_parent_tests.py")),
            "--parent", str(source), "--candidate", str(fixtures),
            "--candidate-sha", CANDIDATE, "--receipt", str(parent_receipt),
        ], check=True)
    if (source / COMMON).read_bytes() != common:
        raise SystemExit("Both arms must start with the identical frozen common fixture")
    before_instrument = (source / SOURCE).read_bytes()
    if not before_instrument.startswith(original_source):
        raise SystemExit("Parent fixture modified the original production prefix")
    meter_target = source / "crates/nazo-state-server/src/timeseries_cluster/first_use_meter.rs"
    full_target = source / "crates/nazo-state-server/src/timeseries_cluster/full_first_use_fixture.rs"
    if meter_target.exists() or full_target.exists():
        raise SystemExit("Refusing to overwrite existing instrument paths")
    (source / COMMON).write_bytes(payloads["instrumented_bind_tests.rs"])
    meter_target.write_bytes(payloads["first_use_meter_v2.rs"])
    full_target.write_bytes(payloads["full_first_use_fixture_v2.rs"])
    receiver_type = "Mutex<mpsc::Receiver<Task>>" if args.arm == "parent" else "(Mutex<mpsc::Receiver<Task>>, Binding)"
    suffix = (
        "\n#[cfg(test)]\nmod first_use_meter;\n"
        "#[cfg(all(test, target_os = \"linux\"))]\n"
        "fn session_g_actual_receiver_layout() -> (usize, usize) {\n"
        f"    (std::mem::size_of::<{receiver_type}>(), std::mem::align_of::<{receiver_type}>())\n"
        "}\n"
    ).encode()
    (source / SOURCE).write_bytes(before_instrument + suffix)
    if (source / "docs/convergence/source-manifest.json").read_bytes() != original_manifest:
        raise SystemExit("Never rewrite an original manifest to hide test-only instrumentation")
    expected_changed = {SOURCE, COMMON, str(meter_target.relative_to(source)), str(full_target.relative_to(source))}
    if args.arm == "parent":
        expected_changed.add("crates/nazo-state-server/src/timeseries_cluster/parent_alias_counterexample.rs")
    changed = set(git(source, "diff", "--name-only").decode().splitlines())
    changed.update(git(source, "ls-files", "--others", "--exclude-standard").decode().splitlines())
    if changed != expected_changed:
        raise SystemExit(f"Unexpected overlay paths: {sorted(changed ^ expected_changed)}")
    names = sorted(expected_changed)
    record = {
        "schema": "session-g.ts-bind.private-error-task-overlay.v1", "arm": args.arm,
        "baseline": BASE, "candidate": CANDIDATE,
        "source_original_head": git(source, "rev-parse", "HEAD").decode().strip(),
        "source_original_tree": git(source, "rev-parse", "HEAD^{tree}").decode().strip(),
        "source_path": str(source), "source_is_clean_after_overlay": False,
        "original_production_module_prefix_unchanged": True,
        "original_production_module": digest(original_source),
        "original_manifest_unchanged": digest(original_manifest),
        "common_original": digest(common),
        "instrumented_common": digest((source / COMMON).read_bytes()),
        "actual_receiver_type_measured": receiver_type,
        "appended_private_test_declarations": digest(suffix),
        "instrument_files": {name: digest(data) for name, data in payloads.items()},
        "overlay_files": {name: digest((source / name).read_bytes()) for name in names},
        "compiled": False, "executed": False,
        "scope": "private TS.MGET arity-error task queue/executor allocation facet only; no valid-query/cross-node/performance acceptance",
    }
    receipt.parent.mkdir(parents=True, exist_ok=True)
    receipt.write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps({"receipt": str(receipt), "arm": args.arm, "overlay_paths": names, "executed": False}))


if __name__ == "__main__":
    main()
