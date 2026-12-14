#!/usr/bin/env python3
"""Link the same public drivers against the actual default release artifacts."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("repo", type=Path)
    p.add_argument("compiler", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--rustc", required=True)
    p.add_argument("--main", action="store_true")
    args = p.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    records = [json.loads(line) for line in args.compiler.read_text().splitlines() if line.startswith("{")]
    assert records[-1] == {"reason": "build-finished", "success": True}, records[-1]
    artifacts = [r for r in records if r.get("reason") == "compiler-artifact"]
    libs = {r["target"]["name"]: next(f for f in r["filenames"] if f.endswith(".rlib"))
            for r in artifacts if "lib" in r["target"]["kind"] and any(f.endswith(".rlib") for f in r["filenames"])}
    paths = sorted({str(Path(f).parent) for r in artifacts for f in r["filenames"]})
    source = Path(__file__).resolve().parent
    receipt = {
        "commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=args.repo, text=True).strip(),
        "trees": {x: subprocess.check_output(["git", "rev-parse", "HEAD:" + x], cwd=args.repo, text=True).strip()
                  for x in ("src", "crates", "Cargo.toml", "Cargo.lock", "tests")},
        "rustc": subprocess.check_output([args.rustc, "-vV"], text=True),
        "compiler_sha256": sha(args.compiler),
        "artifacts": [r for r in artifacts if r["target"]["name"] in ("nazo_state", "nazo_state_server", "nazo-state-server")],
        "drivers": {},
    }
    assert not subprocess.check_output(["git", "status", "--porcelain"], cwd=args.repo, text=True).strip()
    jobs = [("native", "embedded.rs", True), ("owners", "owners.rs", False)]
    if not args.main:
        jobs += [("sessions", "sessions.rs", False), ("life", "life.rs", False)]
    for name, file, native in jobs:
        output = args.output / name
        command = [args.rustc, "--edition=2024", "-O", "-C", "lto=thin", "-C", "codegen-units=1", "-C", "debuginfo=1",
                   "--extern", "nazo_state=" + libs["nazo_state"], str(source / file), "-o", str(output)]
        if native:
            command += ["--cfg", "native_only"]
        if name in ("sessions", "life"):
            command += ["--extern", "nazo_state_server=" + libs["nazo_state_server"]]
        for directory in paths:
            command += ["-L", "dependency=" + directory]
        subprocess.run(command, check=True)
        receipt["drivers"][name] = {"source_sha256": sha(source / file), "sha256": sha(output), "command": command}
        print("linked", name, flush=True)
    servers = [r["executable"] for r in artifacts if r["target"]["name"] == "nazo-state-server" and r.get("executable")]
    assert len(servers) == 1
    shutil.copy2(servers[0], args.output / "server")
    receipt["server_sha256"] = sha(args.output / "server")
    (args.output / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")


if __name__ == "__main__":
    main()
