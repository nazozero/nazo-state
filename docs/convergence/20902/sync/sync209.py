#!/usr/bin/env python3
"""Closed-loop, fixed-work ext4 Sync comparison for the two frozen #81 revisions."""
import argparse
import contextlib
import ctypes
import datetime
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import signal
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import time
import zlib

BASE = "ce9613752e4dcde5eaca050302e612e53300a7e2"
CANDIDATE = "89df60b57653f0ac139e5770e752e524cf85a49d"
KEY = b"f209\x00k\xff"
TRAILER = bytes(range(56))
OK = b"+OK\r\n"
LOCK = "/tmp/nazo-state-round5-timing.lock"


def value(sequence):
    return sequence.to_bytes(8, "little") + TRAILER


def request(*args):
    return b"*%d\r\n" % len(args) + b"".join(
        b"$%d\r\n" % len(arg) + arg + b"\r\n" for arg in args)


def exact_reply(sock, command, expected):
    sock.sendall(command)
    reply = sock.recv(len(expected))
    while reply and len(reply) < len(expected):
        remaining = sock.recv(len(expected) - len(reply))
        if not remaining:
            break
        reply += remaining
    if reply != expected:
        raise ValueError(f"unexpected response {reply!r}, expected {expected!r}")


def get_final(sock, n):
    exact_reply(sock, request(b"GET", KEY), b"$64\r\n" + value(n) + b"\r\n")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def memory(pid):
    values = {}
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
        if line.startswith(("Rss:", "Pss:")):
            name, kb, unit = line.split()
            if unit != "kB":
                raise ValueError(line)
            values[name[:-1].lower() + "_kib"] = int(kb)
    if len(values) != 2:
        raise ValueError(f"missing memory for {pid}")
    return values


def server_clock(pid):
    clock = ctypes.c_int()
    result = ctypes.CDLL(None).clock_getcpuclockid(pid, ctypes.byref(clock))
    if result:
        raise OSError(result, os.strerror(result))
    return lambda: time.clock_gettime_ns(clock.value)


def server_sched(pid):
    return list(map(int, Path(f"/proc/{pid}/schedstat").read_text().split()))


@contextlib.contextmanager
def server(binary, state, cpu):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    proc = subprocess.Popen([binary, f"127.0.0.1:{port}", "1", str(state)],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            preexec_fn=lambda: os.sched_setaffinity(0, {cpu}))
    try:
        deadline = time.monotonic() + 20
        while True:
            if proc.poll() is not None:
                raise RuntimeError(f"server exited {proc.communicate()!r}")
            try:
                conn = socket.create_connection(("127.0.0.1", port), timeout=10)
                break
            except ConnectionRefusedError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.01)
        with conn:
            conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            yield proc, conn
    finally:
        if proc.poll() is None:
            proc.terminate()
        stdout, stderr = proc.communicate(timeout=15)
        if stdout != f"127.0.0.1:{port}\n".encode() or stderr or proc.returncode != -signal.SIGTERM:
            raise RuntimeError(f"server status {proc.returncode}, output {stdout!r} {stderr!r}")


def wal_audit(path, n):
    data = path.read_bytes()
    if data[:8] != b"NZSTATE1":
        raise ValueError("invalid WAL magic")
    offset = 8
    for seq in range(n + 1):
        size, complement, crc = struct.unpack_from("<QQI", data, offset)
        if complement != (size ^ 0xffffffffffffffff):
            raise ValueError("invalid WAL size complement")
        offset += 20
        payload = data[offset:offset + size]
        # Postcard one-operation list, Put discriminant zero, key, value, no TTL.
        expected = b"\x01\x00" + bytes([len(KEY)]) + KEY + b"\x40" + value(seq) + b"\x00"
        if payload != expected or zlib.crc32(payload) != crc:
            raise ValueError(f"incorrect frame {seq} ({payload.hex()})")
        offset += size
    if offset != len(data):
        raise ValueError("unexpected trailing/missing WAL bytes")
    return {"frames": n + 1, "bytes": len(data), "sha256": sha(data)}


