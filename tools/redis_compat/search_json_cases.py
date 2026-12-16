"""Typed JSON values keep distinct container, scalar and vector precision."""
import json
import struct


def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]


def bfloat(value):
    bits = struct.unpack("<I", struct.pack("<f", value))[0]
    return struct.pack("<H", (bits + 0x7fff + ((bits >> 16) & 1)) >> 16)


def hinted(value, hint):
    if hint == "FP16":
        return struct.unpack("<e", struct.pack("<e", f32(value)))[0]
    if hint == "BF16":
        return struct.unpack("<f", b"\0\0" + bfloat(value))[0]
    if hint == "FP32":
        return f32(value)
    return value


def vector(precision, values):
    if precision == "BFLOAT16":
        return b"".join(bfloat(value) for value in values)
    code = {"FLOAT32": "f", "FLOAT64": "d", "FLOAT16": "e", "INT8": "b", "UINT8": "B"}[precision]
    if precision == "FLOAT16":
        values = [f32(value) for value in values]
    return struct.pack("<" + code * len(values), *values)


def cases(protocol):
    for number in (
        "1", "1.0", "0.30000001192092896", "9007199254740993",
        "9223372036854775807", "9223372036854775808", "18446744073709551615",
        "-9223372036854775808", "1e300", "1e-10", "0.0000000012345678901234567",
    ):
        label = f"Search JSON scalar number/{number}"
        yield label, ["FLUSHALL"]
        yield label, ["FT.CREATE", "i", "ON", "JSON", "SCHEMA", "$.n", "AS", "n", "NUMERIC", "SORTABLE"]
        yield label, ["JSON.SET", "doc", "$", '{"n":' + number + '}']
        yield label, ["JSON.GET", "doc", "$.n"]
        yield label, ["FT.SEARCH", "i", "*", "RETURN", 1, "$.n"]
        yield label, ["FT.AGGREGATE", "i", "*", "LOAD", 3, "@$.n", "AS", "x", "APPLY", f"@x - {number}", "AS", "delta"]
    for hint in (None, "FP16", "BF16", "FP32", "FP64"):
        label = f"Search typed JSON scalar/{hint or 'default'}"
        options = [] if hint is None else ["FPHA", hint]
        yield label, ["FLUSHALL"]
        yield label, ["FT.CREATE", "i", "ON", "JSON", "SCHEMA", "$.a[0]", "AS", "n", "NUMERIC", "SORTABLE"]
        yield label, ["JSON.SET", "doc", "$", '{"a":[0.3,0.1]}', *options]
        yield label, ["JSON.GET", "doc", "$.a[0]"]
        yield label, ["FT.SEARCH", "i", "*", "RETURN", 3, "$", "$.a", "$.a[0]"]
        yield label, ["FT.SEARCH", "i", "*", "RETURN", 1, "n"]
        yield label, ["FT.SEARCH", "i", "@n:[0.3 0.3]", "NOCONTENT"]
        wide = repr(hinted(0.3, hint))
        yield label, ["FT.SEARCH", "i", f"@n:[{wide} {wide}]", "NOCONTENT"]
        yield label, ["FT.AGGREGATE", "i", "*", "LOAD", 2, "@$.a", "@$.a[0]"]
        yield label, ["FT.AGGREGATE", "i", "*", "LOAD", 1, "@n"]
        yield label, ["FT.AGGREGATE", "i", "*", "LOAD", "*"]

    for algorithm in ("FLAT", "HNSW"):
        for hint in (None, "FP16", "BF16", "FP32", "FP64"):
            for precision in ("FLOAT32", "FLOAT64", "FLOAT16", "BFLOAT16"):
                label = f"Search typed JSON vector/{algorithm}/{hint or 'default'}/{precision}"
                options = [] if hint is None else ["FPHA", hint]
                query = vector(precision, [hinted(0.3, hint), hinted(0.1, hint)])
                yield label, ["FLUSHALL"]
                yield label, ["FT.CREATE", "i", "ON", "JSON", "SCHEMA", "$.v", "AS", "v", "VECTOR", algorithm,
                              6, "TYPE", precision, "DIM", 2, "DISTANCE_METRIC", "L2"]
                yield label, ["JSON.SET", "doc", "$", '{"v":[0.3,0.1],"a":"text"}', *options]
                yield label, ["FT.SEARCH", "i", "*", "RETURN", 3, "$", "$.v", "$.v[0]"]
                yield label, ["FT.SEARCH", "i", "*=>[KNN 1 @v $q]", "PARAMS", 2, "q", query, "DIALECT", 2,
                              "RETURN", 3, "$.v", "__v_score", "$.v[0]"]
                if hint is None and precision == "FLOAT32":
                    for fields in (
                        ["$.v", "AS", "x", "__v_score"], ["$.v", "__v_score", "AS", "d"],
                        ["$.v", "AS", "__v_score"], ["$.v", "$.v"],
                        ["$.v", "AS", "x", "$.a", "AS", "x"],
                        ["$.missing", "AS", "x", "$.a", "AS", "x"],
                        ["__v_score", "AS", "$.v", "$.v"],
                    ):
                        yield label, ["FT.SEARCH", "i", "*=>[KNN 1 @v $q]", "PARAMS", 2, "q", query, "DIALECT", 2,
                                      "RETURN", len(fields), *fields]
        for precision, values, query in (
            ("FLOAT32", [16777217, 1], [16777216, 1]),
            ("INT8", [300, -129], [44, 127]), ("UINT8", [-1, 256], [255, 0]),
            ("INT8", [1.0, 2.0], [1, 2]), ("UINT8", [1.0, 2.0], [1, 2]),
        ):
            label = f"Search JSON numeric conversion/{algorithm}/{precision}/{values}"
            yield label, ["FLUSHALL"]
            yield label, ["FT.CREATE", "i", "ON", "JSON", "SCHEMA", "$.v", "AS", "v", "VECTOR", algorithm,
                          6, "TYPE", precision, "DIM", 2, "DISTANCE_METRIC", "L2"]
            yield label, ["JSON.SET", "doc", "$", json.dumps({"v": values}, separators=(",", ":"))]
            yield label, ["FT.SEARCH", "i", "*", "NOCONTENT"]
            yield label, ["FT.SEARCH", "i", "*=>[KNN 1 @v $q]", "PARAMS", 2, "q", vector(precision, query), "DIALECT", 2,
                          "RETURN", 2, "$.v", "__v_score"]
