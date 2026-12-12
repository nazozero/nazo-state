"""Legacy Search document access and its physical database attachment."""


def cases(protocol):
    index = f"compat:legacy-search:{protocol}"
    prefix = index + ":d:"
    key = prefix + "one"
    outside = index + ":outside"
    for request in (
        ["FT.GET"], ["FT.GET", "missing-index"],
        ["FT.GET", "missing-index", "key", "extra"],
        ["FT.MGET"], ["FT.MGET", "missing-index"],
        ["FT.DEL"], ["FT.DEL", "missing-index"],
        ["FT.SYNADD"], ["FT.SYNADD", "missing-index", "red", "blue"],
        ["FT.CREATE", index, "PREFIX", 1, prefix, "SCHEMA", "body", "TEXT"],
        ["FT.GET", index, key],
        ["HSET", key, "body", "one", "unindexed", "content"],
        ["FT.GET", index, key], ["FT.MGET", index, key, "missing"],
        ["FT.ALIASADD", index + ":alias", index],
        ["FT.GET", index + ":alias", key],
        ["SELECT", 1], ["HSET", key, "body", "two"], ["FT.GET", index, key],
        ["SELECT", 2], ["FT.SEARCH", index, "*"],
        ["SELECT", 0], ["FT.GET", index, key],
        ["SELECT", 1], ["RENAME", key, outside],
        ["FT.GET", index, key], ["FT.GET", index, outside],
        ["FT.MGET", index, outside, key],
        ["FT.DEL", index, outside, "arbitrary", "trailing", "options"],
        ["EXISTS", outside], ["FT.GET", index, outside],
        ["FT.DEL", index, outside, "arbitrary"], ["EXISTS", outside],
        ["SET", outside, "string"], ["FT.GET", index, outside],
        ["FT.DEL", index, outside], ["FT.DEL", index, outside],
        ["SELECT", 0], ["FT.GET", index, key],
        ["FT.DEL", "missing-index", key], ["EXISTS", key],
        ["FT.DEL", index, key, "DD"], ["EXISTS", key],
        ["FT.MGET", index, key, outside],
        ["FT.CREATE", index + ":json", "ON", "JSON", "PREFIX", 1, prefix,
         "SCHEMA", "$.body", "AS", "body", "TEXT"],
        ["JSON.SET", key, "$", '{"body":"json content"}'],
        ["FT.GET", index, key], ["FT.GET", index + ":json", key],
        ["FT.MGET", index + ":json", key, "missing"],
        ["FT.DEL", index, key], ["EXISTS", key],
    ):
        yield "legacy search document access", request
    yield "command key specification maps", ["COMMAND", "INFO", "FT.GET", "FT.MGET", "FT.DEL", "FT.SYNADD"]
    yield "command documentation maps", ["COMMAND", "DOCS", "FT.GET", "FT.MGET", "FT.DEL", "FT.SYNADD"]
