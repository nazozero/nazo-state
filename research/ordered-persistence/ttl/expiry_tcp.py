"""Compare two otherwise identical release servers against the same expiry command and bytes."""

import argparse, csv, hashlib, math, os, select, socket, statistics, struct, subprocess, tempfile, time
from pathlib import Path


def wire(*args):
    fields = [x if isinstance(x, bytes) else str(x).encode() for x in args]
    return b"*%d\r\n" % len(fields) + b"".join(
        b"$%d\r\n" % len(x) + x + b"\r\n" for x in fields
    )


def answer(f):
    line = f.readline()
    if not line.startswith(b"$"):
        return line.rstrip(b"\r\n")
    n = int(line[1:])
    result = f.read(n)
    assert f.read(2) == b"\r\n"
    return result


def cpu(pid):
    return sum(
        int(p.read_text().split()[0])
        for p in Path("/proc", str(pid), "task").glob("*/schedstat")
    )


def run(exe, root, command, size, depth, width, n, stamp):
    with tempfile.TemporaryDirectory(dir=root) as d:
        p = subprocess.Popen(
            [exe, "127.0.0.1:0", "2", d, "write-group" if depth > 1 else "write"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        try:
            address = p.stdout.readline()
            if not address:
                raise ValueError(p.stderr.read())
            port = int(address.strip().split(b":")[-1])
            with socket.create_connection(("127.0.0.1", port), 4) as s, s.makefile(
                "rb"
            ) as f:
                s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                val = b"x" * size
                s.sendall(wire("SET", "key:00042", val))
                assert answer(f) == b"+OK"
                w = (
                    wire("PEXPIREAT", "key:00042", stamp)
                    if command == "PEXPIREAT"
                    else wire("GETEX", "key:00042", "PXAT", stamp)
                )
                want = b":1" if command == "PEXPIREAT" else val
                packet = w * depth
                times = []
                c = cpu(p.pid)
                t = time.perf_counter_ns()
                for i in range(n // depth):
                    start = time.perf_counter_ns()
                    s.sendall(packet)
                    for j in range(depth):
                        assert answer(f) == want
                    times.append((time.perf_counter_ns() - start) / 1000)
                elapsed = time.perf_counter_ns() - t
                c = cpu(p.pid) - c
                s.sendall(wire("NZSYNC"))
                assert answer(f) == b"+OK"
            path = Path(d, "state.wal")
            digest = hashlib.file_digest(path.open("rb"), "sha256").hexdigest()
            return [
                round(n * 1e9 / elapsed, 2),
                round(c / 1000 / n, 3),
                round(sorted(times)[math.ceil(0.99 * len(times)) - 1], 2),
                path.stat().st_size,
                digest,
            ]
        finally:
            p.kill()
            p.wait()


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("old")
    ap.add_argument("new")
    ap.add_argument("root")
    ap.add_argument("results")
    ap.add_argument("--confirm", action="store_true")
    args = ap.parse_args()
    assert (
        hashlib.file_digest(open(args.old, "rb"), "sha256").digest()
        != hashlib.file_digest(open(args.new, "rb"), "sha256").digest()
    )
    # Exact epoch millisecond makes WAL bytes match between arms. Nanoseconds
    # 128,000,000 and 512,000,000 occupy four and five Postcard bytes.
    base = 2_010_000_000_000
    cases = [
        (s, d, w)
        for s, d in [(64, 1), (16384, 1), (16384, 16), (524288, 1)]
        for w in ([4, 5] if s == 524288 else [5])
    ]
    with open(args.results, "w", newline="") as f:
        out = csv.writer(f)
        out.writerow(
            "arm round command size depth nanos_width commands qps server_cpu_us batch_p99_us wal_bytes wal_sha256".split()
        )
        for r in range(6 if args.confirm else 4):
            for command in ["PEXPIREAT", "GETEX"]:
                for size, depth, width in cases:
                    if args.confirm and (size == 64 or width == 4):
                        continue
                    n = (
                        (3072 if size < 524288 else 192)
                        if args.confirm
                        else (512 if size < 524288 else 80)
                    )
                    stamp = base + (128 if width == 4 else 512)
                    pair = []
                    for arm, exe in (
                        [("old", args.old), ("new", args.new)]
                        if r % 2 == 0
                        else [("new", args.new), ("old", args.old)]
                    ):
                        vals = run(
                            exe, args.root, command, size, depth, width, n, stamp
                        )
                        out.writerow(
                            [arm, r + 1, command, size, depth, width, n, *vals]
                        )
                        f.flush()
                        pair.append(vals)
                    assert pair[0][-2:] == pair[1][-2:]
