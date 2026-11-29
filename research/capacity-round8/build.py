#!/usr/bin/env python3
"""Build both measurement artifacts under the common hardware-work lock."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
INPUTS = ["src/store.rs", "research/capacity-round8/f7_store.rs",
          "research/capacity-round8/bench/src/main.rs", "research/capacity-round8/bench/src/metrics.rs",
          "research/capacity-round8/bench/Cargo.toml", "research/capacity-round8/bench/Cargo.lock",
          "research/capacity-round8/bench/rust-toolchain.toml"]

def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def source():
    return {p: sha(ROOT / p) for p in INPUTS}

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--normal-target", type=Path, default=Path("/tmp/nazo-q8-bench"))
    parser.add_argument("--census-target", type=Path, default=Path("/tmp/nazo-q8-census"))
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    assert not args.output.exists(), "Use a new receipt; do not overwrite a previous build identity"
    before = source()
    compiler = subprocess.check_output(["rustc", "+1.100.0", "-Vv"], text=True)
    assert compiler.startswith("rustc 1.100.0 ")
    metadata = json.loads(subprocess.check_output(["cargo", "+1.100.0", "metadata", "--offline", "--locked",
        "--format-version", "1", "--filter-platform", "x86_64-unknown-linux-gnu", "--manifest-path", str(HERE / "bench/Cargo.toml")], text=True))
    dependencies = {}
    for package in metadata["packages"]:
        if package["source"] is None:
            continue
        directory = Path(package["manifest_path"]).parent
        files = sorted(p for p in directory.rglob("*") if p.is_file() and "target" not in p.relative_to(directory).parts)
        listing = "".join(f"{p.relative_to(directory)}\0{sha(p)}\n" for p in files)
        dependencies[package["name"] + "@" + package["version"]] = {
            "source": package["source"], "files": len(files), "directory_content_sha256": hashlib.sha256(listing.encode()).hexdigest()}
    binaries, commands, log = {}, [], []
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        waiting = time.monotonic()
        announced = -30.0
        while True:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                elapsed = time.monotonic() - waiting
                if elapsed - announced >= 30:
                    print(f"Waiting for shared hardware lock: {elapsed:.0f}s", flush=True)
                    announced = elapsed
                time.sleep(0.25)
        assert source() == before, "compiled input changed while queued"
        for mode, target, features in [("normal", args.normal_target, []), ("census", args.census_target, ["census"])]:
            env = os.environ.copy()
            env["CARGO_TARGET_DIR"] = str(target.resolve())
            cmd = ["cargo", "+1.100.0", "build", "--release", "--offline", "--locked", "--manifest-path", str(HERE / "bench/Cargo.toml")]
            if features:
                cmd += ["--features", ",".join(features)]
            print(f"Building {mode} measurement artifact", flush=True)
            start = time.time()
            result = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True)
            log.append(result.stdout + result.stderr)
            args.output.with_suffix(".log").write_text("\n".join(log))
            assert result.returncode == 0, result.stderr
            assert source() == before, "compiled input changed during build"
            path = target.resolve() / "release/nazo-capacity-round8"
            binaries[mode] = {"path": str(path), "sha256": sha(path), "features": features, "profile": "release"}
            commands.append({"argv": cmd, "target": str(target.resolve()), "elapsed_seconds": time.time()-start,
                "exit_code": result.returncode, "features": features})
        assert source() == before
    receipt = {"schema": 1, "source_before": before, "source_after": source(), "binaries": binaries,
        "commands": commands, "compiler": compiler, "dependencies": dependencies,
        "git_head": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "git_tree": subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], cwd=ROOT, text=True).strip(),
        "environment": {k: os.environ.get(k) for k in ["CARGO_HOME", "RUSTUP_HOME", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
            "RUSTC_WRAPPER", "CARGO_BUILD_TARGET", "CARGO_PROFILE_RELEASE_OPT_LEVEL", "CARGO_PROFILE_RELEASE_LTO"]},
        "log_sha256": sha(args.output.with_suffix(".log"))}
    args.output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"receipt": str(args.output), "binaries": binaries}), flush=True)

if __name__ == "__main__":
    main()
