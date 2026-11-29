#!/usr/bin/env python3
"""Validate only the new fixed-tree native crate; preserve all older evidence."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]
WORK = ROOT / "research/issue24-round5"
CRATE = WORK / "boundary"
ENV = os.environ.copy()
ENV["PATH"] = "/home/agent/.cargo/bin:" + ENV.get("PATH", "")


def hashes():
    files = [p for base in [CRATE, WORK / "dynamic"] for p in base.rglob("*")
             if p.is_file() and "target" not in p.parts
             and p.suffix in {".rs", ".toml", ".lock"}]
    files.append(Path(__file__).resolve())
    return {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(files)}


def main():
    destination = WORK / "evidence/boundary-checks.json"
    if destination.exists():
        raise RuntimeError("refusing to overwrite completed checks")
    before = hashes()
    result = {"source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
              "source_sha256": before, "scope": "new boundary crate only; unchanged dynamic path dependency", "commands": []}
    manifest = "research/issue24-round5/boundary/Cargo.toml"
    commands = [["rustc", "+1.100.0", "--version", "--verbose"]]
    for action, rest in [("fmt", ["--check"]), ("test", ["--offline"]),
                         ("clippy", ["--offline", "--all-targets", "--", "-D", "warnings"]),
                         ("build", ["--offline", "--release"])]:
        commands.append(["cargo", "+1.100.0", action, "--manifest-path", manifest, *rest])
    success = True
    try:
        for command in commands:
            started = time.time_ns()
            run = subprocess.run(command, cwd=ROOT, env=ENV, capture_output=True, text=True, timeout=60)
            result["commands"].append({"command": command, "exit_code": run.returncode,
                                       "elapsed_ns": time.time_ns() - started,
                                       "stdout": run.stdout, "stderr": run.stderr})
            print(json.dumps({"command": command, "exit_code": run.returncode}), flush=True)
            if run.returncode:
                success = False
                break
    except Exception as error:
        success = False
        result["exception"] = {"type": type(error).__name__, "message": str(error)}
        raise
    finally:
        result["source_unchanged"] = before == hashes()
        result["passed"] = success and result["source_unchanged"]
        result["release_files"] = {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
                                   for p in sorted((CRATE / "target/release").glob("*"))
                                   if p.is_file() and p.name == "nazo-state-issue24-boundary"}
        destination.write_text(json.dumps(result, indent=2) + "\n")
    raise SystemExit(0 if result["passed"] else 1)


if __name__ == "__main__":
    main()
