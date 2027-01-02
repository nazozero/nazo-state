"""Search lookup registration order, schema coercion and explicit RETURN aliases."""
import struct


def cases(protocol=2):
    del protocol
    for json_source in (False, True):
        label = "search returned columns " + ("JSON" if json_source else "HASH")
        yield label, ["FLUSHALL"]
        schema = []
        for name, kind, options in (
            ("t", "TEXT", ["SORTABLE"]), ("n", "NUMERIC", ["SORTABLE"]),
            ("m", "NUMERIC", []), ("u", "TEXT", ["SORTABLE", "UNF"]),
        ):
            schema += (["$." + name, "AS", name] if json_source else [name]) + [kind] + options
        schema += (["$.v", "AS", "v"] if json_source else ["v"]) + [
            "VECTOR", "FLAT", 6, "TYPE", "FLOAT32", "DIM", 2, "DISTANCE_METRIC", "L2",
        ]
        yield label, ["FT.CREATE", "i", *(["ON", "JSON"] if json_source else []), "SCHEMA", *schema]
        if json_source:
            yield label, ["JSON.SET", "doc", "$", '{"t":"MiXeD","n":123.12345678901234,"m":7,"u":"MiXeD","v":[1,0]}']
        else:
            # Choose a stable hash enumeration for LOAD *; explicit RETURN
            # cases below separately assert the query lookup column order.
            yield label, ["HSET", "doc", "m", "007", "n", "001.2300", "t", "MiXeD", "u", "MiXeD", "v", struct.pack("<2f", 1, 0)]
        for by in ("n", "t", "u", "m", "missing"):
            for tail in (
                [], ["RETURN", 2, "t", "n"], ["RETURN", 2, "n", "t"],
                ["RETURN", 4, "t", by, "AS", "alias"],
                ["RETURN", 4, "t", "missing", "AS", by],
                ["RETURN", 3, "missing", "AS", by],
                ["RETURN", 3, "n", "AS", by],
                ["RETURN", 3, "t", "AS", by],
                ["RETURN", 2, "t", "missing"],
                ["RETURN", 4, by, "AS", "alias", "t"],
                ["RETURN", 4, "n", "AS", "t", "n"],
            ):
                yield label, ["FT.SEARCH", "i", "*", "SORTBY", by, *tail]
        for by in ("n", "t", "__v_score"):
            yield label, [
                "FT.SEARCH", "i", "*=>[KNN 1 @v $v]", "PARAMS", 2, "v",
                struct.pack("<2f", 1, 0), "SORTBY", by, "RETURN", 3,
                "t", "n", "__v_score", "DIALECT", 2,
            ]


if __name__ == "__main__":
    from search_diff import repeat

    # This sequence calls FLUSHALL and must run on its own disposable servers.
    repeat(__doc__, lambda: (command for _, command in cases()))