def row(args):
    os.sched_setaffinity(0, {args.client_cpu})
    n = args.operations
    commands = [request(b"SET", KEY, value(seq)) for seq in range(1, n + 1)]
    samples = [0] * n
    with tempfile.TemporaryDirectory(prefix="f209-sync-", dir=args.data_root) as state_dir:
        state = Path(state_dir)
        binary = str(Path(getattr(args, args.arm)).resolve())
        with server(binary, state, args.server_cpu) as (proc, conn):
            exact_reply(conn, request(b"SET", KEY, value(0)), OK)
            get_final(conn, 0)
            srvtime = server_clock(proc.pid)
            sc0 = server_sched(proc.pid)
            cpu0 = srvtime()
            client0 = time.process_time_ns()
            start = time.perf_counter_ns()
            for index, command in enumerate(commands):
                before = time.perf_counter_ns()
                exact_reply(conn, command, OK)
                samples[index] = time.perf_counter_ns() - before
            elapsed = time.perf_counter_ns() - start
            client_cpu = time.process_time_ns() - client0
            server_cpu = srvtime() - cpu0
            sc1 = server_sched(proc.pid)
            server_mem = memory(proc.pid)
            client_mem = memory(os.getpid())
            get_final(conn, n)
        wal = wal_audit(state / "state.wal", n)
        with server(binary, state, args.server_cpu) as (_, conn):
            get_final(conn, n)
        if sha((state / "state.wal").read_bytes()) != wal["sha256"]:
            raise ValueError("WAL changed on reopen")
    name = f"{args.mode}-{args.pair:02d}-{args.arm}"
    samples_path = Path(args.out, name + "-nanoseconds.txt")
    with samples_path.open("x") as f:
        f.writelines(f"{x}\n" for x in samples)
    samples.sort()
    def quantile(p):
        return samples[math.ceil(p * n) - 1]
    result = {
        "mode": args.mode, "pair": args.pair, "arm": args.arm,
        "sha": {"baseline": BASE, "candidate": CANDIDATE}[args.arm],
        "completed_utc": utc(), "server_cpu": args.server_cpu, "client_cpu": args.client_cpu,
        "operations": n, "wall_ns": elapsed, "server_cpu_ns": server_cpu,
        "client_cpu_ns": client_cpu, "server_sched_delta": [b - a for a, b in zip(sc0, sc1)],
        "server_end": server_mem, "client_end": client_mem,
        "ops_per_sec": n * 1e9 / elapsed, "server_cpu_ns_per_op": server_cpu / n,
        "client_cpu_ns_per_op": client_cpu / n, "total_cpu_ns_per_op": (client_cpu + server_cpu) / n,
        "p50_ns": quantile(0.50), "p95_ns": quantile(0.95), "p99_ns": quantile(0.99),
        "p999_ns": quantile(0.999) if n >= 100000 else None, "max_ns": samples[-1],
        "acknowledged": n, "seed_roundtrip": True, "live_readback": True, "reopened_readback": True,
        "seed_and_sequence_crc_wal": wal, "ledger": samples_path.name,
        "ledger_sha256": sha(samples_path.read_bytes()),
        "server_elf_sha256": sha(Path(binary).read_bytes())}
    with Path(args.out, name + ".json").open("x") as f:
        json.dump(result, f, indent=2)
        f.write("\n")
    print(name, round(result["ops_per_sec"]), wal, flush=True)


def study(args):
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    fs = subprocess.check_output(["findmnt", "-n", "-o", "TARGET,SOURCE,FSTYPE,OPTIONS",
                                  "-T", args.data_root], text=True).strip()
    if "ext4" not in fs.split():
        raise ValueError(f"ext4 required, found {fs}")
    repeats = 1 if args.mode == "smoke" else 6
    schedule = [["baseline", "candidate"] if i % 2 == 0 else ["candidate", "baseline"]
                for i in range(repeats)]
    plan = {"method": "two release ELFs, one inline Sync connection, one outstanding SET, changing 64B",
            "argv": sys.argv, "started_utc": utc(), "filesystem": fs, "kernel": platform.release(),
            "platform": platform.machine(), "python": sys.version, "cpu_allowlist": sorted(os.sched_getaffinity(0)),
            "client_cpu": args.client_cpu, "server_cpu": args.server_cpu, "source": [BASE, CANDIDATE],
            "data_root": str(Path(args.data_root).resolve()), "mode": args.mode, "pairs": schedule,
            "per_arm_n": args.operations, "lock": args.lock, "driver_sha256": sha(Path(__file__).read_bytes()),
            "elf_sha256": {arm: sha(Path(getattr(args, arm)).read_bytes()) for arm in schedule[0]},
            "free_bytes_before": os.statvfs(args.data_root).f_bavail * os.statvfs(args.data_root).f_frsize}
    with (out / f"{args.mode}-plan.json").open("x") as f:
        json.dump(plan, f, indent=2)
        f.write("\n")
    for pair, order in enumerate(schedule, start=1):
        with open(args.lock, "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            for arm in order:
                subprocess.run([sys.executable, *sys.argv, "--pair", str(pair), "--arm", arm], check=True)
    if args.mode == "formal":
        summary = {}
        for metric in ("ops_per_sec", "server_cpu_ns_per_op", "client_cpu_ns_per_op", "total_cpu_ns_per_op",
                       "server_end.rss_kib", "server_end.pss_kib", "client_end.rss_kib", "client_end.pss_kib",
                       "p50_ns", "p95_ns", "p99_ns"):
            ratios = []
            for pair in range(1, repeats + 1):
                observed = {}
                for arm in ("baseline", "candidate"):
                    data = json.loads((out / f"formal-{pair:02d}-{arm}.json").read_text())
                    for key in metric.split("."):
                        data = data[key]
                    observed[arm] = data
                ratios.append(observed["candidate"] / observed["baseline"])
            summary[metric] = {"paired": ratios, "median": statistics.median(ratios),
                               "min": min(ratios), "max": max(ratios)}
        with (out / "summary.json").open("x") as f:
            json.dump(summary, f, indent=2)
            f.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["smoke", "formal"])
    for arg in ("baseline", "candidate", "data-root", "out"):
        parser.add_argument("--" + arg, required=True)
    parser.add_argument("--operations", required=True, type=int)
    parser.add_argument("--server-cpu", default=7, type=int)
    parser.add_argument("--client-cpu", default=8, type=int)
    parser.add_argument("--lock", default=LOCK)
    parser.add_argument("--arm", choices=["baseline", "candidate"])
    parser.add_argument("--pair", type=int)
    options = parser.parse_args()
    if options.arm is None:
        study(options)
    else:
        row(options)
