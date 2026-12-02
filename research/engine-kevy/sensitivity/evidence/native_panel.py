"""Fixed-work native acceptance subset. Save phase and role metrics, never raw HDR buckets."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import subprocess


def digest(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def closed(args, case, arm, repeat, observer):
    op, threads, size, keys = case
    exe = args.bin / ((args.base if arm == "kevy" else arm) + "-accept")
    engine = "kevy" if arm == "kevy" else "nazo"
    n = 1048576 if observer == "throughput" else 524288
    cmd = ["taskset", "-c", args.mask, str(exe), "--engine", engine, "--mode", "memory",
           "--workload", op, "--threads", str(threads), "--shards", "256",
           "--keys", str(keys), "--payload", str(size), "--fixed-batches", str(n // threads),
           "--fixed-warmup-batches", str(32768 // threads), "--warmup", "0.001", "--seconds", "0.001",
           "--ttl-ms", "600000", "--pass", observer, "--seed", str(918273 + repeat)]
    return dict(case=case, arm=arm, repeat=repeat, observer=observer, n=n, cmd=cmd)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("bin", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--base", default="base")
    p.add_argument("--arm", required=True)
    p.add_argument("--mask", default="10,12,14,16,18")
    p.add_argument("--mode", choices=["guard", "complete"], required=True)
    a = p.parse_args()
    cells = [("changing_write",1,64,8192), ("changing_write",4,4096,65536),
             ("mixed20",4,64,65536), ("mixed50",4,64,8192)]
    arms = [a.base, a.arm]
    if a.mode == "complete":
        arms += ["kevy"]
        cells += [("read",1,64,8192), ("read",4,64,65536), ("read",4,4096,8192),
                  ("miss",4,64,65536), ("ttl_read",4,64,8192), ("churn",4,64,8192),
                  ("tx2",4,64,8192)]
    orders = list(itertools.permutations(arms))
    jobs = [closed(a,cell,arm,r,ob) for cell in cells for r in range(6)
            for ob in ("throughput","latency") for arm in orders[r % len(orders)]]
    a.out.mkdir()
    manifest = {arm: digest(a.bin / ((a.base if arm == "kevy" else arm) + "-accept")) for arm in arms}
    plan = {"mode":a.mode, "source":digest(Path(__file__)), "elf_sha256":manifest,
            "platform":list(os.uname()),"affinity":sorted(os.sched_getaffinity(0)),
            "cpu_max":Path("/sys/fs/cgroup/cpu.max").read_text().strip(), "jobs":jobs}
    (a.out / "plan.json").write_text(json.dumps(plan, separators=(",",":")) + "\n")
    with (a.out / "rounds.jsonl").open("x") as log:
        for j in jobs:
            run = subprocess.run(j["cmd"], capture_output=True, check=True)
            report = json.loads(run.stdout)["result"]
            m, oracle = report["measurement"], report["oracle"]
            assert m["operations"] == j["n"] and oracle["passed"] and m["errors"] == 0
            assert report["warmup"]["operations"] == 32768
            measured_wall = max(m["maintenance_completion_seconds"], *(w["elapsed_seconds"] for w in m["workers"]))
            assert measured_wall > .001 and m["elapsed_seconds"] == measured_wall
            row = {k:v for k,v in j.items() if k != "cmd"}
            row.update({k:m[k] for k in ("operations_per_second","total_cpu_ns_per_operation",
                        "client_sampled_peak","latency","read_latency","write_latency","maintenance_calls",
                        "maintenance_completion_seconds","read_operations","write_operations","elapsed_seconds")})
            row["oracle"] = oracle
            print(json.dumps(row,separators=(",",":")),file=log,flush=True)


if __name__ == "__main__":
    main()
