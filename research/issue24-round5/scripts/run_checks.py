#!/usr/bin/env python3
"""Bounded new-source validation. No historical crate or matrix is executed."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[4]
WORK = ROOT / "research/issue24-round5"
ENV = os.environ.copy()
ENV["PATH"] = "/home/agent/.cargo/bin:" + ENV.get("PATH", "")


def source_hashes():
    return {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(WORK.rglob("*"))
            if p.is_file() and "target" not in p.parts
            and p.suffix in {".rs", ".toml", ".lock", ".py"}}


def main():
    before = source_hashes()
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    result = {"source_commit": head, "source_sha256": before,
              "scope": "new round-five code only", "commands": []}
    commands = [["rustc", "+1.100.0", "--version", "--verbose"]]
    for part in ["prototype", "verification"]:
        manifest = f"research/issue24-round5/{part}/Cargo.toml"
        for arguments in [["fmt", "--check"], ["test", "--offline"],
                          ["clippy", "--offline", "--all-targets", "--", "-D", "warnings"],
                          ["build", "--offline", "--release"]]:
            subcommand, *rest = arguments
            commands.append(["cargo", "+1.100.0", subcommand, "--manifest-path", manifest, *rest])
    commands.append(["research/issue24-round5/verification/target/release/check-action"])
    status = 0
    for command in commands:
        started = time.time_ns()
        run = subprocess.run(command, cwd=ROOT, env=ENV, capture_output=True, text=True, timeout=90)
        record = {"command": command, "exit_code": run.returncode,
                  "elapsed_ns": time.time_ns() - started, "stdout": run.stdout, "stderr": run.stderr}
        result["commands"].append(record)
        print(json.dumps({"command": command, "exit_code": run.returncode}), flush=True)
        if run.returncode:
            status = run.returncode
            break
    result["source_unchanged"] = before == source_hashes()
    result["binary_sha256"] = {}
    for p in [WORK / "prototype/target/release/nazo-state-issue24-actions",
              WORK / "verification/target/release/check-action"]:
        if p.exists():
            result["binary_sha256"][str(p.relative_to(ROOT))] = hashlib.sha256(p.read_bytes()).hexdigest()
    result["passed"] = status == 0 and result["source_unchanged"]
    destination = WORK / "evidence/checks.json"
    destination.parent.mkdir(parents=True, exist_ok=True)
    if destination.exists():
        raise RuntimeError("refusing to overwrite a previous execution receipt")
    destination.write_text(json.dumps(result, indent=2) + "\n")
    raise SystemExit(0 if result["passed"] else 1)


if __name__ == "__main__":
    main()

