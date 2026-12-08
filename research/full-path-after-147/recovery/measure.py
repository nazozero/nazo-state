"""Verify ordinary WAL replay and measure a writer arriving during a dirty checkpoint."""
import csv
import ctypes
import itertools
import os
import select
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path


def uint(n):
    out = bytearray()
    while n >= 128:
        out.append(128 | n & 127)
        n >>= 7
    return bytes(out) + bytes([n])


def sized(b):
    return uint(len(b)) + b


def stamp(t):
    return b"\0" if t is None else b"\1" + uint(t) + b"\0"


def put(k, v, t=None):
    return b"\0" + sized(k) + sized(v) + stamp(t)


def renew(k, n, t=None):
    return b"\5" + sized(k) + uint(n) + stamp(t)


def field(k, o, v):
    return b"\3" + sized(k) + uint(o) + sized(v)


def frame(*ops):
    b = uint(len(ops)) + b"".join(ops)
    return struct.pack("<QQI", len(b), ~len(b) & (2**64 - 1), zlib.crc32(b)) + b


def dataset(dirpath, shape):
    body = bytes(range(256)) * 32
    dead = 1_600_000_000
    fill = b"f" * 65539
    wal = dirpath / "state.wal"
    with wal.open("wb") as f:
        f.write(b"NZSTATE1")
        f.write(frame(put(b"keep", body, dead), put(b"drop", body, dead)))
        if shape != "plain":
            f.write(frame(renew(b"keep", len(body))))
        if shape.startswith("late_"):
            f.write(frame(renew(b"drop", len(body))))
        for _ in range(512):
            f.write(frame(put(b"fill", fill)))
        if shape == "late_delete":
            f.write(frame(field(b"drop", 0, b"x"), b"\1" + sized(b"drop")))
        elif shape == "late_overwrite":
            f.write(frame(put(b"drop", b"new")))
        elif shape == "late_expire":
            f.write(frame(renew(b"drop", len(body), dead)))
        elif shape == "live_field":
            f.write(frame(field(b"keep", 7, b"!")))
    return {b"keep": None if shape == "plain" else body[:7]+b"!"+body[8:] if shape == "live_field" else body,
            b"drop": b"new" if shape == "late_overwrite" else None, b"fill": fill}


def wire(*args):
    return b"*%d\r\n" % len(args) + b"".join(b"$%d\r\n" % len(v) + v + b"\r\n" for v in args)


def expect_get(sock, reader, key, expected):
    sock.sendall(wire(b"GET", key))
    assert reader.readline() == (b"$-1\r\n" if expected is None else b"$%d\r\n" % len(expected)), key
    if expected is not None:
        assert reader.read(len(expected) + 2) == expected + b"\r\n", key


