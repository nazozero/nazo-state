#!/usr/bin/env python3
"""Prepare an explicit test-only overlay; never compile or run product code."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess

BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
SOURCE = Path("crates/nazo-state-server/src/timeseries_cluster.rs")
COMMON = Path("crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs")
PARENT_FIXTURE = Path("research/pr158-session-g/ts-bind-20261211/parent_alias_counterexample.rs")
PARENT_TARGET = Path("crates/nazo-state-server/src/timeseries_cluster/parent_alias_counterexample.rs")


def git(root, *args):
    return subprocess.check_output(["git", "-C", str(root), *args])


def digest(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--parent", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--candidate-sha", required=True)
    parser.add_argument("--receipt", type=Path, required=True)
    args = parser.parse_args()
    parent, candidate = args.parent.resolve(), args.candidate.resolve()
    receipt = args.receipt.resolve()
    if parent == candidate or receipt.is_relative_to(parent) or receipt.is_relative_to(candidate):
        raise SystemExit("Use distinct worktrees and a receipt outside both source trees")
    if receipt.exists():
        raise SystemExit("Refusing to overwrite a preparation receipt")
    for name, root, expected in (("parent", parent, BASE), ("candidate", candidate, args.candidate_sha)):
        if len(expected) != 40 or git(root, "rev-parse", "HEAD").decode().strip() != expected:
            raise SystemExit(f"{name}: exact commit mismatch")
        if git(root, "status", "--porcelain=v1", "--untracked-files=all"):
            raise SystemExit(f"{name}: require clean original committed source")
    if git(candidate, "rev-parse", "HEAD^").decode().strip() != BASE:
        raise SystemExit("Candidate must have the frozen direct parent")
    before = (parent / SOURCE).read_bytes()
    if before != git(parent, "show", f"{BASE}:{SOURCE.as_posix()}"):
        raise SystemExit("Parent source differs from exact Git content")
    source_inputs = [(COMMON, COMMON), (PARENT_FIXTURE, PARENT_TARGET)]
    content = []
    for src, dst in source_inputs:
        data = (candidate / src).read_bytes()
        if data != git(candidate, "show", f"{args.candidate_sha}:{src.as_posix()}"):
            raise SystemExit(f"Uncommitted fixture: {src}")
        if (parent / dst).exists():
            raise SystemExit(f"Refusing to replace existing parent path: {dst}")
        content.append((src, dst, data))
    # No production statement is changed. This intentional dirty source is a
    # common correctness/resource test fixture, not a clean production build.
    suffix = b"\n#[cfg(test)]\nmod bind_tests;\n#[cfg(test)]\nmod parent_alias_counterexample;\n"
    for src, dst, data in content:
        (parent / dst).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(candidate / src, parent / dst)
        if (parent / dst).read_bytes() != data:
            raise SystemExit("Fixture copy verification failed")
    (parent / SOURCE).write_bytes(before + suffix)
    allowed = sorted(str(x) for x in (SOURCE, COMMON, PARENT_TARGET))
    changed = sorted(git(parent, "diff", "--name-only").decode().splitlines() +
                     git(parent, "ls-files", "--others", "--exclude-standard").decode().splitlines())
    if changed != allowed or (parent / SOURCE).read_bytes() != before + suffix:
        raise SystemExit("Unexpected change outside the declared test-only overlay")
    record = {
        "schema": "session-g.ts-bind.parent-test-overlay.v1",
        "parent_commit": BASE,
        "parent_original_tree": git(parent, "rev-parse", "HEAD^{tree}").decode().strip(),
        "candidate_commit": args.candidate_sha,
        "candidate_tree": git(candidate, "rev-parse", "HEAD^{tree}").decode().strip(),
        "parent_repository": str(parent),
        "candidate_fixture_repository": str(candidate),
        "source_clean_after_overlay": False,
        "production_prefix_byte_identical": True,
        "production_prefix": digest(before),
        "appended_test_module_declarations": digest(suffix),
        "overlay_paths": allowed,
        "fixtures": [{"source": str(src), "target": str(dst), **digest(data)}
                     for src, dst, data in content],
        "compiled_or_executed": False,
        "scope": "common tests plus forced private-interleaving witness only; not performance acceptance"
    }
    receipt.parent.mkdir(parents=True, exist_ok=True)
    receipt.write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps({"receipt": str(receipt), "overlay_paths": allowed, "compiled_or_executed": False}))


if __name__ == "__main__":
    main()
