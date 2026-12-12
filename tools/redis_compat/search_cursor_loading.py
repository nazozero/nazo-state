#!/usr/bin/env python3
"""Cursor materialization boundaries, live LOAD and original document identities.

Only opaque cursor IDs are mapped. Requests and original replies are retained;
row order, field order, page totals, types and errors must match exactly.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from search_cursors import normalize
from streams import server
from wire import Connection


PIPELINES = {
    "none": [],
    "load": ["LOAD", 1, "@u"],
    "load-n": ["LOAD", 1, "@n"],
    "load-sort": ["LOAD", 1, "@u", "SORTBY", 2, "@n", "ASC"],
    "sort-load": ["SORTBY", 2, "@n", "ASC", "LOAD", 1, "@u"],
    "sort": ["SORTBY", 2, "@n", "ASC"],
    "filter": ["LOAD", 2, "@u", "@n", "FILTER", "@n>1"],
    "limit": ["LOAD", 1, "@u", "LIMIT", 1, 2],
    "load-all": ["LOAD", "*"],
    "sort-load-all": ["SORTBY", 2, "@n", "ASC", "LOAD", "*"],
    "load-all-sort": ["LOAD", "*", "SORTBY", 2, "@n", "ASC"],
    "load-sort-load": ["LOAD", 1, "@u", "SORTBY", 2, "@n", "ASC", "LOAD", 1, "@u"],
    "sort-load-n": ["SORTBY", 2, "@n", "ASC", "LOAD", 1, "@n"],
    "apply": ["LOAD", 1, "@n", "APPLY", "@n+1", "AS", "v"],
    "sort-filter": ["SORTBY", 2, "@n", "ASC", "FILTER", "@n!=2"],
    "sort-load-filter": ["SORTBY", 2, "@n", "ASC", "LOAD", 1, "@u", "FILTER", "@u=='old-b'"],
    "load-filter-sort": ["LOAD", 1, "@u", "FILTER", "@u!='old-b'", "SORTBY", 2, "@n", "ASC"],
    "group": ["GROUPBY", 0, "REDUCE", "COUNT", 0, "AS", "n"],
    "group-load": ["GROUPBY", 0, "REDUCE", "COUNT", 0, "AS", "n", "LOAD", 1, "@n"],
    "loadall-filter": ["LOAD", "*", "FILTER", "@u!='old-b'"],
    "limit-chain": ["LOAD", 1, "@u", "LIMIT", 1, 2, "LIMIT", 1, 1],
}
MUTATIONS = {
    "untouched": [],
    "unindexed": [["HSET", "b", "u", "new-b"]],
    "indexed": [["HSET", "b", "n", 20, "u", "new-b"]],
    "recreate": [["DEL", "b"], ["HSET", "b", "n", 20, "u", "new-b"]],
    "delete": [["DEL", "b"]],
    "new": [["HSET", "d", "n", 4, "u", "new-d"]],
    "rename": [["RENAME", "b", "z"]],
    "otherdb": [["SELECT", 1], ["HSET", "b", "n", 200, "u", "db1-b"]],
}


def scenarios():
    for sortable in (False, True):
        for name, steps in PIPELINES.items():
            for mutation, changes in MUTATIONS.items():
                yield dict(sortable=sortable, pipeline=name, mutation=mutation), steps, changes
    for prefix in ([], ["LOAD", 1, "@n"], ["LOAD", 1, "@n", "FILTER", "@n>1"], ["SORTBY", 2, "@n", "ASC"]):
        for limit in ((0, 0), (1, 0), (0, 2)):
            for tail in ([], ["FILTER", "@n>1"]):
                steps = [*prefix, "LIMIT", *limit, *tail]
                yield dict(sortable=True, pipeline="count boundary", mutation="untouched", steps=steps), steps, []
    for steps in (["FILTER", "@n>1"], ["APPLY", "@n+1", "AS", "v"],
                  ["SORTBY", 2, "@n", "ASC", "SORTBY", 2, "@n", "DESC"]):
        yield dict(sortable=True, pipeline="column admission", mutation="untouched", steps=steps), steps, []


def requests(scope, steps, changes):
    for command in (
        ["SELECT", 0], ["FLUSHALL"],
        ["FT.CREATE", "i", "SCHEMA", "n", "NUMERIC", *(["SORTABLE"] if scope["sortable"] else [])],
        ["HSET", "a", "n", 1, "u", "old-a"],
        ["HSET", "b", "n", 2, "u", "old-b"],
        ["HSET", "c", "n", 3, "u", "old-c"],
    ):
        yield command, None
    yield ["FT.AGGREGATE", "i", "*", *steps, "WITHCURSOR", "COUNT", 1], "plain"
    for command in changes:
        yield command, None
    for _ in range(5):
        yield ["FT.CURSOR", "READ", "i", "<cursor>"], "plain"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--redis-server", required=True)
    parser.add_argument("--modules", required=True, type=Path)
    parser.add_argument("--candidate")
    args = parser.parse_args()
    total = differences = 0
    for mode in ((None, "sync-group") if args.candidate else (None,)):
        for protocol in (2, 3):
            with ExitStack() as stack:
                root = Path(stack.enter_context(TemporaryDirectory()))
                oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, "distribution")), protocol)))
                candidate = None
                if args.candidate:
                    candidate = stack.enter_context(closing(Connection(stack.enter_context(server(args.candidate, root, mode)), protocol)))
                for scope, steps, changes in scenarios():
                    cursors = ["0", "0"]
                    for command, page in requests(scope, steps, changes):
                        actual_requests, replies, compared = [], [], []
                        for index, client in enumerate((oracle, candidate) if candidate else (oracle,)):
                            request = [cursors[index] if word == "<cursor>" else word for word in command]
                            reply = client.request(*request)
                            if index == 0:
                                settle_reference_index(client, request, reply)
                            normalized, cursors[index] = normalize(reply, page, cursors[index])
                            actual_requests.append(request); replies.append(reply); compared.append(normalized)
                        row = dict(mode=mode or "memory", protocol=protocol, scope=scope,
                                   requests=actual_requests, reference=replies[0])
                        if candidate:
                            equal = compared[0] == compared[1]
                            row.update(candidate=replies[1], equal=equal)
                            differences += not equal
                        total += 1
                        print(json.dumps(row), flush=True)
    print(json.dumps(dict(summary=True, observations=total, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == "__main__":
    main()
