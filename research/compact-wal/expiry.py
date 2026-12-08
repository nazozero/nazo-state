"""Run paired, verified TCP measurements on one real filesystem, including strict and ordered ACKs."""
import argparse
import csv
import importlib.util
import math
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import zlib

source = Path(__file__).resolve().parents[1] / "ordered-persistence" / "ttl" / "expiry_tcp.py"
spec = importlib.util.spec_from_file_location("expiry_tcp", source)
legacy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(legacy)
wire, answer, cpu = legacy.wire, legacy.answer, legacy.cpu


def server(exe, root, mode, compact_args):
    process = subprocess.Popen([exe, "127.0.0.1:0", "2", str(root), mode, *compact_args],
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    line = process.stdout.readline()
    if not line:
        raise RuntimeError(process.stderr.read().decode())
    port = int(line.strip().split(b":")[-1])
    sock = socket.create_connection(("127.0.0.1", port), 20)
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return process, sock


def journal(path, start):
    counts = [0] * 6
    with path.open("rb") as f:
        f.seek(start)
        while h := f.read(20):
            assert len(h) == 20
            n, inverted = int.from_bytes(h[:8], "little"), int.from_bytes(h[8:16], "little")
            assert inverted == (n ^ ((1 << 64) - 1))
            body = f.read(n)
            assert len(body) == n and zlib.crc32(body) == int.from_bytes(h[16:], "little")
            assert body[0] == 1
            counts[body[1]] += 1
    return counts


def measure(args, mode, work, depth, compact):
    keys = [f"key-{i}" for i in range(depth)]
    vals = [bytes([65 + i]) * args.size for i in range(depth)]
    # Identical absolute times in both arms; every finite deadline in "shorten" changes.
    anchor = args.anchor
    compact_args = args.compact_arg if compact else []
    with tempfile.TemporaryDirectory(dir=args.volume) as tmp:
        root = Path(tmp)
        path = root / "state.wal"
        p, sock = server(args.exe, root, mode, compact_args)
        try:
            with sock, sock.makefile("rb") as f:
                sock.sendall(b"".join(wire("SET", k, v) for k, v in zip(keys, vals)))
                assert [answer(f) for _ in keys] == [b"+OK"] * depth
                start_bytes = path.stat().st_size
                packets = []
                for b in range(args.batches):
                    if work == "persist" and b % 2:
                        commands = [wire("PERSIST", k) for k in keys]
                    elif work == "getex":
                        commands = [wire("GETEX", k, "PXAT", anchor - b) for k in keys]
                    else:
                        commands = [wire("PEXPIREAT", k, anchor - b) for k in keys]
                    packets.append(b"".join(commands))
                expected = vals if work == "getex" else [b":1"] * depth
                elapsed = []
                cb = cpu(p.pid)
                t = time.perf_counter_ns()
                for packet in packets:
                    tb = time.perf_counter_ns()
                    sock.sendall(packet)
                    replies = [answer(f) for _ in keys]
                    if replies != expected:
                        raise ValueError("unexpected command replies")
                    elapsed.append(time.perf_counter_ns() - tb)
                duration = time.perf_counter_ns() - t
                cpu_ns = cpu(p.pid) - cb
                sock.sendall(wire("NZSYNC"))
                assert answer(f) == b"+OK"
        finally:
            p.kill()
            p.wait()
        count = args.batches * depth
        tags = journal(path, start_bytes)
        expected_compact = (args.batches + 1) // 2 * depth if work == "persist" else count
        assert sum(tags) == count and tags[2] == (expected_compact if compact else 0), tags
        assert tags[5] == (count - expected_compact if compact else 0), tags
        after = path.stat().st_size
        # Stock/default configuration of the new reader must recover the exact data.
        p, sock = server(args.exe, root, "write", [])
        try:
            with sock, sock.makefile("rb") as f:
                for key, value in zip(keys, vals):
                    sock.sendall(wire("GET", key) + wire("PTTL", key))
                    assert answer(f) == value
                    ttl = int(answer(f)[1:])
                    if work == "persist" and args.batches % 2 == 0:
                        assert ttl == -1
                    else:
                        assert ttl > 0
        finally:
            p.kill()
            p.wait()
        return (count, (after-start_bytes), tags[0], tags[2], round(count*1e9/duration, 2),
                round(cpu_ns/count/1000, 3), round(sorted(elapsed)[math.ceil(.99*len(elapsed))-1]/1000, 2))


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("exe")
    ap.add_argument("volume")
    ap.add_argument("result")
    ap.add_argument("--size", type=int, default=16384)
    ap.add_argument("--rounds", type=int, default=4)
    ap.add_argument("--batches", type=int, default=128)
    ap.add_argument("--compact-arg", action="append")
    args = ap.parse_args()
    args.compact_arg = args.compact_arg or ["--compact-wal"]
    args.anchor = int(time.time()) * 1000 + 86400000
    args.exe = os.path.abspath(args.exe)
    with open(args.result, "w", newline="") as out:
        w = csv.writer(out)
        w.writerow("round mode work depth compact commands wal_bytes puts deadlines qps cpu_us batch_p99_us".split())
        for rep in range(args.rounds):
            for mode, depth in [("write", 1), ("write-group", 16), ("sync-group", 16),
                                ("write-published", 16)]:
                for work in ("shorten", "persist", "getex"):
                    for compact in ((False, True) if rep % 2 == 0 else (True, False)):
                        row = measure(args, mode, work, depth, compact)
                        w.writerow((rep+1, mode, work, depth, int(compact), *row))
                        out.flush()
