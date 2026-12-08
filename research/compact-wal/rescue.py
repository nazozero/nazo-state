"""One-pass expired-base locators versus two-pass rescue and full-image redo.
Run: python3 research/compact-wal/rescue.py OUT.csv DISK_DIR --rounds 3
The private expiry tag carries an optional deadline. These files are never opened by the product.
"""
import argparse
import csv
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import resource
import struct
import subprocess
import sys
import tempfile
import time
import zlib

source = Path(__file__).resolve().parents[1] / "ordered-persistence" / "ttl" / "ttl_replay.py"
spec = importlib.util.spec_from_file_location("previous", source)
prior = importlib.util.module_from_spec(spec)
spec.loader.exec_module(prior)
MAGIC = b"NZSTATE1"
HEAD = struct.Struct("<QQI")
MASK = (1 << 64) - 1
NOW = prior.WALL
PAST, FUTURE = prior.PAST, prior.FUTURE


def visible(deadline):
    return deadline is None or deadline > NOW


def decode(p):
    # This experiment emits one operation per command frame. Tag 2 is private.
    if p[:1] != b"\x01" or len(p) < 3:
        raise ValueError("unexpected command count")
    tag = p[1]
    klen, i = prior.vi(p, 2)
    key, i = p[i:i + klen], i + klen
    if tag == 1 and i == len(p):
        return tag, key, None, None
    body = None
    if tag == 0:
        size, i = prior.vi(p, i)
        body = memoryview(p)[i:i + size]
        i += size
    elif tag != 2:
        raise ValueError("unknown operation")
    present, i = p[i], i + 1
    deadline = None
    if present == 1:
        deadline, i = prior.vi(p, i)
        nanos, i = prior.vi(p, i)
        if nanos != 0:
            raise ValueError("nonzero fixture nanos")
    if present > 1 or i != len(p):
        raise ValueError("invalid deadline or trailing bytes")
    return tag, key, body, deadline


def size_of(header):
    if len(header) != HEAD.size:
        raise ValueError("torn header")
    n, inv, checksum = HEAD.unpack(header)
    if n ^ inv != MASK:
        raise ValueError("length complement")
    return n, checksum


def checked(payload, n, checksum):
    if len(payload) != n or zlib.crc32(payload) != checksum:
        raise ValueError("frame checksum")
    return decode(payload)


def scan(f):
    f.seek(0)
    if f.read(8) != MAGIC:
        raise ValueError("journal magic")
    while True:
        pos = f.tell()
        header = f.read(HEAD.size)
        if not header:
            return
        n, checksum = size_of(header)
        yield pos, *checked(f.read(n), n, checksum)


def reload(f, pos, key):
    # One known frame offset, two positional reads, full framing and CRC rechecked.
    # The same open descriptor remains private to this recovery.
    n, checksum = size_of(os.pread(f.fileno(), HEAD.size, pos))
    tag, prior_key, value, _ = checked(os.pread(f.fileno(), n, pos + HEAD.size), n, checksum)
    if tag != 0 or prior_key != key:
        raise ValueError("locator points to another base")
    return bytes(value), HEAD.size + n


def digest(rows):
    h = hashlib.sha256()
    for key in sorted(rows):
        value, deadline = rows[key][:2]
        h.update(struct.pack("<IQQ", len(key), len(value), 0 if deadline is None else deadline))
        h.update(key)
        h.update(value)
    return h.hexdigest()


def build(fullpath, deltapath, case):
    n, size = (131072, 32) if case == "wide-none" else (2048, 16384)
    bases = [bytes([i]) * size for i in range(16)]
    state = {}
    with fullpath.open("wb") as full, deltapath.open("wb") as delta:
        full.write(MAGIC)
        delta.write(MAGIC)

        def put(k, v, d):
            p = prior.put(k, v, d)
            prior.frame(full, p)
            prior.frame(delta, p)
            state[k] = v, d

        def deadline(k, d):
            v, _ = state[k]
            prior.frame(full, prior.put(k, v, d))
            prior.frame(delta, prior.expiry(k, d))
            state[k] = v, d

        def delete(k):
            p = b"\x01\x01" + prior.length(k)
            prior.frame(full, p)
            prior.frame(delta, p)
            state.pop(k, None)

        for i in range(n):
            k = i.to_bytes(4, "big")
            put(k, bases[i % 8], PAST)
        for i in range(n):
            k = i.to_bytes(4, "big")
            if case == "all" or (case == "sparse" and i % 16 == 0):
                deadline(k, None)
            elif case == "revivals" and i % 8 == 0:
                deadline(k, FUTURE)
                deadline(k, PAST)
                if i % 32 == 0:
                    delete(k)
                    put(k, bases[8 + i % 8], PAST)
                elif i % 32 == 8:
                    # A field after-image replaces its previous generation.
                    value, _ = state[k]
                    put(k, value[:8192] + b"X" + value[8193:], PAST)
                deadline(k, None)
                if i % 32 == 16:
                    delete(k)
        # Independent materialized oracle at the fixed restart wall.
    rows = {k: row for k, row in state.items() if visible(row[1])}
    return len(rows), digest(rows)


