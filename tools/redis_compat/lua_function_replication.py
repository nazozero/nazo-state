#!/usr/bin/env python3
"""Standalone Redis/Nazo function catalog and ordered data replication."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import tempfile

from replica import fields, process
from topology import free_port, request, wait_for
from wire import Connection


def library(name, delta, reader):
    return (f"#!lua name={name}\n"
            f"redis.register_function('{name}write',function(k) "
            f"return redis.call('INCRBY',k[1],{delta}) end)\n"
            "redis.register_function{"
            f"function_name='{reader}',flags={{'no-writes'}},"
            "callback=function(k) return redis.call('GET',k[1]) end}")


def run(primary, replica, redis):
    with ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        ports = [free_port(), free_port()]
        for port, binary in zip(ports, (primary, replica)):
            cwd = root / str(port)
            cwd.mkdir()
            argv = ([binary, "--bind", "127.0.0.1", "--port", str(port), "--save", "",
                     "--appendonly", "no", "--repl-diskless-sync-delay", "0"]
                    if binary == redis else [binary, f"127.0.0.1:{port}", "32"])
            process(stack, argv, cwd)
            wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        a, b = [stack.enter_context(closing(Connection(port))) for port in ports]
        ok = ["+", "OK"]
        queued = ["+", "QUEUED"]

        def check(got, expected):
            assert got == expected, (got, expected)
            return got

        def observed(value):
            want = ["$", str(value).encode().hex()]
            wait_for(lambda: b.request("GET", "counter") == want)
            return check(b.request("FCALL_RO", "view", 1, "counter"), want)

        check(a.request("SET", "counter", 1), ok)
        check(a.request("FUNCTION", "LOAD", library("current", 2, "view")), ["$", "63757272656e74"])
        check(b.request("FUNCTION", "LOAD", library("old", 23, "previous")), ["$", "6f6c64"])
        check(b.request("FCALL", "oldwrite", 1, "before-sync"), [":", "23"])
        check(b.request("REPLICAOF", "127.0.0.1", ports[0]), ok)
        sync = observed(1)
        check(b.request("FCALL_RO", "previous", 1, "counter"), ["-", "ERR Function not found"])
        check(a.request("FCALL", "currentwrite", 1, "counter"), [":", "3"])
        standalone = observed(3)
        check(a.request("MULTI"), ok)
        for cmd in (("FCALL", "currentwrite", 1, "counter"),
                    ("INCR", "counter"), ("FCALL", "currentwrite", 1, "counter")):
            check(a.request(*cmd), queued)
        check(a.request("EXEC"), ["*", [[":", "5"], [":", "6"], [":", "8"]]])
        transaction = observed(8)
        check(a.request("MULTI"), ok)
        check(a.request("FUNCTION", "LOAD", "REPLACE", library("current", 1, "view")), queued)
        check(a.request("FCALL", "currentwrite", 1, "counter"), queued)
        check(a.request("EXEC"), ["*", [["$", "63757272656e74"], [":", "9"]]])
        replacement = observed(9)
        check(a.request("WAIT", 1, 3000), [":", "1"])
        before = fields(ports[0], "stats").get("sync_partial_ok")
        check(a.request("CLIENT", "KILL", "TYPE", "replica"), [":", "1"])
        check(a.request("FUNCTION", "LOAD", "REPLACE", library("current", 2, "newview")), ["$", "63757272656e74"])
        check(a.request("INCR", "counter"), [":", "10"])
        wait_for(lambda: b.request("FCALL_RO", "newview", 1, "counter") == ["$", "3130"])
        check(b.request("FCALL_RO", "view", 1, "counter"), ["-", "ERR Function not found"])
        after = fields(ports[0], "stats").get("sync_partial_ok")
        if primary == redis:
            assert int(after) > int(before), (before, after)
        check(b.request("REPLICAOF", "NO", "ONE"), ok)
        promoted = check(b.request("FCALL", "currentwrite", 1, "counter"), [":", "12"])
        return {"full_sync": sync, "standalone": standalone, "exec": transaction,
                "replace_in_exec": replacement, "reconnect": ["$", "3130"],
                "promoted": promoted, "partial_sync": None if before is None else int(after) - int(before)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--redis-server", required=True, type=lambda s: str(Path(s).resolve()))
    parser.add_argument("--nazo-server", required=True, type=lambda s: str(Path(s).resolve()))
    args = parser.parse_args()
    for source, primary in (("redis", args.redis_server), ("nazo", args.nazo_server)):
        for target, replica in (("redis", args.redis_server), ("nazo", args.nazo_server)):
            result = run(primary, replica, args.redis_server)
            print(json.dumps({"from": source, "to": target, **result}), flush=True)


if __name__ == "__main__":
    main()
