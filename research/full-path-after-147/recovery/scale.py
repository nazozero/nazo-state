"""High-cardinality cancellation and exact wall-stamp checks for ordinary WAL."""
import csv
import os
from pathlib import Path
import random
import socket
import statistics
import sys
import tempfile
import time

from measure import active, expect_get, field, frame, port, put, renew, sized, start, uint, wire


def time_wire(sec, ns=0):
    return uint(sec) + uint(ns)


def deadline(key, sec, ns=0):
    return b"\x02" + sized(key) + time_wire(sec, ns)


def timed_field(key, at, data, sec, ns=0):
    return b"\x04" + sized(key) + uint(at) + time_wire(sec, ns) + sized(data)


def write_ops(f, operations):
    group = []
    for op in operations:
        group.append(op)
        if len(group) == 256:
            f.write(frame(*group))
            group.clear()
    if group:
        f.write(frame(*group))


def key(i):
    return i.to_bytes(8, "little")


def value(i):
    return key(i) * 16


def population(path, shape, n):
    dead = 1600000000
    with (path / "state.wal").open("wb") as f:
        f.write(b"NZSTATE1")
        write_ops(f, (put(key(i), value(i), dead) for i in range(n)))
        write_ops(f, (renew(key(i), len(value(i))) for i in range(n)))
        if shape != "all_live":
            f.write(frame(put(b"pad", b"." * (1 << 20))))
            write_ops(f, (b"\x01" + sized(key(i)) for i in range(1, n)))
            if shape == "sparse_equal_prefix":
                f.write(frame(field(key(0), 24, b"abc")))
    sample = {0, 1, n - 2, n - 1, *random.Random(148).sample(range(n), 64)}
    def expected(i):
        v = value(i)
        if i == 0 and shape == "sparse_equal_prefix":
            return v[:24] + b"abc" + v[27:]
        return v if shape == "all_live" or i == 0 else None
    return {key(i): expected(i) for i in sample}


def clocks(exe, path):
    future = int(time.time()) + 3600
    old = future - 7200
    k = b"row"
    initial = frame(put(k, b"0000", old), renew(k, 4, future))
    short = deadline(k, future - 60, 72)
    valid = initial + frame(short, timed_field(k, 0, b"ok", future-60, 72),
                            timed_field(k, 4, b"", future-60, 72))
    wal = path / "state.wal"
    wal.write_bytes(b"NZSTATE1" + valid)
    p = start(exe, path, workers=1)
    try:
        addr = port(p)
        with socket.create_connection(("127.0.0.1", addr), 8) as sock, sock.makefile("rb") as reader:
            expect_get(sock, reader, k, b"ok00")
            sock.sendall(wire(b"PTTL", k))
            response = reader.readline()
            assert response.startswith(b":") and 3000000 < int(response[1:]) < 3600000, response
    finally:
        p.kill()
        p.wait()
    suffixes = [timed_field(k, 0, b"x", future-60, 71), timed_field(k, 4, b"x", future-60, 72),
                deadline(k, future-60, 73), field(k, 2, b"x"), renew(k, 3)]
    for suffix in suffixes:
        data = b"NZSTATE1" + valid + frame(suffix) + b"trailing"
        wal.write_bytes(data)
        p = start(exe, path, workers=1)
        try:
            out, _ = p.communicate(timeout=8)
            assert p.returncode != 0 and not out
        finally:
            p.kill()
            p.wait()
        assert wal.read_bytes() == data
    wal.write_bytes(b"NZSTATE1" + valid + frame(renew(k, 4, old)))
    active(exe, path, {k: None})
    wal.write_bytes(b"NZSTATE1" + valid + frame(renew(k, 4, old), renew(k, 4), field(k, 2, b"!!")))
    active(exe, path, {k: b"ok!!"})


def main():
    a, b, volume, dest = sys.argv[1:]
    arms = {"A": a, "B": b}
    with tempfile.TemporaryDirectory(dir=volume) as root, open(dest, "w", newline="") as out:
        path = Path(root)
        writer = csv.writer(out)
        writer.writerow("shape round arm n elapsed_ms rchar main_cpu_ms hwm_kib".split())
        for exe in arms.values():
            clocks(exe, path)
        for shape in ("all_live", "sparse_equal_prefix", "sparse_early"):
            n = 65536
            expected = population(path, shape, n)
            ratios = []
            for r in range(6):
                pair = {}
                for arm in ("AB" if r%2 == 0 else "BA"):
                    v = active(arms[arm], path, expected)
                    writer.writerow([shape, r, arm, n, *v])
                    out.flush()
                    pair[arm] = v
                ratios.append([vb / va for va, vb in zip(pair["A"], pair["B"])])
            print(shape, "B/A wall/read/CPU/peak", *[round(statistics.median(c), 4) for c in zip(*ratios)])
    print("TimedField matched/unequal wall nanoseconds, shortening/extension, zero-width/end bounds, cancellation and resurrection checked on both arms")


if __name__ == "__main__":
    main()
