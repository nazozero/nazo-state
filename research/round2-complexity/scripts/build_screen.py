#!/usr/bin/env python3
"""Build a published exact-compiler screen and preserve actual build provenance."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parent.parent
REPO = ROOT.parent.parent
OUTPUT = ROOT / "evidence/build-screen.json"


def main():
    relevant = ["src", "Cargo.toml", "Cargo.lock", "research/round2-complexity/prototype", "research/round2-complexity/scripts/build_screen.py", "research/round2-complexity/scripts/run_screen.py"]
    dirty = subprocess.check_output(["git", "status", "--porcelain", "--", *relevant], cwd=REPO, text=True)
    if dirty:
        raise SystemExit("Publish the source checkpoint before building: " + dirty)
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
    rustc = str(Path(cargo).with_name("rustc"))
    version = subprocess.check_output([rustc, "+1.100.0", "-Vv"], text=True)
    if "release: 1.100.0\n" not in version:
        raise SystemExit("Exact Rust 1.100.0 required")
    command = [cargo, "+1.100.0", "build", "--manifest-path", str(ROOT / "prototype/Cargo.toml"), "--release", "--features", "engine-control", "--locked", "--bin", "screen"]
    environment = dict(os.environ, RUSTFLAGS="-C target-cpu=native")
    names = subprocess.check_output(["git", "ls-files", "--", *relevant], cwd=REPO, text=True).splitlines()
    record = {
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip(),
        "source_sha256": {p: hashlib.sha256((REPO / p).read_bytes()).hexdigest() for p in names},
        "rustc": version, "command": command, "RUSTFLAGS": environment["RUSTFLAGS"],
        "build_environment": {k: v for k, v in environment.items() if k.startswith("CARGO_PROFILE_") or k in ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_ENCODED_RUSTFLAGS")},
        "status": "prepared",
    }
    if record["build_environment"]:
        raise SystemExit("Unexpected compiler/profile overrides: clear them before the controlled build")
    OUTPUT.write_text(json.dumps(record, indent=2) + "\n")
    result = subprocess.run(command, cwd=REPO, env=environment, capture_output=True, text=True)
    record.update(exit_code=result.returncode, stdout=result.stdout, stderr=result.stderr)
    if result.returncode == 0:
        binary = ROOT / "prototype/target/release/screen"
        record.update(status="built", binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    else:
        record["status"] = "failed"
    OUTPUT.write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps({"status": record["status"], "source_commit": record["source_commit"], "exit_code": result.returncode}))
    raise SystemExit(result.returncode)


if __name__ == "__main__":
    main()
