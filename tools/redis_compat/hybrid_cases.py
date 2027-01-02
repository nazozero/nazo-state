"""Hybrid fusion, query pipelines, and aliases against a real module index."""
import math
import struct


RESULT = "hybrid result maps"
UNORDERED = "hybrid NOSORT result maps"
GROUPED = "hybrid unsorted grouped result maps"
ALIASES = "search alias set"


def _map(reply):
    tag, values = reply
    if tag == "%":
        return tag, list(values)
    if tag == "*" and isinstance(values, list) and len(values) % 2 == 0:
        return tag, list(zip(values[::2], values[1::2]))
    raise ValueError("expected a result map")


def _text(value):
    tag, body = value
    if tag == "+":
        return body
    if tag == "$" and body is not None:
        return bytes.fromhex(body).decode("utf8")
    raise ValueError("expected a field name")


def normalize(reply, unordered=False):
    """Keep wire types/data; exclude a validated, inherently local duration.

    Map field order is unspecified. Result order remains significant unless
    NOSORT was explicitly requested. Duplicate fields are retained, not folded
    into a dictionary. Raw replies are stored by the matrix before this step.
    """
    if reply[0] in ("-", "!"):
        return reply
    tag, pairs = _map(reply)
    timing = [value for key, value in pairs if _text(key) == "execution_time"]
    if len(timing) != 1 or timing[0][0] != ("," if tag == "%" else "$"):
        raise ValueError("missing or mistyped execution time")
    elapsed = float(timing[0][1] if tag == "%" else bytes.fromhex(timing[0][1]))
    if not math.isfinite(elapsed) or elapsed < 0:
        raise ValueError("invalid execution time")
    result = []
    for key, value in pairs:
        name = _text(key)
        if name == "execution_time":
            continue
        if name == "results":
            if value[0] != "*":
                raise ValueError("expected ordered result rows")
            rows = []
            for row in value[1]:
                row_tag, fields = _map(row)
                rows.append([row_tag, sorted(fields, key=repr)])
            if unordered:
                rows.sort(key=repr)
            value = [value[0], rows]
        result.append([key, value])
    return [tag, sorted(result, key=repr)]


def compare(case, expected, actual):
    if case not in (RESULT, UNORDERED, GROUPED, ALIASES):
        return None
    rule = "unordered aliases" if case == ALIASES else case
    try:
        if case == ALIASES:
            if expected[0] not in ("*", "~") or actual[0] not in ("*", "~"):
                return expected == actual, "exact RESP type and value"
            return expected[0] == actual[0] and sorted(expected[1], key=repr) == sorted(actual[1], key=repr), rule
        unordered = case in (UNORDERED, GROUPED)
        return normalize(expected, unordered) == normalize(actual, unordered), rule
    except (ValueError, TypeError, IndexError, UnicodeError, OverflowError):
        return False, rule


