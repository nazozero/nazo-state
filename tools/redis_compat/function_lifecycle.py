#!/usr/bin/env python3
"""Executable Redis 8.12 FUNCTION lifecycle oracle for the optional Lua adapter."""
import argparse
import json
import socket
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, running
from wire import Connection

ORIGINAL = b"#!lua name=f\nredis.register_function('g',function() return 7 end)"
REPLACEMENT = ORIGINAL.replace(b"return 7", b"return 9")
BROKEN = REPLACEMENT + b"\nerror('do not publish')"
STATEFUL = b"""#!lua name=stateful
local n = 0
redis.register_function('advance', function()
    n = n + 1
    return n
end)
"""
COMPRESSED = b"#!lua name=long\n-- " + b"x" * 4096 + b"\nredis.register_function('long',function() return 13 end)"


def exercise(port, protocol, *, redis_config=False):
    client = Connection(port, protocol)
    rows = {}
    def command(name, args, tag, value=None):
        got = client.request(*args)
        assert got[0] == tag and (value is None or got[1] == value), (name, got)
        rows[name] = got
        return got[1]
    def call(name, value, fixture):
        command(fixture, ["FCALL", name, 0], ":", str(value))
    def snapshot(name):
        data = command(name, ["FUNCTION", "DUMP"], "$")
        assert data
        return bytes.fromhex(data)
    try:
        command("empty", ["FUNCTION", "FLUSH", "SYNC"], "+", "OK")
        snapshot("empty dump")
        if redis_config:
            command("uncompressed oracle", ["CONFIG", "SET", "rdbcompression", "no"], "+", "OK")
        command("load", ["FUNCTION", "LOAD", ORIGINAL], "$", "66")
        call("g", 7, "original")
        single = snapshot("single dump")
        command("failed replace", ["FUNCTION", "LOAD", "REPLACE", BROKEN], "-")
        call("g", 7, "original after failed replace")
        command("flushdb", ["FLUSHDB"], "+", "OK")
        command("flushall", ["FLUSHALL"], "+", "OK")
        call("g", 7, "code survives keyspace flush")
        command("replacement", ["FUNCTION", "LOAD", "REPLACE", REPLACEMENT], "$", "66")
        command("default append conflict", ["FUNCTION", "RESTORE", single], "-")
        call("g", 9, "replacement survives append conflict")
        corrupt = single[:-1] + bytes([single[-1] ^ 1])
        command("corrupt restore", ["FUNCTION", "RESTORE", corrupt, "FLUSH"], "-")
        call("g", 9, "replacement survives corrupt restore")
        command("restore replace", ["FUNCTION", "RESTORE", single, "REPLACE"], "+", "OK")
        call("g", 7, "restored original")
        command("load closure", ["FUNCTION", "LOAD", STATEFUL], "$", "737461746566756c")
        call("advance", 1, "first closure call")
        call("advance", 2, "second closure call")
        multi = snapshot("two libraries dump")
        command("restore flush", ["FUNCTION", "RESTORE", multi, "FLUSH"], "+", "OK")
        call("g", 7, "restored first library")
        call("advance", 1, "closure recreated from source")
        command("flush libraries", ["FUNCTION", "FLUSH", "SYNC"], "+", "OK")
        if redis_config:
            command("compression on", ["CONFIG", "SET", "rdbcompression", "yes"], "+", "OK")
        command("load compressible source", ["FUNCTION", "LOAD", COMPRESSED], "$", "6c6f6e67")
        compressed = snapshot("compressible dump")
        command("compressed restore", ["FUNCTION", "RESTORE", compressed, "FLUSH"], "+", "OK")
        call("long", 13, "call after compressed restore")
        rows["source lengths"] = [len(x) for x in (ORIGINAL, STATEFUL, COMPRESSED)]
        return rows
    finally:
        client.close()


