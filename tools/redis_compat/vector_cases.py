"""Deterministic Vector Set requests with exact RESP2/3 wire comparisons."""
from struct import pack


def cases(protocol):
    prefix = f"vector:{protocol}:"
    label = "Vector Set"
    missing = prefix + "missing"
    for command, tail in [
        ("VCARD", []), ("VDIM", []), ("VINFO", []), ("VRANGE", ["-", "+"]),
        ("VEMB", ["absent", "RAW"]), ("VLINKS", ["absent", "WITHSCORES"]),
        ("VREM", ["absent"]), ("VISMEMBER", ["absent"]), ("VGETATTR", ["absent"]),
        ("VSETATTR", ["absent", "{}"]), ("VRANDMEMBER", []), ("VRANDMEMBER", [-2]),
        ("VSIM", ["bad-format", "payload", "WITHSCORES"]),
    ]:
        yield label + " missing", [command, missing, *tail]

    for quant in ("Q8", "BIN", "NOQUANT"):
        key = prefix + quant
        first = b"m:\x00\xff"
        options = [quant, "M", 8]
        for request in [
            ["VADD", key, "FP32", pack("<4f", 1, 0, 0, 0), first, *options, "EF", 50,
             "SETATTR", '{"kind":"blue","mass":4,"tags":["a","b"]}'],
            ["VRANDMEMBER", key], ["VRANDMEMBER", key, 5], ["VRANDMEMBER", key, -2],
            ["VEMB", key, first, "RAW"], ["VEMB", key, first], ["VGETATTR", key, first],
            ["VADD", key, "VALUES", 4, -1, 0, 0, 0, "second", *options, "CAS"],
            ["VADD", key, "VALUES", 4, 0, 1, 0, 0, "third", *options, "SETATTR", '{"mass":9}'],
            ["VADD", key, "VALUES", 4, 0, 1, 0, 0, "third", *options, "SETATTR", ""],
            ["VADD", key, "VALUES", 4, 0, 1, 0, 0, "third", quant],
            ["VADD", key, "VALUES", 4, 0, 1, 0, 0, "third", *options, "M", 3],
            ["VCARD", key], ["VDIM", key], ["VISMEMBER", key, first],
            ["VGETATTR", key, "second"], ["VSETATTR", key, "second", "non-JSON"],
            ["VGETATTR", key, "second"], ["VSETATTR", key, "absent", "no"],
            ["VRANGE", key, "-", "+"], ["VRANGE", key, "(second", "[third", 3],
            ["VRANGE", key, "+", "-"], ["VRANGE", key, "[", "+"],
            ["VSIM", key, "ELE", "absent"],
            ["VSIM", key, "ELE", first, "COUNT", 1, "WITHSCORES", "WITHATTRIBS"],
            ["VSIM", key, "ELE", first, "COUNT", 1, "WITHSCORES", "EPSILON", 0.01, "EF", 15],
            ["VSIM", key, "ELE", first, "COUNT", 1, "WITHSCORES", "FILTER", '.kind == "blue"'],
            ["VSIM", key, "ELE", first, "WITHATTRIBS", "FILTER", '"b" in .tags and .mass == 2 ** 2', "FILTER-EF", 200],
            ["VSIM", key, "ELE", first, "WITHSCORES", "FILTER", ".mass == 10", "TRUTH"],
            ["VSIM", key, "ELE", first, "WITHSCORES", "COUNT", 0],
            ["VSIM", key, "ELE", first, "FILTER-EF", 0],
            ["VSIM", key, "ELE", first, "EPSILON", 0],
            ["VSETATTR", key, first, ""], ["VGETATTR", key, first],
            ["MULTI"], ["VREM", key, "second"], ["VCARD", key], ["VRANGE", key, "-", "+"], ["EXEC"],
            ["VREM", key, first], ["VREM", key, "third"], ["TYPE", key],
        ]:
            yield label + " " + quant, request

    key = prefix + "project"
    for request in [
        ["VADD", key, "REDUCE", 2, "VALUES", 4, 1, 0, 0, 0, "a", "NOQUANT"],
        ["VDIM", key], ["VEMB", key, "a"], ["VSIM", key, "VALUES", 4, 1, 0, 0, 0, "COUNT", 1],
        ["VADD", key, "REDUCE", 2, "VALUES", 3, 1, 0, 0, "b", "NOQUANT"],
        ["VADD", key, "REDUCE", 6, "VALUES", 4, 1, 0, 0, 0, "b", "NOQUANT"],
        ["VADD", key, "VALUES", 4, 1, 0, 0, 0, "b", "NOQUANT"],
        ["VSIM", key, "VALUES", 3, 1, 0, 0],
    ]:
        yield label + " projection", request
