#!/usr/bin/env python3
"""20902 fixed-work TCP pairs for the frozen #76/#81 ELFs. See WIRE.md."""
import fcntl
from itertools import groupby
import json
import os
from pathlib import Path
import platform
import resource
import signal
import subprocess
import sys
import time

OUT = Path(os.environ["WIRE_OUT"]).resolve()
HARNESS = Path(os.environ["WIRE_HARNESS"]).resolve()
STOCK = Path(os.environ["WIRE_STOCK"]).resolve()
CLIENT = Path(os.environ["WIRE_CLIENT"]).resolve()
CPUS = os.environ.get("WIRE_CPUS", "7,8")
LOCK = "/tmp/nazo-state-round5-timing.lock"
SOURCES = {arm: Path(os.environ["WIRE_" + arm.upper() + "_SOURCE"]).resolve()
           for arm in ("baseline", "candidate")}
ELFS = {arm: Path(os.environ["WIRE_" + arm.upper() + "_BIN"]).resolve()
        for arm in SOURCES}
SHAS = {"baseline": "ce9613752e4dcde5eaca050302e612e53300a7e2",
        "candidate": "89df60b57653f0ac139e5770e752e524cf85a49d"}
sys.path[:0] = [str(STOCK), str(HARNESS / "acceptance")]
import memory_panel
memory_panel.CPUS = CPUS
sha = memory_panel.sha

def command(*args):
    return subprocess.check_output(args, text=True).strip()

def stat(path):
    p = Path(path)
    return p.read_text().strip() if p.exists() else None

def child_cpu():
    r = resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((r.ru_utime + r.ru_stime) * 1e9)

def jobs():
    for cell, workload in [("get64", "read"), ("set64", "changing_write")]:
        for rep in range(1, 7):
            passes = ["throughput", "latency"]
            for observer in (passes if rep % 2 else reversed(passes)):
                arms = list(SOURCES)
                if (rep + int(observer == "latency")) % 2 == 0:
                    arms.reverse()
                for arm in arms:
                    yield {"id": f"{cell}-{rep}-{observer}-{arm}", "cell": cell, "rep": rep,
                           "arm": arm, "pass_name": observer, "pipeline": 1, "workers": 1,
                           "batches_per_worker": 114688, "warmup_per_worker": 4096,
                           "command": ["taskset", "-c", CPUS, str(CLIENT), "--engine", "nazo-wire",
                                       "--server", str(ELFS[arm]), "--mode", "memory", "--workload", workload,
                                       "--keys", "8192", "--payload", "64", "--threads", "1", "--pipeline", "1",
                                       "--wire-arity", "0", "--pass", observer, "--seconds", "1", "--warmup",
                                       "0.35", "--fixed-batches", "114688", "--fixed-warmup-batches", "4096",
                                       "--seed", str(0x805100 + rep), "--directory", str(OUT / "run-data")]}

