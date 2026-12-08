"""Research-only expiry replay model using complete checksummed NZSTATE1 frame encoding.
Tag 2 is a prototype extension. It must never be written to an existing-format directory.
"""

import argparse
import itertools
import json
import os
import resource
import struct
import socket
import subprocess
import tempfile
import sys
import time
import zlib
from pathlib import Path

N = 2048
V = bytes(range(256)) * 64
ROOT = Path(__file__).parent
PAST = 1_000_000_000
FUTURE = 3_000_000_000
WALL = 2_000_000_000


def var(n):
    if n < 128:
        return bytes([n])
    return bytes([(n & 127) | 128]) + var(n >> 7)


def length(b):
    return var(len(b)) + b


def times(d):
    return b"\x00" if d is None else b"\x01" + var(d) + b"\x00"


def put(k, v, d):
    return b"\x01\x00" + length(k) + length(v) + times(d)


def expiry(k, d):
    return b"\x01\x02" + length(k) + times(d)


def frame(f, p):
    n = len(p)
    f.write(struct.pack("<QQI", n, n ^ 0xFFFF_FFFF_FFFF_FFFF, zlib.crc32(p)))
    f.write(p)


def create():
    for role in [
        "full",
        "unsafe",
        "guarded",
        "shorten-full",
        "shorten-guarded",
        "hot-full",
        "hot-ref",
    ]:
        out = ROOT / (role + ".wal")
        with out.open("wb") as f:
            f.write(b"NZSTATE1")
            for i in range(N):
                k = i.to_bytes(4, "big")
                frame(f, put(k, V, None if role.startswith("shorten") else PAST))
            if role.startswith("shorten"):
                for i in range(N):
                    k = i.to_bytes(4, "big")
                    frame(
                        f,
                        (
                            expiry(k, FUTURE)
                            if role == "shorten-guarded"
                            else put(k, V, FUTURE)
                        ),
                    )
            elif role.startswith("hot"):
                for i in range(16):
                    if i == 0 or role == "hot-full":
                        frame(f, put(b"hot!", V, FUTURE + i))
                    else:
                        frame(f, expiry(b"hot!", FUTURE + i))
            else:
                for i in range(0, N, 16):
                    k = i.to_bytes(4, "big")
                    frame(f, (expiry(k, None) if role == "unsafe" else put(k, V, None)))


def vi(b, o):
    n = 0
    s = 0
    while True:
        v = b[o]
        o += 1
        n |= (v & 127) << s
        if v < 128:
            return n, o
        s += 7


def scan(path):
    with path.open("rb") as f:
        assert f.read(8) == b"NZSTATE1"
        while h := f.read(20):
            n, inv, crc = struct.unpack("<QQI", h)
            assert inv == n ^ 0xFFFF_FFFF_FFFF_FFFF
            pos = f.tell()
            p = f.read(n)
            assert len(p) == n and zlib.crc32(p) == crc
            assert p[0] == 1
            tag = p[1]
            keylen, o = vi(p, 2)
            k = p[o : o + keylen]
            o += keylen
            if tag == 0:
                size, o = vi(p, o)
                start = o
                o += size
            else:
                start = size = 0
            finite = p[o]
            o += 1
            if finite:
                d, o = vi(p, o)
                ns, o = vi(p, o)
                assert ns == 0
            else:
                d = None
            assert o == len(p)
            yield tag, k, d, memoryview(p)[start : start + size], pos + start


def recover(role, policy):
    path = ROOT / (role + ".wal")
    live = {}
    pending = set()
    hints = {}
    scans = 1
    for tag, k, d, v, pos in scan(path):
        visible = d is None or d > WALL
        if tag == 0:
            pending.discard(k)
            if visible or policy == "retain":
                live[k] = (bytes(v), d)
            else:
                live.pop(k, None)
        elif policy == "retain":
            if k in live:
                live[k] = (live[k][0], d)
        elif visible:
            if k in live:
                live[k] = (live[k][0], d)
            elif policy == "second":
                pending.add(k)
        else:
            live.pop(k, None)
            pending.discard(k)
    if policy == "retain":
        for k in list(live):
            d = live[k][1]
            if d is not None and d <= WALL:
                del live[k]
    if pending:
        scans += 1
        for tag, k, d, v, pos in scan(path):
            if k in pending:
                if tag == 0:
                    hints[k] = (pos, len(v), d)
                else:
                    hints[k] = (*hints[k][:2], d)
        with path.open("rb") as f:
            for k in pending:
                pos, size, d = hints[k]
                f.seek(pos)
                live[k] = (f.read(size), d)
    assert all(v == V for v, d in live.values())
    return len(live), scans


