"""Per-command ordinary WAL and successful libc I/O audit on all six Nazo routes."""

from collections import Counter
import csv
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import sys
import tempfile
import zlib
from peer import read, resp
from workload import COMMANDS, KEYS, VALUE, case


def verify_state(send, cmd):
    prefix = {"INCR": b"c", "DEL-miss": b"z", "NX": b"x", "MSET": b"a"}.get(cmd, b"")
    keys = [prefix + k for k in KEYS]
    if cmd == "MSET":
        keys.extend(b"b" + k for k in KEYS)
    replies = send([("GET", k) for k in keys])
    want = {
        "INCR": b"1",
        "GETDEL": None,
        "DEL": None,
        "DEL-miss": None,
        "XX": b"y" * 16384,
    }.get(cmd, VALUE)
    assert replies == [want] * len(keys), cmd
    if cmd in ("PERSIST", "EXPIRE", "GETEX", "GETEX_ro"):
        ttls = send([("PTTL", k) for k in keys])
        if cmd in ("PERSIST", "GETEX_ro"):
            assert ttls == [-1] * len(keys), (cmd, ttls)
        else:
            limit = 3_000_000 if cmd == "EXPIRE" else 2_000_000
            assert all(limit - 60_000 < t <= limit for t in ttls), (cmd, ttls)


def decode_frames(wal):
    pos = records = operations = 0
    while pos < len(wal):
        length, inverse, crc = struct.unpack_from("<QQI", wal, pos)
        data = wal[pos + 20 : pos + 20 + length]
        assert (
            inverse == 2**64 - 1 - length
            and len(data) == length
            and zlib.crc32(data) == crc
        )
        # The first Postcard varint is the count of operations in the frame.
        assert 1 <= data[0] <= 2, data[:10]
        operations += data[0]
        records += 1
        pos += 20 + length
    return records, operations


def run(mode):
    with tempfile.TemporaryDirectory(dir=os.environ["DB_ROOT"]) as name:
        directory = Path(name)
        trace = directory / "io"
        trace.touch()
        wal = directory / "state.wal"
        child = subprocess.Popen(
            [os.environ["NAZO_BIN"], "127.0.0.1:0", "2", name, mode],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=dict(os.environ, LD_PRELOAD=os.environ["HOOK"], KIVI_AUDIT=str(trace)),
        )
        try:
            addr = child.stdout.readline().decode().strip()
            assert addr, child.stderr.read()
            with socket.create_connection(
                ("127.0.0.1", int(addr.rsplit(":", 1)[1])), 5
            ) as sock, sock.makefile("rb") as f:

                def send(requests):
                    sock.sendall(b"".join(resp(r) for r in requests))
                    return [read(f) for _ in requests]

                assert send([("PING",)]) == [b"PONG"]
                assert wal.read_bytes() == b"NZSTATE1"
                for cmd in COMMANDS:
                    seeds, requests, expected = case(cmd)
                    if seeds:
                        assert send(seeds) == [b"OK"] * len(seeds)
                    start = wal.stat().st_size
                    io_start = trace.stat().st_size
                    assert send(requests) == expected, (mode, cmd)
                    with trace.open("rb") as events:
                        events.seek(io_start)
                        calls = Counter()
                        transferred = 0
                        for line in events:
                            m = re.search(
                                rb" (writev?|fdatasync|fsync)\(\d+<[^>]+/state\.wal>\) = (\d+)",
                                line,
                            )
                            if m:
                                kind = m[1].decode()
                                calls[kind] += 1
                                transferred += (
                                    int(m[2]) if kind.startswith("write") else 0
                                )
                    with wal.open("rb") as journal:
                        journal.seek(start)
                        new = journal.read()
                    frames, operations = decode_frames(new)
                    assert len(new) == transferred, (mode, cmd, transferred, len(new))
                    verify_state(send, cmd)
                    yield [
                        mode,
                        cmd,
                        len(requests),
                        len(requests),
                        frames,
                        operations,
                        len(new),
                        *[calls[k] for k in ("write", "writev", "fdatasync", "fsync")],
                    ]
        finally:
            child.kill()
            child.wait()


if __name__ == "__main__":
    writer = csv.writer(sys.stdout)
    writer.writerow(
        "mode command issued checked_replies frames wal_ops bytes write writev fdatasync fsync".split()
    )
    for policy in (
        "write",
        "sync",
        "write-group",
        "sync-group",
        "write-published",
        "sync-published",
    ):
        writer.writerows(run(policy))