def plan():
    evidence = {}
    for arm, src in SOURCES.items():
        assert command("git", "-C", src, "rev-parse", "HEAD") == SHAS[arm]
        assert not command("git", "-C", src, "status", "--porcelain", "--untracked-files=no")
        evidence[arm] = {
            "sha": SHAS[arm], "tree": command("git", "-C", src, "rev-parse", "HEAD^{tree}"),
            "elf": str(ELFS[arm]), "elf_sha256": sha(ELFS[arm]), "source": str(src),
            "files": {p: sha(src / p) for p in ["Cargo.lock", "Cargo.toml", "src/lib.rs", "src/store.rs",
                                                "crates/nazo-state-server/Cargo.toml", "crates/nazo-state-server/src/resp.rs",
                                                "crates/nazo-state-server/src/main.rs"]}}
    assert set(map(int, CPUS.split(","))) <= os.sched_getaffinity(0)
    all_jobs = list(jobs())
    groups = {}
    for job in all_jobs[::2]:
        groups.setdefault((job["cell"], job["pass_name"]), []).append(job["arm"])
    assert len(all_jobs) == 48 and all(arms.count("baseline") == arms.count("candidate") == 3
                                        for arms in groups.values())
    harness_files = [HARNESS / "acceptance" / "verify.py", HARNESS / "acceptance" / "Cargo.lock",
                     HARNESS / "acceptance" / "Cargo.toml", *sorted((HARNESS/"acceptance"/"closed").glob("*.rs")),
                     *(STOCK / x for x in ["memory_panel.py", "patch_fixed.py", "patch_harness.py"])]
    return {"schema": "F-20902-wire-v1", "frozen_before_timing": True, "servers": evidence,
            "client_elf": str(CLIENT), "client_elf_sha256": sha(CLIENT), "driver_sha256": sha(Path(__file__)),
            "harness_inputs": {str(p): sha(p) for p in harness_files},
            "upstream_harness_scripts": "bbdb8121e89a28ead95422bfda134c0030f6f1a7",
            "cooperative_lock": LOCK, "lock_scope": "whole observer pair", "jobs": all_jobs,
            "environment": {"guest_affinity": sorted(os.sched_getaffinity(0)), "job_affinity": CPUS,
                            "uname": list(platform.uname()), "rust": command("rustc", "+1.100.0", "-Vv"),
                            "topology": subprocess.run(["lscpu", "-p=CPU,CORE,SOCKET,NODE"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout.strip(), "cpuinfo": stat("/proc/cpuinfo").splitlines()[:9],
                            "clk_tck": command("getconf", "CLK_TCK"), "cpu_max": stat("/sys/fs/cgroup/cpu.max"),
                            "memory_max": stat("/sys/fs/cgroup/memory.max"), "physical_exclusivity_unverified": True}}

def run_job(j, p, plan_hash, dst):
    raw = OUT / "raw"
    stdout, stderr = (raw / (j["id"] + ext) for ext in [".json", ".log"])
    row = j | {"plan_sha256": plan_hash, "client_elf_sha256": sha(CLIENT), "server_elf_sha256": sha(ELFS[j["arm"]])}
    try:
        assert row["client_elf_sha256"] == p["client_elf_sha256"]
        assert row["server_elf_sha256"] == p["servers"][j["arm"]]["elf_sha256"]
        t, cpu = time.monotonic_ns(), child_cpu()
        row["cgroup_cpu_before"] = stat("/sys/fs/cgroup/cpu.stat")
        with stdout.open("xb") as o, stderr.open("xb") as e:
            with subprocess.Popen(j["command"], stdout=o, stderr=e, start_new_session=True) as child:
                try:
                    code = child.wait(timeout=120)
                except BaseException:
                    os.killpg(child.pid, signal.SIGKILL)
                    child.wait()
                    raise
        row.update(lifecycle_cpu_ns=child_cpu()-cpu, lifecycle_wall_ns=time.monotonic_ns()-t,
                   cgroup_cpu_after=stat("/sys/fs/cgroup/cpu.stat"), returncode=code,
                   raw_sha256=sha(stdout), stderr_sha256=sha(stderr))
        if code:
            raise RuntimeError(f"exit {code}; see {stderr}")
        answer = json.loads(stdout.read_text())
        row.update(memory_panel.evaluate(answer, j))
        assert row["operations"] == 114688 and row["warmup_operations"] == 4096
        assert row["verified_keys"] == 8192
        assert [w["operations"] for w in answer["result"]["measurement"]["workers"]] == [114688]
        assert (row["read_commands"], row["write_commands"]) == ((114688, 0) if j["cell"] == "get64" else (0, 114688))
    except BaseException as err:
        row.update(correct=False, error=repr(err))
        raise
    finally:
        print(json.dumps(row, separators=(",", ":")), file=dst, flush=True)
    print(j["id"], round(row["wall_seconds"], 3), flush=True)

if __name__ == "__main__":
    receipt = plan()
    OUT.mkdir(exist_ok=True)
    fp = OUT / "plan.json"
    with fp.open("x") as dst:
        print(json.dumps(receipt, indent=2), file=dst)
    digest = sha(fp)
    (OUT / "raw").mkdir()
    (OUT / "run-data").mkdir()
    print("plan", digest, flush=True)
    with open(LOCK, "a") as lock, (OUT / "rounds.jsonl").open("x") as results:
        for _, pair in groupby(receipt["jobs"], lambda j: (j["cell"], j["rep"], j["pass_name"])):
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                for job in pair:
                    run_job(job, receipt, digest, results)
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
