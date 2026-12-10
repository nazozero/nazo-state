"""Dialect-aware numeric predicates share the ordinary and vector filter plan."""


def cases(protocol):
    index = f"compat:numeric-search:{protocol}"
    prefix = index + ":d:"
    label = "search dialect numeric predicates"
    yield label, ["FT.CREATE", index, "PREFIX", 1, prefix, "SCHEMA", "n", "NUMERIC", "body", "TEXT"]
    for position, value in enumerate((-2, 0, 1, 2, 3)):
        yield label, ["HSET", prefix + str(position), "n", value, "body", "red"]
    yield label, ["HSET", prefix + "missing", "body", "red"]
    for dialect in (1, 2):
        for operator in (">", ">=", "<", "<=", "==", "!=", "="):
            for expression in (f"@n {operator} 1", f"@n{operator}1", f"@n:{operator}1"):
                yield label, ["FT.SEARCH", index, expression, "NOCONTENT", "SORTBY", "n", "DIALECT", dialect]
        for expression in (
            "@n > 0 red", "@n > 0 | @n < 0", "(@n >= 1 @n <= 2)",
            "-@n == 1", "@missing > 0", "@body > 0", "@n > nan",
            "@n>=NaN(1)", "@n <= non_numeric next", r"@n != price\-tag",
            "@n > +nan", "@n > -nan", '@n > "nan"', "@missing > nan",
            "@n > +inf", "@n > -inf", "@n > (1", "@n > 1.0",
            "@n > 1e0", "@n >", "@n ! 1",
        ):
            yield label, ["FT.SEARCH", index, expression, "NOCONTENT", "SORTBY", "n", "DIALECT", dialect]
