#!/usr/bin/env python3
"""Capture reproducible, non-secret experimental prerequisites."""
import datetime
import hashlib
import json
import os
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent


def command(args):
    p = subprocess.run(args, text=True, capture_output=True, check=False)
    return {"command": args, "exit": p.returncode, "stdout": p.stdout, "stderr": p.stderr}


def optional_file(path):
    p = pathlib.Path(path)
    return {"path": path, "content": p.read_text() if p.is_file() else None}


def main():
    rust = pathlib.Path.home() / ".cargo/bin/rustc"
    cargo = pathlib.Path.home() / ".cargo/bin/cargo"
    info = {
        "captured_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "source": command(["git", "rev-parse", "HEAD"]),
        "rustc": command([str(rust), "+1.100.0", "-Vv"]),
        "cargo": command([str(cargo), "+1.100.0", "-V"]),
        "kernel": command(["uname", "-a"]),
        "allowed_cpus": sorted(os.sched_getaffinity(0)),
        "cpuinfo": pathlib.Path("/proc/cpuinfo").read_text().split("\n\n")[0],
        "memory": pathlib.Path("/proc/meminfo").read_text(),
        "isolation_files": [optional_file(p) for p in [
            "/sys/fs/cgroup/cpu.max", "/sys/fs/cgroup/cpuset.cpus.effective",
            "/sys/fs/cgroup/cpuset.cpus.partition", "/sys/devices/system/cpu/isolated",
            "/sys/devices/system/cpu/possible", "/proc/self/cgroup"]],
        "formal_benchmark_eligible": False,
        "isolation_reason": "No independently verifiable exclusive physical cores, CPU partition, or host reservation. Affinity is not exclusivity.",
        "permitted_evidence": ["exact arithmetic", "bounded model exploration", "correctness tests", "logical operation counts"],
        "forbidden_inference": "No formal timing superiority, physical cache/coherence attribution or equivalent full-engine win from this host.",
    }
    sysroot = command([str(rust), "+1.100.0", "--print", "sysroot"])
    compiler = pathlib.Path(sysroot["stdout"].strip()) / "bin/rustc"
    info["compiler_sha256"] = hashlib.sha256(compiler.read_bytes()).hexdigest()
    out = ROOT / "results/environment.json"
    out.write_text(json.dumps(info, indent=2) + "\n")
    print(json.dumps({"output": str(out), "rust": info["rustc"]["stdout"].splitlines()[0],
                      "allowed_cpus": info["allowed_cpus"], "formal_benchmark_eligible": False}))


if __name__ == "__main__":
    main()
