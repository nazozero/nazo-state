#!/usr/bin/env python3
"""Static F8 source/patch audit and isolated integration snapshot; never builds."""
from __future__ import annotations

import argparse
import datetime as dt
import difflib
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


F7 = "ac8f72426d1563c524b933df5c50b9980f461033"
F8 = "cb6b816923bd6f074599e7eda7afed3dea2df7d5"
C1 = "68c0777e523d7790cf0be2b379184b6be9d8baa6"
C2 = "1704eff06ff0c0e5034d3de834fe76cc67cfbb3b"
OLD_COMMENT = (
    "        // Reuse staged Put slots for replaced values. Removed records need\n"
    "        // storage only if a Delete actually finds one. Both retire after unlock.\n"
)
F8_COMMENT = (
    "        // Reuse the staged changes to hold replaced values until every change\n"
    "        // has published and all locks have been released. Only actual deletions\n"
    "        // need separate storage for their removed records.\n"
)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def blob(data: bytes) -> str:
    return hashlib.sha1(b"blob " + str(len(data)).encode() + b"\0" + data).hexdigest()


def identity(data: bytes) -> dict:
    return {"bytes": len(data), "sha256": digest(data), "git_blob": blob(data)}


def production(data: bytes) -> bytes:
    assert data.count(b"\n#[cfg(test)]\n") == 1
    return data.split(b"\n#[cfg(test)]\n", 1)[0]


def map_p_to_f8(data: bytes) -> bytes:
    text = data.decode()
    assert text.count(OLD_COMMENT) == 1
    assert text.count("if retired_records.is_empty() {") == 1
    return text.replace(OLD_COMMENT, F8_COMMENT).replace(
        "if retired_records.is_empty() {", "if retired_records.capacity() == 0 {"
    ).encode()


def method(data: bytes, signature: str) -> bytes:
    text = data.decode()
    start = text.index(signature)
    opening = text.index("{", start)
    depth = 1
    end = opening + 1
    while depth:
        depth += (text[end] == "{") - (text[end] == "}")
        end += 1
    return text[start:end].encode()


