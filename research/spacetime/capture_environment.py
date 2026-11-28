#!/usr/bin/env python3
"""Capture the execution environment, including unavailable metadata."""
import datetime
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess


def read(path):
    try:
        return Path(path).read_text().strip()
    except OSError as error:
        return {"unavailable": str(error)}


def main():
    cargo_bin = Path.home() / ".cargo" / "bin"
    toolchain = {}
    for name, args in [("rustc", ["+1.100.0", "-Vv"]),
                       ("cargo", ["+1.100.0", "--version"])]:
        exe = shutil.which(name) or str(cargo_bin / name)
        toolchain[name] = subprocess.check_output([exe, *args], text=True).strip()
    info = read("/proc/cpuinfo")
    first_cpu = info.split("\n\n")[0] if isinstance(info, str) else info
    memory = read("/proc/meminfo")
    if isinstance(memory, str):
        memory = "\n".join(line for line in memory.splitlines()
                           if line.startswith(("MemTotal:", "MemAvailable:", "SwapTotal:")))
    print(json.dumps({
        "schema": 1,
        "captured_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "kernel": platform.uname()._asdict(),
        "libc": platform.libc_ver(),
        "cpu": first_cpu,
        "available_affinity": sorted(os.sched_getaffinity(0)),
        "memory": memory,
        "cgroup_cpu_max": read("/sys/fs/cgroup/cpu.max"),
        "cgroup_memory_max": read("/sys/fs/cgroup/memory.max"),
        "toolchain": toolchain,
        "scope": "virtualized x86_64 execution host; no dedicated-host or frequency-isolation claim",
    }, indent=2))


if __name__ == "__main__":
    main()
