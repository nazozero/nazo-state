"""Validate accepted and rejected TCP writes, allocation counts, and cross-version recovery on Linux."""
import argparse
import hashlib
import itertools
import json
import math
import os
import socket
import struct
import sys
import tempfile
import time
from pathlib import Path

repo = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(repo / "crates/nazo-state-server/tests/linux"))
from write_contract import frame, reply, server


def cpu(pid):
    return sum(int(p.read_text().split()[0]) for p in Path(f"/proc/{pid}/task").glob("*/schedstat"))


def pss(pid):
    return int(next(line for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
                    if line.startswith("Pss:")).split()[1])


def measure(binary, other, mode, label, width, rounds, disk, shim):
    key = b"conditional"
    missing = b"absent"
    initial = b"x" * width
    selected = key if label != "xx-miss" else missing
    options = {"xx": (b"XX",), "xx-miss": (b"XX",), "nx": (b"NX",),
               "xx-ttl": (b"XX", b"PX", b"600000"), "blind": ()}[label]
    accepted = label not in ("nx", "xx-miss")
    depth = 1 if mode == "sync" or width >= 65536 else 8
    values = [b"a" * width, b"b" * width]
    batches = [frame(b"SET", selected, v, *options) * depth for v in values]
    response = (b"+OK\r\n" if accepted else b"$-1\r\n") * depth
    with tempfile.TemporaryDirectory(dir=disk) as tmp:
        folder = Path(tmp)
        counts = folder / "allocations"
        counts.write_bytes(bytes(16))
        env = dict(os.environ)
        if shim:
            env.update(LD_PRELOAD=str(shim), GETEX_COUNT_SIZE=str(width), GETEX_COUNT_FILE=str(counts))
        args = [] if mode == "memory" else [str(folder / "db"), mode]
        with server(binary, args, env) as (proc, addr), socket.create_connection(addr, timeout=30) as sock:
            os.sched_setaffinity(proc.pid, {args_cli.server_cpu})
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            with sock.makefile("rb") as stream:
                def call(*args):
                    sock.sendall(frame(*args))
                    return reply(stream)
                assert call(b"SET", key, initial, b"PX", b"600000") == b"+OK\r\n"
                for wire in batches:
                    sock.sendall(wire)
                    assert stream.read(len(response)) == response
                before = struct.unpack("=QQ", counts.read_bytes())
                used = cpu(proc.pid)
                started = time.perf_counter_ns()
                latency = []
                for i in range(rounds):
                    t = time.perf_counter_ns()
                    sock.sendall(batches[i % 2])
                    assert stream.read(len(response)) == response
                    latency.append(time.perf_counter_ns() - t)
                elapsed = time.perf_counter_ns() - started
                used = cpu(proc.pid) - used
                after = struct.unpack("=QQ", counts.read_bytes())
                last = values[(rounds - 1) % 2] if accepted else initial
                check_ttl = (not accepted or label == "xx-ttl")
                assert call(b"GET", key) == last and call(b"GET", missing) is None
                ttl = int(call(b"PTTL", key)[1:])
                assert (ttl > 0) if check_ttl else (ttl == -1)
                footprint = pss(proc.pid)
        if mode != "memory":
            with server(other, args) as (_, addr), socket.create_connection(addr, timeout=30) as sock:
                with sock.makefile("rb") as stream:
                    sock.sendall(frame(b"GET", key) + frame(b"PTTL", key) + frame(b"GET", missing))
                    assert reply(stream) == last
                    ttl = int(reply(stream)[1:])
                    assert (ttl > 0) if check_ttl else (ttl == -1)
                    assert reply(stream) is None
        latency.sort()
        return dict(ops=depth * rounds, depth=depth, ns=elapsed, cpu_ns=used,
                    p99_batch_ns=latency[math.ceil(.99 * len(latency)) - 1], pss_kib=footprint,
                    malloc=after[0]-before[0], realloc=after[1]-before[1], reopened=(mode != "memory"))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for field in ("baseline", "candidate", "disk", "output"):
        p.add_argument(field, type=Path)
    p.add_argument("--shim", type=Path)
    p.add_argument("--server-cpu", type=int, default=2)
    p.add_argument("--client-cpu", type=int, default=3)
    args_cli = p.parse_args()
    os.sched_setaffinity(0, {args_cli.client_cpu})
    arms = {"A": args_cli.baseline.resolve(), "B": args_cli.candidate.resolve()}
    digest = {k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in arms.items()}
    assert digest["A"] != digest["B"]
    with args_cli.output.open("x") as out:
        for r in range(2 if args_cli.shim else 6):
            for mode, label, width in itertools.chain(
                itertools.product(("write", "sync"), ("xx",), (31, 4096, 65536, 524288)),
                (("memory", "xx", 4096), ("write", "blind", 4096), ("write", "nx", 4096),
                 ("write", "xx-miss", 4096), ("write", "xx-ttl", 4096))):
                count = 16 if width == 524288 else 32 if args_cli.shim else (96 if mode == "sync" else
                        (160 if width >= 65536 else (350 if width == 4096 else 2048)))
                for arm in (("B", "A") if r % 2 else ("A", "B")):
                    result = measure(arms[arm], arms["A" if arm == "B" else "B"], mode, label,
                                     width, count, args_cli.disk, args_cli.shim)
                    print(json.dumps(dict(round=r, mode=mode, label=label, bytes=width, arm=arm,
                                          binary=digest[arm], **result)), file=out, flush=True)
