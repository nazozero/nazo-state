#!/usr/bin/env python3
"""Build source-bound U9 parent/candidate binaries under the shared timing lock."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def inputs(repo):
    paths = [repo / "Cargo.toml", repo / "Cargo.lock"]
    paths += sorted((repo / "src").glob("*.rs"))
    paths += [repo / "research/42-baseline-round7/baseline_store.rs",
              repo / "benchmarks/src/resp.rs"]
    paths += [repo / "research/tail-stability-round9/bench" / p for p in
              ("Cargo.toml", "Cargo.lock", "src/main.rs")]
    return {str(p.relative_to(repo)): sha(p) for p in paths}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--baseline-root", type=Path, required=True)
    p.add_argument("--toolchain-root", type=Path, required=True)
    p.add_argument("--cargo-home", type=Path, required=True)
    p.add_argument("--work-root", type=Path, required=True)
    p.add_argument("--checks", action="store_true")
    args = p.parse_args()
    work = args.work_root.resolve()
    work.mkdir(parents=True, exist_ok=True)
    (work / "bin").mkdir(exist_ok=True)
    logs = HERE / "results/build"
    logs.mkdir(parents=True, exist_ok=True)
    cargo = args.toolchain_root / "bin/cargo"
    env = dict(os.environ, CARGO_HOME=str(args.cargo_home.resolve()),
               RUSTC=str(args.toolchain_root / "bin/rustc"),
               RUSTDOC=str(args.toolchain_root / "bin/rustdoc"),
               CARGO_TARGET_DIR=str(work / "target"), CARGO_BUILD_JOBS="2",
               PATH=str(args.toolchain_root / "bin") + os.pathsep + os.environ["PATH"])
    compiler = subprocess.check_output([env["RUSTC"], "-Vv"], env=env, text=True)
    if "release: 1.100.0\n" not in compiler:
        raise SystemExit("Rust 1.100.0 is required")
    receipt = {"schema": "u9-build-v1", "compiler": compiler,
               "flags": {"profile": "release", "lto": "thin", "codegen_units": 1,
                         "debug": 1, "jobs": 2}, "commands": [], "variants": {}}

    def run(label, command, cwd=REPO):
        log = logs / (label + ".log")
        start = time.time()
        print(json.dumps({"stage": label, "status": "started"}), flush=True)
        with log.open("w") as out:
            r = subprocess.run(command, cwd=cwd, env=env, stdout=out, stderr=subprocess.STDOUT)
        receipt["commands"].append(dict(label=label, argv=[str(x) for x in command],
                                         cwd=str(cwd), exit=r.returncode,
                                         elapsed_seconds=time.time()-start, log_sha256=sha(log)))
        (logs / "receipt.json").write_text(json.dumps(receipt, indent=2)+"\n")
        print(json.dumps({"stage": label, "exit": r.returncode}), flush=True)
        if r.returncode:
            print(log.read_text()[-6000:], flush=True)
            raise SystemExit(r.returncode)

    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        print('{"status":"waiting_for_shared_build_lock"}', flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)
        if args.checks:
            run("fmt-root", [cargo, "fmt", "--all", "--", "--check"])
            run("fmt-bench", [cargo, "fmt", "--manifest-path", HERE/"bench/Cargo.toml", "--", "--check"])
            run("clippy-root", [cargo, "clippy", "--offline", "--locked", "--all-features", "--all-targets", "--", "-D", "warnings"])
            run("clippy-bench", [cargo, "clippy", "--offline", "--locked", "--manifest-path", HERE/"bench/Cargo.toml", "--", "-D", "warnings"])
            run("test-debug", [cargo, "test", "--offline", "--locked", "--all-features"])
            run("test-release", [cargo, "test", "--release", "--offline", "--locked", "--all-features"])
        for variant, repo in (("parent", args.baseline_root.resolve()), ("candidate", REPO)):
            if variant == "parent":
                dest = repo / "research/tail-stability-round9/bench"
                shutil.copytree(HERE / "bench", dest, dirs_exist_ok=True,
                                ignore=shutil.ignore_patterns("target"))
            before = inputs(repo)
            run("build-"+variant, [cargo, "build", "--release", "--offline", "--locked", "--manifest-path",
                                   repo/"research/tail-stability-round9/bench/Cargo.toml"], repo)
            after = inputs(repo)
            if before != after:
                raise SystemExit("source changed during build")
            binary = work / "bin" / variant
            shutil.copy2(work / "target/release/nazo-tail-bench", binary)
            receipt["variants"][variant] = dict(inputs=before, binary=str(binary),
                                                sha256=sha(binary), bytes=binary.stat().st_size)
            (logs / "receipt.json").write_text(json.dumps(receipt, indent=2)+"\n")
    print(json.dumps({"status": "complete", "receipt": str(logs/"receipt.json")}), flush=True)


if __name__ == "__main__":
    main()
