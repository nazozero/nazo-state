#!/usr/bin/env python3
"""Executable Redis 8.12 FUNCTION lifecycle oracle for the optional Lua adapter."""
import argparse
import json
import socket
from pathlib import Path
from tempfile import TemporaryDirectory

from servers import reference, running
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
        stats_tag = "%" if protocol == 3 else "*"
        command("stats empty", ["FUNCTION", "STATS"], stats_tag)
        help_rows = command("help", ["FUNCTION", "HELP"], "*")
        assert all(x[0] == "+" for x in help_rows), help_rows
        assert all(any(x[1].startswith(verb) for x in help_rows)
                   for verb in ("LOAD", "RESTORE", "STATS", "DUMP", "LIST")), help_rows
        command("stats syntax", ["FUNCTION", "STATS", "extra"], "-")
        command("help syntax", ["FUNCTION", "HELP", "extra"], "-")
        if redis_config:
            command("uncompressed oracle", ["CONFIG", "SET", "rdbcompression", "no"], "+", "OK")
        command("load", ["FUNCTION", "LOAD", ORIGINAL], "$", "66")
        call("g", 7, "original")
        command("clear script cache only", ["SCRIPT", "FLUSH", "ASYNC"], "+", "OK")
        call("g", 7, "function survives script cache flush")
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
        command("stats two libraries", ["FUNCTION", "STATS"], stats_tag)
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
        command("stats one library", ["FUNCTION", "STATS"], stats_tag)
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


READ_ONLY = b"""#!lua name=readonly
redis.register_function{
    FuNcTiOn_NaMe = "fetch",
    callback = function(keys) return redis.call("GET", keys[1]) end,
    description = "read one key",
    flags = {"NO-WRITES"},
}
"""
DENIED_WRITE = b"""#!lua name=denied
redis.register_function{
    function_name = "denied",
    callback = function(keys) return redis.call("SET", keys[1], "changed") end,
    flags = {"no-writes"},
}
redis.register_function{
    function_name = "caught",
    callback = function(keys)
        local result = redis.pcall("SET", keys[1], "changed")
        if type(result) ~= "table" or not result.err then return "missed denial" end
        return redis.call("GET", keys[1])
    end,
    flags = {"no-writes"},
}
"""
UNMARKED = b"""#!lua name=unmarked
local n = 0
redis.register_function("unmarked", function() n = n+1; return n end)
"""


def readonly(port, protocol):
    peer = Connection(port, protocol)
    rows = {}
    def check(label, args, want):
        got = peer.request(*args)
        assert (got[0] == "-" if want == "-" else got == want), (label, got, want)
        rows[label] = got
    try:
        check("initial value", ["SET", "ro-key", "original"], ["+", "OK"])
        for name, source in [("readonly", READ_ONLY), ("denied", DENIED_WRITE), ("unmarked", UNMARKED)]:
            check("load " + name, ["FUNCTION", "LOAD", "REPLACE", source], ["$", name.encode().hex()])
        for verb in ("FCALL", "FCALL_RO"):
            check(verb + " reads", [verb, "FETCH", 1, "ro-key"], ["$", b"original".hex()])
            check(verb + " rejects write", [verb, "denied", 1, "ro-key"], "-")
            check(verb + " catches denied write", [verb, "caught", 1, "ro-key"], ["$", b"original".hex()])
            check(verb + " preserves value", ["GET", "ro-key"], ["$", b"original".hex()])
        check("FCALL_RO key extraction", ["COMMAND", "GETKEYS", "FCALL_RO", "fetch", 1, "ro-key"],
              ["*", [["$", b"ro-key".hex()]]])
        check("ACL configure read-only caller", ["ACL", "SETUSER", "rofn", "on", ">testing", "~ro-key", "+fcall_ro", "+get"],
              ["+", "OK"])
        principal = Connection(port, protocol)
        try:
            assert principal.request("AUTH", "rofn", "testing") == ["+", "OK"]
            allowed = principal.request("FCALL_RO", "fetch", 1, "ro-key")
            denied = principal.request("FCALL_RO", "fetch", 1, "other")
            assert allowed == ["$", b"original".hex()] and denied[0] == "-", (allowed, denied)
            rows["ACL allows declared key"], rows["ACL denies undelegated key"] = allowed, denied
        finally:
            principal.close()
        check("plain callback rejected", ["FCALL_RO", "unmarked", 0], "-")
        check("rejected callback did not run", ["FCALL", "unmarked", 0], [":", "1"])
        list_args = ["FUNCTION", "LIST", "LIBRARYNAME", "readonly", "WITHCODE"]
        metadata = peer.request(*list_args)
        assert metadata[0] == "*" and len(metadata[1]) == 1, metadata
        rows["metadata"] = metadata
        dump = peer.request("FUNCTION", "DUMP")
        assert dump[0] == "$", dump
        check("restore with flag", ["FUNCTION", "RESTORE", bytes.fromhex(dump[1]), "FLUSH"], ["+", "OK"])
        check("restored metadata", list_args, metadata)
        check("restored read-only callback", ["FCALL_RO", "fetch", 1, "ro-key"], ["$", b"original".hex()])
        check("restored no-writes", ["FCALL", "denied", 1, "ro-key"], "-")
        bad = READ_ONLY.replace(b"NO-WRITES", b"invalid-flag")
        check("unknown registration flag rejected", ["FUNCTION", "LOAD", "REPLACE", bad], "-")
        check("failed registration preserves metadata", list_args, metadata)
        return rows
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
            reference_ro = readonly(oracle, protocol)
            if args.nazo_server is None:
                with reference(args, "bare") as peer:
                    reports[protocol] = {"reference": reference_rows,
                                         "reference_self_check": exchange(oracle, peer, protocol),
                                         "reference_restart": restart}
                continue
            with TemporaryDirectory() as scratch, running(
                [args.nazo_server, "127.0.0.1:0", "32"], Path(scratch),
            ) as candidate:
                candidate_ro = readonly(candidate, protocol)
                for key, want in reference_ro.items():
                    got = candidate_ro[key]
                    assert (got[0] == "-" if want[0] == "-" else got == want), (protocol, key, got, want)
                candidate_rows = exercise(candidate, protocol)
                for key in ("stats empty", "stats two libraries", "stats one library"):
                    assert candidate_rows[key] == reference_rows[key], (protocol, key, candidate_rows[key], reference_rows[key])
                reports[protocol] = {
                    "readonly_reference": reference_ro,
                    "readonly_candidate": candidate_ro,
                    "reference": reference_rows,
                    "reference_restart": restart,
                    "candidate": candidate_rows,
                    "redis_to_nazo": exchange(oracle, candidate, protocol),
                    "nazo_to_redis": exchange(candidate, oracle, protocol),
                    "redis_compressed_to_nazo": import_compressed(candidate, protocol, reference_rows),
                }
    args.output.write_text(json.dumps(reports, indent=2) + "\n")
    print(f"Function lifecycle observations: {sum(len(x.get('candidate', x['reference'])) for x in reports.values())}")


if __name__ == "__main__":
    main()
