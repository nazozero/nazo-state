#!/usr/bin/env python3
"""Compare calibrated graph recall and distance errors to exact L2 and Redis Search."""
import argparse
import json
import pathlib
import random
import statistics
import struct
import tempfile
import time
from contextlib import ExitStack
from servers import reference, running
from wire import Connection


def bulk(frame):
    assert frame[0] == "$", frame
    return bytes.fromhex(frame[1])


def info(frame):
    if frame[0] == "%":
        return {k[1]: v for k, v in frame[1]}
    return {k[1]: v for k, v in zip(frame[1][::2], frame[1][1::2])}


def scores(frame):
    assert frame[0] == "*", frame
    return [(bulk(k), float(bulk(fields[1][1])))
            for k, fields in zip(frame[1][1::2], frame[1][2::2])]


def trial(servers, algorithm, mode, rows, probes):
    label = algorithm + "-" + mode
    idx = "idx/" + label
    opts = [] if mode == "plain" else ["COMPRESSION", mode, "TRAINING_THRESHOLD", 1024 if algorithm == "SVS-VAMANA" else 64]
    schema = ["FT.CREATE", idx, "PREFIX", 1, "doc/", "SCHEMA", "v", "VECTOR", algorithm,
              6 + len(opts), "TYPE", "FLOAT32", "DIM", len(rows[0]), "DISTANCE_METRIC", "L2", *opts]
    recalls = [[], []]
    differences = []
    for c in servers:
        assert c.request(*schema) == ["+", "OK"]
    metadata = []
    for c in servers:
        deadline = time.monotonic() + 180
        while True:
            result = info(c.request("FT.INFO", idx))
            if result["num_docs"] == [":", str(len(rows))]:
                metadata.append(result)
                break
            if time.monotonic() >= deadline:
                raise TimeoutError(f"{idx} indexed {result['num_docs']} of {len(rows)}")
            time.sleep(0.02)
    schema_match = all(metadata[0][k] == metadata[1][k] for k in ["attributes", "num_docs", "index_definition"])
    for q in probes:
        count = 10
        truth = set(sorted(range(len(rows)), key=lambda i: sum((a-b)**2 for a, b in zip(q, rows[i])))[:count])
        request = ["FT.SEARCH", idx, f"*=>[KNN {count} @v $q AS d]", "PARAMS", 2, "q",
                   struct.pack("<%df" % len(q), *q), "SORTBY", "d", "RETURN", 1, "d", "DIALECT", 2]
        hits = [dict(scores(c.request(*request))) for c in servers]
        for i, found in enumerate(hits):
            recalls[i].append(len(truth & {int(k.split(b"/")[1]) for k in found}) / count)
        differences.extend(abs(hits[0][k]-hits[1][k]) for k in hits[0].keys() & hits[1].keys())
    for c in servers:
        assert c.request("FT.DROPINDEX", idx) == ["+", "OK"]
    return dict(algorithm=algorithm, mode=mode, rows=len(rows), queries=len(probes), schema_match=schema_match,
                redis_recall=statistics.mean(recalls[0]), candidate_recall=statistics.mean(recalls[1]),
                shared_scores=len(differences), max_abs_distance_delta=max(differences, default=None),
                mean_abs_distance_delta=statistics.mean(differences) if differences else None)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--candidate", required=True)
    p.add_argument("--redis-server", required=True)
    p.add_argument("--modules", type=pathlib.Path, required=True)
    p.add_argument("--count", type=int, default=1100)
    p.add_argument("--dim", type=int, default=12)
    p.add_argument("--queries", type=int, default=16)
    p.add_argument("--seed", type=int, default=158)
    args = p.parse_args()
    if args.count < 1024:
        p.error("at least 1024 rows are required for SVS training")
    rng = random.Random(args.seed)
    rows, probes = ([[rng.uniform(-1, 1) for _ in range(args.dim)] for _ in range(n)] for n in [args.count, args.queries])
    with ExitStack() as stack:
        directory = pathlib.Path(stack.enter_context(tempfile.TemporaryDirectory()))
        ref = stack.enter_context(reference(args, "distribution"))
        candidate = stack.enter_context(running([args.candidate, "127.0.0.1:0", "16"], directory))
        servers = [Connection(port, 2) for port in [ref, candidate]]
        for c in servers:
            stack.callback(c.close)
            c.sock.settimeout(180)
            for i, row in enumerate(rows):
                assert c.request("HSET", f"doc/{i}", "v", struct.pack("<%df" % len(row), *row)) == [":", "1"]
        for algorithm, mode in [("HNSW","plain"),("HNSW","SQ8"),("SVS-VAMANA","plain"),("SVS-VAMANA","LVQ8")]:
            print(json.dumps(trial(servers,algorithm,mode,rows,probes)),flush=True)


if __name__ == "__main__":
    main()