def recover(path, policy):
    rows = {}
    waiting = {}  # unresolved final-live keys in the two-pass algorithm
    offsets = {}  # current hidden or rescued bases in the one-pass algorithm
    scans, fetches, reread = 1, 0, 0
    with Path(path).open("rb") as f:
        for pos, tag, k, v, d in scan(f):
            if tag == 0 or tag == 1:
                rows.pop(k, None)
                if policy == "two":
                    waiting.pop(k, None)
                elif policy == "offset":
                    offsets.pop(k, None)
                if tag == 0:
                    if visible(d):
                        rows[k] = (bytes(v), d, pos if policy == "offset" else None)
                    elif policy == "offset":
                        offsets[k] = pos, d
            elif k in rows:
                body, _, origin = rows.pop(k)
                if visible(d):
                    rows[k] = body, d, origin
                elif policy == "offset":
                    offsets[k] = origin, d
            elif policy == "offset":
                origin, _ = offsets[k]
                offsets[k] = origin, d
            elif policy == "two":
                if visible(d):
                    waiting[k] = d
                else:
                    waiting.pop(k, None)
            else:
                raise ValueError("metadata record in full-image control")
        if waiting:
            scans += 1
            for pos, tag, k, _, _ in scan(f):
                if k in waiting:
                    if tag == 0:
                        offsets[k] = pos, waiting[k]
                    elif tag == 1:
                        offsets.pop(k, None)
            if len(waiting) != len(offsets):
                raise ValueError("unresolved base")
            waiting.clear()
        while offsets:
            k, (pos, d) = offsets.popitem()
            if visible(d):
                body, n = reload(f, pos, k)
                rows[k] = body, d, None
                fetches += 1
                reread += n
    return rows, scans, fetches, reread


def worker(path, policy):
    before = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    wall, cpu = time.perf_counter_ns(), time.process_time_ns()
    rows, scans, fetches, reread = recover(path, policy)
    wall, cpu = time.perf_counter_ns() - wall, time.process_time_ns() - cpu
    peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return [len(rows), digest(rows), scans, fetches, reread, wall, cpu, peak, peak - before]


def main():
    if len(sys.argv) == 5 and sys.argv[1] == "--build":
        print(json.dumps(build(Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4])))
        return
    if len(sys.argv) == 4 and sys.argv[1] == "--worker":
        print(json.dumps(worker(*sys.argv[2:])))
        return
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    args.root.mkdir(parents=True, exist_ok=True)
    with args.out.open("w", newline="") as output:
        csvout = csv.writer(output)
        csvout.writerow("case round policy wal_bytes rows sha256 scans rescued_frames rescued_bytes wall_ns cpu_ns peak_KiB growth_KiB".split())
        for case in ("none", "sparse", "all", "revivals", "wide-none"):
            with tempfile.TemporaryDirectory(dir=args.root) as tmp:
                full, delta = [Path(tmp) / s for s in ("full.wal", "delta.wal")]
                # Keep fixture allocations out of the parent that spawns RSS workers.
                n, expected = json.loads(subprocess.check_output(
                    [sys.executable, __file__, "--build", str(full), str(delta), case]))
                for rnd in range(args.rounds):
                    policies = ["full", "two", "offset"]
                    for j in range(3):
                        pol = policies[(rnd + j) % 3]
                        path = full if pol == "full" else delta
                        result = json.loads(subprocess.check_output(
                            [sys.executable, __file__, "--worker", str(path), pol]))
                        if result[:2] != [n, expected]:
                            raise ValueError((case, pol, n, expected, result[:2]))
                        csvout.writerow([case, rnd, pol, path.stat().st_size, *result])
                        output.flush()


if __name__ == "__main__":
    main()
