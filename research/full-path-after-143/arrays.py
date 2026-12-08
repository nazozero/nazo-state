"""Paired release TCP measurements. Validate every returned byte, including NIL and duplicates."""
import csv
import math
import socket
import subprocess
import sys
import time
from pathlib import Path


def frame(parts):
    return b"*%d\r\n" % len(parts) + b"".join(b"$%d\r\n" % len(x) + x + b"\r\n" for x in parts)


def pss(pid):
    return int(next(s for s in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
                    if s.startswith("Pss:")).split()[1])


def run(binary, cpu, reverse):
    server = subprocess.Popen(["taskset", "-c", cpu, binary, "127.0.0.1:0", "12"],
                              stdout=subprocess.PIPE)
    try:
        port = int(server.stdout.readline().strip().split(b":")[-1])
        with socket.create_connection(("127.0.0.1", port), 8) as s, s.makefile("rb", buffering=65536) as stream:
            s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            cases = [(8, 64, 16, 1200), (4, 16384, 1, 600), (8, 65536, 1, 200),
                     (2, 524288, 1, 160), (4, 16384, 4, 200)]
            for count, width, depth, steps in cases[::(-1 if reverse else 1)]:
                vals = [(bytes(range(i, i + 97)) * (width // 97 + 1))[:width] for i in range(count)]
                keys = [b"key-" + bytes([i]) for i in range(count)]
                s.sendall(b"".join(frame([b"SET", k, v]) for k, v in zip(keys, vals)))
                assert stream.read(5 * count) == b"+OK\r\n" * count
                wire = frame([b"MGET", *keys, b"missing", keys[-1]]) * depth
                reply = (b"*%d\r\n" % (count + 2) +
                         b"".join(b"$%d\r\n" % len(v) + v + b"\r\n" for v in vals) +
                         b"$-1\r\n" + b"$%d\r\n" % width + vals[-1] + b"\r\n") * depth

                def batch():
                    s.sendall(wire)
                    assert stream.read(len(reply)) == reply

                for _ in range(12):
                    batch()
                latency = []
                clock = (~server.pid << 3) | 2
                before = time.clock_gettime_ns(clock)
                start = time.perf_counter_ns()
                for _ in range(steps):
                    t = time.perf_counter_ns()
                    batch()
                    latency.append(time.perf_counter_ns() - t)
                wall = time.perf_counter_ns() - start
                cpu_used = time.clock_gettime_ns(clock) - before
                yield (count, width, depth, steps, steps * depth * 1e9 / wall, cpu_used / (steps * depth),
                       sorted(latency)[math.ceil(.99 * steps) - 1] / 1000, pss(server.pid))
    finally:
        server.kill()
        server.wait()


if __name__ == "__main__":
    base, candidate, cpu = sys.argv[1:]
    out = csv.writer(sys.stdout)
    out.writerow("round arm keys bytes pipe batches ops_s cpu_ns p99_us pss_kib".split())
    for r, order in enumerate(("AXB", "BXA", "XBA", "ABX", "BAX", "XAB")):
        for arm in order:
            for row in run(candidate if arm == "B" else base, cpu, r % 2):
                out.writerow((r, arm, *row))
            sys.stdout.flush()
