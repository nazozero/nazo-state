#!/usr/bin/env python3
"""Ordered Search mutations on an existing replication connection.

Initial snapshots are empty so document ordering is determined by the recorded
commands. Catalog mutations must keep the replication history and preserve
SKIPINITIALSCAN; a reconnect/full snapshot cannot stand in for those effects.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import tempfile

from matrix import reference, settle_reference_index
from replication_offsets import eventually, info
from rdb_search import canonical, encoded
from streams import server
from wire import Connection, recording


def stages():
    yield "create and data order", [
        ("FT.CREATE", "i", "PREFIX", 1, "doc:", "SCHEMA", "title", "AS", "t", "TEXT", "n", "NUMERIC", "SORTABLE"),
        ("HSET", "doc:c", "title", "red", "n", 3),
        ("HSET", "doc:a", "title", "red", "n", 1),
        ("HSET", "doc:b", "title", "blue", "n", 2),
    ], [("FT.SEARCH", "i", "*", "NOCONTENT")]
    yield "unindexed field preserves IDs", [
        ("HSET", "doc:a", "memo", 0), ("HINCRBY", "doc:a", "memo", 2),
    ], [("FT.SEARCH", "i", "*", "NOCONTENT")]
    yield "alias and dictionary", [
        ("FT.ALIASADD", "alias", "i"), ("FT.DICTADD", "words", "hello", "world"),
        ("FT.DICTDEL", "words", "hello"),
    ], [("FT.SEARCH", "alias", "*", "NOCONTENT"), ("FT.DICTDUMP", "words")]
    yield "skip initial scan", [
        ("FT.SYNUPDATE", "i", "colors", "SKIPINITIALSCAN", "red", "crimson"),
    ], [("FT.SEARCH", "i", "crimson", "NOCONTENT", "SORTBY", "n")]
    yield "EXEC order", [
        ("MULTI",), ("HSET", "doc:d", "title", "red", "n", 4),
        ("FT.SYNUPDATE", "i", "colors", "SKIPINITIALSCAN", "red", "crimson", "maroon"),
        ("HSET", "doc:e", "title", "red", "n", 5), ("EXEC",),
    ], [("FT.SEARCH", "i", word, "NOCONTENT", "SORTBY", "n") for word in ("red", "crimson", "maroon")]
    yield "Lua order", [
        ("EVAL", "redis.call('HSET','doc:f','title','red','n',6); "
         "redis.call('FT.SYNUPDATE','i','colors','SKIPINITIALSCAN','red','crimson','maroon','ruby'); "
         "redis.call('HSET','doc:g','title','red','n',7); return 1", 0),
    ], [("FT.SEARCH", "i", word, "NOCONTENT", "SORTBY", "n") for word in ("maroon", "ruby")]
    yield "schema extension", [
        ("HSET", "doc:a", "extra", "earlier"),
        ("FT.ALTER", "i", "SCHEMA", "ADD", "extra", "TEXT"),
        ("HSET", "doc:b", "extra", "later"),
    ], [("FT.SEARCH", "i", "@extra:earlier|@extra:later", "NOCONTENT", "SORTBY", "n")]
    yield "alias replacement", [
        ("FT.ALIASDEL", "alias"), ("FT.ALIASADD", "alias", "i"),
        ("FT.ALIASUPDATE", "alias", "i"),
    ], [("FT.SEARCH", "alias", "*", "NOCONTENT", "SORTBY", "n")]
    yield "explicit rescan", [
        ("FT.SYNUPDATE", "i", "colors", "red", "crimson", "maroon", "ruby", "scarlet"),
    ], [("FT.SEARCH", "i", "scarlet", "NOCONTENT", "SORTBY", "n")]
    yield "drop keeps values", [("FT.DROP", "i", "KEEPDOCS")], [
        ("FT._LIST",), ("HGET", "doc:a", "title"), ("FT.SEARCH", "alias", "*", "NOCONTENT"),
    ]
    yield "drop deletes values", [
        ("FT.CREATE", "i", "PREFIX", 1, "doc:", "SCHEMA", "title", "TEXT"),
        ("FT.DROPINDEX", "i", "DD"),
    ], [("FT._LIST",), ("EXISTS", "doc:a", "doc:b", "doc:c", "doc:d", "doc:e", "doc:f", "doc:g")]


def flow(first, second, protocol, source_redis):
    rows = []
    with closing(Connection(first, protocol)) as primary, closing(Connection(second, protocol)) as replica:
        if source_redis:
            assert primary.request("CONFIG", "SET", "repl-diskless-sync-delay", 0) == ["+", "OK"]
        assert replica.request("REPLICAOF", "127.0.0.1", first) == ["+", "OK"]
        assert eventually(lambda: info(replica).get("master_link_status") == "up", 8), info(replica)
        initial = info(primary)["master_replid"]
        def request(client, phase, command):
            reply = client.request(*command)
            rows.append((phase, command, reply))
            return reply
        for phase, commands, queries in stages():
            for command in commands:
                reply = request(primary, phase, command)
                settle_reference_index(primary, command, reply)
            # A separate indexed query is unnecessary for the barrier key. WAIT
            # proves application of all earlier bytes on this exact connection.
            assert primary.request("SET", "replication:barrier", phase) == ["+", "OK"]
            waited = request(primary, phase, ("WAIT", 1, 5000))
            assert waited == [":", "1"], (phase, waited, info(replica))
            assert eventually(lambda: replica.request("GET", "replication:barrier") == ["$", phase.encode().hex()], 5)
            if phase not in ("drop keeps values", "drop deletes values"):
                for client in (primary, replica):
                    settle_reference_index(client, ("FT.CREATE", "i"), ["+", "OK"])
            current = info(primary)["master_replid"]
            rows.append((phase, ("history retained",), current == initial))
            for command in queries:
                request(replica, phase, command)
        for command in (("COMMAND", "INFO", "_FT.SYNUPDATE", "_FT._CREATEIFNX"),
                        ("_FT._CREATEIFNX", "private", "SCHEMA", "n", "NUMERIC"),
                        ("FT._LIST",)):
            request(replica, "client admission", command)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--redis-server", required=True)
    parser.add_argument("--modules", type=Path, required=True)
    parser.add_argument("--candidate")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    total = differences = 0
    with args.output.open("w") as output:
        def compare(scope, expected, actual):
            nonlocal total, differences
            for left, right in zip(expected, actual, strict=True):
                assert left[:2] == right[:2]
                phase, command, answer = left
                equal = canonical(command, answer) == canonical(command, right[2])
                total += 1; differences += not equal
                output.write(json.dumps(dict(scope=scope, phase=phase, request_hex=encoded(command),
                                             reference=answer, candidate=right[2], equal=equal)) + "\n")
            output.flush()
        for protocol in (2, 3):
            with reference(args, "distribution") as first, reference(args, "distribution") as second:
                with recording() as raw:
                    expected = flow(first, second, protocol, True)
                output.write(json.dumps(dict(scope=dict(protocol=protocol, direction="reference"), raw_observations=raw)) + "\n")
            if not args.candidate:
                compare(dict(protocol=protocol, direction="reference"), expected, expected)
                continue
            for mode in (None, "sync"):
                for direction in ("from-redis", "to-redis", "native"):
                    scope = dict(protocol=protocol, mode=mode or "memory", direction=direction)
                    with ExitStack() as stack:
                        path = Path(stack.enter_context(tempfile.TemporaryDirectory()))
                        (path/"first").mkdir(); (path/"second").mkdir()
                        first = stack.enter_context(reference(args, "distribution") if direction == "from-redis" else server(args.candidate, path/"first", mode))
                        second = stack.enter_context(reference(args, "distribution") if direction == "to-redis" else server(args.candidate, path/"second", mode))
                        with recording() as raw:
                            try:
                                actual = flow(first, second, protocol, direction == "from-redis")
                            finally:
                                output.write(json.dumps(dict(scope=scope, raw_observations=raw)) + "\n")
                                output.flush()
                        compare(scope, expected, actual)
        output.write(json.dumps(dict(summary=True, observations=total, differences=differences)) + "\n")
    print(json.dumps(dict(observations=total, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == "__main__":
    main()
