#!/usr/bin/env python3
"""Search text ranking, aggregation expressions and document update ordering."""
import argparse
import json
import pathlib
import tempfile
import time
from contextlib import ExitStack
from servers import reference, running
from search_quality import info
from wire import Connection


def requests():
    yield ["FT.CREATE", "i", "PREFIX", 1, "d:", "SCHEMA", "t", "TEXT", "n", "NUMERIC", "tag", "TAG"]
    for key, text, number, tag in [("1", "Running runners run", 2, "a"), ("2", "run run", 3, "a"), ("3", "runner run run run", 4, "b")]:
        yield ["HSET", "d:" + key, "t", text, "n", number, "tag", tag]
    for query in ["run", "running", "runner", "@t:run", "*", "the run", "@t:(running|runner)"]:
        yield ["FT.SEARCH", "i", query, "WITHSCORES", "RETURN", 1, "n"]
        for scorer in ["DOCSCORE", "BM25STD.NORM", "BM25STD.TANH"]:
            yield ["FT.SEARCH", "i", query, "WITHSCORES", "NOCONTENT", "SCORER", scorer]
    for extra in [
        ["LOAD", 1, "@n", "APPLY", "@n * 2 + 1", "AS", "p", "FILTER", "@p > 5", "SORTBY", 2, "@p", "ASC"],
        ["LOAD", "*", "SORTBY", 2, "@n", "ASC"],
        ["APPLY", "2", "AS", "v"],
        ["LOAD", 1, "@n", "APPLY", "@none + 2", "AS", "v"],
        ["LOAD", 1, "@n", "APPLY", "@n == 3", "AS", "v", "SORTBY", 2, "@n", "ASC"],
        ["LOAD", 1, "@n", "FILTER", "@missing > 0"],
        ["GROUPBY", 0, "REDUCE", "SUM", 1, "@n", "AS", "sum", "APPLY", "@sum * 2", "AS", "double"],
    ]:
        yield ["FT.AGGREGATE", "i", "*", *extra]
    for expression in [
        "@n", "upper(@n)", "upper(@t)", "lower(@t)", "strlen(@t)",
        "substr(@t,1,3)", 'contains(@t,"run")', 'startswith(@t,"run")',
        "@n ^ 2", "2^3^2", "1 / 0", "0 / 0", "NULL", '"2"==2',
        "abs(-2)", "log(4)", "log2(4)", "floor(1.5)", "ceil(1.5)", "sqrt(4)", "exp(1)",
        'format("%s/%s", @n, @t)', "to_str(@n)", 'to_number("2.5")',
        "exists(@empty) && @empty > 0", "case(exists(@empty), @empty, @n)",
        "2+3", 'to_number("bad")', '"bad" + 2', "round(1)",
    ]:
        yield ["FT.AGGREGATE", "i", "*", "LOAD", 3, "@n", "@t", "@empty", "APPLY", expression, "AS", "v", "SORTBY", 2, "@n", "ASC"]
    for update in [
        ["HSET", "d:1", "t", "run run"],
        ["HSET", "d:2", "unindexed", "extra"],
        ["HSET", "d:3", "t", "runner run run run"],
        ["HSET", "d:2", "unindexed", "extra"],
        ["DEL", "d:1"],
        ["HSET", "d:1", "t", "run", "n", 2],
    ]:
        yield update
        yield ["FT.SEARCH", "i", "*", "NOCONTENT", "SCORER", "DOCSCORE"]
    yield ["FT.DROPINDEX", "i"]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--redis-server", required=True)
    parser.add_argument("--modules", type=pathlib.Path, required=True)
    args = parser.parse_args()
    failed = False
    for version in (2, 3):
        with ExitStack() as stack:
            directory = pathlib.Path(stack.enter_context(tempfile.TemporaryDirectory()))
            actual_port = stack.enter_context(running([args.candidate, "127.0.0.1:0", "16"], directory))
            reference_port = stack.enter_context(reference(args, "distribution"))
            actual, oracle = Connection(actual_port, version), Connection(reference_port, version)
            stack.callback(actual.close)
            stack.callback(oracle.close)
            for request in requests():
                left, right = actual.request(*request), oracle.request(*request)
                equal = left == right
                failed |= not equal
                print(json.dumps(dict(protocol=version, request=request, candidate=left, reference=right, equal=equal)), flush=True)
                if request[0] == "FT.CREATE" and right == ["+", "OK"]:
                    deadline = time.monotonic() + 30
                    while info(oracle.request("FT.INFO", "i"))["indexing"] != [":", "0"]:
                        if time.monotonic() >= deadline:
                            raise TimeoutError("initial Search scan did not complete")
                        time.sleep(0.01)
    raise SystemExit(int(failed))


if __name__ == "__main__":
    main()