def start(exe, dirpath, mode="write", workers=2):
    cpus = sorted(os.sched_getaffinity(0))[:workers]
    return subprocess.Popen(["taskset", "-c", ",".join(map(str, cpus)), exe, "127.0.0.1:0",
                             str(workers), str(dirpath), mode], stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def port(p):
    line = p.stdout.readline()
    assert line, p.stderr.read().decode()
    return int(line.strip().split(b":")[-1])


def active(exe, dirpath, expected):
    t = time.monotonic_ns()
    p = start(exe, dirpath, workers=1)
    try:
        addr = port(p)
        ms = (time.monotonic_ns() - t) / 1e6
        io = dict(s.split(": ") for s in Path(f"/proc/{p.pid}/io").read_text().splitlines())
        cpu_ms = int(Path(f"/proc/{p.pid}/schedstat").read_text().split()[0]) / 1e6
        peak = int(next(x for x in Path(f"/proc/{p.pid}/status").read_text().splitlines() if x.startswith("VmHWM:")).split()[1])
        with socket.create_connection(("127.0.0.1", addr), 8) as s, s.makefile("rb") as r:
            for key, value in expected.items():
                expect_get(s, r, key, value)
        return ms, int(io["rchar"]), cpu_ms, peak
    finally:
        p.kill()
        p.wait()


def faults(exe, dirpath):
    expected = dataset(dirpath, "late_delete")
    wal = dirpath / "state.wal"
    good = wal.read_bytes()
    for suffix in [b"short", frame(put(b"broken", b"x"*256))[:-5]]:
        wal.write_bytes(good + suffix)
        active(exe, dirpath, expected)
        assert wal.read_bytes() == good
    # Valid CRC with bad syntax or a bad CRC after the last live dependency.
    suffixes = [frame(b"\x7f"), frame(put(b"broken", b"ok"))[:-1]+b"!", frame(renew(b"missing", 512))]
    for suffix in suffixes:
        wal.write_bytes(good + suffix + b"torn")
        p = start(exe, dirpath)
        try:
            out, _ = p.communicate(timeout=10)
            assert p.returncode != 0 and not out, "corrupt WAL opened"
        finally:
            p.kill()
            p.wait()
        assert wal.read_bytes() == good + suffix + b"torn"
    wal.write_bytes(good)


def dirty(exe, dirpath):
    # Create an ordinary WAL first. The service subsequently opens that file in Sync-group.
    wal = dirpath / "state.wal"
    wal.write_bytes(b"NZSTATE1")
    p = start(exe, dirpath, mode="sync-group")
    body = bytes(range(256))*512
    try:
        addr = port(p)
        with socket.create_connection(("127.0.0.1", addr), 10) as c, c.makefile("rb") as cr, \
             socket.create_connection(("127.0.0.1", addr), 10) as w, w.makefile("rb") as wr:
            for i in range(32):
                c.sendall(wire(b"SET", str(i).encode(), body))
                assert cr.readline() == b"+OK\r\n"
            c.sendall(wire(b"NZCHECKPOINT"))
            assert cr.readline() == b"+OK\r\n"
            w.sendall(wire(b"SET", b"dirty", b"before"))
            assert wr.readline() == b"+OK\r\n"
            libc = ctypes.CDLL(None, use_errno=True)
            fd = libc.inotify_init1(os.O_CLOEXEC | os.O_NONBLOCK)
            assert fd >= 0
            try:
                assert libc.inotify_add_watch(fd, os.fsencode(dirpath), 0x100) >= 0
                t = time.monotonic_ns()
                c.sendall(wire(b"NZCHECKPOINT"))
                assert select.select([fd], [], [], 10)[0]
                assert b"checkpoint.tmp\0" in os.read(fd, 8192)
                tc = time.monotonic_ns()
                in_flight = not bool(select.select([c], [], [], 0)[0])
                w.sendall(wire(b"SET", b"during", b"after"))
                assert wr.readline() == b"+OK\r\n"
                writer_ms = (time.monotonic_ns() - tc) / 1e6
                assert cr.readline() == b"+OK\r\n"
                both_ms = (time.monotonic_ns() - t) / 1e6
            finally:
                os.close(fd)
    finally:
        p.kill()
        p.wait()
    active(exe, dirpath, {b"during": b"after", b"dirty": b"before", b"0": body, b"31": body})
    return both_ms, writer_ms, int(in_flight)


def main():
    a, b, volume, dest = sys.argv[1:]
    arms = {"A": a, "B": b}
    results = []
    with tempfile.TemporaryDirectory(dir=volume) as root:
        path = Path(root)
        with open(dest, "w") as f:
            w = csv.writer(f)
            w.writerow(["shape","round","arm","elapsed_ms","rchar_or_writer_ms","main_thread_cpu_ms_or_overlap","hwm_kib"])
            for shape in ["late_delete","late_overwrite","late_expire","live_field","plain"]:
                expected = dataset(path, shape)
                for round_number in range(6):
                    pair = {}
                    for arm in ("AB" if round_number % 2 == 0 else "BA"):
                        vals = active(arms[arm], path, expected)
                        pair[arm] = vals
                        w.writerow([shape, round_number, arm, *vals])
                    results.append((shape, pair))
                f.flush()
            for arm in "AB":
                faults(arms[arm], path)
            for n in range(4):
                for arm in ("AB" if n%2==0 else "BA"):
                    elapsed, writer, overlap = dirty(arms[arm], path)
                    w.writerow(["dirty_checkpoint",n,arm,elapsed,writer,overlap,""])
            f.flush()
    for name, rows in itertools.groupby(results, key=lambda r:r[0]):
        pairs = [x[1] for x in rows]
        for i,label in enumerate(["elapsed_ms","rchar","cpu_ms","hwm_kib"]):
            vals = [statistics.median(pair[arm][i] for pair in pairs) for arm in "AB"]
            ratio = statistics.median(pair["B"][i]/pair["A"][i] for pair in pairs if pair["A"][i])
            print(name,label,"A/B",*vals,"paired B/A",round(ratio,4))
    print("torn repairs, late CRC/syntax/predecessor rejections and SIGKILL reopens passed")


if __name__ == "__main__":
    main()
