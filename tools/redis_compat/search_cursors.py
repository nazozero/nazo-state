#!/usr/bin/env python3
"""Cursor identity across ordinary, transaction and Lua Search commands.

Only opaque cursor identifiers are mapped for comparison. Raw replies retain
their original identifiers, array/map types, row ordering and error messages.
"""
import argparse
from contextlib import ExitStack
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


AGGREGATE = [
    "FT.AGGREGATE", "i", "*", "LOAD", 1, "@n", "SORTBY", 2, "@n", "ASC",
    "WITHCURSOR", "COUNT", 1,
]
SCENARIOS = (
    "exec-start", "lua-start", "exec-read", "lua-read", "exec-drop-create",
    "lua-drop-create", "exec-flush-create", "lua-flush-create", "exec-alter",
)
CAPACITY_SCENARIOS = (
    "capacity-other-index", "capacity-recreate", "capacity-flush",
    "capacity-flush-gc", "capacity-delete", "capacity-exhaust",
)


def requests(scenario):
    for request in (
        ["SELECT", 0], ["FLUSHALL"], ["FT.CREATE", "i", "SCHEMA", "n", "NUMERIC"],
        ["HSET", "a", "n", 1], ["HSET", "b", "n", 2], ["HSET", "c", "n", 3],
    ):
        yield request, None
    if scenario.startswith("capacity-"):
        for _ in range(128):
            yield AGGREGATE, "plain"
        yield AGGREGATE, "plain"  # The current index's 129th cursor is rejected.
        command = AGGREGATE
        if scenario == "capacity-other-index":
            yield ["FT.CREATE", "j", "SCHEMA", "n", "NUMERIC"], None
            command = [AGGREGATE[0], "j", *AGGREGATE[2:]]
        elif scenario == "capacity-recreate":
            yield ["FT.DROPINDEX", "i"], None
            yield ["FT.CREATE", "i", "SCHEMA", "n", "NUMERIC"], None
        elif scenario in ("capacity-flush", "capacity-flush-gc"):
            yield ["FLUSHALL"], None
            yield ["FT.CREATE", "i", "SCHEMA", "n", "NUMERIC"], None
            if scenario.endswith("-gc"):
                yield ["FT.CURSOR", "GC", "i", 0], None
            yield ["HSET", "a", "n", 1], None
            yield ["HSET", "b", "n", 2], None
        elif scenario == "capacity-delete":
            yield ["FT.CURSOR", "DEL", "i", "<cursor>"], None
        else:
            yield ["FT.CURSOR", "READ", "i", "<cursor>", "COUNT", 10], "plain"
        yield command, "plain"
        return
    if scenario == "exec-start":
        yield ["MULTI"], None
        yield AGGREGATE, None
        yield ["EXEC"], "exec"
    elif scenario == "lua-start":
        yield ["EVAL", "return redis.call('FT.AGGREGATE','i','*','LOAD',1,'@n',"
               "'SORTBY',2,'@n','ASC','WITHCURSOR','COUNT',1)", 0], "plain"
    else:
        yield AGGREGATE, "plain"
    if scenario == "exec-read":
        yield ["MULTI"], None
        yield ["FT.CURSOR", "READ", "i", "<cursor>"], None
        yield ["EXEC"], "exec"
    elif scenario == "lua-read":
        yield ["EVAL", "return redis.call('FT.CURSOR','READ','i',ARGV[1])",
               0, "<cursor>"], "plain"
    elif scenario in ("exec-drop-create", "exec-flush-create"):
        yield ["MULTI"], None
        yield (["FT.DROPINDEX", "i"] if "drop" in scenario else ["FLUSHDB"]), None
        yield ["FT.CREATE", "i", "SCHEMA", "n", "NUMERIC"], None
        yield ["EXEC"], None
    elif scenario in ("lua-drop-create", "lua-flush-create"):
        first = "redis.call('FT.DROPINDEX','i')" if "drop" in scenario else "redis.call('FLUSHDB')"
        yield ["EVAL", first + "; return redis.call('FT.CREATE','i','SCHEMA','n','NUMERIC')", 0], None
    elif scenario == "exec-alter":
        yield ["MULTI"], None
        yield ["FT.ALTER", "i", "SCHEMA", "ADD", "a", "TEXT"], None
        yield ["EXEC"], None
    yield ["FT.CURSOR", "READ", "i", "<cursor>"], "plain"
    yield ["FT.CURSOR", "READ", "i", "<cursor>"], "plain"
    yield ["FT.CURSOR", "DEL", "i", "<cursor>"], None


def normalize(reply, page, cursor):
    result = deepcopy(reply)
    body = result
    if page == "exec" and body[0] == "*" and body[1]:
        body = body[1][0]
    if page and body[0] == "*" and len(body[1]) == 2 and body[1][1][0] == ":":
        cursor = body[1][1][1]
        body[1][1][1] = "active" if int(cursor) else "0"

    def errors(node):
        if node[0] == "-":
            node[1] = node[1].replace("id: " + cursor, "id: <cursor>")
        elif node[0] in ("*", "~", ">") and node[1] is not None:
            for child in node[1]:
                errors(child)
    errors(result)
    return result, cursor


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--redis-server", required=True)
    parser.add_argument("--modules", type=Path, required=True)
    args = parser.parse_args()
    failed = False
    for mode in (None, "sync-group"):
        for protocol in (2, 3):
            with ExitStack() as stack:
                directory = Path(stack.enter_context(TemporaryDirectory()))
                ports = (
                    stack.enter_context(reference(args, "distribution")),
                    stack.enter_context(server(args.candidate, directory, mode)),
                )
                clients = [Connection(port, protocol) for port in ports]
                for client in clients:
                    stack.callback(client.close)
                for scenario in SCENARIOS + (CAPACITY_SCENARIOS if mode is None else ()):
                    cursors = ["0", "0"]
                    for request, page in requests(scenario):
                        sent, replies, normalized = [], [], []
                        for index, client in enumerate(clients):
                            command = [cursors[index] if v == "<cursor>" else v for v in request]
                            reply = client.request(*command)
                            if index == 0:
                                settle_reference_index(client, command, reply)
                            comparison, cursors[index] = normalize(reply, page, cursors[index])
                            sent.append(command)
                            replies.append(reply)
                            normalized.append(comparison)
                        equal = normalized[0] == normalized[1]
                        failed |= not equal
                        print(json.dumps(dict(
                            mode=mode or "memory", protocol=protocol, scenario=scenario,
                            requests=sent, reference=replies[0], candidate=replies[1], equal=equal,
                        )), flush=True)
    raise SystemExit(int(failed))


if __name__ == "__main__":
    main()
