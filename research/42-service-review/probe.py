"""Benign functional proof against private child processes. Supply the fixed source root and three executables."""
import argparse
import json
import os
from pathlib import Path
import socket
import sys
import tempfile
import time
from contextlib import contextmanager

ap = argparse.ArgumentParser()
for name in ("root", "candidate", "redis", "valkey"):
    ap.add_argument("--" + name, type=Path, required=True)
opt = ap.parse_args()
sys.path.insert(0, str(opt.root.resolve() / "research/75-service"))
from server_harness import frame, server

@contextmanager
def peer(address):
    with socket.create_connection(address, 5) as sock, sock.makefile("rb") as stream:
        sock.settimeout(15)
        yield sock, stream

def response(stream):
    line = stream.readline()
    if not line:
        return None
    assert line.endswith(b"\r\n")
    if line.startswith(b"$") and int(line[1:]) >= 0:
        data = stream.read(int(line[1:]))
        assert stream.read(2) == b"\r\n"
        return data
    return line[:-2]

def batch(sock, stream, rows):
    sock.sendall(b"".join(frame(*row) for row in rows))
    return [response(stream) for _ in rows]

def equality(addr):
    # Each assertion starts from a newly set expiry on the same key.
    sec = int(time.time()) + 3600
    out = {}
    with peer(addr) as (sock, stream):
        for cmd, timestamp in [(b"PEXPIREAT", sec * 1000 + 123), (b"EXPIREAT", sec)]:
            arg = str(timestamp).encode()
            for flag in (b"GT", b"LT"):
                bad = 0
                for i in range(24):
                    results = batch(sock, stream, [(b"SET", b"clock", b"v"),
                        (cmd, b"clock", arg), (cmd, b"clock", arg, flag)])
                    assert results[:2] == [b"+OK", b":1"]
                    assert results[2] in (b":0", b":1")
                    bad += results[2] == b":1"
                out[f"{cmd.decode()} {flag.decode()}"] = {"unexpected_1": bad, "cases": 24}
    return out

def connection_checks(addr):
    key = b"\x00\xff\r\nkey"
    val = b"\x00\xff\r\n" * 5000
    with peer(addr) as (sock, stream):
        msg = frame(b"SET", key, val)
        for start, end in [(0, 1), (1, 6), (6, 17), (17, 4096), (4096, len(msg))]:
            sock.sendall(msg[start:end])
        assert response(stream) == b"+OK"
        # The empty value remains distinguishable from a missing key.
        rows = [(b"GET", key), (b"SET", b"", b""), (b"GET", b""), (b"GET", b"missing")]
        assert batch(sock, stream, rows) == [val, b"+OK", b"", b"$-1"]
        # More than a single command turn and more than one RX chunk.
        payloads = [str(i).encode() + b"x" * 260 for i in range(140)]
        sock.sendall(b"".join(frame(b"ECHO", p) for p in payloads))
        sock.shutdown(socket.SHUT_WR)
        assert [response(stream) for _ in payloads] == payloads
        assert response(stream) is None
    for gate in [(b"MULTI",), (b"WATCH", key), (b"QUIT",)]:
        with peer(addr) as (sock, stream):
            sock.sendall(frame(b"PING") + frame(*gate) + frame(b"SET", b"after", b"bad"))
            assert response(stream) == b"+PONG"
            reply = response(stream)
            assert reply == b"+OK" if gate[0] == b"QUIT" else reply.startswith(b"-ERR")
            assert response(stream) is None
        with peer(addr) as (sock, stream):
            assert batch(sock, stream, [(b"GET", b"after")]) == [b"$-1"]
    with peer(addr) as (sock, stream):
        rows = [(b"SET", b"ttl", b"x"), (b"PERSIST", b"ttl"),
                (b"EXPIRE", b"ttl", b"3600", b"NX"), (b"EXPIRE", b"ttl", b"3600", b"NX"),
                (b"PERSIST", b"ttl"), (b"PERSIST", b"ttl")]
        assert batch(sock, stream, rows) == [b"+OK", b":0", b":1", b":0", b":1", b":0"]
    return {"binary_and_empty": "pass", "ordered_half_close": 140,
            "closed_gates_with_suppressed_suffix": ["MULTI", "WATCH", "QUIT"],
            "expire_nx_persist": "pass"}

results = {}
core = min(os.sched_getaffinity(0))
for name, arm, exe, sync in [("memory", "nazo", opt.candidate, False),
                               ("sync", "nazo", opt.candidate, True),
                               ("redis", "redis", opt.redis, False),
                               ("valkey", "valkey", opt.valkey, False)]:
    with tempfile.TemporaryDirectory() as tmp:
        with server(arm, exe.resolve(), core, limit=16, directory=tmp, sync=sync) as (addr, _):
            res = {"equality": equality(addr)}
            if arm == "nazo":
                res["connections"] = connection_checks(addr)
        if sync:
            with server(arm, exe.resolve(), core, limit=16, directory=tmp, sync=True) as (addr, _):
                with peer(addr) as (sock, stream):
                    assert batch(sock, stream, [(b"GET", b"after"), (b"GET", b"ttl"),
                                                (b"PTTL", b"ttl")]) == [b"$-1", b"x", b":-1"]
                    res["reopen"] = "pass"
        results[name] = res
print(json.dumps(results, ensure_ascii=False, indent=2))
