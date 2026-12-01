#!/usr/bin/env python3
"""One-connection synchronous ACK comparison and restart oracle."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import tempfile
import time

from check76 import client, rss_pss
from panel75 import LOCK, sha
from server_harness import server

ENGINES = ("nazo", "redis", "valkey")
KEYS = 128
N = 1024


def ticks(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def run(arm, binary, core, use):
    with tempfile.TemporaryDirectory(prefix="nazo75-service-sync-") as root:
        with server(arm, binary, core, directory=root, sync=True) as (addr, process), client(addr) as cl:
            payload = lambda i: i.to_bytes(8, "little") + b"Q" * 56
            key = lambda i: b"binary-\x00" + (i % KEYS).to_bytes(2, "big")
            for i in range(KEYS):
                assert cl.set(key(i), payload(i))
            a = ticks(process.pid)
            q0 = time.process_time_ns()
            now = time.monotonic_ns()
            samples = []
            for i in range(KEYS, KEYS + N):
                before = time.monotonic_ns()
                assert cl.set(key(i), payload(i))
                samples.append(time.monotonic_ns() - before)
            elapsed = time.monotonic_ns() - now
            ccpu = time.process_time_ns() - q0
            scpu = (ticks(process.pid) - a) * 1_000_000_000 // os.sysconf("SC_CLK_TCK")
            sa = rss_pss(process.pid)
            ca = rss_pss(os.getpid())
            process.kill()
            process.wait(timeout=8)
        with server(arm, binary, core, directory=root, sync=True) as (addr, _), client(addr) as cl:
            for i in range(N, N + KEYS):
                assert cl.get(key(i)) == payload(i)
        samples.sort()
        return {"n": N, "ops_s": N * 1e9 / elapsed, "total_cpu_ns_op": (ccpu + scpu) / N,
                "server_cpu_ns_op": scpu / N, "rss_kib": ca["Rss"] + sa["Rss"], "pss_kib": ca["Pss"] + sa["Pss"],
                "p95_ns": samples[(95 * N + 99) // 100 - 1], "p99_ns": samples[(99 * N + 99) // 100 - 1],
                "p999_ns": None, "reopened_verified_keys": KEYS, "art_sha": sha(binary), "f_type": use}


def main():
    p = argparse.ArgumentParser()
    for name in (*ENGINES, "output"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--core", type=int, required=True)
    args = p.parse_args()
    use = os.statvfs(tempfile.gettempdir()).f_fsid
    with args.output.open("x") as f, open(LOCK, "a") as lock:
        for rep in range(3):
            fcntl.flock(lock, fcntl.LOCK_EX)
            for arm in ENGINES[rep:] + ENGINES[:rep]:
                row = {"arm": arm, "rep": rep} | run(arm, getattr(args, arm), args.core, use)
                print(json.dumps(row, separators=(",", ":")), file=f, flush=True)
                print(arm, rep, round(row["ops_s"]), flush=True)
            fcntl.flock(lock, fcntl.LOCK_UN)


if __name__ == "__main__":
    main()
