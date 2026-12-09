"""Stateful module cases run on the distribution profile with explicit labels and timestamps."""
def cases(version):
    prefix = f"ts{version}/"
    def k(s):
        return prefix + s
    topic = f"sensor{version}"
    primary, second, missing, wrong = map(k, ("a", "z", "absent", "string"))
    for command in [
        ["TS.CREATE", primary, "RETENTION", 1024, "CHUNK_SIZE", 128, "DUPLICATE_POLICY", "LAST", "LABELS", topic, "active", "region", "south", "name", "one"],
        ["TS.CREATE", second, "ENCODING", "UNCOMPRESSED", "LABELS", topic, "active", "region", "south"],
        ["TYPE", primary], ["TYPE", second], ["TS.GET", primary],
        ["TS.CREATE", primary], ["SET", wrong, "text"],
        ["TS.GET", wrong], ["TS.ADD", wrong, 1, 2], ["TS.RANGE", missing, "-", "+"],
        ["TS.ADD", primary, 2, 3.5], ["TS.ADD", primary, 16, 2.5], ["TS.ADD", primary, 5, -1],
        ["TS.ADD", primary, 2, 4, "ON_DUPLICATE", "FIRST"], ["TS.GET", primary],
        ["TS.MADD", primary, 17, -4, missing, 2, 3, second, 17, 9, wrong, 1, 3, primary, 33, 10],
        ["TS.INCRBY", primary, 1, "TIMESTAMP", 33], ["TS.DECRBY", primary, 2, "TIMESTAMP", 34],
        ["TS.INCRBY", primary, 3, "TIMESTAMP", 30], ["TS.ADD", second, 17, 3],
        ["TS.GET", primary, "LATEST"], ["TS.RANGE", primary, "-", "+"],
        ["TS.REVRANGE", primary, "-", "+", "COUNT", 3], ["TS.RANGE", primary, 2, 33, "FILTER_BY_TS", 2, 5, 34],
        ["TS.RANGE", primary, "-", "+", "FILTER_BY_VALUE", -1, 10],
        *[["TS.RANGE", primary, "-", "+", "AGGREGATION", agg, 8, "EMPTY"] for agg in
            ("avg", "sum", "min", "max", "range", "count", "first", "last", "std.p", "std.s", "var.p", "var.s")],
        ["TS.RANGE", primary, 1, 40, "ALIGN", "-", "AGGREGATION", "sum", 8, "BUCKETTIMESTAMP", "~"],
        ["TS.ADD", primary, 100, 11.5], ["TS.ALTER", primary, "RETENTION", 70],
        ["TS.ADD", primary, 29, -2], ["TS.RANGE", primary, "-", "+"],
        ["TS.QUERYINDEX", topic + "=active"], ["TS.QUERYINDEX", topic + "=active", "name!="],
        ["TS.QUERYINDEX", topic + "=active", "region!=(north,east)"], ["TS.QUERYINDEX", topic + "!="],
        ["TS.MGET", "WITHLABELS", "FILTER", topic + "=active"], ["TS.MGET", "SELECTED_LABELS", "region", "name", "FILTER", topic+"=active"],
        ["TS.MRANGE", "-", "+", "AGGREGATION", "max", 8, "WITHLABELS", "FILTER", topic + "=active"],
        ["TS.MREVRANGE", "-", "+", "FILTER", topic + "=active"],
        ["TS.MRANGE", "-", "+", "WITHLABELS", "FILTER", topic + "=active", "GROUPBY", "region", "REDUCE", "sum"],
        ["TS.ALTER", primary, "LABELS", topic, "gone"], ["TS.QUERYINDEX", topic + "=active"],
        ["TS.DEL", primary, 33, 33], ["TS.DEL", primary, 30, 29], ["TS.GET", primary],
        ["TS.DEL", primary, "-", "+"], ["TYPE", primary], ["TS.GET", primary], ["TS.ALTER", missing],
        ["MULTI"], ["TS.ADD", primary, 1, 9], ["TS.MADD", primary, 2, 3, second, 20, 8],
        ["TS.RANGE", primary, "-", "+"], ["EXEC"],
    ]:
        yield "time series samples, labels, retention and aggregation", command
    for mode in ("BLOCK", "FIRST", "LAST", "MIN", "MAX", "SUM"):
        name = k(mode)
        for command in [["TS.CREATE",name,"DUPLICATE_POLICY",mode],["TS.ADD",name,1,5],
                    ["TS.ADD",name,1,4],["TS.GET",name],["TS.ADD",name,1,"NaN"],
                    ["TS.GET",name],["TS.ADD",name,2,"nan"],["TS.ADD",name,2,7],["TS.GET",name]]:
            yield "time series duplicate policies and NaNs", command

    for timestamp, value in enumerate(("0", "-0", "0.3", "-0.75", "0.01", "1000000.5", "1e-6", "1e20", "1e-20", "12345678901234568", "0.30000000000000004", "NaN")):
        key = k("number")
        yield "time series number rendering", ["TS.ADD", key, timestamp, value]
        yield "time series number rendering", ["TS.GET", key]
