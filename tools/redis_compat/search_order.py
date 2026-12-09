#!/usr/bin/env python3
"""Per-index document identifiers across writes, scripts and Sync recovery."""
import argparse
from contextlib import ExitStack
import json
import pathlib
import tempfile
import time
from matrix import reference
from search_quality import info
from streams import server
from wire import Connection


def setup():
    for name, field in (("a", "a"), ("b", "b")):
        yield ["FT.CREATE", name, "PREFIX", 1, "d:", "SCHEMA", field, "TEXT"]
    yield ["FT.CREATE", "j", "ON", "JSON", "PREFIX", 1, "j:", "SCHEMA", "$.a", "AS", "a", "TEXT"]
    for key in ("1", "2", "3"):
        yield ["HSET", "d:" + key, "a", "text", "b", "text", "u", 0]
        yield ["JSON.SET", "j:" + key, "$", '{"a":"text","u":0}']


def queries():
    for index in ("a", "b", "j"):
        yield ["FT.SEARCH", index, "*", "NOCONTENT", "SCORER", "DOCSCORE", "LIMIT", 0, 100]


def mutations():
    for request in [
        ["HSET", "d:1", "a", "text"],
        ["HSET", "d:2", "b", "text"],
        ["HSET", "d:3", "u", 0],
        ["HINCRBY", "d:1", "u", 0],
        ["HSETNX", "d:3", "a", "text"],
        ["HDEL", "d:2", "u"],
        ["HSETEX", "d:2", "FIELDS", 1, "u", 0],
        ["HPEXPIRE", "d:3", 1000000, "FIELDS", 1, "u"],
        ["HPEXPIRE", "d:3", 1000000, "FIELDS", 1, "a"],
        ["HPERSIST", "d:3", "FIELDS", 1, "a"],
    ]:
        yield [request]
    yield [["MULTI"], ["HSET", "d:1", "b", "text"], ["HSET", "d:2", "a", "text"],
           ["HSET", "d:3", "u", 0], ["EXEC"]]
    yield [["EVAL", "redis.call('HSET',KEYS[1],'a','text'); redis.call('HSET',KEYS[2],'u','0'); return 1", 2, "d:1", "d:2"]]
    for request in [
        ["COPY", "d:1", "d:4"], ["RENAME", "d:2", "d:5"],
        ["COPY", "d:4", "d:1", "REPLACE"], ["RENAME", "d:5", "outside"],
        ["COPY", "outside", "d:6"], ["MOVE", "d:4", 1],
        ["JSON.SET", "j:1", "$.u", 1], ["JSON.SET", "j:2", "$.u", 0],
        ["JSON.NUMINCRBY", "j:3", "$.u", 0],
        ["JSON.MSET", "j:2", "$.u", 2, "j:1", "$.u", 2],
    ]:
        yield [request]
    yield [["MULTI"], ["COPY", "d:6", "d:7"], ["RENAME", "d:3", "d:8"],
           ["JSON.SET", "j:3", "$.u", 3], ["JSON.MSET", "j:2", "$.u", 3, "j:1", "$.u", 3], ["EXEC"]]
    yield [["DEL", "d:7", "d:8"]]
    yield [["HSET", "d:7", "a", "text", "b", "text"]]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--redis-server", required=True)
    parser.add_argument("--modules", type=pathlib.Path, required=True)
    args = parser.parse_args()
    failed = False
    for mode in (None, "sync-group"):
        for protocol in (2, 3):
            with ExitStack() as stack:
                directory = pathlib.Path(stack.enter_context(tempfile.TemporaryDirectory()))
                oracle = Connection(stack.enter_context(reference(args, "distribution")), protocol)
                stack.callback(oracle.close)
                def probe(actual, request, phase):
                    nonlocal failed
                    candidate, redis = actual.request(*request), oracle.request(*request)
                    equal = candidate == redis
                    failed |= not equal
                    print(json.dumps(dict(mode=mode or "memory", protocol=protocol, phase=phase,
                                          request=request, candidate=candidate, reference=redis, equal=equal)), flush=True)
                    if request[0] == "FT.CREATE" and redis == ["+", "OK"]:
                        deadline = time.monotonic() + 30
                        while info(oracle.request("FT.INFO", request[1]))["indexing"] != [":", "0"]:
                            if time.monotonic() >= deadline:
                                raise TimeoutError("Search initial scan")
                            time.sleep(.01)
                with server(args.candidate, directory, mode) as port:
                    actual = Connection(port, protocol)
                    try:
                        for request in setup(): probe(actual, request, "setup")
                        for group in mutations():
                            for request in group: probe(actual, request, "mutation")
                            for request in queries(): probe(actual, request, "query")
                    finally:
                        actual.close()
                if mode:
                    with server(args.candidate, directory, mode) as port:
                        actual = Connection(port, protocol)
                        try:
                            probe(actual, ["HSET", "d:1", "a", "text"], "write-before-first-query-after-reopen")
                            for request in queries(): probe(actual, request, "reopen")
                            probe(actual, ["EXPIRE", "d:1", 0], "expiry")
                            for request in queries(): probe(actual, request, "expiry")
                            probe(actual, ["HSET", "d:1", "u", 0], "recreate")
                            for request in queries(): probe(actual, request, "recreate")
                        finally:
                            actual.close()
    raise SystemExit(int(failed))


if __name__ == "__main__":
    main()
