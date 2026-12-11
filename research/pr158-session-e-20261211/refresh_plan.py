#!/usr/bin/env python3
"""Prepare one public RESP2 indexed-update/Search refresh workload.

Usage: python3 refresh_plan.py /path/to/new/search-refresh.json

This only writes a service_driver-compatible plan; it never starts a server.
The 8-command cycle has four alternating HSET edits, each followed immediately
by FT.SEARCH with a complete independently constructed expected result. Every
edit changes the indexed title, including across cycle/preflight boundaries.

The unmodified service_driver counts and times one command per operation.
Its throughput and CPU include both updates and queries. Divide command
throughput by two for completed update/query pairs; the reported P99 remains
the mixed single-command distribution and is not a two-command pair P99.
The embedded request API accepts exactly one RESP command, so concatenating
commands into a plan item would not be a valid common embedded/TCP workload.
"""

import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
from plans import array, bulk, pair  # Shared framing only; the oracle below is independent.


COUNT = 256
HOT_ID = 127
INDEX = "e-refresh"
PREFIX = "e-refresh-doc:"


def key(identity):
    # Numeric id order differs from both physical-key and insertion order.
    return f"{PREFIX}{COUNT - 1 - identity:03}".encode()


def matching_ids(hot_title):
    if hot_title not in ("alpha", "beta"):
        raise ValueError("The hot document title must be alpha or beta")
    return [identity for identity in range(COUNT)
            if (hot_title == "alpha" if identity == HOT_ID else identity % 2 == 0)]


def expected_search(hot_title):
    selected = matching_ids(hot_title)
    return array([b":%d\r\n" % len(selected), *[bulk(key(identity)) for identity in selected]])


def search_command():
    return ["FT.SEARCH", INDEX, "alpha", "NOCONTENT", "SORTBY", "id", "ASC",
            "LIMIT", 0, COUNT, "DIALECT", 2, "TIMEOUT", 0]


def build_plan():
    seed = [pair(["FT.CREATE", INDEX, "ON", "HASH", "PREFIX", 1, PREFIX,
                  "SCHEMA", "title", "TEXT", "id", "NUMERIC", "SORTABLE"], b"+OK\r\n")]
    for identity in reversed(range(COUNT)):
        title = "alpha" if identity % 2 == 0 else "beta"
        seed.append(pair(["HSET", key(identity), "title", title, "id", identity], b":2\r\n"))
    # Establish and verify the initial indexed state before the update cycles.
    search = search_command()
    seed.append(pair(search, expected_search("beta")))

    queries = []
    states = ["alpha", "beta", "alpha", "beta"]
    previous = "beta"
    for title in states:
        if title == previous:
            raise ValueError("Each indexed update must change the stored title")
        queries.append(pair(["HSET", key(HOT_ID), "title", title], b":0\r\n"))
        queries.append(pair(search, expected_search(title)))
        previous = title
    if len(queries) != 8 or previous != "beta":
        raise ValueError("The cycle must contain eight commands and restore beta")

    # The existing driver completes whole cycles before its measurement barrier.
    post = [pair(["HGET", key(HOT_ID), "title"], bulk(b"beta")),
            pair(["HGET", key(HOT_ID), "id"], bulk(str(HOT_ID).encode())),
            pair(search, expected_search("beta"))]
    return {
        "label": "search-refresh-hash-n256-mixed50",
        "seed": seed,
        "queries": queries,
        "post": post,
        "oracle": "independent fixed document model; complete numeric-id ordered alpha matches after every real title change",
        "verified_fields": "HSET field counts, complete RESP2 Search totals and ordered names, final hot-document title and id",
        "documents": COUNT,
        "hot_document": {"id": HOT_ID, "key": key(HOT_ID).decode(), "initial_title": "beta"},
        "cycle": {
            "commands": 8,
            "indexed_updates": 4,
            "searches": 4,
            "completed_update_query_pairs": 4,
            "title_after_each_update": states,
            "initial_and_final_title": "beta",
            "search_total_after_each_update": [len(matching_ids(title)) for title in states],
        },
        "expected_matching_ids": {title: matching_ids(title) for title in ("alpha", "beta")},
        "measurement_scope": {
            "driver_operation": "one public command and its fully verified response",
            "includes": "HSET indexed mutation, Search refresh and query, response materialization, transport/API and validation",
            "update_query_pair_throughput": "measured driver ops_per_second / 2",
            "update_query_pair_cpu": "measured driver cpu_ns_per_op * 2",
            "p99": "mixed per-command P99; no pair P99 or isolated refresh-time claim",
            "cache_control": "every FT.SEARCH in the measured cycle follows a title transition; hot membership alternates",
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="A new plan JSON file; existing files are not overwritten")
    args = parser.parse_args()
    plan = build_plan()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x") as stream:
        stream.write(json.dumps(plan, separators=(",", ":")) + "\n")
    print(args.output)


if __name__ == "__main__":
    main()
