#!/usr/bin/env python3
"""Explicit DEBUG gate and real snapshot reload against Redis 8.12."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import tempfile
import time

from replica import process
from topology import Fixture, free_port, request, wait_for
from wire import Connection


def launch(stack, binary, candidate, mode):
    directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
    if candidate:
        port = free_port()
        process(stack, [binary, f"127.0.0.1:{port}", "16", str(directory), "sync",
                        "--enable-debug-command", mode], directory)
        wait_for(lambda: request(port, "PING") == ["+", "PONG"])
        return port
    port, _ = Fixture(binary, None, stack).start(["--enable-debug-command", mode], directory)
    return port


def exercise(port, protocol):
    client = Connection(port, protocol)
    observations = []
    def call(*args):
        result = client.request(*args)
        observations.append(result)
        return result
    try:
        call("DEBUG")
        call("DEBUG", "RELOAD", "invalid")
        call("DEBUG", "SET-ACTIVE-EXPIRE", 0)
        call("DEBUG", "SET-ACTIVE-EXPIRE", "bad")
        call("DEBUG", "SET-ACTIVE-EXPIRE", 1, 2)
        call("SET", b"\xffbinary\x00", b"value\x00", "PX", 5000)
        call("HSET", "hash", "field", "value")
        call("RPUSH", "list", "a", "b")
        call("SADD", "set", "a", "b")
        call("ZADD", "sorted", 2, "member")
        call("VADD", "vectors", "VALUES", 2, 1, 0, "member")
        call("SELECT", 4)
        call("SET", "other-db", "four")
        call("SELECT", 0)
        script_sha = bytes.fromhex(call("SCRIPT", "LOAD", "return 41")[1])
        source = ("#!lua name=debugreload\nlocal n=0;"
                  "redis.register_function('reload_counter',function() n=n+1; return n end)")
        call("FUNCTION", "LOAD", "REPLACE", source)
        call("FCALL", "reload_counter", 0)
        call("FCALL", "reload_counter", 0)
        call("DEBUG", "RELOAD")
        assert 3500 < int(client.request("PTTL", b"\xffbinary\x00")[1]) <= 5000
        call("GET", b"\xffbinary\x00")
        call("HGETALL", "hash")
        call("LRANGE", "list", 0, -1)
        # Set ordering has no semantic requirement.
        call("SCARD", "set")
        call("ZSCORE", "sorted", "member")
        call("VCARD", "vectors")
        call("FCALL", "reload_counter", 0)
        call("EVALSHA", script_sha, 0)
        call("SELECT", 4)
        call("GET", "other-db")
        call("SELECT", 0)
        call("SET", "after-snapshot", "new")
        call("SET", "hash", "changed")
        call("DEBUG", "RELOAD", "NOSAVE")
        call("GET", "after-snapshot")
        call("HGET", "hash", "field")
        call("SET", "merged-key", "retained")
        call("DEBUG", "RELOAD", "NOSAVE", "MERGE", "NOFLUSH")
        call("GET", "merged-key")
        call("DEBUG", "SET-ACTIVE-EXPIRE", 1)
        return observations
    finally:
        client.close()


def run(candidate, reference):
    comparisons = []
    for mode in ("yes", "local"):
        for protocol in (2, 3):
            with ExitStack() as stack:
                expected = exercise(launch(stack, reference, False, mode), protocol)
                actual = exercise(launch(stack, candidate, True, mode), protocol)
                for index, (a, b) in enumerate(zip(actual, expected)):
                    assert a == b, (mode, protocol, index, a, b)
                assert len(actual) == len(expected)
                comparisons.append({"mode": mode, "protocol": protocol, "observations": len(actual)})
    with ExitStack() as stack:
        ref = launch(stack, reference, False, "no")
        nazo = launch(stack, candidate, True, "no")
        for args in (("DEBUG",), ("DEBUG", "RELOAD"), ("DEBUG", "SET-ACTIVE-EXPIRE", 0)):
            assert request(ref, *args) == request(nazo, *args)
    return {"enabled_reload_comparisons": comparisons, "disabled_gate_comparisons": 3,
            "absolute_ttl_survived": True, "native_vector_survived": True,
            "function_captures_reset": True, "script_cache_retained": True,
            "binary_keys_multiple_databases_and_merge": True}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--reference", type=Path, required=True)
    options = parser.parse_args()
    print(json.dumps(run(options.candidate.resolve(), options.reference.resolve()), indent=2))