def worker(role, policy):
    before = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    t = time.perf_counter()
    cpu = time.process_time()
    live, scans = recover(role, policy)
    print(
        json.dumps(
            (
                live,
                scans,
                (time.perf_counter() - t) * 1000,
                (time.process_time() - cpu) * 1000,
                resource.getrusage(resource.RUSAGE_SELF).ru_maxrss - before,
            )
        )
    )


# A second PUT generation and DEL cover cross-generation/reset errors.
OPS = [
    ("P", (b"A", 1)),
    ("P", (b"B", 3)),
    ("P", (b"A", None)),
    ("D", None),
    ("T", 1),
    ("T", 2),
    ("T", 4),
    ("T", None),
]


def live(d, t):
    return d is None or d > t


def check(ss):
    state = None
    log = []
    writes = 0
    for tag, arg in ss:
        if tag == "P":
            state = arg
            log.append(("P", arg))
        if tag == "D":
            state = None
            log.append(("D", None))
        if tag == "T":
            if state is None:
                continue
            v, d = state
            state = v, arg
            safe = d is None or (arg is not None and arg <= d)
            log.append(("T", arg) if safe else ("P", state))
            writes += safe
    for t in range(6):
        actual = None
        for tag, arg in log:
            if tag == "P":
                actual = arg if live(arg[1], t) else None
            if tag == "D":
                actual = None
            if tag == "T":
                actual = (actual[0], arg) if actual and live(arg, t) else None
        want = state if state and live(state[1], t) else None
        assert actual == want
    return writes


def verify_histories():
    n = w = 0
    for ss in itertools.product(OPS, repeat=5):
        w += check(ss)
        n += 1
    print(
        "verified", n, "histories", n * 6, "reopen observations", w, "safe TTL records"
    )


def verify_old(exe):
    for role in ["full", "unsafe", "shorten-full", "shorten-guarded"]:
        with tempfile.TemporaryDirectory() as tmp:
            os.link(ROOT / (role + ".wal"), Path(tmp, "state.wal"))
            p = subprocess.Popen(
                [exe, "127.0.0.1:0", "1", tmp, "write"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            try:
                addr = p.stdout.readline().strip()
                print(role, end=" ")
                if addr:
                    with socket.create_connection(
                        ("127.0.0.1", int(addr.split(b":")[-1])), 2
                    ) as s:
                        f = s.makefile("rb")
                        matches = misses = 0
                        for i in range(N):
                            key = i.to_bytes(4, "big")
                            s.sendall(b"*2\r\n$3\r\nGET\r\n$4\r\n" + key + b"\r\n")
                            n = int(f.readline()[1:])
                            if n < 0:
                                misses += 1
                            else:
                                assert f.read(n) == V and f.read(2) == b"\r\n"
                                matches += 1
                        print("old reader successful match/miss", matches, misses)
                else:
                    print("exit", p.wait(), "stderr", p.stderr.read(160))
            finally:
                p.kill()
                p.wait()


def main():
    global ROOT
    if len(sys.argv) == 5 and sys.argv[1] == "--worker":
        ROOT = Path(sys.argv[2])
        return worker(sys.argv[3], sys.argv[4])
    parser = argparse.ArgumentParser()
    parser.add_argument("--old-server", required=True)
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        ROOT = Path(tmp)
        create()
        verify_old(args.old_server)
        verify_histories()
        for role, pol in [
            ("full", "normal"),
            ("unsafe", "normal"),
            ("unsafe", "retain"),
            ("unsafe", "second"),
            ("guarded", "normal"),
            ("shorten-full", "normal"),
            ("shorten-guarded", "normal"),
            ("hot-full", "normal"),
            ("hot-ref", "normal"),
        ]:
            r = [
                json.loads(
                    subprocess.check_output(
                        [sys.executable, __file__, "--worker", str(ROOT), role, pol]
                    )
                )
                for _ in range(args.rounds)
            ]
            print(
                json.dumps(
                    dict(
                        wal=role,
                        reader=pol,
                        bytes=(ROOT / (role + ".wal")).stat().st_size,
                        columns=[
                            "live_keys",
                            "scans",
                            "wall_ms",
                            "cpu_ms",
                            "peak_rss_growth_KiB",
                        ],
                        rounds=r,
                    )
                ),
                flush=True,
            )


if __name__ == "__main__":
    main()
