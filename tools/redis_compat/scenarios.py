"""Ordered client operations with deterministic keys and wire replies."""


def commands_for(version):
    from json_cases import json_cases
    yield from json_cases(f"p{version}:json")
    prefix = f"p{version}:"
    def key(s):
        return prefix + s
    for request in [
        ["CONFIG", "GET", "databases"], ["SELECT"], ["SELECT", "0", "1"],
        ["SELECT", "15"], ["SET", key("db"), "fifteen"],
        *[["SELECT", i] for i in ("-1", "16", "01", "-0", "+1", "2147483648", "9223372036854775808")],
        ["GET", key("db")], ["SELECT", "0"], ["GET", key("db")],
        ["MULTI"], ["SET", key("tx"), "zero"], ["SELECT", "15"], ["GET", key("tx")],
        ["SET", key("tx"), "fifteen"], ["SELECT", "16"], ["GET", key("tx")],
        ["EXEC"], ["GET", key("tx")], ["SELECT", "0"], ["GET", key("tx")],
    ]:
        yield "database limits and transaction selection", request
    for request in [
        ["SET", key("ttl"), "v"], ["MULTI"], ["PEXPIRE", key("ttl"), "200000", "NX"],
        ["PERSIST", key("ttl")], ["GETEX", key("ttl"), "EX", "300"],
        ["EXPIRE", key("ttl"), "0", "LT"], ["GET", key("ttl")], ["EXEC"], ["EXISTS", key("ttl")],
        ["WATCH", key("ttl")], ["SET", key("ttl"), "w"], ["MULTI"], ["GET", key("ttl")], ["EXEC"],
    ]:
        yield "expiry visibility and WATCH", request
    k = key("s")
    for request in [
        ["XADD", k, "1-0", "f", "one"], ["XADD", k, "2-0", "f", "two"],
        ["XGROUP", "CREATE", k, "g", "0"], ["XREADGROUP", "GROUP", "g", "a", "STREAMS", k, ">"],
        ["XNACK", k, "g", "FIFO", "IDS", "1", "1-0"],
        ["XCLAIM", k, "g", "b", "0", "1-0", "JUSTID"], ["XACK", k, "g", "1-0"],
        ["XTRIM", k, "MINID", "=", "2-0"], ["XADD", k, "MAXLEN", "=", "1", "3-0", "f", "three"],
        ["XRANGE", k, "-", "+"], ["XREVRANGE", k, "+", "-"], ["XREAD", "BLOCK", "1", "STREAMS", k, "0-0"],
    ]:
        yield "stream delivery trimming and references", request
    v = key("vectors")
    for request in [
        ["VADD", v, "VALUES", "2", "1", "0", "e", "NOQUANT", "SETATTR", '{"x":1}'],
        ["VADD", v, "VALUES", "2", "0", "1", "f"], ["TYPE", v], ["VCARD", v], ["VDIM", v],
        ["VISMEMBER", v, "e"], ["VGETATTR", v, "e"], ["VSETATTR", v, "e", '{"x":2}'],
        ["VRANGE", v, "-", "+"], ["VSIM", v, "ELE", "e", "WITHSCORES", "FILTER", ".x == 2"],
        ["VREM", v, "e"], ["VREM", v, "f"], ["TYPE", v],
    ]:
        yield "vector set operations", request
    for label, requests in [
        ("strings", [["SET", key("bin"), b"\x00\xff"], ["GET", key("bin")], ["GETRANGE", key("bin"), "0", "0"],
                     ["APPEND", key("bin"), "z"], ["SET", key("bin"), "y", "NX", "GET"],
                     ["MSET", key("a"), "1", key("b"), "2"], ["MGET", key("b"), key("a"), key("none")],
                     ["INCRBY", key("a"), "-2"], ["GETDEL", key("b")]]),
        ("hash", [["HSET", key("h"), "x", "v"], ["HGET", key("h"), "x"], ["HLEN", key("h")],
                  ["HEXISTS", key("h"), "missing"], ["GET", key("h")], ["HDEL", key("h"), "x"]]),
        ("list", [["RPUSH", key("l"), "a", "b"], ["BLMOVE", key("l"), key("m"), "RIGHT", "LEFT", "0"],
                  ["LRANGE", key("m"), "0", "-1"], ["LPOP", key("l")]]),
        ("set", [["SADD", key("set"), "a", "b"], ["SCARD", key("set")], ["SISMEMBER", key("set"), "b"]]),
        ("sorted set", [["ZADD", key("z"), "2", "b", "1", "a"], ["ZRANGE", key("z"), "0", "-1", "WITHSCORES"]]),
        ("bitmap", [["SETBIT", key("bits"), "7", "1"], ["GETBIT", key("bits"), "7"], ["BITCOUNT", key("bits")]]),
        ("pubsub", [["PUBLISH", key("channel"), "payload"]]),
        ("hyperloglog", [["PFADD", key("hll"), "x"], ["PFCOUNT", key("hll")]]),
        ("geospatial", [["GEOADD", key("geo"), "114.05", "22.55", "sz"], ["GEODIST", key("geo"), "sz", "sz", "km"]]),
        ("lua", [["EVAL", "return {KEYS[1],ARGV[1],redis.call('GET',KEYS[1])}", "1", key("a"), "xyz"],
                 ["SCRIPT", "EXISTS", "0000000000000000000000000000000000000000"],
                 ["FCALL", "missing", "0"]]),
        ("JSON", [["JSON.SET", key("doc"), "$", '{"x":[7,9]}'], ["JSON.GET", key("doc"), "$.x[1]"],
                  ["JSON.TYPE", key("doc"), "$.x"], ["JSON.ARRLEN", key("doc"), "$.x"], ["TYPE", key("doc")]]),
        ("search", [["FT.CREATE", key("idx"), "ON", "HASH", "PREFIX", "1", key("docs/"), "SCHEMA", "text", "TEXT"],
                    ["FT.SEARCH", key("idx"), "*", "NOCONTENT"], ["FT.DROPINDEX", key("idx")]]),
        ("search vector", [["FT.CREATE", key("vidx"), "ON", "HASH", "PREFIX", "1", key("vec/"), "SCHEMA",
                            "v", "VECTOR", "HNSW", "6", "TYPE", "FLOAT32", "DIM", "2", "DISTANCE_METRIC", "COSINE"],
                           ["FT.SEARCH", key("vidx"), "*=>[KNN 1 @v $q]", "PARAMS", "2", "q", b"\0\0\x80?\0\0\0\0",
                            "NOCONTENT", "DIALECT", "2"], ["FT.DROPINDEX", key("vidx")]]),
        ("time series", [["TS.CREATE", key("ts"), "RETENTION", "60000"], ["TS.ADD", key("ts"), "123", "9.5"],
                         ["TS.RANGE", key("ts"), "-", "+"], ["TS.GET", key("ts")]]),
        ("probabilistic", [["BF.ADD", key("bf"), "x"], ["BF.EXISTS", key("bf"), "x"],
                           ["CF.ADD", key("cf"), "x"], ["CF.EXISTS", key("cf"), "x"],
                           ["CMS.INITBYDIM", key("cms"), "16", "2"], ["TOPK.RESERVE", key("top"), "2"],
                           ["TDIGEST.CREATE", key("td")]]),
        ("replication", [["WAIT", "0", "1"]]),
    ]:
        for request in requests:
            yield label, request

    from vector_cases import cases
    yield from cases(version)

    from lua_cases import cases as lua_cases
    yield from lua_cases(version)

    from search_cases import cases as search_cases
    yield from search_cases(version)

    from timeseries_cases import cases as timeseries_cases
    yield from timeseries_cases(version)

    a, b = key("transferA"), key("transferB")
    for cmd in (
        ["DEL",a,b],["RENAME",a,a],["RENAMENX",a,a],["COPY",a,a],["MOVE",a,"0"],
        ["MSETNX",a,"1",a,"2"],["GET",a],["MSETNX",b,"3",a,"2"],["GET",b],
        ["RENAME",a,a],["RENAMENX",a,a],["EXPIREAT",a,"2000000000"],["COPY",a,b],
        ["EXPIRETIME",b],["COPY",a,b],["COPY",a,b,"REPLACE"],["RENAMENX",a,b],["RENAME",a,b],
        ["TOUCH",a,b,b],["COPY",b,b,"DB","1"],["MOVE",b,"1"],["SELECT","1"],["GET",b],["EXPIRETIME",b],
        ["UNLINK",b,b],["SELECT","0"],["MULTI"],["MOVE",b,"1"],["SELECT","1"],["GET",b],
        ["COPY",b,a,"DB","0"],["SELECT","0"],["GET",a],["EXEC"],["EXPIRETIME",a],["DEL",a,b]
    ):
        yield "key transfer and conditional write",cmd

    a,b=key("cas1"),key("cas2")
    for cmd in (["DEL",a,b],["DIGEST",a],["SET",a,"abc","IFNE","abc"],["DIGEST",a],
                ["SET",a,"xyz","IFDEQ","78AF5F94892F3950","GET"],["DIGEST",a],
                ["SET",a,"p","IFEQ","abc"],["SET",a,"p","IFNE","abc"],["SET",a,"p","IFDNE","invalid"],
                ["DELEX",a,"bogus","x"],["DELEX",a,"IFEQ","p"],["DELEX",a,"bad","not checked"],
                ["MSETEX","0",a,"0"],["MSETEX","2",a,"missing"],["MSETEX","2",a,"v",b,"w","NX","EXAT","2000000000"],
                ["MSETEX","2",a,"v2",b,"w2","XX","KEEPTTL"],["EXPIRETIME",a],["MGET",a,b],
                ["MULTI"],["MSETEX","2",a,"w",b,"v","XX","PXAT","2000000000123"],["DELEX",a,"IFNE","v"],
                ["DIGEST",b],["EXEC"],["PEXPIRETIME",b],["DEL",a,b]):
        yield "conditional strings and digest",cmd
