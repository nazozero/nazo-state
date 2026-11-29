#!/usr/bin/env python3
"""New-source targeted controls, not a replay of the completed F7 matrix."""
import argparse
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import time


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inputs():
    files = list((ROOT / "src").glob("*.rs"))
    files += [ROOT / "Cargo.toml", ROOT / "Cargo.lock"]
    files += [HERE / "Cargo.toml", HERE / "Cargo.lock", HERE / "src/main.rs",
              HERE / "rust-toolchain.toml", HERE / "run.py"]
    files += [HERE.parent / "audit/control_store.rs",
              ROOT / "research/42-baseline-round7/baseline_store.rs"]
    return {str(p.relative_to(ROOT)): digest(p) for p in sorted(files)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--target", type=Path, default=Path("/tmp/nazo42-r8-native-target"))
    parser.add_argument("--build-only", action="store_true")
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    env["CARGO_HOME"] = "/workspace/scratch/f24e11454917/toolchain/cargo"
    env["CARGO_TARGET_DIR"] = str(args.target)
    env["CARGO_BUILD_JOBS"] = "2"
    build = ["/home/agent/.cargo/bin/cargo", "+1.100.0", "build", "--release",
             "--locked", "--offline", "--manifest-path", str(HERE / "Cargo.toml")]
    with open("/tmp/nazo-state-round5-timing.lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        frozen = inputs()
        started = time.time()
        result = subprocess.run(build, cwd=ROOT, env=env, text=True, capture_output=True)
        (args.output / "build.log").write_text(result.stdout + result.stderr)
        if result.returncode:
            raise SystemExit(result.stderr)
        assert frozen == inputs(), "source changed during build"
        elf = args.target / "release/nazo-round8-native"
        binary = digest(elf)
        receipt = {"source_sha256": frozen, "elf_sha256": binary, "elf": str(elf),
                   "build_argv": build, "build_seconds": time.time() - started,
                   "source_head": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()}
        (args.output / "build-receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
        if args.build_only:
            print(json.dumps({"built": str(elf), "elf_sha256": binary}), flush=True)
            return
        plan = []
        repeats = 1 if args.smoke else 3
        for rep in range(repeats):
            block = []
            for engine in ["baseline", "f7", "candidate"]:
                for work in ["read", "overwrite", "tx2", "tx-churn", "sparse-expire", "no-due-sweep"]:
                    for phase in ["throughput", "latency"]:
                        ops = 200 if args.smoke else (100_000 if phase == "latency" else (20_000 if "expire" in work or "sweep" in work else 2_000_000))
                        block.append({"rep": rep, "mode": "native", "engine": engine,
                                      "workload": work, "keys": 65536, "phase": phase, "ops": ops})
                for shape in ["scalar", "owned64", "inline4096"]:
                    block.append({"rep": rep, "mode": "life", "engine": engine,
                                  "workload": shape, "keys": 128 if args.smoke else 4096,
                                  "phase": "throughput", "ops": 1})
            random.Random(420800 + rep).shuffle(block)
            plan += block
        (args.output / "manifest.json").write_text(json.dumps({"smoke": args.smoke, "runs": plan,
            "affinity": [0], "purpose": "new candidate full-path acceptance and native ownership control"}, indent=2) + "\n")
        rows = []
        with (args.output / "runs.jsonl").open("w") as stream:
            for number, item in enumerate(plan, 1):
                assert inputs() == frozen and digest(elf) == binary, "measured inputs changed"
                argv = [str(elf), item["mode"], item["engine"], item["workload"],
                        str(item["keys"]), "256", "1", str(item["ops"]), item["phase"]]
                result = subprocess.run(argv, cwd=ROOT, env=env, text=True, capture_output=True,
                                        preexec_fn=lambda: os.sched_setaffinity(0, {0}), timeout=180)
                row = {"index": number, **item, "argv": argv, "returncode": result.returncode,
                       "stderr": result.stderr, "stdout": result.stdout}
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                stream.flush()
                if result.returncode:
                    raise SystemExit(f"run {number} failed: {result.stderr}")
                measured = json.loads(result.stdout)
                rows.append({**item, "measurement": measured})
                print(f"{number}/{len(plan)} {item['engine']} {item['mode']}/{item['workload']}/{item['phase']}", flush=True)
        raw = (args.output / "runs.jsonl").read_bytes()
        with gzip.GzipFile(filename=str(args.output / "runs.jsonl.gz"), mode="wb", mtime=0) as archive:
            archive.write(raw)
        (args.output / "runs.jsonl").unlink()
        (args.output / "receipt.json").write_text(json.dumps({"completed_rows": len(rows),
            "expected_rows": len(plan), "runs_sha256": hashlib.sha256(raw).hexdigest(),
            "source_sha256": frozen, "elf_sha256": binary, "all_children_successful": True}, indent=2) + "\n")


if __name__ == "__main__":
    main()
