"""Paired native bounded-write screen using the unmodified #85 consumer."""
import argparse
import hashlib
import importlib.util
import itertools
import json
import os
import platform
from pathlib import Path


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def quantiles(bins, count):
    result = []
    for per_mille in (950, 990, 999):
        target = (count * per_mille + 999) // 1000
        running = 0
        for value, frequency in bins:
            running += frequency
            if running >= target:
                result.append(value)
                break
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("tools", type=Path)
    parser.add_argument("executables", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--worker", type=int, required=True)
    parser.add_argument("--watcher", type=int, required=True)
    parser.add_argument("--candidate", default="route")
    args = parser.parse_args()
    spec = importlib.util.spec_from_file_location("f_panel", args.tools / "panel.py")
    panel = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(panel)
    jobs = []
    for op, arity in itertools.product(("replace", "delete"), (2, 64)):
        for rep in range(6):
            for observer, count in (("throughput", 131072), ("latency", 131072), ("allocation", 8192)):
                arms = ["base", args.candidate] if rep % 2 == 0 else [args.candidate, "base"]
                for arm in arms:
                    exe = args.executables / (arm + ("-count" if observer == "allocation" else "-common"))
                    jobs.append(dict(id=f"{op}-{arity}-{rep}-{observer}-{arm}", arm=arm, op=op,
                                     arity=arity, rep=rep, observer=observer, work=count,
                                     command=["taskset", "-c", str(args.worker), str(exe), op,
                                              str(arity), str(count), observer, "dynamic"]))
    args.output.mkdir()
    cpus = sorted(os.sched_getaffinity(0))
    assert {args.worker, args.watcher} <= set(cpus) and args.worker != args.watcher
    os.sched_setaffinity(0, {args.watcher})
    elfs = {j["command"][3] for j in jobs}
    plan = {"jobs": jobs, "executor": digest(Path(__file__)), "tool": digest(args.tools / "panel.py"),
            "driver": digest(args.tools / "native.rs"), "elfs": {e: digest(Path(e)) for e in sorted(elfs)},
            "platform": platform.platform(), "affinity": cpus, "watcher": args.watcher,
            "cpu_max": Path("/sys/fs/cgroup/cpu.max").read_text().strip()}
    (args.output / "plan.json").write_text(json.dumps(plan, separators=(",", ":")) + "\n")
    with (args.output / "rounds.jsonl").open("x") as log:
        for job in jobs:
            row = panel.child(job)
            bins = row.pop("bins")
            samples = row.pop("memory_samples")
            if bins:
                row["tail_ns"] = quantiles(bins, job["work"])
            if samples:
                row["rss_pss_kib"] = list(map(max, zip(*samples)))
            print(json.dumps({"id": job["id"], **row}, separators=(",", ":")), file=log, flush=True)


if __name__ == "__main__":
    main()