def cases(protocol):
    for metric in ("L2", "COSINE", "IP"):
        index = f"compat:hybrid:{protocol}:{metric}"
        prefix = index + ":doc:"
        yield "hybrid index admission", ["FT.CREATE", index, "PREFIX", 1, prefix, "SCHEMA", "body", "TEXT", "n", "NUMERIC", "SORTABLE", "v", "VECTOR", "FLAT", 6, "TYPE", "FLOAT32", "DIM", 2, "DISTANCE_METRIC", metric]
        documents = [("red blue", (1, 0)), ("red", (0, 1)), ("blue", (1, 1)), ("green", (2, 0)), ("opposite", (-2, 0))]
        for i, (body, vector) in enumerate(documents):
            yield "hybrid document mutation", ["HSET", prefix + str(i), "body", body, "n", i, "v", struct.pack("<2f", *vector)]
        base = ["FT.HYBRID", index, "SEARCH", "red", "VSIM", "@v", "$vec"]
        params = ["PARAMS", 2, "vec", struct.pack("<2f", 1, 0)]
        for options in [[], ["YIELD_SCORE_AS", "vector"], ["COMBINE", "LINEAR", 0], ["FORMAT", "EXPAND"]]:
            yield RESULT, [*base, *options, *params]
        if metric != "L2":
            continue
        for options in [
            ["LIMIT", 0, 2], ["LIMIT", 1, 2], ["LIMIT", 0, 0],
            ["LOAD", 1, "@body"], ["LOAD", "*"], ["LOAD", 1, "@__key"],
            ["APPLY", "@__score * 100", "AS", "scaled"],
            ["LOAD", 1, "@body", "GROUPBY", 1, "@body", "REDUCE", "COUNT", 0, "AS", "n"],
            ["LOAD", 1, "@body", "GROUPBY", 1, "@body", "REDUCE", "COUNT", 0, "AS", "n", "SORTBY", 2, "@body", "ASC"],
            ["LOAD", 1, "@n", "FILTER", "@n < 3"],
            ["APPLY", "@n + 1", "AS", "plus", "LOAD", 1, "@n"],
            ["FILTER", "@n > 0", "LOAD", 1, "@n"],
            ["SORTBY", 2, "@__score", "ASC"], ["SORTBY", 1, "@n"],
            ["COMBINE", "RRF", 2, "WINDOW", 1], ["COMBINE", "RRF", 2, "WINDOW", 2],
            ["COMBINE", "RRF", 2, "CONSTANT", 0], ["COMBINE", "RRF", 2, "CONSTANT", -1],
            ["COMBINE", "LINEAR", 4, "ALPHA", 2, "BETA", -1],
            ["COMBINE", "RRF", 0, "YIELD_SCORE_AS", "fused"],
            ["COMBINE", "LINEAR", 6, "ALPHA", 0.5, "BETA", 0.5, "YIELD_SCORE_AS", "fused", "LOAD", 1, "@body"],
            ["KNN", 2, "K", 2], ["KNN", 2, "K", 2, "YIELD_SCORE_AS", "vs"],
            ["RANGE", 2, "RADIUS", 1], ["FILTER", 1, "red"], ["FILTER", "red"],
            ["FILTER", 3, "red", "POLICY", "ADHOC"],
            ["FILTER", 1, "blue", "COMBINE", "RRF", 0],
            ["KNN", 4, "K", 3, "EF_RUNTIME", 20], ["KNN", 4, "K", 3, "RERANK", 10],
            ["KNN", 4, "K", 3, "RERANK", "TRUE"],
            ["KNN", 4, "K", 3, "RERANK", "FALSE"],
            ["KNN", 4, "K", 3, "RERANK", 0],
            ["KNN", 4, "K", 3, "RERANK", -1],
            ["KNN", 4, "K", 3, "RERANK", "garbage"],
            ["RANGE", 4, "RADIUS", 1, "EPSILON", 0.1],
            ["YIELD_SCORE_AS", "vs", "YIELD_SCORE_AS", "again"],
            ["DIALECT", 2], ["WITHCURSOR"], ["WITHSCORES"], ["LOAD", 0],
            ["GROUPBY", 0, "REDUCE", "COUNT", 0],
            ["COMBINE", "RRF", 2, "CONSTANT", "nan"],
            ["COMBINE", "LINEAR", 2, "ALPHA", 0.5],
        ]:
            label = GROUPED if "GROUPBY" in options and "SORTBY" not in options else RESULT
            yield label, [*base, *options, *params]
        yield RESULT, ["FT.HYBRID", index, 2, "SEARCH", "red", "YIELD_SCORE_AS", "text", "VSIM", "@v", "$vec", "YIELD_SCORE_AS", "vector", *params]
        yield UNORDERED, [*base, "NOSORT", *params]
        yield RESULT, [*base, "NOSORT", "SORTBY", 2, "@__score", "DESC", *params]
        for request in [["FT.ALIASLIST"], ["FT.ALIASLIST", index], ["FT.ALIASADD", index + ":z", index], ["FT.ALIASADD", index + ":a", index], ["FT.ALIASLIST", index], ["FT.ALIASLIST", index + ":a"], ["FT.ALIASDEL", index + ":z"], ["FT.ALIASLIST", index], ["FT.ALIASLIST", "compat:hybrid:missing"]]:
            yield ALIASES, request
