#!/usr/bin/env python3
"""Process-crash (not power-loss) recovery, freshly seeded independent paired images."""
import argparse
import ctypes
import hashlib
import json
import os
import pathlib
import selectors
import signal
import subprocess
import tempfile
import time
from contextlib import contextmanager


def expected(index):
    mask = 2**64 - 1
    stream = bytearray()
    for j in range(8):
        v = 0xf055 << (j + 1)
        x = ((index * 0x9e3779b97f4a7c15) ^ v ^ (j * 0xbf58476d1ce4e5b9)) & mask
        stream.extend(x.to_bytes(8, "big"))
    return bytes(stream)


def read_reply(p):
    with selectors.DefaultSelector() as sel:
        sel.register(p.stdout, selectors.EVENT_READ)
        if not sel.select(90):
            raise TimeoutError("service failed to respond within 90 seconds")
    line = p.stdout.readline()
    if not line:
        raise RuntimeError(f"service ended before response, exit {p.poll()}")
    return json.loads(line)


@contextmanager
def child(cmd):
    p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        yield p
    finally:
        if p.poll() is None:
            p.kill()
        p.wait()
        p.stdout.close()
        p.stdin.close()


def process_cpu_ns(pid):
    clock_id = ctypes.c_int()
    libc = ctypes.CDLL(None)
    error = libc.clock_getcpuclockid(pid, ctypes.byref(clock_id))
    if error:
        raise OSError(error, os.strerror(error))
    return time.clock_gettime_ns(clock_id.value)


def memory(pid):
    d = {}
    for f in ["smaps_rollup", "status"]:
        for line in pathlib.Path(f"/proc/{pid}/{f}").read_text().splitlines():
            field, _, value = line.partition(":")
            if field in {"Rss", "Pss", "VmHWM"}:
                d[field + "_kib"] = int(value.split()[0])
    return d


def run(args, engine, history, compact, rep):
    with tempfile.TemporaryDirectory(prefix="restart-", dir=args.store) as path:
        tail = [engine, path, str(args.keys), str(history), str(compact).lower()]
        with child([args.binary, "seed", *tail, "0"]) as writer:
            seed = read_reply(writer)
            if seed["ack"] != "complete":
                raise RuntimeError("missing ACK")
            writer.kill()
            assert writer.wait() == -signal.SIGKILL
            dead_ns = time.monotonic_ns()
            if time.time_ns() // 1_000_000 >= seed["short_ms"]:
                raise RuntimeError("short TTL did not expire while process was dead")
        until = (seed["short_ms"] + 25) * 1_000_000 - time.time_ns()
        if until > 0:
            time.sleep(until / 1e9)
        idx = ((rep * 13) % (args.keys // 8)) * 8 + 3
        wanted = expected(idx)
        cmd = [args.binary, "serve", *tail, str(seed["long_ms"])]
        before_ns = time.monotonic_ns()
        with child(cmd) as srv:
            srv.stdin.write(f"GET {idx}\n".encode())
            srv.stdin.flush()
            reply = read_reply(srv)
            if bytes(reply.pop("reply")) != wanted:
                raise RuntimeError("incorrect service response")
            end_ns = time.monotonic_ns()
            ram = memory(srv.pid)
            cpu_ns = process_cpu_ns(srv.pid)
            srv.stdin.close()
            assert srv.wait() == 0
        return {"rep": rep, "engine": engine, "keys":args.keys,"history_rounds":history,
                "compact":compact, "query_key":idx, "spawn_to_verified_reply_ns":end_ns-before_ns,
                "outage_ns":end_ns-dead_ns,"intentional_ttl_wait_ns":before_ns-dead_ns,
                "process_cpu_to_reply_sample_ns":cpu_ns, **ram, **seed, **reply}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("binary"); p.add_argument("store"); p.add_argument("out")
    p.add_argument("--keys", default=512, type=int); p.add_argument("--pairs", default=4,type=int)
    p.add_argument("--history",default=32,type=int)
    args = p.parse_args()
    binary = pathlib.Path(args.binary).resolve()
    args.binary = str(binary)
    affinity = sorted(os.sched_getaffinity(0))
    assert args.keys >= 8 and args.keys % 8 == 0 and args.pairs > 0 and args.history > 0
    root = pathlib.Path(args.store); root.mkdir(parents=True, exist_ok=True)
    meta = {"binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),
            "affinity":affinity, "uname":list(os.uname()), "clock_ticks":os.sysconf("SC_CLK_TCK"),
            "mount":subprocess.check_output(["findmnt","-n","-o","SOURCE,FSTYPE,TARGET","-T",str(root)],text=True).strip(),
            "cache":"same-machine warm page cache, no cache eviction","shards":16, "keys":args.keys,
            "value_bytes":64, "pairs":args.pairs, "history_rounds":args.history,
            "clk":"parent CLOCK_MONOTONIC", "cpu":"process CPU at response before destructor, no cost subtraction"}
    with open(args.out, "x") as out:
        print(json.dumps({"environment":meta}),file=out,flush=True)
        for rep in range(args.pairs):
            arms = [(0,False),(args.history,False),(args.history,True)]
            arms = arms[rep%3:] + arms[:rep%3]
            for pos, (history, compact) in enumerate(arms):
                engines = ["nazo","kevy"] if (rep + int(history > 0) + int(compact))%2 == 0 else ["kevy","nazo"]
                for engine in engines:
                    row = run(args,engine,history,compact,rep)
                    print(json.dumps(row,separators=(",",":")),file=out,flush=True)


if __name__ == "__main__":
    main()
