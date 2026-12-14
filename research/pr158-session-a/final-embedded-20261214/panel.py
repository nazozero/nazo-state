#!/usr/bin/env python3
"""Frozen embedded-only acceptance. All windows and adverse pairs are retained."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import signal
import subprocess
import threading
import time


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def memory(pid):
    return {s.split(":")[0]: int(s.split()[1])
            for s in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
            if s.startswith(("Rss:", "Pss:", "Pss_Anon:", "Pss_File:"))}


def cpu(pid):
    return time.clock_gettime_ns((-pid - 1) * 8 + 2)


def cells():
    native = [("native", op, n, 64, 262144) for op in ("varset", "set", "get", "mix", "mget") for n in (1, 4)]
    native += [("native", op, 4, 4096, 131072) for op in ("varset", "set", "get", "mix")]
    native += [("native", op, 4, 16384, 32768) for op in ("get", "varset")]
    owners = [("owners", op, n, 64, 16384) for op in ("insert", "getdel") for n in (1, 4)]
    short = [(s, op, n, 64, 32768) for s in ("commands", "request") for op in ("get", "set", "mixed20") for n in (1, 4)]
    large = [("commands", "set", n, size, batches) for size, batches in ((4096, 12288), (16384, 4096)) for n in (1, 4)]
    large += [("request", "get", n, 4096, 12288) for n in (1, 4)]
    life = [("life", op, n, 0, 2048 if op == "retain" else 4096) for n in (1, 4) for op in ("open", "ping", "retain")]
    return native + owners + short + large + life


def make_plan(root, cpus):
    rng = random.Random(15853142026)
    groups = cells()
    rows = []
    for r in range(6):
        if r % 2 == 0:
            order = {c: rng.sample(["main", "pr", "self", "candidate"] if c[0] in ("native", "owners")
                                   else ["pr", "self", "candidate"], 4 if c[0] in ("native", "owners") else 3)
                     for c in groups}
        for c in rng.sample(groups, len(groups)):
            for arm in order[c] if r % 2 == 0 else reversed(order[c]):
                rows.append({"round": r, "arm": arm, "cell": dict(zip(("surface", "op", "n", "size", "batches"), c))})
    builds = {arm: json.loads((root / arm / "receipt.json").read_text()) for arm in ("main", "pr", "candidate")}
    for arm, receipt in builds.items():
        for name, driver in receipt["drivers"].items():
            assert sha(root / arm / name) == driver["sha256"], (arm, name)
    return {"schema": "a-h54-embedded-long-v1", "seed": 15853142026, "cpus": cpus, "rows": rows, "builds": builds,
            "same_binary_control": "self uses the exact pr executable", "host": {"uname": list(os.uname()),
            "cpuinfo": Path("/proc/cpuinfo").read_text(), "meminfo": Path("/proc/meminfo").read_text()},
            "controller_sha256": sha(__file__), "selection": "all rounds retained; paired ratios, signs and A/A reported; no noise subtraction"}


def window(root, out, cpus, row, owned, owned_lock):
    c = row["cell"]
    arm = "pr" if row["arm"] == "self" else row["arm"]
    surface, op, n, size, batches = (c[x] for x in ("surface", "op", "n", "size", "batches"))
    name = surface if surface in ("native", "owners", "life") else "sessions"
    cmd = [str(root / arm / name), "commands" if surface == "life" else surface, op]
    if name in ("sessions", "life"):
        cmd += ["default"]
    cmd += list(map(str, (n, size, batches)))
    env = dict(os.environ, A_CPUS=",".join(map(str, cpus)))
    with (out / f"error-{row['index']:04}.log").open("w") as err:
        with owned_lock:
            p = subprocess.Popen(["taskset", "-c", ",".join(map(str, cpus)), *cmd],
                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err, text=True, env=env)
            owned.add(p.pid)
        try:
            assert p.stdout.readline().strip() == "ready", cmd
            warm = memory(p.pid)
            start = cpu(p.pid)
            p.stdin.write("go\n"); p.stdin.flush()
            elapsed = int(p.stdout.readline())
            used = cpu(p.pid) - start
            after = memory(p.pid)
            tail = p.communicate("verify\n", timeout=25)[0]
            assert p.returncode == 0, (cmd, p.returncode)
            p50, p95, p99, p999, wait, slices = map(int, tail.split())
            assert 0 < p50 <= p95 <= p99 <= p999
            work = n * batches * 16
            return dict(row, complete=True, work=work, elapsed_ns=elapsed, qps=work * 1e9 / elapsed,
                        cpu_ns_per_op=used / work, p50_ns=p50, p95_ns=p95, p99_ns=p99, p999_ns=p999,
                        memory_kib=after, warm_memory_kib=warm, runqueue_ns=wait, timeslices=slices)
        finally:
            if p.poll() is None:
                p.kill(); p.wait()
            owned.discard(p.pid)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("binaries", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--smoke", action="store_true")
    args = p.parse_args()
    root, out = args.binaries.resolve(), args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    available = sorted(os.sched_getaffinity(0))
    assert len(available) >= 5
    cpus = available[:4]
    plan = make_plan(root, cpus)
    (out / "plan.json").write_text(json.dumps(plan, indent=2) + "\n")
    os.sched_setaffinity(0, {available[-1]})
    owned, stop, foreign = {os.getpid()}, threading.Event(), []
    owned_lock = threading.Lock()

    def observer():
        while not stop.is_set():
            for path in Path("/proc").glob("[0-9]*/comm"):
                try:
                    name = path.read_text().strip()
                    pid = int(path.parent.name)
                    with owned_lock:
                        if name in ("rustc", "cargo", "native", "owners", "sessions", "life") and pid not in owned:
                            foreign.append({"time": time.time(), "pid": pid, "name": name})
                except (OSError, ValueError):
                    pass
            stop.wait(0.2)

    def timeout(*_):
        raise TimeoutError("embedded window exceeded 55 seconds")

    signal.signal(signal.SIGALRM, timeout)
    monitor = threading.Thread(target=observer)
    monitor.start()
    started = time.time()
    try:
        rows = plan["rows"]
        if args.smoke:
            rows = [{"round": 0, "arm": arm, "cell": dict(zip(("surface", "op", "n", "size", "batches"), c))}
                    for c in [("native", "varset", 4, 64, 32), ("owners", "insert", 4, 64, 32),
                              ("owners", "getdel", 4, 64, 32), ("commands", "set", 4, 64, 32),
                              ("request", "get", 1, 64, 32), ("life", "ping", 4, 0, 32)]
                    for arm in (["main", "pr", "candidate"] if c[0] in ("native", "owners") else ["pr", "candidate"])]
        with (out / "raw.jsonl").open("w") as log:
            for index, row in enumerate(rows):
                signal.alarm(55)
                try:
                    result = window(root, out, cpus, dict(row, index=index), owned, owned_lock)
                except BaseException as e:
                    log.write(json.dumps(dict(row, index=index, complete=False, error=repr(e))) + "\n"); log.flush()
                    raise
                finally:
                    signal.alarm(0)
                log.write(json.dumps(result) + "\n"); log.flush()
                if index % 48 == 0:
                    print(index + 1, "/", len(rows), "windows", flush=True)
    finally:
        stop.set(); monitor.join()
        (out / "isolation.json").write_text(json.dumps({"started": started, "finished": time.time(),
            "foreign": foreign, "passed": not foreign,
            "scope": "visible processes; all owned compilers/linkers were awaited before measurement"}, indent=2) + "\n")
    assert not foreign, "foreign compiler or measurement recorded; preserve raw data without accepting isolation"


if __name__ == "__main__":
    main()
