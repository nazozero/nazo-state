#!/usr/bin/env python3
"""Reuse the closed fixed-work fixture for exactly two sensitivity cells."""
import argparse
import hashlib
import importlib.util
from itertools import permutations
import json
import os
from pathlib import Path
import subprocess
import time
from types import SimpleNamespace

ARMS = {"base-a": "base", "base-b": "base", "final1": "final1", "kevy": "base"}
SOURCES = {"base": "726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63",
           "final1": "63c27c6d0ec4bc9d240355889f85066121b46ede",
           "kevy": "kevy-embedded 7.0.0"}
CELLS = [
    ("changing_write_4x4096_65536_256", ("changing_write", 4, 4096, 65536), 256,
     ("base-a", "base-b", "final1")),
    ("tx2_4x64_8192_1", ("tx2", 4, 64, 8192), 1, ("base-a", "final1", "kevy")),
]
CGROUP = Path("/sys/fs/cgroup")

def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def fp(name):
    return (CGROUP / name).read_text().strip()

def freeze(args):
    args.root = args.root.resolve()
    driver = args.root / "native_panel.py"
    spec = importlib.util.spec_from_file_location("existing_native_panel", driver)
    panel = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(panel)
    conf = SimpleNamespace(bin=args.root, base="base", mask=args.mask)
    jobs = []
    for name, case, shards, arms in CELLS:
        for block, order in enumerate(permutations(arms)):
            for observer in ("throughput", "latency"):
                for arm in order:
                    chooser = arm if arm == "kevy" else ARMS[arm]
                    j = panel.closed(conf, case, chooser, block, observer)
                    j["cmd"][j["cmd"].index("--shards") + 1] = str(shards)
                    j.update(arm=arm, cell=name, shards=shards)
                    jobs.append(j)
    files = [args.root / f for f in ("base-accept", "final1-accept", "native_panel.py",
             "base/acceptance/Cargo.lock", "final1/acceptance/Cargo.lock",
             "base/acceptance/Cargo.toml", "final1/acceptance/Cargo.toml")]
    cpus = [int(n) for n in args.mask.split(",")]
    data = dict(sha256={str(f):digest(f) for f in files}, script_sha256=digest(Path(__file__)),
                sources=SOURCES, masks=dict(work=cpus, caller=sorted(os.sched_getaffinity(0)),
                cgroup=fp("cpuset.cpus.effective"), quota=fp("cpu.max")),
                siblings={c:Path(f"/sys/devices/system/cpu/cpu{c}/topology/thread_siblings_list").read_text().strip()
                          for c in cpus}, kernel=list(os.uname())[:3],
                rustc=subprocess.check_output(["rustc","-vV"], text=True),
                build_ids={f:next(line.split()[-1] for line in subprocess.check_output(
                               ["readelf","-n", str(args.root/f)],text=True).splitlines() if "Build ID" in line)
                           for f in ("base-accept", "final1-accept")},
                jobs=jobs)
    args.out.mkdir()
    path = args.out / "plan.json"
    path.write_text(json.dumps(data,separators=(",",":")) + "\n")
    print("frozen", len(jobs), digest(path))

def run(args):
    plan = json.loads((args.out/"plan.json").read_text())
    assert digest(Path(__file__)) == plan["script_sha256"]
    assert all(digest(Path(p)) == sha for p,sha in plan["sha256"].items())
    assert fp("cpu.max") == plan["masks"]["quota"] and fp("cpuset.cpus.effective") == plan["masks"]["cgroup"]
    start = dict(time_ns=time.time_ns(),cgroup_cpu_stat=fp("cpu.stat"))
    (args.out/"start.json").write_text(json.dumps(start)+"\n")
    kept = ("operations", "operations_per_second", "total_cpu_ns_per_operation",
            "total_mean_cpu_cores", "client_sampled_peak", "latency", "read_latency",
            "write_latency", "maintenance_calls", "maintenance_completion_seconds",
            "read_operations", "write_operations", "transactions", "elapsed_seconds",
            "client_cpu_ns", "worker_cpu_ns", "process_cpu_wall_window_ns", "errors")
    with (args.out/"rounds.jsonl").open("x") as log:
        for j in plan["jobs"]:
            process = subprocess.run(j["cmd"],capture_output=True,check=True)
            report = json.loads(process.stdout)["result"]
            m, oracle = report["measurement"], report["oracle"]
            n = j["n"]
            assert oracle["passed"] and oracle["verified_keys"] == j["case"][3]
            assert m["operations"] == n and m["errors"] == 0
            assert report["warmup"]["operations"] == 32768
            assert len(m["workers"]) == j["case"][1]
            assert all(w["operations"] == n//j["case"][1] for w in m["workers"])
            wall = max(m["maintenance_completion_seconds"], *(w["elapsed_seconds"] for w in m["workers"]))
            assert wall > .001 and m["elapsed_seconds"] == wall
            assert m["maintenance_calls"] == 0
            role = "write_operations" if j["case"][0] == "changing_write" else "transactions"
            assert m[role] == n
            assert all(m["client_sampled_peak"][label] > 0 for label in ("rss_kib","pss_kib"))
            expected = n if j["observer"] == "latency" else 0
            assert m["latency"]["samples"] == expected
            for label in ("latency","read_latency","write_latency"):
                h = m[label]
                assert (h["p999_ns"] is not None) == (h["samples"] >= 100000)
            row = {k:v for k,v in j.items() if k != "cmd"}
            row.update({k:m[k] for k in kept}, oracle=oracle, warmup_operations=32768)
            print(json.dumps(row,separators=(",",":")),file=log,flush=True)
    (args.out/"end.json").write_text(json.dumps(dict(time_ns=time.time_ns(),cgroup_cpu_stat=fp("cpu.stat")))+"\n")

if __name__ == "__main__":
    arg = argparse.ArgumentParser()
    arg.add_argument("action", choices=("freeze","run"))
    arg.add_argument("root", type=Path, help="ELFs and existing native_panel.py")
    arg.add_argument("out", type=Path)
    arg.add_argument("--mask", default="10,12,14,16,18")
    a = arg.parse_args()
    (freeze if a.action == "freeze" else run)(a)
