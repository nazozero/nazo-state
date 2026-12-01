#!/usr/bin/env python3
"""One CPU for the server, common independent load clients, balanced paired runs."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

from panel75 import capture, compact, counters, LOCK, sha
from server_harness import server

ARMS = ("nazo", "redis", "valkey")
ORDERS = ((0, 1, 2), (1, 2, 0), (2, 0, 1))
CLOSED = (("read", 64), ("mix20", 64), ("read", 4096), ("pipe_get4", 64), ("ttl", 64))
OPEN = (("read", 64, 80000), ("read", 64, 160000), ("read", 64, 260000),
        ("read", 64, 340000), ("mix", 64, 160000), ("mix", 64, 260000),
        ("pipe", 64, 110000), ("pipe", 64, 240000), ("read", 4096, 160000))


def resource(pid):
    try:
        text = Path(f"/proc/{pid}/smaps_rollup").read_text()
        v = {l.split()[0]: int(l.split()[1]) for l in text.splitlines()
             if l.startswith(("Rss:", "Pss:"))}
        return v["Rss:"], v["Pss:"]
    except (FileNotFoundError, ProcessLookupError, IndexError, KeyError):
        return 0, 0


def open_load(args, arm, work, size, rate, duration, seed, addr, server_pid):
    command = [args.load, f"{addr[0]}:{addr[1]}", str(server_pid), work, str(size), str(rate),
               str(duration), str(args.producer), ",".join(map(str, args.cores)), str(seed)]
    peaks = [0, 0]
    before = [0, 0]
    last = [0, 0]
    with tempfile.TemporaryFile() as err, subprocess.Popen(command, stdout=subprocess.PIPE, stderr=err) as p:
        started = time.monotonic()
        while p.poll() is None:
            client, server_res = resource(p.pid), resource(server_pid)
            if client[0] and server_res[0]:
                last = [x + y for x, y in zip(client, server_res)]
                peaks = [max(a, b) for a, b in zip(peaks, last)]
                if not before[0]:
                    before = last[:]
            if time.monotonic() - started > max(duration / 1000 + 20, 30):
                p.kill()
                raise RuntimeError(f"timed out {arm} {work} {rate}")
            time.sleep(0.19)
        output = p.stdout.read()
        if p.returncode:
            err.seek(0)
            raise RuntimeError((arm, work, rate, err.read().decode(errors="replace")[-2000:]))
    row = json.loads(output)
    assert row["errors"] == 0 and row["oracle_keys"] == 8192
    assert row["offered"] == row["completed"] + row["dropped"] == rate * duration // 1000
    assert all(h["count"] == row["completed"] for h in row["latency_ns"])
    assert peaks[0] and peaks[1], (arm, work, rate)
    return row | {"peak_rss_kib": peaks[0], "peak_pss_kib": peaks[1],
                  "first_rss_kib": before[0], "first_pss_kib": before[1],
                  "last_rss_kib": last[0], "last_pss_kib": last[1]}


def main():
    p = argparse.ArgumentParser()
    for item in ("nazo", "redis", "valkey", "client", "load", "output"):
        p.add_argument("--" + item, type=lambda s: Path(s).resolve(), required=True)
    p.add_argument("--cores", type=lambda s: list(map(int, s.split(","))), required=True)
    p.add_argument("--server-core", type=int, required=True)
    p.add_argument("--producer", type=int, required=True)
    p.add_argument("--panel", choices=("closed", "open", "long"), required=True)
    p.add_argument("--short", action="store_true")
    p.add_argument("--smoke", action="store_true")
    args = p.parse_args()
    cores = args.cores + [args.server_core, args.producer]
    assert len(cores) == 6 and len(set(cores)) == 6 and set(cores) <= os.sched_getaffinity(0)
    case = {
        "closed": [(work, size, 0) for work, size in CLOSED],
        "open": list(OPEN),
        "long": [("mix", 64, 120000)],
    }[args.panel]
    if args.short:
        case = [x for x in case if x in (("read", 64, 0), ("pipe_get4", 64, 0),
            ("read", 64, 160000), ("read", 64, 260000), ("mix", 64, 160000)) or args.panel == "long"]
    if args.smoke:
        case = case[:1]
    manifest = {
        "kernel": platform.release(), "arch": platform.machine(), "available": sorted(os.sched_getaffinity(0)),
        "cores": args.cores, "server": args.server_core, "producer": args.producer,
        "siblings": {cpu: Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list").read_text().strip()
                     for cpu in cores},
        "quota": {str(path): path.read_text().strip() for path in map(Path, (
            "/sys/fs/cgroup/cpu/cpu.cfs_quota_us", "/sys/fs/cgroup/cpu/cpu.cfs_period_us",
            "/sys/fs/cgroup/cpu.max", "/proc/self/cgroup")) if path.exists()},
        "clock_ticks": os.sysconf("SC_CLK_TCK"),
        "hashes": {name: sha(getattr(args, name)) for name in ("nazo", "redis", "valkey", "client", "load")},
        "versions": {name: subprocess.check_output([getattr(args, name), "--version"], text=True).strip()
                     for name in ("redis", "valkey")},
        "cases": case, "arm_orders": ORDERS, "panel": args.panel, "key_count": 8192,
    }
    args.output.with_suffix(".manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    with args.output.open("x") as out, open(LOCK, "a") as lock:
        for rep, order in enumerate(ORDERS[:1] if args.smoke or args.panel == "long" else ORDERS):
            for work, size, rate in case[rep % len(case):] + case[:rep % len(case)]:
                fcntl.flock(lock, fcntl.LOCK_EX)
                for stride in ((0, 1) if rep % 2 == 0 else (1, 0)) if args.panel == "closed" and not args.smoke else (0,):
                    for index in order if stride == 0 else reversed(order):
                        arm = ARMS[index]
                        before = counters()["nr_throttled"]
                        with server(arm, getattr(args, arm), args.server_core) as (addr, proc):
                            if args.panel == "closed":
                                row, digest = capture(args.client, "redis", work, size, args.cores,
                                    1024 if args.smoke else 131072, stride, 0x756000 + rep,
                                    f"{addr[0]}:{addr[1]}", proc.pid)
                                data = compact(row, digest)
                            else:
                                ms = 30000 if args.panel == "long" else (300 if args.smoke else 1500)
                                data = open_load(args, arm, work, size, rate, ms, 0x756000 + rep, addr, proc.pid)
                        metadata = {"arm": arm, "work": work, "size": size, "rep": rep, "rate_jobs": rate,
                                    "stride": stride, "throttled": counters()["nr_throttled"] - before}
                        print(json.dumps(metadata | data, separators=(",", ":")), file=out, flush=True)
                        print(arm, work, size, rate, rep, stride, data.get("dropped", ""), flush=True)
                fcntl.flock(lock, fcntl.LOCK_UN)


if __name__ == "__main__":
    main()
