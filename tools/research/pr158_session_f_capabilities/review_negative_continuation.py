#!/usr/bin/env python3
"""Offline review of the completed b266 matrix and diagnostic transport evidence.

No Cargo, server, benchmark or network call is made. The original job remains
failed; this verifier does not award the missing product negative-API gate.
"""
from __future__ import annotations

import argparse
import ast
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import zipfile


SOURCE = "b266f875110e982443b9a03512973e52739253b2"
TREE = "fdb8ed7628d349d3f605cf721b0860a52cf4f99a"
ZIP_SHA = "f078f1b6bdae55306eb1ad6a34cbf619228d6a4704294eca1027a6da30a631d8"
HERE = Path(__file__).resolve().parent


def digest(data):
    return hashlib.sha256(data).hexdigest()


def json_lines(data):
    return [json.loads(line) for line in data.decode().splitlines() if line.strip()]


def function_source(source, name):
    node = next(node for node in ast.parse(source).body
                if isinstance(node, ast.FunctionDef) and node.name == name)
    return ast.get_source_segment(source, node)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    repo, evidence = args.repo.resolve(), args.evidence.resolve()
    checks = 0

    def require(condition, message):
        nonlocal checks
        checks += 1
        if not condition:
            raise ValueError(message)

    def git(*words):
        return subprocess.check_output(["git", "-C", str(repo), *words])

    original = evidence / "original-matrix-48775007041.zip"
    require(digest(original.read_bytes()) == ZIP_SHA, "original matrix ZIP bytes changed")
    members = {}
    with zipfile.ZipFile(original) as archive:
        require(archive.testzip() is None, "original ZIP CRC failure")
        for entry in archive.infolist():
            path = PurePosixPath(entry.filename)
            require(not path.is_absolute() and ".." not in path.parts, "unsafe archive member")
            if entry.is_dir():
                continue
            require(entry.filename not in members, "duplicate ZIP member")
            members[entry.filename] = archive.read(entry)
    roots = [name.removesuffix("results.json") for name in members
             if name.endswith("/results.json") and "/probes/" not in name]
    require(len(roots) == 1, "matrix evidence root is ambiguous")
    prefix = roots[0]

    def read(name):
        return members[prefix + name]

    def document(name):
        return json.loads(read(name))

    results = document("results.json")
    matrix = document("matrix.json")
    preflight = document("preflight.json")
    steps = document("steps.json")
    require(results["source"] == {"head": SOURCE, "tree": TREE, "clean": True}, "wrong source identity")
    require(git("rev-parse", SOURCE + "^{tree}").decode().strip() == TREE, "source Git tree mismatch")
    require(results["state"] == "failed" and results["runtime_coverage"] is False,
            "the original failed matrix must remain failed")
    require(document("failure.json")["error"] ==
            "ContractError: negative API expected one compiler error, got 0", "unexpected failure boundary")
    for path, expected in preflight["source_sha256"].items():
        require(digest(git("show", SOURCE + ":" + path)) == expected, "source hash: " + path)
    for name, data in members.items():
        if name.startswith(prefix + "source-inputs/"):
            path = name[len(prefix + "source-inputs/"):]
            require(git("show", SOURCE + ":" + path) == data, "retained source bytes: " + path)
    harness_dir = "tools/research/pr158_session_f_capabilities/"
    for path, expected in document("harness-identity.json").items():
        require(digest(git("show", SOURCE + ":" + harness_dir + path)) == expected,
                "original harness source hash: " + path)
    old_harness = git("show", SOURCE + ":" + harness_dir + "run_capability_ci.py").decode()
    current_harness = (HERE / "run_capability_ci.py").read_text()
    require(function_source(old_harness, "negative_gate") ==
            function_source(current_harness, "negative_gate"), "negative gate must remain unchanged")

    by_stdout = {step["stdout"]: step for step in steps}
    require(len(by_stdout) == len(steps) == 272, "step multiplicity")
    for step in steps:
        require(step["state"] == "completed" and not step["timed_out"]
                and step["remaining_owned_processes"] == [], "step did not complete cleanly")
        require(step["returncode"] == (101 if step["name"] == "core-api-absent" else 0),
                "unexpected step exit: " + step["name"])
        read(step["stdout"])
        read(step["stderr"])

    declarations = {case["id"]: case for case in matrix["cases"]}
    planned = {case["id"]: case for case in preflight["cases"]}
    require(len(results["cases"]) == len(declarations) == 16, "cell count mismatch")
    exact_count, probe_count, probe_checks = 0, 0, 0
    cell_counts, probe_counts = {}, {}
    artifact_fields = ("package_id", "target", "features", "profile", "fresh", "executable")
    for cell in results["cases"]:
        cell_id = cell["id"]
        declaration = declarations[cell_id]
        if cell["state"] == "not-applicable-feature-not-exposed":
            require(cell_id in {"server-search-if-exposed", "server-json-if-exposed"},
                    "unexpected conditional cell")
            continue
        if cell_id == "core-api-absent":
            require(cell["state"] == "failed", "negative API failure must not be relabelled")
            continue
        require(cell["state"] == "passed", "unexpected incomplete positive cell")
        require(cell["expected_artifact_features"] == planned[cell_id]["expected_artifact_features"],
                "feature contract differs from original plan")
        cell_steps = [step for step in steps if step["name"].startswith(cell_id + "-")]
        artifacts = []
        for step in cell_steps:
            if any(str(item).startswith("--message-format=") for item in step["command"]):
                messages = json_lines(read(step["stdout"]))
                require(any(row.get("reason") == "build-finished" and row.get("success") is True
                            for row in messages), "positive build did not finish successfully")
                artifacts.extend(row for row in messages if row.get("reason") == "compiler-artifact")
        for package, records in cell["product_artifacts"].items():
            require(records, "product artifact receipt is empty")
            for record in records:
                require(record["features"] == cell["expected_artifact_features"][package],
                        "actual full feature array differs from intended union")
                require(any(all(raw.get(key) == record.get(key) for key in artifact_fields)
                            for raw in artifacts), "receipt has no matching raw Cargo artifact")
        expected_tests = {(group["target"], exact) for group in declaration["tests"] for exact in group["exact"]}
        actual_tests = {(test["target"], test["exact"]) for test in cell["tests"]}
        require(actual_tests == expected_tests and len(actual_tests) == len(cell["tests"]),
                "exact tests missing/duplicated")
        for test in cell["tests"]:
            step = by_stdout[test["stdout"]]
            require(test["state"] == "passed" and step["stderr"] == test["stderr"], "test receipt mismatch")
            require(step["command"] == [test["executable"], test["exact"], "--exact", "--nocapture", "--test-threads=1"],
                    "test command is not exact")
            listing = [item for item in cell_steps if item["command"] == [test["executable"], "--list"]]
            require(len(listing) == 1 and test["exact"] + ": test" in read(listing[0]["stdout"]).decode().splitlines(),
                    "exact test absent from compiled listing")
            output = read(test["stdout"]).decode()
            summaries = re.findall(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored;", output)
            require(summaries and summaries[-1] == ("1", "0", "0"), "zero/ignored/failed exact test")
            require(re.search(r"test " + re.escape(test["exact"]) + r" \.\.\. ok\s", output) is not None,
                    "named test did not report ok")
            matching_files = [file for records in cell["product_artifacts"].values() for record in records
                              for file in record["files"] if file["path"] == test["executable"]]
            require(matching_files and all(file["sha256"] == test["executable_sha256"] for file in matching_files),
                    "test executable hash receipt mismatch")
            exact_count += 1
        cell_counts[cell_id] = len(cell["tests"])
        for probe in cell.get("probes", []):
            require(probe["state"] == "passed" and by_stdout[probe["stdout"]]["stderr"] == probe["stderr"],
                    "probe execution receipt mismatch")
            probe_base = f"probes/{cell_id}/{probe['probe']}/"
            if probe["probe"] == "timeseries-async":
                observations = json_lines(read(probe_base + "observations.jsonl"))
                require(len(observations) >= 91, "inherited TS async scope was truncated")
            else:
                observations = json_lines(read(probe_base + "checks.jsonl"))
                summary = document(probe_base + "results.json")
                require(summary["checks"] == len(observations) and summary["state"] == "passed"
                        and summary["binary_sha256"] == probe["server_sha256"], "probe summary mismatch")
                wire = document(probe_base + "wire-observations.json")
                require(wire and all(isinstance(row.get("request_hex"), list) and "response" in row for row in wire),
                        "raw protocol observations missing")
            require(observations and all(item["passed"] is True for item in observations), "probe contains a failure")
            probe_counts[cell_id + "/" + probe["probe"]] = len(observations)
            probe_count += 1
            probe_checks += len(observations)
    require(exact_count == results["executed_exact_tests"] == 191, "exact count mismatch")
    require(len(cell_counts) == 13 and probe_count == 10, "positive coverage count mismatch")
    negative = next(step for step in steps if step["name"] == "core-api-absent")
    negative_stdout = json_lines(read(negative["stdout"]))
    require(not any(row.get("reason") == "compiler-message" for row in negative_stdout),
            "the original parser failure assumption changed")
    require(any(row.get("reason") == "build-finished" and row.get("success") is False for row in negative_stdout),
            "original negative build-finished missing")
    negative_stderr = read(negative["stderr"]).decode()
    require(re.findall(r"^error\[([^]]+)\]", negative_stderr, re.M) == ["E0599"]
            and "src/lib.rs:6:" in negative_stderr and "native_set_replica_mode" in negative_stderr,
            "original stderr boundary changed")

    transport = evidence / "diagnostic-transport"
    receipt = json.loads((transport / "receipt.json").read_text())
    require(receipt["state"] == "passed" and receipt["product_build_executed"] is False,
            "transport experiment must not be labelled product coverage")
    structured = json_lines((transport / "json.stdout").read_bytes())
    errors = [row for row in structured if row.get("reason") == "compiler-message" and row["message"]["level"] == "error"]
    require(len(errors) == 1 and errors[0]["package_id"] == receipt["fixture_package_id"]
            and errors[0]["message"]["code"]["code"] == "E0599", "transport structured error mismatch")
    require(receipt["modes"]["json-render-diagnostics"]["gate_accepted"] is False
            and receipt["modes"]["json"]["gate_accepted"] is True, "transport mode gate result mismatch")
    focused = json.loads((HERE / "matrix-api-negative.json").read_text())
    expected_cells = [case for case in matrix["cases"] if case["id"] in {"feature-union-positive", "core-api-absent"}]
    require(focused["cases"] == expected_cells, "continuation modified the two original gate definitions")
    report = {"schema": "nazo-capability-negative-continuation-review/v1", "state": "passed",
              "checks": checks, "source": SOURCE, "source_tree": TREE,
              "original_run": 48775007041, "original_zip_sha256": ZIP_SHA,
              "original_job_state": "failed", "original_required_matrix_complete": False,
              "positive_cells": len(cell_counts), "executed_exact_tests": exact_count,
              "cell_exact_counts": cell_counts, "probe_count": probe_count,
              "probe_checks": probe_checks, "probe_check_counts": probe_counts,
              "negative_api_runtime_gate_completed": False, "negative_predicate_unchanged": True,
              "diagnostic_transport_is_product_coverage": False,
              "scope": "Offline original evidence review. No compilation, runtime test, benchmark or network executed.",
              "limitations": ["The recorded binaries are not in this artifact; hashes are linked receipts, not a new ELF recomputation.",
                              "The final product API-negative gate still requires the focused two-cell remote execution.",
                              "F-only service tree has no Search/JSON/Lua feature selectors; combined A/D/E capability closure remains separate."]}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
