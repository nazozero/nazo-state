#!/usr/bin/env python3
"""Build two external Rust consumers, kill each writer, and audit the other reader."""
import argparse
import json
import os
from pathlib import Path
import random
import selectors
import shutil
import signal
import subprocess
import tempfile
import time

MODES = ("write", "sync", "parallel", "parallel-write", "async", "snapshot", "disabled")


def build(checkout, work):
    checkout = checkout.resolve()
    (work / "src").mkdir(parents=True, exist_ok=True)
    shutil.copyfile(Path(__file__).with_name("lifecycle.rs"), work / "src/main.rs")
    shutil.copyfile(checkout / "Cargo.lock", work / "Cargo.lock")
    (work / "Cargo.toml").write_text(
        '[package]\nname = "allocation-lifecycle-probe"\nversion = "0.1.0"\nedition = "2024"\n'
        '[dependencies]\nnazo-state = { path = ' + json.dumps(str(checkout)) +
        ', features = ["fixed-clock", "sharded-bytes"] }\n'
        '[profile.release]\ncodegen-units = 1\nlto = "thin"\n'
    )
    target = work / "target"
    subprocess.run(["cargo", "build", "--release", "--manifest-path", work / "Cargo.toml"],
                   env=dict(os.environ, CARGO_INCREMENTAL="0", CARGO_TARGET_DIR=str(target)),
                   check=True)
    return target / "release/allocation-lifecycle-probe"


def phases(lines):
    return {key: int(ns) for key, ns in (line.split() for line in lines.splitlines())}


def kill_after_ack(command):
    with tempfile.TemporaryFile() as errors, selectors.DefaultSelector() as selector:
        proc = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=errors)
        try:
            selector.register(proc.stdout, selectors.EVENT_READ)
            deadline = time.monotonic() + 90
            seen = bytearray()
            while b"ACK\n" not in seen:
                if not selector.select(max(0, deadline - time.monotonic())):
                    raise TimeoutError("writer did not publish its audited boundary")
                data = os.read(proc.stdout.fileno(), 4096)
                if not data:
                    errors.seek(0)
                    raise RuntimeError(errors.read().decode(errors="replace"))
                seen.extend(data)
            proc.kill()
            assert proc.wait(timeout=10) == -signal.SIGKILL
            return phases(seen.decode().removesuffix("ACK\n"))
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=10)
            proc.stdout.close()


def verify(writer, reader, mode, state):
    ops = 1024 if mode in ("sync", "parallel") else 8192
    writes = kill_after_ack([writer, mode, "write", state, str(ops)])
    reads = ["read"]
    if mode in ("write", "sync", "parallel", "parallel-write"):
        reads.append("stream")
    elif mode == "async":
        reads.append("restore")
    reopened = {}
    for action in reads:
        result = subprocess.run([reader, mode, action, state, str(ops)],
                                text=True, capture_output=True, timeout=60)
        if result.returncode:
            raise RuntimeError(result.stderr)
        reopened[action] = phases(result.stdout)
    return {"ops": ops, "keys": 257, "write": writes, "reopen": reopened}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--baseline", required=True, type=Path, help="baseline repository checkout")
    p.add_argument("--candidate", required=True, type=Path, help="candidate repository checkout")
    p.add_argument("--build-dir", required=True, type=Path, help="disposable build directory outside both checkouts")
    p.add_argument("--output", required=True, type=Path)
    p.add_argument("--rounds", default=3, type=int)
    args = p.parse_args()
    if args.rounds < 1:
        p.error("--rounds must be positive")
    work = args.build_dir.resolve()
    if any(work.is_relative_to(repo.resolve()) for repo in (args.baseline, args.candidate)):
        p.error("use an external --build-dir")
    bins = {name: build(src, work / name) for name, src in
            [("base", args.baseline), ("final", args.candidate)]}
    jobs = [(w, mode, r) for w in bins for mode in MODES for r in range(args.rounds)]
    random.Random(992).shuffle(jobs)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x") as out:
        for writer, mode, iteration in jobs:
            reader = "final" if writer == "base" else "base"
            with tempfile.TemporaryDirectory(dir=args.output.parent) as state:
                result = verify(bins[writer], bins[reader], mode, state)
            print(json.dumps({"writer": writer, "reader": reader, "mode": mode,
                              "round": iteration, **result}), file=out, flush=True)


if __name__ == "__main__":
    main()
