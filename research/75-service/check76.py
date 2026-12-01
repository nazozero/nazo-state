#!/usr/bin/env python3
"""RESP2 differential, framing, resource and restart oracles."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import random
import socket
import subprocess
import tempfile
import time

import redis

from server_harness import frame, server


def client(addr):
    return redis.Redis(host=addr[0], port=addr[1], protocol=2, socket_timeout=3,
                       decode_responses=False, single_connection_client=True)


def result(conn, command):
    try:
        return conn.execute_command(*command)
    except redis.ResponseError:
        return "ERR"


def differential(addresses):
    clients = [client(addr) for addr in addresses]
    for conn in clients:
        conn.set_response_callback("SET", lambda response, **_: True if response == b"OK" else response)
    counts = {"command_comparisons": 0, "binary_bytes_checked": 0, "random_seed": 0x750076}
    rng = random.Random(counts["random_seed"])
    keys = [b"", b"\x00\r\n\xff", b"ordinary", b"\x00" * 511]
    keys += [rng.randbytes(size) for size in range(1, 31)]
    value = b"a\r\n\x00\xff"
    k = keys[1]
    count = b"counter"

    def match(*command, want=...):
        got = [result(cl, command) for cl in clients]
        assert got == [got[0]] * len(got), (command, [repr(v)[:150] for v in got])
        if want is not ...:
            assert got[0] == want, (command, got[0], want)
        counts["command_comparisons"] += 1
        return got[0]

    match("PING", want=True)
    match("ECHO", value, want=value)
    match("GET", k, want=None)
    match("SET", k, b"", want=True)
    match("GET", k, want=b"")
    match("SET", k, value, "NX", want=None)
    match("SET", k, value, "NX", "GET", want=b"")
    match("GET", k, want=b"")
    match("SET", k, value, "XX", "GET", want=b"")
    match("GET", k, want=value)
    match("EXISTS", k, k, b"missing", want=2)
    match("GETDEL", k, want=value)
    match("GETDEL", k, want=None)
    match("SET", k, value, "XX", "GET", want=None)
    match("SET", k, value, "NX", "GET", want=None)
    match("TTL", k, want=-1)
    match("TTL", b"absent", want=-2)
    match("SET", k, value, "EX", 0, want="ERR")
    match("SET", k, value, "PX", 9223372036854775807, want="ERR")
    match("SET", k, value, "NX", "XX", want="ERR")
    match("SET", k, value, "PX", 80000, want=True)
    match("PEXPIRE", k, 100000, "NX", want=False)
    match("PEXPIRE", k, 100000, "XX", "GT", want=True)
    match("PEXPIRE", k, 60000, "LT", want=True)
    match("SET", k, b"updated", "KEEPTTL", want=True)
    for cl in clients:
        assert 59000 <= cl.pttl(k) <= 60000
    match("GETEX", k, "PERSIST", want=b"updated")
    match("PTTL", k, want=-1)
    match("PERSIST", k, want=False)
    match("GETEX", k, "PX", 60000, want=b"updated")
    match("PERSIST", k, want=True)
    match("SET", k, b"expired", "PXAT", 1, want=True)
    match("GET", k, want=None)
    match("SETEX", k, 60, value, want=True)
    match("GETEX", k, "PXAT", 1, want=value)
    match("GET", k, want=None)
    match("PSETEX", k, 60000, value, want=True)
    match("PEXPIRE", k, 0, want=True)
    match("GET", k, want=None)
    match("INCR", count, want=1)
    match("DECRBY", count, 4, want=-3)
    match("SET", count, b"9223372036854775807", want=True)
    match("INCR", count, want="ERR")
    match("GET", count, want=b"9223372036854775807")
    match("SET", count, b"-9223372036854775808", want=True)
    match("DECRBY", count, b"-9223372036854775808")
    match("SET", count, b"01", want=True)
    match("DECR", count, want="ERR")
    match("SET", k, value, "PX", 80, want=True)
    time.sleep(0.14)
    match("GET", k, want=None)
    match("PTTL", k, want=-2)

    # Work on the same replayable stream with binary, empty and variable-sized data.
    expected = {key: None for key in keys}
    for _ in range(1400):
        key = rng.choice(keys)
        shape = rng.randrange(6)
        if shape in (0, 1):
            new = rng.randbytes(rng.choice((0, 1, 64, 303, 4096)))
            counts["binary_bytes_checked"] += len(new)
            match("SET", key, new, want=True)
            expected[key] = new
        elif shape == 2:
            match("DEL", key, want=int(expected[key] is not None))
            expected[key] = None
        elif shape == 3:
            match("GETDEL", key, want=expected[key])
            expected[key] = None
        elif shape == 4:
            match("STRLEN", key, want=len(expected[key] or b""))
        else:
            match("GET", key, want=expected[key])
    for key in keys:
        match("GET", key, want=expected[key])

    for cl in clients:
        with cl.pipeline(transaction=False) as pipe:
            pipe.set(b"p", b"one").get(b"p").set(b"p", b"two").get(b"p").get(b"p-absent")
            assert pipe.execute() == [True, b"one", True, b"two", None]
            pipe.set(b"p", b"before-error").execute_command("SET", b"p", b"bad", "NX", "XX").get(b"p")
            items = pipe.execute(raise_on_error=False)
            assert items[0] is True and isinstance(items[1], redis.ResponseError) and items[2] == b"before-error"
        cl.close()
    counts["pipeline_replies_checked"] = len(addresses) * 8
    return counts


def read_bulk(inp, value):
    prefix = b"$" + str(len(value)).encode() + b"\r\n"
    assert inp.readline() == prefix
    assert inp.read(len(value) + 2) == value + b"\r\n"


def framed(addr):
    key = b"full\x00\r\n"
    val = b"\x00\xff" * (256 * 1024)
    correct = frame(b"SET", key, val)
    with socket.create_connection(addr, 3) as conn, conn.makefile("rb") as inp:
        sequential = frame(b"PING") + correct + frame(b"GET", key)
        splits = [0, 1, 2, 5, 8, 17, 19, 60, 32760, 123222, len(sequential)]
        for a, b in zip(splits, splits[1:]):
            conn.sendall(sequential[a:b])
        assert inp.readline() == b"+PONG\r\n"
        assert inp.readline() == b"+OK\r\n"
        read_bulk(inp, val)
        get = frame(b"GET", key)
        conn.sendall(frame(b"PING") + get[:-3])
        assert inp.readline() == b"+PONG\r\n"
        conn.sendall(get[-3:])
        read_bulk(inp, val)
        conn.sendall(b"".join(frame(b"PING") for _ in range(200)))
        conn.shutdown(socket.SHUT_WR)
        assert [inp.readline() for _ in range(200)] == [b"+PONG\r\n"] * 200
        assert inp.readline() == b""
    invalid = (b"*0\r\n", b"*65\r\n", b"*1\r\n$524289\r\n", b"*1\r\n$10\n",
               b"*1\r\n$4\r\nPINGzz", b"*999999999999999999\r\n", b"*1\r\n$-1\r\n",
               b"*3\r\n$4\r\nECHO\r\n$524288\r\n" + bytes(524288) + b"\r\n$524288\r\n" + bytes(524288) + b"\r\n",
               b"*4\r\n$4\r\nECHO\r\n$524288\r\n" + bytes(524288) + b"\r\n$524288\r\n" + bytes(524288) + b"\r\n$4096\r\n")
    # Inputs of valid framing but unsupported command arity are ordinary errors.
    for index, bad in enumerate(invalid):
        with socket.create_connection(addr, 4) as conn, conn.makefile("rb") as inp:
            conn.sendall(frame(b"PING") + bad)
            if index == 3:  # Incomplete header reaches the framing-error cap.
                conn.sendall(b"X" * 25)
            assert inp.readline() == b"+PONG\r\n"
            if index == len(invalid) - 2:
                assert inp.readline().startswith(b"-ERR wrong number")
                conn.sendall(frame(b"PING"))
                assert inp.readline() == b"+PONG\r\n"
            else:
                assert inp.readline().startswith(b"-ERR Protocol error:"), index
                assert inp.readline() == b""
    return {"split_frames": True, "half_close_ordered_replies": 200, "malformed_or_arity_cases": len(invalid)}


def rss_pss(pid):
    lines = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
    return {l.split()[0].rstrip(":"): int(l.split()[1]) for l in lines if l.startswith(("Rss:", "Pss:"))}


def backpressure(addr, pid):
    count = 32
    blob = b"x" * (256 * 1024)
    with client(addr) as cl:
        assert cl.set(b"large", blob)
        before = rss_pss(pid)
        with socket.socket() as slow:
            slow.settimeout(8)
            slow.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 32 * 1024)
            slow.connect(addr)
            command = frame(b"GET", b"large") * count + frame(b"SET", b"slow-sentinel", b"published")
            slow.sendall(command)
            time.sleep(0.25)
            during = rss_pss(pid)
            assert cl.get(b"slow-sentinel") is None
            start = time.monotonic_ns()
            for _ in range(256):
                assert cl.ping()
            healthy_us = (time.monotonic_ns() - start) // 1000
            assert cl.get(b"slow-sentinel") is None
            with slow.makefile("rb") as inp:
                for _ in range(count):
                    read_bulk(inp, blob)
                assert inp.readline() == b"+OK\r\n"
        assert cl.get(b"slow-sentinel") == b"published"
        assert during["Pss"] - before["Pss"] < 2048, (before, during)
    return {"queued_response_bytes": count * len(blob), "healthy_pings": 256, "healthy_total_us": healthy_us,
            "before_kib": before, "blocked_kib": during, "sentinel_waited": True, "fully_drained": True}


def cap(binary, core):
    with server("nazo", binary, core, 3) as (addr, _), contextlib.ExitStack() as stack:
        sockets = []
        for _ in range(3):
            peer = stack.enter_context(socket.create_connection(addr, 2))
            peer.sendall(frame(b"PING"))
            with peer.makefile("rb") as inp:
                assert inp.readline() == b"+PONG\r\n"
            sockets.append(peer)
        with socket.create_connection(addr, 2) as excess:
            refused = False
            try:
                excess.sendall(frame(b"PING"))
                refused = excess.recv(1) == b""
            except (ConnectionResetError, BrokenPipeError):
                refused = True
            assert refused
        sockets.pop().close()
        time.sleep(0.05)
        with client(addr) as cl:
            assert cl.ping()
    return {"limit": 3, "extra_connection_closed": True, "closed_slot_reused": True}


def recovery(binary, core):
    with tempfile.TemporaryDirectory(prefix="nazo-service-sync-oracle-") as tmp:
        db = Path(tmp) / "db"
        with server("nazo", binary, core, directory=db, sync=True) as (addr, proc), client(addr) as cl:
            assert cl.set(b"survive", b"\x00payload")
            assert cl.set(b"expire", b"old", px=280)
            assert cl.set(b"remove", b"gone")
            assert cl.getdel(b"remove") == b"gone"
            assert cl.set(b"persist", b"still-here", px=20000)
            assert cl.persist(b"persist")
            proc.kill()
            proc.wait(timeout=6)
        time.sleep(0.33)
        with server("nazo", binary, core, directory=db, sync=True) as (addr, proc), client(addr) as cl:
            assert cl.get(b"survive") == b"\x00payload"
            assert cl.get(b"expire") is None and cl.get(b"remove") is None
            assert cl.get(b"persist") == b"still-here" and cl.pttl(b"persist") == -1
            proc.kill()
            proc.wait(timeout=6)
        journals = [p for p in db.iterdir() if p.is_file() and p.stat().st_size > 8]
        assert len(journals) == 1, journals
        wal = journals[0]
        with wal.open("r+b") as fp:
            fp.seek(-1, os.SEEK_END)
            last = fp.read(1)[0]
            fp.seek(-1, os.SEEK_END)
            fp.write(bytes([last ^ 0x01]))
            fp.flush()
            os.fsync(fp.fileno())
        bad = subprocess.run([binary, "127.0.0.1:0", "16", db], capture_output=True, timeout=6)
        assert bad.returncode != 0 and not bad.stdout and b"checksum" in bad.stderr.lower(), bad.stderr
    return {"observed_ACKs": 6, "retained_value": True, "expiry": True, "deletion": True,
            "persist": True, "complete_crc_damage_refused": True}


def main():
    p = argparse.ArgumentParser()
    for item in ("nazo", "redis", "valkey", "cli"):
        p.add_argument("--" + item, type=Path, required=True)
    p.add_argument("--cores", type=lambda s: list(map(int, s.split(","))), required=True)
    args = p.parse_args()
    with contextlib.ExitStack() as stack:
        installed = [stack.enter_context(server(arm, getattr(args, arm), args.cores[idx]))
                     for idx, arm in enumerate(("nazo", "redis", "valkey"))]
        addresses = [addr for addr, _ in installed]
        results = differential(addresses)
        nazo, process = installed[0]
        assert subprocess.check_output([args.cli, "-2", "-p", str(nazo[1]), "PING"]).strip() == b"PONG"
        results |= framed(nazo) | backpressure(nazo, process.pid)
    results["cap"] = cap(args.nazo, args.cores[0])
    results["recovery"] = recovery(args.nazo, args.cores[0])
    results["redis_py"] = redis.__version__
    results["nazo_elf_sha256"] = hashlib.file_digest(args.nazo.open("rb"), "sha256").hexdigest()
    print(json.dumps(results, sort_keys=True))


if __name__ == "__main__":
    main()
