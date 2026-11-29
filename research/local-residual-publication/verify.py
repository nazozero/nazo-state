#!/usr/bin/env python3
"""Portable finite verification; outputs belong in an independent scratch directory.

Default: exact toolchain, format/lint/tests, actual Rust histories, independent
history oracle, its reference controls, the focused replacement model and
deterministic operation counts. --models also runs the larger frozen finite
mathematical enumerators. No speed benchmark or original research task is
executed. Each command has an explicit timeout.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--models", action="store_true")
    parser.add_argument("--focus-seal", action="store_true",
                        help="accept the new seal construction without repeating older model/harness runs")
    parser.add_argument("--timeout", type=int, default=60)
    args = parser.parse_args()
    if args.focus_seal and args.models:
        parser.error("choose focused seal acceptance or complete model replay")
    base = Path(__file__).resolve().parent
    repo = base.parents[1]
    output = args.out.resolve()
    if output == base or base in output.parents:
        raise SystemExit("choose a separate scratch output directory, outside the accepted source")
    output.mkdir(parents=True, exist_ok=True)
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
    rustup = shutil.which("rustup") or str(Path.home() / ".cargo/bin/rustup")
    compiler = subprocess.check_output(
        [rustup, "which", "--toolchain", "1.100.0", "rustc"], text=True).strip()
    version = subprocess.check_output([compiler, "-Vv"], text=True)
    assert "\nrelease: 1.100.0\n" in version, version
    (output / "compiler.txt").write_text(version)
    environment = os.environ.copy()
    environment["RUSTC"] = compiler
    manifest_path = base / "prototype/Cargo.toml"
    build = output / "build"
    receipt = {"schema": 1, "source_checkpoint": subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip(),
        "source_status": subprocess.check_output(
            ["git", "status", "--porcelain", "--", str(base)], cwd=repo, text=True),
        "compiler": version, "compiler_sha256": digest(Path(compiler)),
        "timeout_seconds_per_command": args.timeout, "commands": [],
        "sources": [], "complete": False}
    for path in sorted(base.rglob("*")):
        if path.is_file() and path.suffix in {".rs", ".py", ".toml", ".lock"} \
                and "target" not in path.parts and "__pycache__" not in path.parts:
            receipt["sources"].append({"path": str(path.relative_to(repo)), "sha256": digest(path)})

    def save():
        (output / "verification-manifest.json").write_text(json.dumps(receipt, indent=2) + "\n")

    def run(name, command, stdout=None):
        result = {"name": name, "argv": [str(x) for x in command], "status": "running"}
        receipt["commands"].append(result)
        save()
        try:
            completed = subprocess.run(command, cwd=repo, env=environment,
                                       capture_output=True, timeout=args.timeout, check=False)
            (output / (name + ".stderr.txt")).write_bytes(completed.stderr)
            destination = output / (stdout or name + ".stdout.txt")
            destination.write_bytes(completed.stdout)
            result.update({"status": "passed" if completed.returncode == 0 else "failed",
                           "returncode": completed.returncode, "stdout": destination.name,
                           "stdout_sha256": digest(destination)})
            save()
            if completed.returncode:
                raise SystemExit(f"{name} failed; inspect {output}")
        except subprocess.TimeoutExpired as exc:
            (output / (name + ".partial.stdout.txt")).write_bytes(exc.stdout or b"")
            (output / (name + ".partial.stderr.txt")).write_bytes(exc.stderr or b"")
            result["status"] = "timeout, no mathematical verdict"
            save()
            raise SystemExit(f"{name} exceeded {args.timeout}s; partial evidence preserved") from exc

    common = ["--offline", "--manifest-path", str(manifest_path), "--target-dir", str(build)]
    run("format", [cargo, "+1.100.0", "fmt", "--manifest-path", str(manifest_path), "--check"])
    run("clippy", [cargo, "+1.100.0", "clippy", *common, "--all-targets", "--", "-D", "warnings"])
    run("tests", [cargo, "+1.100.0", "test", *common])
    run("build", [cargo, "+1.100.0", "build", *common, "--release", "--bins"])
    binaries = [("seal", "seal_evidence")] if args.focus_seal else [
        ("counter", "residual-publication-research"),
        ("anchor", "anchor_evidence"), ("replacement", "replacement_evidence"),
        ("seal", "seal_evidence")]
    for name, binary in binaries:
        run(name + "-histories", [str(build / "release" / binary), "histories"], name + "-histories.jsonl")
        run(name + "-history-check", [sys.executable, str(base / "checker/verify_histories.py"),
            str(output / (name + "-histories.jsonl")), "--summary-only"], name + "-history-check.json")
        run(name + "-costs", [str(build / "release" / binary), "costs"], name + "-costs.json")
    controls = [] if args.focus_seal else [
        ("controls", "controls.py"), ("replace-controls", "replace_controls.py"),
        ("observable-boundary", "observable_boundary.py")]
    controls += [("local-seal", "local_seal.py"), ("lifetime-algebra", "lifetime_algebra.py")]
    for name, script in controls:
        run(name, [sys.executable, str(base / "checker" / script),
                   "--out", str(output / (name + ".json"))])
    run("planes-algebra", [sys.executable, str(base / "checker/planes_algebra.py")],
        "planes-algebra.json")
    if not args.focus_seal:
        run("anchor-controls", [sys.executable, str(base / "checker/anchor_controls.py"),
                                "--controls-only", "--out", str(output / "anchor-controls.json")])
    if args.models:
        for name, script in [("sc", "explore_sc.py"),
                             ("algebra", "algebra_sweep.py"), ("anchor-sc", "explore_anchor.py")]:
            run(name, [sys.executable, str(base / "checker" / script),
                       "--out", str(output / (name + ".json"))])
        run("batch", [sys.executable, str(base / "theory/verify_batch.py")], "batch.json")
        run("multiwriter", [sys.executable, str(base / "checker/multiwriter_sc.py"),
                            "--out", str(output / "multiwriter.json")])
    receipt["complete"] = True
    save()
    print(json.dumps({"complete": True, "output": str(output),
                      "commands": len(receipt["commands"]), "timing_benchmark": False}))


if __name__ == "__main__":
    main()