def exchange(source_port, target_port, protocol):
    """Compare executable behavior, not arbitrary serialization order."""
    source = Connection(source_port, protocol)
    target = Connection(target_port, protocol)
    try:
        assert source.request("FUNCTION", "LOAD", "REPLACE", ORIGINAL) == ["$", "66"]
        tag, payload = source.request("FUNCTION", "DUMP")
        assert tag == "$"
        assert target.request("FUNCTION", "RESTORE", bytes.fromhex(payload), "FLUSH") == ["+", "OK"]
        assert target.request("FCALL", "g", 0) == [":", "7"]
        # Loading a second copy with the default APPEND policy must fail
        # without clearing or partially modifying the existing catalog.
        conflict = target.request("FUNCTION", "RESTORE", bytes.fromhex(payload))
        assert conflict[0] == "-"
        assert target.request("FCALL", "g", 0) == [":", "7"]
        return {"bytes": len(payload) // 2, "call": "7", "default_append_conflict": conflict}
    finally:
        source.close()
        target.close()


def import_compressed(port, protocol, reference_rows):
    tag, raw = reference_rows["compressible dump"]
    payload = bytes.fromhex(raw)
    assert tag == "$" and payload[:2] == b"\xf5\xc3"
    peer = Connection(port, protocol)
    try:
        assert peer.request("FUNCTION", "RESTORE", payload, "FLUSH") == ["+", "OK"]
        assert peer.request("FCALL", "LONG", 0) == [":", "13"]
        return {"bytes": len(payload), "call": 13}
    finally:
        peer.close()


def reference_restart(binary, protocol):
    """A process restart tests persisted source, not the DUMP exchange path."""
    binary = str(Path(binary).resolve())
    with TemporaryDirectory() as scratch:
        directory = Path(scratch)
        def start():
            with socket.socket() as reservation:
                reservation.bind(("127.0.0.1", 0))
                port = reservation.getsockname()[1]
            return running([binary, "--bind", "127.0.0.1", "--port", str(port),
                            "--save", "", "--logfile", str(directory / "redis.log")], directory, port)
        with start() as port:
            client = Connection(port, protocol)
            try:
                assert client.request("FUNCTION", "LOAD", STATEFUL) == ["$", "737461746566756c"]
                assert client.request("FCALL", "advance", 0) == [":", "1"]
                assert client.request("FCALL", "advance", 0) == [":", "2"]
                assert client.request("SAVE") == ["+", "OK"]
            finally:
                client.close()
        assert (directory / "dump.rdb").is_file()
        with start() as port:
            client = Connection(port, protocol)
            try:
                after = client.request("FCALL", "advance", 0)
                assert after == [":", "1"]
                return {"before_restart": 2, "after_restart": after}
            finally:
                client.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--redis-server", required=True)
    parser.add_argument("--nazo-server", type=lambda p: Path(p).resolve())
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    reports = {}
    for protocol in (2, 3):
        restart = reference_restart(args.redis_server, protocol)
        with reference(args, "bare") as oracle:
            reference_rows = exercise(oracle, protocol, redis_config=True)
            if args.nazo_server is None:
                with reference(args, "bare") as peer:
                    reports[protocol] = {"reference": reference_rows,
                                         "reference_self_check": exchange(oracle, peer, protocol),
                                         "reference_restart": restart}
                continue
            with TemporaryDirectory() as scratch, running(
                [args.nazo_server, "127.0.0.1:0", "32"], Path(scratch),
            ) as candidate:
                reports[protocol] = {
                    "reference": reference_rows,
                    "reference_restart": restart,
                    "candidate": exercise(candidate, protocol),
                    "redis_to_nazo": exchange(oracle, candidate, protocol),
                    "nazo_to_redis": exchange(candidate, oracle, protocol),
                    "redis_compressed_to_nazo": import_compressed(candidate, protocol, reference_rows),
                }
    args.output.write_text(json.dumps(reports, indent=2) + "\n")
    print(f"Function lifecycle observations: {sum(len(x.get('candidate', x['reference'])) for x in reports.values())}")


if __name__ == "__main__":
    main()
