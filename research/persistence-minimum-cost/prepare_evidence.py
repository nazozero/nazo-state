#!/usr/bin/env python3
"""Freeze exact compiler/source/binary/environment identities before timing."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[2]


def command(argv):
    result = subprocess.run(argv, cwd=ROOT, text=True, capture_output=True)
    return {"argv": argv, "exit_code": result.returncode, "stdout": result.stdout, "stderr": result.stderr}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--redis", type=Path, required=True)
    parser.add_argument("--valkey", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    args.data.mkdir(parents=True, exist_ok=True)
    paths = [ROOT / p for p in subprocess.check_output(
        ["git", "ls-files", "src", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
         "research/persistence-minimum-cost", "benchmarks/src/resp.rs", "benchmarks/src/resources.rs"],
        cwd=ROOT, text=True).splitlines()]
    receipt = {"git_head": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
               "git_status": subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True),
               "elf_path": str(args.binary.resolve()),
               "elf_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
               "source_sha256": {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},
               "rustc": command(["rustc", "--version", "--verbose"]),
               "redis": {"version": command([str(args.redis), "--version"]), "sha256": hashlib.sha256(args.redis.read_bytes()).hexdigest()},
               "valkey": {"version": command([str(args.valkey), "--version"]), "sha256": hashlib.sha256(args.valkey.read_bytes()).hexdigest()}}
    (args.output / "build-receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    env = {"uname": command(["uname", "-a"]), "cpu": command(["lscpu"]),
           "filesystem": command(["df", "-T", str(args.data)]), "affinity": sorted(os.sched_getaffinity(0)),
           "physical_power_loss": False, "physical_device_verified": False,
           "independent_runner": os.environ.get("GITHUB_ACTIONS") == "true", "hardware_exclusivity_proven": False}
    for name in ["/proc/cpuinfo", "/proc/meminfo", "/proc/self/cgroup", "/sys/fs/cgroup/cpu.max",
                 "/sys/fs/cgroup/cpuset.cpus.effective", "/proc/sys/kernel/perf_event_paranoid"]:
        try:
            env[name] = Path(name).read_text()
        except OSError as error:
            env[name] = {"unavailable": str(error)}
    (args.output / "environment.json").write_text(json.dumps(env, indent=2) + "\n")


if __name__ == "__main__":
    main()