def test_names(data: bytes) -> list[str]:
    return re.findall(r"#\[test\]\s*fn\s+(\w+)", data.decode())


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    parser.add_argument("--snapshot", type=Path, default=Path("/tmp/nazo-p8-f8-compat-9a14c82de1a3/f8"))
    parser.add_argument("--integration", type=Path, default=Path("/tmp/nazo-p8-f8-integration-9a14c82de1a3"))
    args = parser.parse_args()
    os.sched_setaffinity(0, {0})
    repo = args.repo.resolve()
    audit = repo / "research/33-full-engine-round8/audit"
    evidence = audit / "f-receiver"
    candidates = repo / "research/33-full-engine-round8/candidates"
    proof_path = evidence / "source-identities.json"
    proof = json.loads(proof_path.read_text())
    assert proof["latest_checkpoint_from_issue"] == F8
    assert all(not value["truncated"] for value in proof["trees"].values())
    trees = {name: {e["path"]: e for e in t["tree"] if e["type"] == "blob"}
             for name, t in proof["trees"].items()}
    paths = sorted(trees["latest_f8"])
    assert len(paths) == 15
    source = {path: (args.snapshot / path).read_bytes() for path in paths}
    for path, data in source.items():
        assert blob(data) == trees["latest_f8"][path]["sha"], path
        assert len(data) == trees["latest_f8"][path]["size"], path
    assert source["src/store.rs"] == (evidence / "f8-store.rs").read_bytes()
    assert source["tests/round8_transaction_retirement.rs"] == (evidence / "f8-retirement-test.rs").read_bytes()

    def git_file(ref: str, path: str) -> bytes:
        return subprocess.check_output(["git", "show", f"{ref}:{path}"], cwd=repo)

    f7 = {path: git_file(F7, path) for path in paths if path in trees["f7"]}
    for path, data in f7.items():
        assert blob(data) == trees["f7"][path]["sha"], path
    c1_store = git_file(C1, "src/store.rs")
    c2_store = git_file(C2, "research/33-full-engine-round8/unlock-order/engine/src/store.rs")
    assert production(source["src/store.rs"]) == map_p_to_f8(production(c1_store))
    f8_unit_tests = source["src/store.rs"].split(b"\n#[cfg(test)]\n", 1)[1]
    f7_unit_tests = f7["src/store.rs"].split(b"\n#[cfg(test)]\n", 1)[1]
    assert f8_unit_tests == f7_unit_tests
    p_tests = git_file(C2, "tests/round8_retirement.rs")
    assert p_tests == (repo / "tests/round8_retirement.rs").read_bytes()
    assert not args.integration.exists(), "Refuse to change an existing integration directory"

    logs = []
    def apply_at(folder: Path, patch: Path, options: list[str], expected: int = 0) -> None:
        command = ["git", "apply", *options, str(patch)]
        result = subprocess.run(command, cwd=folder, capture_output=True, text=True)
        logs.append({"snapshot": folder.name, "command": command, "exit_code": result.returncode,
                     "stdout": result.stdout, "stderr": result.stderr})
        assert result.returncode == expected, logs[-1]

    combined = candidates / "combined-retirement-reverse.patch"
    existing_delta = candidates / "normal-reverse-release.patch"
    f8_delta = candidates / "f8-normal-reverse-release.patch"
    with tempfile.TemporaryDirectory(prefix="nazo-p8-f8-static-") as directory:
        work = Path(directory)
        f7_work, f8_work = work / "f7", work / "f8"
        for folder, contents in [(f7_work, f7), (f8_work, source)]:
            for path, data in contents.items():
                (folder / path).parent.mkdir(parents=True, exist_ok=True)
                (folder / path).write_bytes(data)
        apply_at(f7_work, combined, ["--check", "--verbose"])
        apply_at(f7_work, combined, [])
        f7_combined = (f7_work / "src/store.rs").read_bytes()
        assert production(f7_combined) == production(c2_store)
        apply_at(f7_work, combined, ["--reverse", "--check", "--verbose"])
        apply_at(f7_work, combined, ["--reverse"])
        assert (f7_work / "src/store.rs").read_bytes() == f7["src/store.rs"]

        apply_at(f8_work, combined, ["--check", "--verbose"], expected=1)
        apply_at(f8_work, combined, ["--reverse", "--check", "--verbose"], expected=1)
        assert (f8_work / "src/store.rs").read_bytes() == source["src/store.rs"]
        apply_at(f8_work, existing_delta, ["--check", "--verbose"])
        apply_at(f8_work, existing_delta, [])
        f8_patched = (f8_work / "src/store.rs").read_bytes()
        patch = "".join(difflib.unified_diff(
            source["src/store.rs"].decode().splitlines(True), f8_patched.decode().splitlines(True),
            fromfile="a/src/store.rs", tofile="b/src/store.rs"
        )).encode()
        f8_delta.write_bytes(patch)
        apply_at(f8_work, f8_delta, ["--reverse", "--check", "--verbose"])
        apply_at(f8_work, f8_delta, ["--reverse"])
        assert (f8_work / "src/store.rs").read_bytes() == source["src/store.rs"]
        apply_at(f8_work, f8_delta, ["--check", "--verbose"])
        apply_at(f8_work, f8_delta, [])
        assert (f8_work / "src/store.rs").read_bytes() == f8_patched
        assert production(f8_patched) == map_p_to_f8(production(c2_store))
        for path in paths:
            assert (f8_work / path).read_bytes() == (f8_patched if path == "src/store.rs" else source[path])

    retained = {}
    for path in ["src/store.rs", "src/durable.rs"]:
        fragment = method(source[path], "pub fn insert_if_absent")
        assert fragment == method(f7[path], "pub fn insert_if_absent")
        assert fragment == method(f8_patched if path == "src/store.rs" else source[path], "pub fn insert_if_absent")
        retained[path] = {"matches_f7_and_after_patch": True, **identity(fragment)}

    shutil.copytree(args.snapshot, args.integration)
    (args.integration / "src/store.rs").write_bytes(f8_patched)
    new_test = "tests/p8_round8_retirement.rs"
    assert not (args.integration / new_test).exists()
    (args.integration / new_test).write_bytes(p_tests)
    integrated = {path: identity((args.integration / path).read_bytes()) for path in paths + [new_test]}
    build_paths = [p for p in paths if not p.startswith("tests/")]
    assert len(build_paths) == 8
    comparison = [{"path": path, **identity(source[path]),
                   "matches_f7_blob": trees["latest_f8"][path]["sha"] == trees["f7"][path]["sha"],
                   "matches_earlier_f8_blob": trees["latest_f8"][path]["sha"] == trees["earlier_f8"][path]["sha"],
                   "matches_c1_blob": blob(source[path]) == blob(git_file(C1, path))}
                  for path in build_paths]
    report = {
        "schema": "nazo-p8-f8-static-compatibility-v1", "status": "passed-static-with-explicit-source-differences",
        "completed_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "issue_updated_at": proof["issue_updated_at"], "latest_f8": F8,
        "earlier_f8": trees["earlier_f8"]["src/store.rs"]["sha"],
        "earlier_f8_commit": "07b1222ac2105819efd50929e14a01e288ea2a23",
        "f7": F7, "c1_tested_source": C1, "c2_tested_source": C2,
        "source_proof_sha256": digest(proof_path.read_bytes()),
        "static_checker_sha256": digest(Path(__file__).read_bytes()),
        "remote_snapshot_files": {path: identity(data) for path, data in source.items()},
        "production_build_comparisons": comparison,
        "store_sources": {"f7": identity(f7["src/store.rs"]), "c1": identity(c1_store),
                          "c2": identity(c2_store), "f8": identity(source["src/store.rs"]),
                          "f7_combined": identity(f7_combined), "f8_patched": identity(f8_patched)},
        "production_relation": {
            "f7_combined_equals_c2_before_cfg_test": True,
            "f8_equals_c1_after_only_documented_comment_and_predicate_substitution": True,
            "f8_patched_equals_c2_after_only_documented_comment_and_predicate_substitution": True,
            "full_f8_store_equals_c1": False, "full_f8_patched_store_equals_c2": False,
            "f8_predicate": "retired_records.capacity() == 0", "c1_c2_predicate": "retired_records.is_empty()",
            "equivalence_scope": "Vec starts empty, only pushes after actual Delete; Record has u64 hash (non-ZST); actual Delete implies N>0. No arbitrary Vec equivalence or machine-code identity is claimed.",
        },
        "patches": {p.name: identity(p.read_bytes()) for p in [combined, existing_delta, f8_delta]},
        "f7_combined_forward_reverse_exact": True, "f8_combined_check": "does-not-apply",
        "f8_delta_forward_reverse_exact": True, "f8_original_normal_delta_hunk2_offset_lines": 1,
        "p7_rejected_drop": retained,
        "test_difference": {
            "f8_inline_tests_identical_f7": True,
            "c1_c2_extra_inline_test": "failed_transaction_drops_staged_native_owners_without_publication",
            "f8_retirement_integration_tests": test_names(source["tests/round8_transaction_retirement.rs"]),
            "p8_separately_copied_tests": test_names(p_tests), "copied_from_commit": C2,
            "copied_from_path": "tests/round8_retirement.rs", "copied_to": new_test,
            "copied_bytes": identity(p_tests), "original_f8_tests_unchanged": True,
        },
        "integration_directory": str(args.integration), "integration_files": integrated,
        "commands": logs, "compilation_executed": False, "tests_executed": False,
        "benchmarks_executed": False, "performance_transfer_to_f8": False,
        "integration_gate": "Prepared for separately recorded all-features/fmt/Clippy and targeted release validation; not yet run by this checker.",
    }
    (audit / "F_RECEIVER_COMPATIBILITY.json").write_text(json.dumps(report, indent=2) + "\n")
    (evidence / "patch-checks.json").write_text(json.dumps(logs, indent=2) + "\n")
    (evidence / "f8-vs-c1.diff").write_text("".join(difflib.unified_diff(
        c1_store.decode().splitlines(True), source["src/store.rs"].decode().splitlines(True),
        fromfile="P-C1/src/store.rs", tofile="F8/src/store.rs")))
    print(json.dumps({"status": report["status"], "integration_directory": str(args.integration),
                      "source_files": len(paths), "added_test_files": 1,
                      "f8_delta_sha256": digest(patch), "f8_patched_store_sha256": digest(f8_patched),
                      "tests_executed": False, "benchmarks_executed": False}, indent=2))


if __name__ == "__main__":
    main()
