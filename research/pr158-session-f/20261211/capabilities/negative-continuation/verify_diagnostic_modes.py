#!/usr/bin/env python3
"""Check real Cargo diagnostic transport with a dependency-free throwaway crate.

This does not compile Nazo-State or mirror its replica API. It supplies actual
Cargo output to the unchanged production harness's negative diagnostic gate.
"""
from __future__ import annotations

import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cargo", type=Path, required=True)
    parser.add_argument("--rustc", type=Path, required=True)
    parser.add_argument("--harness", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    if args.output.exists() and any(args.output.iterdir()):
        parser.error("output must be new/empty; previous evidence is preserved")
    args.output.mkdir(parents=True, exist_ok=True)
    sys.dont_write_bytecode = True
    spec = importlib.util.spec_from_file_location("capability_harness", args.harness)
    harness = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(harness)

    fixture = args.output / "fixture"
    (fixture / "src").mkdir(parents=True)
    (fixture / "Cargo.toml").write_text(
        '[package]\nname = "cargo-diagnostic-transport-probe"\n'
        'version = "0.0.0"\nedition = "2024"\npublish = false\n\n[workspace]\n'
    )
    (fixture / "src/lib.rs").write_text(
        'use std::fmt::Debug;\npub struct DiagnosticProbe;\n\n'
        '// Cargo transport only; there is no Nazo-State dependency.\n'
        'pub fn diagnostic_mode_witness(probe: &DiagnosticProbe) {\n'
        '    probe.missing_diagnostic_probe_method();\n}\n'
    )
    environment = dict(os.environ)
    cleared = []
    for key in list(environment):
        if (key.startswith("CARGO_PROFILE_") or key in {
                "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTDOCFLAGS", "RUSTC",
                "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTFLAGS",
                "CARGO_BUILD_TARGET", "CARGO_TARGET_DIR"}
                or (key.startswith("CARGO_TARGET_") and key.endswith("_RUSTFLAGS"))):
            cleared.append(key)
            del environment[key]
    environment.update({"RUSTC": str(args.rustc.resolve()), "RUSTFLAGS": "",
                        "CARGO_ENCODED_RUSTFLAGS": "", "CARGO_TERM_COLOR": "never",
                        "CARGO_INCREMENTAL": "0", "CARGO_BUILD_JOBS": "1"})
    receipt = {"schema": "nazo-cargo-diagnostic-mode-review/v1", "state": "running",
               "started_utc": datetime.now(timezone.utc).isoformat(),
               "clock_source": "local-runner-utc", "product_build_executed": False,
               "harness_sha256": hashlib.sha256(args.harness.read_bytes()).hexdigest(),
               "cleared_environment_names": sorted(cleared), "steps": [], "modes": {}}

    def run(name, command):
        command = [str(item) for item in command]
        started = time.monotonic()
        result = subprocess.run(command, cwd=fixture, env=environment,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                stdin=subprocess.DEVNULL, timeout=60, check=False)
        (args.output / (name + ".stdout")).write_bytes(result.stdout)
        (args.output / (name + ".stderr")).write_bytes(result.stderr)
        receipt["steps"].append({"name": name, "command": command, "cwd": str(fixture),
                                 "returncode": result.returncode,
                                 "elapsed_seconds": time.monotonic() - started,
                                 "stdout": name + ".stdout", "stderr": name + ".stderr"})
        return result

    try:
        for name, command in (
            ("cargo-version", [args.cargo, "--version", "--verbose"]),
            ("rustc-version", [args.rustc, "--version", "--verbose"]),
            ("cargo-check-help", [args.cargo, "check", "--help"]),
            ("generate-lockfile", [args.cargo, "generate-lockfile", "--offline"]),
        ):
            harness.require(run(name, command).returncode == 0, name + " failed")
        metadata_step = run("metadata", [args.cargo, "metadata", "--format-version", "1",
                                         "--no-deps", "--locked", "--offline"])
        harness.require(metadata_step.returncode == 0, "metadata failed")
        packages = json.loads(metadata_step.stdout)["packages"]
        harness.require(len(packages) == 1 and not packages[0]["dependencies"],
                        "diagnostic probe must have no dependencies")
        package_id = packages[0]["id"]
        receipt["fixture_package_id"] = package_id
        case = {"manifest": "Cargo.toml", "expected_error": {
            "source": "src/lib.rs", "code": "E0599",
            "method": "missing_diagnostic_probe_method",
            "witness": "probe.missing_diagnostic_probe_method();"}}
        for mode in ("json-render-diagnostics", "json"):
            result = run(mode, [args.cargo, "check", "--lib", "--locked", "--offline",
                                "--jobs", "1", "--target-dir", args.output / "cargo-target",
                                "--message-format=" + mode])
            messages = harness.json_lines(args.output / (mode + ".stdout"))
            observation = {
                "returncode": result.returncode,
                "stdout_reason_counts": dict(Counter(row["reason"] for row in messages)),
                "stderr_error_codes": re.findall(r"^error\[([^]]+)\]", result.stderr.decode(), re.M),
                "build_finished": [row for row in messages if row["reason"] == "build-finished"]}
            try:
                accepted = harness.negative_gate(messages, result.returncode, case, package_id, fixture)
                observation.update({"gate_accepted": True, "warning_count": accepted["warning_count"],
                                    "accepted_error": accepted["accepted_error"]})
            except harness.ContractError as error:
                observation.update({"gate_accepted": False, "gate_error": str(error)})
            receipt["modes"][mode] = observation
        rendered = receipt["modes"]["json-render-diagnostics"]
        structured = receipt["modes"]["json"]
        harness.require(rendered["gate_accepted"] is False
                        and rendered["gate_error"] == "negative API expected one compiler error, got 0"
                        and rendered["returncode"] == 101
                        and rendered["stderr_error_codes"] == ["E0599"],
                        "rendered mode did not show the observed transport failure")
        harness.require(structured["gate_accepted"] is True and structured["warning_count"] == 1,
                        "structured mode did not satisfy the unchanged diagnostic gate")
        receipt["state"] = "passed"
    except BaseException as error:
        receipt.update({"state": "failed", "error": f"{type(error).__name__}: {error}"})
        raise
    finally:
        receipt["finished_utc"] = datetime.now(timezone.utc).isoformat()
        (args.output / "receipt.json").write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"state": receipt["state"], "product_build_executed": False,
                      "rendered_gate_accepted": False, "json_gate_accepted": True}))


if __name__ == "__main__":
    main()
